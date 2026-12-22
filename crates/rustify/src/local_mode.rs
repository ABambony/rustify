//! Account-free workspace. Its state and audio engine never construct an
//! AuthSession, a Connect transport, a catalog client, or the online Desk.
use super::{i18n::{tf, tr}, ui_kit::*, Context, Icon, Key, Panel, ScrollArea, Slider, Weight};
use rustify_audio::{probe_local_audio, EqShared, Player as Audio, StreamDecoder};
use rustify_player::{AbRepeat, AbRepeatAction};
use serde::{Deserialize, Serialize};
use std::{
    collections::HashSet,
    fs::{self, File, OpenOptions},
    io::{Read, Write},
    path::{Path, PathBuf},
    sync::{mpsc, Arc},
    time::{Duration, Instant},
};

const STATE_LIMIT: u64 = 12 * 1024 * 1024;
const PLAYLIST_LIMIT: u64 = 2 * 1024 * 1024;
const WALK_LIMIT: usize = 40000;
const TRACK_LIMIT: usize = 4096;
const MUSIC: &[&str] = &["mp3", "m4a", "aac", "wav", "ogg", "oga", "flac"];

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct LocalTrack {
    pub path: PathBuf,
    pub duration_ms: u64,
}
impl LocalTrack {
    pub fn title(&self) -> &str {
        self.path.file_stem().and_then(|s| s.to_str()).unwrap_or(tr("Local Files"))
    }
}

#[derive(Debug, Serialize, Deserialize)]
#[serde(default)]
struct State {
    startup_local: bool,
    tracks: Vec<LocalTrack>,
    queue: Vec<LocalTrack>,
    index: Option<usize>,
    position_ms: u64,
    volume: f32,
}
impl Default for State {
    fn default() -> Self {
        Self { startup_local: false, tracks: Vec::new(), queue: Vec::new(),
            index: None, position_ms: 0, volume: 0.8 }
    }
}

fn state_path() -> PathBuf {
    rustify_core::user_data::data_dir().join("local-mode-v1.json")
}

fn read_bounded(path: &Path, max: u64) -> std::io::Result<Vec<u8>> {
    let meta = fs::symlink_metadata(path)?;
    if !meta.is_file() || meta.len() > max {
        return Err(std::io::Error::other("not a regular file within the allowed size"));
    }
    let mut bytes = Vec::new();
    File::open(path)?.take(max + 1).read_to_end(&mut bytes)?;
    if bytes.len() as u64 > max {
        return Err(std::io::Error::other("file exceeds the allowed size"));
    }
    Ok(bytes)
}

fn read_state(path: &Path) -> std::io::Result<State> {
    let bytes = match read_bounded(path, STATE_LIMIT) {
        Ok(b) => b,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(State::default()),
        Err(e) => return Err(e),
    };
    let mut s: State = serde_json::from_slice(&bytes).map_err(std::io::Error::other)?;
    s.tracks.truncate(TRACK_LIMIT);
    s.queue.truncate(TRACK_LIMIT);
    s.index = s.index.filter(|&i| i < s.queue.len());
    if s.index.is_none() {
        s.position_ms = 0;
    }
    s.volume = s.volume.clamp(0., 1.);
    Ok(s)
}

fn write_state(path: &Path, state: &State) -> std::io::Result<()> {
    let bytes = serde_json::to_vec(state).map_err(std::io::Error::other)?;
    if bytes.len() as u64 > STATE_LIMIT {
        return Err(std::io::Error::other("local state exceeds limit"));
    }
    let dir = path.parent().ok_or_else(|| std::io::Error::other("missing state directory"))?;
    fs::create_dir_all(dir)?;
    let temp = dir.join(format!(".local-mode-{}.tmp", uuid::Uuid::new_v4()));
    let result = (|| {
        let mut f = OpenOptions::new().write(true).create_new(true).open(&temp)?;
        f.write_all(&bytes)?;
        drop(f);
        fs::rename(&temp, path)?;
        Ok(())
    })();
    if result.is_err() {
        let _ = fs::remove_file(&temp);
    }
    result
}

pub(crate) fn prefer_local() -> bool {
    read_state(&state_path()).is_ok_and(|s| s.startup_local)
}

fn ext(path: &Path, allowed: &[&str]) -> bool {
    path.extension().and_then(|s| s.to_str())
        .is_some_and(|s| allowed.iter().any(|e| s.eq_ignore_ascii_case(e)))
}

fn safe_host_path(path: &Path) -> bool {
    let Some(s) = path.to_str() else { return false };
    if s.is_empty() || s.contains(['\n','\r','\0']) || s.starts_with("//") || s.starts_with("\\\\") {
        return false;
    }
    let s = s.as_bytes();
    if let Some(at) = s.iter().position(|&b| b == b':') {
        if !(cfg!(windows) && at == 1 && s[0].is_ascii_alphabetic()
            && s.get(2).is_some_and(|b| matches!(b, b'/' | b'\\'))
            && !s[2..].contains(&b':'))
        {
            return false;
        }
    }
    true
}

fn normal(path: &Path) -> std::io::Result<(PathBuf, fs::Metadata)> {
    if !safe_host_path(path) {
        return Err(std::io::Error::other("non-local or unsupported path"));
    }
    let m = fs::symlink_metadata(path)?;
    if m.file_type().is_symlink() || !(m.is_file() || m.is_dir()) {
        return Err(std::io::Error::other("unsupported filesystem entry"));
    }
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        if m.file_attributes() & 0x400 != 0 {
            return Err(std::io::Error::other("reparse point not supported"));
        }
    }
    let path = fs::canonicalize(path)?;
    // Windows canonicalize uses the verbatim prefix even for a normal drive.
    // Keep normal drive paths in saved state and never accept UNC/device paths.
    #[cfg(windows)]
    let path = {
        use std::path::{Component, Prefix};
        match path.components().next() {
            Some(Component::Prefix(p)) if matches!(p.kind(), Prefix::VerbatimDisk(_) | Prefix::Disk(_)) => {
                let s = path.to_str().ok_or_else(|| std::io::Error::other("non-UTF-8 path"))?;
                PathBuf::from(s.strip_prefix(r"\\?\").unwrap_or(s))
            }
            _ => return Err(std::io::Error::other("not a local drive")),
        }
    };
    if !safe_host_path(&path) {
        return Err(std::io::Error::other("unsupported canonical path"));
    }
    Ok((path, m))
}

fn track(path: &Path) -> Option<LocalTrack> {
    if !ext(path, MUSIC) { return None }
    let (path, meta) = normal(path).ok()?;
    if !meta.is_file() || !ext(&path, MUSIC) { return None }
    Some(LocalTrack { duration_ms: probe_local_audio(&path).ok()??, path })
}

#[derive(Default)]
struct Import { tracks: Vec<LocalTrack>, playlist: bool }

fn import_playlist(path: &Path) -> std::io::Result<Import> {
    let (path, meta) = normal(path)?;
    if !meta.is_file() { return Err(std::io::Error::other("not a playlist file")) }
    let bytes = read_bounded(&path, PLAYLIST_LIMIT)?;
    let manifest = std::str::from_utf8(&bytes).map_err(std::io::Error::other)?;
    let base = path.parent().ok_or_else(|| std::io::Error::other("no playlist directory"))?;
    let tracks = manifest.trim_start_matches('\u{feff}').lines()
        .map(str::trim)
        .filter(|line| !line.is_empty() && !line.starts_with('#'))
        .take(TRACK_LIMIT)
        .filter_map(|line| {
            let path = Path::new(line);
            if !safe_host_path(path) { return None }
            if path.is_absolute() { track(path) } else { track(&base.join(path)) }
        })
        .collect();
    Ok(Import {tracks, playlist:true})
}

fn import_path(path: &Path) -> std::io::Result<Import> {
    let (path, meta) = normal(path)?;
    if meta.is_file() {
        return if ext(&path, &["m3u", "m3u8"]) { import_playlist(&path) }
        else { Ok(Import { tracks: track(&path).into_iter().collect(), playlist: false }) };
    }
    let mut todo = vec![path];
    let mut found = Vec::new();
    let mut walked = 0;
    while let Some(dir) = todo.pop() {
        for entry in fs::read_dir(&dir)? {
            let entry = entry?;
            walked += 1;
            if walked > WALK_LIMIT {
                return Err(std::io::Error::other("folder entry limit exceeded"));
            }
            let ty = entry.file_type()?;
            if ty.is_dir() {
                if let Ok((path, _)) = normal(&entry.path()) { todo.push(path) }
            } else if ty.is_file() {
                if let Some(t) = track(&entry.path()) {
                    found.push(t);
                    if found.len() >= TRACK_LIMIT { break }
                }
            }
        }
        if found.len() >= TRACK_LIMIT { break }
    }
    found.sort_by(|a,b| a.path.cmp(&b.path));
    Ok(Import {tracks:found, playlist:false})
}

fn export_playlist(path: &Path, tracks: &[LocalTrack]) -> std::io::Result<()> {
    if !safe_host_path(path) || !ext(path, &["m3u", "m3u8"]) || tracks.is_empty() {
        return Err(std::io::Error::other("invalid playlist destination or empty queue"));
    }
    let mut contents = String::from("#EXTM3U\n");
    for track in tracks {
        let path =&track.path;
        if path.is_absolute() && safe_host_path(path) {
            contents.push_str(path.to_str().expect("validated UTF-8 path"));
            contents.push('\n');
        }
    }
    if contents == "#EXTM3U\n" {
        return Err(std::io::Error::other("no local paths"));
    }
    // Never overwrite an existing file, including a symlink.
    let mut file = OpenOptions::new().write(true).create_new(true).open(path)?;
    if let Err(e) = file.write_all(contents.as_bytes()) {
        drop(file);
        let _ = fs::remove_file(path);
        return Err(e);
    }
    Ok(())
}

pub(crate) enum LocalUi { Continue, SignIn, Mini, MiniLyrics, Restore }
pub(crate) struct LocalDesk {
    state: State,
    state_path: PathBuf,
    state_writable: bool,
    player: Option<Audio>,
    playing: bool,
    eq: Arc<EqShared>,
    pending: Option<mpsc::Receiver<std::io::Result<Import>>>,
    note: Option<&'static str>,
    queue_view: bool,
    show_hotkeys: bool,
    filter: String,
    path_input: String,
    saved_at: Instant,
    volume_dirty: bool,
    before_mute: f32,
    ab: AbRepeat,
    mini_artwork: crate::mini::MiniArtwork,
    mini_lyrics: crate::mini::MiniLyricsCache,
}

impl LocalDesk {
    pub(crate) fn open() -> Self { Self::open_at(state_path()) }
    fn open_at(path: PathBuf) -> Self {
        let state = read_state(&path);
        let ok = state.is_ok();
        let state=state.unwrap_or_default();
        let before_mute=if state.volume>0. {state.volume} else {0.8};
        let mut desk = Self {
            state, state_path:path, state_writable:ok,
            player:None, playing:false, eq:Arc::new(EqShared::new()), pending:None,
            note:(!ok).then_some("Could not read local player settings. Existing data was kept."),
            queue_view:false, show_hotkeys:false, filter:String::new(), path_input:String::new(), saved_at:Instant::now(), volume_dirty:false, before_mute, ab:AbRepeat::Off, mini_artwork:Default::default(),mini_lyrics:Default::default(),
        };
        desk.state.startup_local = true;
        desk.save();
        desk
    }
    pub(crate) fn current(&self) -> Option<&LocalTrack> {
        self.state.index.and_then(|i| self.state.queue.get(i))
    }
    pub(crate) fn playing(&self) -> bool { self.playing }
    pub(crate) fn volume(&self) -> f32 { self.state.volume }
    pub(crate) fn position_ms(&self) -> u64 {
        self.player.as_ref().map(Audio::position_ms).unwrap_or(self.state.position_ms)
    }
    pub(crate) fn duration_ms(&self) -> u64 {
        self.player.as_ref().map(Audio::total_ms).or_else(|| self.current().map(|t|t.duration_ms)).unwrap_or(0)
    }
    pub(crate) fn set_volume(&mut self, v:f32) {
        if !v.is_finite() { return }
        self.state.volume=v.clamp(0.,1.);
        if self.state.volume > 0. {self.before_mute=self.state.volume}
        self.volume_dirty=true;
        if let Some(p)=&self.player { p.set_volume(self.state.volume) }
    }
    pub(crate) fn save(&mut self) {
        self.state.position_ms = self.position_ms();
        self.saved_at = Instant::now();
        self.volume_dirty=false;
        if self.state_writable && write_state(&self.state_path, &self.state).is_err() {
            self.note=Some("Could not save local player settings.");
        }
    }
    pub(crate) fn leave(&mut self) {
        self.state.startup_local=false;
        self.save();
    }
    fn start(&mut self,index:usize,position:u64) {
        let Some(track)=self.state.queue.get(index).cloned() else {return};
        self.player=None;
        self.playing=false;
        self.ab.clear();
        self.state.index=Some(index);
        self.state.position_ms=position;
        let result=(|| {
            let (path, m)=normal(&track.path).map_err(|e|e.to_string())?;
            if !m.is_file() || !ext(&path,MUSIC) { return Err("not an ordinary audio file".into()) }
            let decoder=StreamDecoder::file(&path)?;
            let audio=Audio::play_decoder(decoder,track.duration_ms,None,self.eq.clone(),self.state.volume)?;
            if position!=0 { audio.seek_ms(position)? }
            Ok::<_,String>(audio)
        })();
        if let Ok(player)=result {
            self.player=Some(player);
            self.playing=true;
            self.note=None;
        } else {
            self.note=Some("Could not play this local audio file.");
        }
        self.save();
    }
    pub(crate) fn toggle(&mut self) {
        if let Some(player)=&self.player {
            self.playing=player.toggle_pause();
            self.save();
        } else if !self.state.queue.is_empty() {
            self.start(self.state.index.unwrap_or(0),self.state.position_ms);
        }
    }
    pub(crate) fn skip(&mut self,delta:i32) {
        if self.state.queue.is_empty() {return}
        let n=self.state.index.map_or(0,|n|n.saturating_add_signed(delta as isize));
        if n < self.state.queue.len() { self.start(n,0) }
    }
    pub(crate) fn seek_ms(&mut self,value:u64) {
        let duration=self.duration_ms();
        if duration==0 { return }
        let value=self.ab.seek_target(value.min(duration.saturating_sub(1)));
        if self.player.as_ref().is_some_and(|p| p.seek_ms(value).is_err()) {
            self.note=Some("Could not seek in this local audio file.");
            return;
        }
        self.state.position_ms=value;
        if self.player.is_none() { self.save() }
    }
    pub(crate) fn import(&mut self,path:PathBuf) {
        if self.pending.is_some() {return}
        self.note=Some("Scanning…");
        let (tx,rx)=mpsc::channel();
        self.pending=Some(rx);
        std::thread::spawn(move|| {
            let result=if path.as_os_str().is_empty() {
                match super::native::pick_folder() { Some(p)=>import_path(Path::new(&p)), None=>Ok(Import::default()) }
            } else { import_path(&path) };
            let _=tx.send(result);
        });
    }
    fn merge_import(&mut self, data:Import) {
        if data.tracks.is_empty() {
            self.note=Some("No playable local files were added.");
            return;
        }
        let mut known:HashSet<_>=self.state.tracks.iter().map(|t|t.path.clone()).collect();
        for t in &data.tracks {
            if self.state.tracks.len()>=TRACK_LIMIT {break}
            if known.insert(t.path.clone()) { self.state.tracks.push(t.clone()) }
        }
        if data.playlist {
            // Import appends playlist order (including deliberate duplicates).
            let room=TRACK_LIMIT.saturating_sub(self.state.queue.len());
            self.state.queue.extend(data.tracks.into_iter().take(room));
            self.queue_view=true;
        }
        self.note=Some("Local files updated");
        self.save();
    }
    pub(crate) fn can_previous(&self) -> bool {
        self.state.index.is_some_and(|i| i > 0)
    }
    pub(crate) fn can_next(&self) -> bool {
        self.state.index.is_none_or(|i| i + 1 < self.state.queue.len()) && !self.state.queue.is_empty()
    }
    pub(crate) fn loop_active(&self) -> bool {
        self.playing && self.ab.bounds().is_some()
    }
    fn mark(&mut self, action:AbRepeatAction) {
        if self.player.is_none() {return}
        let (now,duration)=(self.position_ms(),self.duration_ms());
        if self.ab.apply(action,now,duration) && action==AbRepeatAction::SetEnd {
            if let Some((a,_))=self.ab.bounds() {self.seek_ms(a)}
        }
    }
    fn remove_queue(&mut self,i:usize) {
        if i>=self.state.queue.len() {return}
        self.state.queue.remove(i);
        if let Some(current)=self.state.index {
            if i==current {
                self.player=None;
                self.playing=false;
                self.ab.clear();
                self.state.position_ms=0;
                self.state.index=(!self.state.queue.is_empty()).then(||
                    i.min(self.state.queue.len().saturating_sub(1)));
            } else if i<current {
                self.state.index=Some(current-1);
            }
        }
        self.save();
    }
    pub(crate) fn tick(&mut self) {
        if let Some(pending)=&self.pending {
            match pending.try_recv() {
                Ok(Ok(data))=>{self.pending=None;self.merge_import(data)}
                Ok(Err(_))|Err(mpsc::TryRecvError::Disconnected)=>{
                    self.pending=None;
                    self.note=Some("Could not import local files or playlist.");
                }
                Err(mpsc::TryRecvError::Empty)=>{}
            }
        }
        if self.player.as_ref().is_some_and(|p|p.stream_error().is_some()) {
            self.state.position_ms=self.position_ms();
            self.player=None;
            self.playing=false;
            self.ab.clear();
            self.note=Some("Could not play this local audio file.");
            self.save();
            return;
        }
        let finished=self.player.as_ref().is_some_and(Audio::is_finished);
        if let Some(start)=self.ab.loop_target(self.position_ms(),self.duration_ms(),self.playing,finished) {
            if let Some(player)=&self.player {
                player.pause();
                if player.seek_ms(start).is_ok() {
                    player.resume();
                    return;
                }
                self.ab.clear();
                self.playing=false;
                self.note=Some("Could not seek in this local audio file.");
                return;
            }
        }
        if finished && self.playing {
            self.player=None;
            self.playing=false;
            self.ab.clear();
            self.state.position_ms=0;
            if let Some(next)=self.state.index.map(|i|i+1).filter(|&i|i<self.state.queue.len()) {
                self.start(next,0);
            } else {self.save()}
        } else if (self.playing && self.saved_at.elapsed()>=Duration::from_secs(5))
            || (self.volume_dirty && self.saved_at.elapsed()>=Duration::from_millis(600)) {
            self.save()
        }
    }
    pub(crate) fn clear_mini(&mut self, ctx:&mut Context) {
        self.mini_artwork.clear(ctx);
        self.mini_lyrics.clear()
    }
    pub(crate) fn render_mini(&mut self,ctx:&mut Context,glow:crate::ImageId,lyrics_open:bool)->LocalUi {
        use crate::mini::{self, MiniAction};
        self.tick();
        if self.playing || self.volume_dirty || self.pending.is_some() {
            ctx.request_repaint_after(Duration::from_millis(if self.loop_active(){22}else{85}));
        }
        let track=self.current();
        let path=track.map(|t|t.path.clone());
        let mut snapshot=mini::Snapshot {
            track_key:track.map(|t|t.path.to_string_lossy().into_owned()).unwrap_or_default(),
            title:track.map(|t|t.title().to_owned()).unwrap_or_else(||tr("Local player").to_owned()),
            artist:tr("Local Files").to_owned(),
            playing:self.playing(),loading:self.pending.is_some(),has_track:track.is_some(),
            can_toggle:track.is_some()||!self.state.queue.is_empty(),
            can_previous:self.can_previous(),can_next:self.can_next(),
            can_seek:track.is_some()&&self.duration_ms()>0,can_volume:true,
            position_ms:self.position_ms(),duration_ms:self.duration_ms(),volume:self.volume(),
            ab_available:self.player.is_some()&&self.duration_ms()>=rustify_player::MIN_AB_GAP_MS,
            ab:self.ab,lyrics:mini::LyricsPanel::default(),
        };
        if lyrics_open{snapshot.lyrics=self.mini_lyrics.load_path(ctx,path.clone());}
        match mini::draw(ctx,glow,&snapshot,|ui,a|self.mini_artwork.draw_path(ui,a,path.clone())) {
            Some(MiniAction::Restore)=>{self.clear_mini(ctx);return LocalUi::Restore}
            Some(MiniAction::Lyrics)=>return LocalUi::MiniLyrics,
            Some(MiniAction::LoadLyrics)=>self.mini_lyrics.request_path(path),
            Some(MiniAction::Toggle)=>self.toggle(),
            Some(MiniAction::Previous)=>self.skip(-1),
            Some(MiniAction::Next)=>self.skip(1),
            Some(MiniAction::Mute)=>{
                let v=self.volume();self.set_volume(if v>0. {0.} else {self.before_mute})
            }
            Some(MiniAction::Volume(v))=>self.set_volume(v),
            Some(MiniAction::Seek(ms))=>self.seek_ms(ms),
            Some(MiniAction::Ab(a))=>self.mark(a),
            None=>{}
        }
        LocalUi::Continue
    }
    pub(crate) fn render(&mut self, ctx:&mut Context) -> LocalUi {
        self.tick();
        if self.playing || self.pending.is_some() || self.volume_dirty {
            ctx.request_repaint_after(Duration::from_millis(if self.loop_active() {22} else {85}))
        }
        let a=ctx.screen.shrink(10.);
        let mut dismiss=LocalUi::Continue;
        Panel::new("account-free-local", super::sub(a,0.,34.,a.width(),a.height()-36.))
            .corner(24.).padding(14.).show(ctx,|ui| {
            let a=ui.available();
            let w=a.width();
            let h=a.height();
            if self.show_hotkeys {
                if pill(ui,"local-settings-back",sub(a,0.,0.,184.,36.),tr("Local player"),Some(Icon::ChevronLeft),false)
                    || ui.ctx.input.take_key(Key::Escape) {
                    self.show_hotkeys=false;
                }
                ui.in_rect("local-hotkeys-view",sub(a,0.,50.,w,(h-50.).max(20.)),|ui| {
                    ScrollArea::new().show(ui, |ui| {
                        crate::appearance::settings(ui);
                        crate::hotkeys::settings(ui);
                    });
                });
                return;
            }
            text(ui,sub(a,0.,0.,(w-335.).max(80.),38.),tr("Local player"),24.,Weight::Bold,WHITE);
            if pill(ui,"local-back",sub(a,w-170.,0.,170.,36.),tr("Back to sign-in"),Some(Icon::Close),false) {
                dismiss=LocalUi::SignIn;
            }
            if pill(ui,"local-mini",sub(a,w-330.,0.,150.,36.),tr("Mini player"),Some(Icon::Expand),false) {
                dismiss=LocalUi::Mini;
            }
            text(ui,sub(a,0.,40.,w,24.),
                self.note.map(tr).unwrap_or_else(||tr("Play files from this device. No account or internet needed.")),
                14.,Weight::Medium,MUTED);
            ui.in_rect("local-utils",sub(a,0.,68.,w,37.),|ui|ui.horizontal(|ui| {
                if action(ui,tr("Add folder"),Icon::Plus,true) {self.import(PathBuf::new())}
                if action(ui,tr("Library"),Icon::Library,!self.queue_view) {self.queue_view=false}
                if action(ui,tr("Queue"),Icon::MusicQueue,self.queue_view) {self.queue_view=true}
            }));
            if pill(ui,"local-show-hotkeys",sub(a,w-258.,68.,168.,36.),tr("Settings"),Some(Icon::Keyboard),false) {
                self.show_hotkeys=true;
            }
            let start=match self.ab {AbRepeat::Start(a)=>Some(a),AbRepeat::Active{start_ms,..}=>Some(start_ms),_=>None};
            let end=self.ab.bounds().map(|(_,b)|b);
            let a_label=start.map_or_else(||tr("Set loop start A").to_owned(), |ms|
                tf("Clear A–B repeat (A: {time})",&[("time",&super::format_ms(ms))]));
            let b_label=end.map_or_else(||tr("Set loop end B (at least 0.5 s after A)").to_owned(),|ms|
                tf("Clear A–B repeat (B: {time})",&[("time",&super::format_ms(ms))]));
            for (key,x,label,enabled,action,active) in [
                ("local-marker-a",w-79.,a_label,self.player.is_some(),
                    if start.is_some() {AbRepeatAction::Clear} else {AbRepeatAction::SetStart},start.is_some()),
                ("local-marker-b",w-39.,b_label,self.player.is_some()&&start.is_some(),
                    if end.is_some() {AbRepeatAction::Clear} else {AbRepeatAction::SetEnd},end.is_some()),
            ] {
                let button=sub(a,x,68.,37.,36.);
                let character=if key.ends_with("-a") {"A"} else {"B"};
                let from=ui.ctx.access_nodes().len();
                let clicked=ui.add_enabled(enabled,|ui|pill(ui,key,button,character,None,active));
                if let Some(node)=ui.ctx.access_nodes().get(from) {
                    let id=node.id;
                    ui.ctx.access_label(id,label);
                }
                if clicked { self.mark(action) }
            }
            let mut text_focus=ui.in_rect("local-path",sub(a,0.,111.,(w-333.).max(100.),35.),|ui|
                ui.text_edit(&mut self.path_input,tr("Local path or .m3u8")).focused);
            if pill(ui,"local-import",sub(a,w-325.,111.,145.,35.),tr("Import path"),Some(Icon::Plus),false)
                && !self.path_input.trim().is_empty() {
                self.import(PathBuf::from(self.path_input.trim()));
            }
            if pill(ui,"local-export",sub(a,w-173.,111.,173.,35.),tr("Export M3U8"),Some(Icon::Download),false)
                && !self.path_input.trim().is_empty() {
                if export_playlist(Path::new(self.path_input.trim()),&self.state.queue).is_ok() {
                    self.note=Some("Local playlist exported.");
                } else {
                    self.note=Some("Could not export playlist. Choose a new .m3u8 file path.");
                }
            }
            text_focus|=ui.in_rect("local-filter",sub(a,0.,150.,w,35.),|ui|
                ui.search_field(&mut self.filter,tr("Filter local files")).focused);
            let filter=self.filter.to_lowercase();
            let rows=if self.queue_view {&self.state.queue} else {&self.state.tracks};
            let matches:Vec<_>=rows.iter().enumerate().filter(|(_,t)|filter.is_empty()
                || t.title().to_lowercase().contains(&filter)).map(|(i,t)|(i,t.clone())).collect();
            let item_area=sub(a,0.,191.,w,(h-278.).max(24.));
            let mut selected=None;
            let mut queued=None;
            let mut removed=None;
            if matches.is_empty() {
                text(ui,sub(item_area,0.,8.,w,40.),
                    tr("Drop a local audio file, folder, or M3U playlist here."),14.,Weight::Medium,MUTED);
            } else {
                ui.in_rect("local-songs",item_area,|ui| {
                    ScrollArea::new().show(ui,|ui| {
                        for (i,t) in matches {
                            let r=row(ui,34.);
                            let rw=r.width();
                            let title=sub(r,7.,0.,(rw-111.).max(0.),34.);
                            text(ui,title,t.title(),14.,Weight::Medium,WHITE);
                            let this=sub(r,rw-100.,0.,40.,34.);
                            if icon(ui,("local-play",i),this,Icon::Play,tr("Play"),false) {selected=Some(i)}
                            let add=sub(r,rw-52.,0.,40.,34.);
                            if !self.queue_view && icon(ui,("local-queue",i),add,Icon::Plus,tr("Queue"),false) {
                                queued=Some(t)
                            }
                            if self.queue_view && icon(ui,("local-queue-remove",i),add,Icon::Close,tr("Remove from queue"),false) {
                                removed=Some(i)
                            }
                        }
                    });
                });
            }
            if let Some(i)=removed {self.remove_queue(i)}
            if let Some(t)=queued {
                if self.state.queue.len()<TRACK_LIMIT {self.state.queue.push(t);self.save()}
            }
            if let Some(i)=selected {
                if !self.queue_view { self.state.queue=self.state.tracks.clone() }
                self.start(i,0)
            }
            let mut pos=self.position_ms() as f32;
            let duration=self.duration_ms();
            ui.in_rect("local-seek",sub(a,0.,h-84.,w,30.),|ui| {
                if duration>0 && ui.add(Slider::new(&mut pos,0.0..=duration as f32).width(w)).changed() {
                    self.seek_ms(pos as u64)
                }
            });
            ui.in_rect("local-transport",sub(a,0.,h-48.,w,39.),|ui|ui.horizontal(|ui| {
                if action(ui,tr("Previous"),Icon::Backward,false) {self.skip(-1)}
                let (label, play)=if self.playing {(tr("Pause"),Icon::Pause)} else {(tr("Play"),Icon::Play)};
                if action(ui,label,play,true) {self.toggle()}
                if action(ui,tr("Next"),Icon::Forward,false) {self.skip(1)}
                let mut volume=self.volume();
                let from=ui.ctx.access_nodes().len();
                if ui.add(Slider::new(&mut volume,0.0..=1.0).width(118.)).changed() {
                    self.set_volume(volume)
                }
                ui.ctx.access_label_since(from,tr("Volume"));
                if let Some(t)=self.current() {
                    let a=tf("Local track: {title}",&[("title",t.title())]);
                    let b=ui.available();
                    text(ui,sub(b,8.,0.,(b.width()-8.).max(0.),35.),&a,13.,Weight::Medium,MUTED);
                }
            }));
            if !text_focus && ui.ctx.input.take_key(Key::Space) {self.toggle()}
            if !text_focus && self.ab!=AbRepeat::Off && ui.ctx.input.take_key(Key::Escape) {
                self.ab.clear()
            }
        });
        dismiss
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Fixture(PathBuf);
    impl Fixture {
        fn new() -> Self {
            let p = std::env::temp_dir().join(format!("rustify-local-{}", uuid::Uuid::new_v4()));
            fs::create_dir(&p).unwrap();
            Self(p)
        }
    }
    impl Drop for Fixture {
        fn drop(&mut self) { let _ = fs::remove_dir_all(&self.0); }
    }
    fn wav(p: &Path, seconds: u32) {
        let length = 16000 * seconds;
        let mut bytes = b"RIFF".to_vec();
        bytes.extend((36 + length).to_le_bytes());
        bytes.extend(b"WAVEfmt ");
        bytes.extend(16u32.to_le_bytes());
        bytes.extend(1u16.to_le_bytes());
        bytes.extend(1u16.to_le_bytes());
        bytes.extend(8000u32.to_le_bytes());
        bytes.extend(16000u32.to_le_bytes());
        bytes.extend(2u16.to_le_bytes());
        bytes.extend(16u16.to_le_bytes());
        bytes.extend(b"data");
        bytes.extend(length.to_le_bytes());
        for frame in 0..(length / 2) {
            bytes.extend((((frame % 80) as i16 - 40) * 90).to_le_bytes());
        }
        fs::write(p, bytes).unwrap();
    }

    #[test]
    fn local_playlist_order_and_scope() {
        let tmp = Fixture::new();
        let a = tmp.0.join("A.wav");
        let b = tmp.0.join("Б.wav");
        wav(&a, 1);
        wav(&b, 1);
        fs::write(tmp.0.join("corrupt.wav"), b"not audio").unwrap();
        let name = tmp.0.join("Test.m3u8");
        fs::write(&name,
            "\u{feff}#EXTM3U\r\nБ.wav\r\nhttps://127.0.0.1/not-local.wav\r\nfile:///A.wav\r\n//127.0.0.1/share/A.wav\r\ncorrupt.wav\r\nA.wav\r\nmissing.wav\r\nБ.wav\n").unwrap();
        let m = import_path(&name).unwrap();
        assert!(m.playlist);
        let names: Vec<_> = m.tracks.iter().map(LocalTrack::title).collect();
        assert_eq!(names, ["Б", "A", "Б"]);
        let out = tmp.0.join("out.m3u8");
        export_playlist(&out, &m.tracks).unwrap();
        let proposed = fs::read(&out).unwrap();
        assert!(export_playlist(&out, &m.tracks).is_err());
        assert_eq!(fs::read(&out).unwrap(), proposed);
        assert_eq!(import_path(&out).unwrap().tracks, m.tracks);
        let scan = import_path(&tmp.0).unwrap();
        assert!(!scan.playlist && scan.tracks.len() == 2);
    }

    #[test]
    fn local_workspace_is_separately_persistent_and_does_not_rewrite_corruption() {
        let tmp = Fixture::new();
        let track = tmp.0.join("A.wav");
        wav(&track, 2);
        let p = tmp.0.join("local-state.json");
        let mut d = LocalDesk::open_at(p.clone());
        let row = super::track(&track).unwrap();
        d.merge_import(Import { tracks: vec![row.clone(), row], playlist:true });
        d.state.index=Some(1);
        d.state.position_ms=350;
        d.set_volume(0.41);
        d.save();
        let saved = read_state(&p).unwrap();
        assert!(saved.startup_local);
        assert_eq!(saved.tracks.len(),1);
        assert_eq!(saved.queue.len(),2);
        assert_eq!(saved.index,Some(1));
        assert_eq!(saved.position_ms,350);
        assert_eq!(saved.volume,0.41);
        assert!(!LocalDesk::open_at(p.clone()).playing());
        d.remove_queue(0);
        assert_eq!(d.state.index,Some(0));
        d.leave();
        assert!(!read_state(&p).unwrap().startup_local);
        fs::write(&p,b"invalid state").unwrap();
        let mut broken=LocalDesk::open_at(p.clone());
        broken.set_volume(0.22);
        broken.save();
        assert_eq!(fs::read(&p).unwrap(),b"invalid state");
    }

    #[cfg(target_os = "linux")]
    #[test]
    #[ignore = "requires Vulkan/Lavapipe and an isolated ALSA null sink"]
    fn local_workspace_headless_signed_out_click_import_play() {
        use crate::{Auth, Rustify};
        use rust_glass::{headless::Headless, input::Event as E, accessibility::Role};
        assert_eq!(std::env::var("RUSTIFY_SYNTHETIC_LOCAL_QA").as_deref(),Ok("1"));
        let parent_ns=std::env::var("RUSTIFY_QA_PARENT_NETNS").unwrap();
        assert_ne!(fs::read_link("/proc/self/ns/net").unwrap().to_str().unwrap(),parent_ns);
        let temp=Fixture::new();
        let file=temp.0.join("Generated song.wav");
        wav(&file,6);
        let mut host=Headless::new(760,540,1.).unwrap();
        host.ctx.set_accessibility(true);
        host.ctx.theme.dark=true;
        let mut app=Rustify {
            window:None, mini:crate::mini::MiniWindow::default(), auth:Auth::Start("Connect your Spotify account to get started."),
            rx:mpsc::channel().1, task:None, desk:None, local:None,
            glow:Some(crate::glow(&mut host.ctx)), login_since:None,
            css:crate::css::CssWatcher::new(crate::css::default_css_path()),
            global_hotkeys:crate::hotkeys::Controller::default(),
        };
        host.step(&mut app,0.02,&[E::Focus(true)]);
        host.settle(&mut app,0.6);
        let button=host.ctx.access_nodes().iter().find(|n|n.role==Role::Button && n.label=="Use local player")
            .expect("visible local-mode entry").rect.center();
        host.step(&mut app,0.04,&[E::PointerMoved(button)]);
        host.step(&mut app,0.04,&[E::PointerDown]);
        host.step(&mut app,0.04,&[E::PointerUp]);
        assert!(app.local.is_some() && app.desk.is_none() && app.task.is_none());
        rust_glass::App::file_dropped(&mut app,&mut host.ctx,&file);
        let begin=Instant::now();
        while app.local.as_ref().unwrap().state.tracks.is_empty() {
            assert!(begin.elapsed() < Duration::from_secs(5),"local import timeout");
            host.step(&mut app,0.03,&[]);
            std::thread::sleep(Duration::from_millis(12));
        }
        host.step(&mut app,0.03,&[]);
        let play=host.ctx.access_nodes().iter().filter(|n|n.role==Role::Button && n.label=="Play")
            .min_by(|a,b|a.rect.top().total_cmp(&b.rect.top())).expect("play row")
            .rect.center();
        host.step(&mut app,0.03,&[E::PointerMoved(play)]);
        host.step(&mut app,0.03,&[E::PointerDown]);
        host.step(&mut app,0.03,&[E::PointerUp]);
        let begin=Instant::now();
        while app.local.as_ref().unwrap().position_ms()==0 {
            assert!(begin.elapsed()<Duration::from_secs(5),"software playback did not start");
            host.step(&mut app,0.03,&[]);
            std::thread::sleep(Duration::from_millis(15));
        }
        let local=app.local.as_mut().unwrap();
        assert!(local.playing() && local.current().unwrap().title()=="Generated song");
        assert_eq!(local.duration_ms(),6000);
        local.toggle();
        assert!(!local.playing());
        local.seek_ms(480);
        assert_eq!(local.position_ms(),480);
        local.mark(AbRepeatAction::SetStart);
        local.seek_ms(1250);
        local.mark(AbRepeatAction::SetEnd);
        assert_eq!(local.ab.bounds(),Some((480,1250)));
        assert_eq!(local.position_ms(),480);
        assert!(!local.playing());
        local.seek_ms(1900);
        assert_eq!(local.position_ms(),480);
        local.mark(AbRepeatAction::Clear);
        local.seek_ms(1900);
        assert_eq!(local.position_ms(),1900);
        assert!(app.task.is_none() && app.desk.is_none());
        if let Some(p)=std::env::var_os("RUSTIFY_LOCAL_QA_SHOT") {
            image::RgbaImage::from_raw(760,540,host.pixels()).unwrap().save(p).unwrap();
        }
    }
    #[test]
    #[ignore = "requires Headless GPU; signed-out local adapter, no audio device or provider"]
    fn local_mini_adapter_seek_volume_restore() {
        use rust_glass::{headless::Headless,input::Event as E,accessibility::Role};
        use crate::{App,FrameInfo,ImageId};
        assert_eq!(std::env::var("RUSTIFY_SYNTHETIC_LOCAL_QA").as_deref(),Ok("1"));
        let parent=std::env::var("RUSTIFY_QA_PARENT_NETNS").unwrap();
        assert_ne!(fs::read_link("/proc/self/ns/net").unwrap().to_str().unwrap(),parent);
        crate::i18n::set(crate::i18n::Language::English);
        let fixture=Fixture::new();
        let path=fixture.0.join("Local mini fixture.wav");
        wav(&path,6);
        let mut desk=LocalDesk::open_at(fixture.0.join("mini-state.json"));
        let row=super::track(&path).unwrap();
        desk.merge_import(Import{tracks:vec![row],playlist:true});
        desk.state.index=Some(0);
        desk.state.position_ms=1000;
        desk.set_volume(0.6);
        assert!(desk.player.is_none()&&!desk.playing());
        struct Demo{desk:LocalDesk,glow:ImageId,restore:bool}
        impl App for Demo{
            fn update(&mut self,ctx:&mut Context,_:&FrameInfo){
                if matches!(self.desk.render_mini(ctx,self.glow,false),LocalUi::Restore){self.restore=true;}
            }
        }
        let mut host=Headless::new(320,132,1.).unwrap();
        host.ctx.theme.dark=true;
        host.ctx.set_accessibility(true);
        let glow=crate::glow(&mut host.ctx);
        let mut app=Demo{desk,glow,restore:false};
        host.step(&mut app,0.05,&[E::Focus(true)]);
        for _ in 0..5{host.step(&mut app,0.05,&[]);}
        let drag=|h:&mut Headless,a:&mut Demo,label:&str,start:f32,end:f32|{
            let r=h.ctx.access_nodes().iter().find(|n|n.role==Role::Slider&&n.label==label)
                .expect("named actual local mini slider").rect;
            let p=|f:f32|crate::vec2(r.left()+r.width()*f,r.center().y);
            h.step(a,0.05,&[E::PointerMoved(p(start))]);
            h.step(a,0.05,&[E::PointerDown]);
            h.step(a,0.05,&[E::PointerMoved(p(end))]);
            h.step(a,0.05,&[E::PointerUp]);
            h.step(a,0.05,&[]);
        };
        drag(&mut host,&mut app,"Playback position",0.17,0.65);
        assert!((3000..5000).contains(&app.desk.position_ms()),"seek {}",app.desk.position_ms());
        drag(&mut host,&mut app,"Volume",0.6,0.28);
        assert!((0.1..0.5).contains(&app.desk.volume()),"volume {}",app.desk.volume());
        let restore=host.ctx.access_nodes().iter().find(|n|n.role==Role::Button&&n.label=="Restore window").unwrap().rect.center();
        host.step(&mut app,0.05,&[E::PointerMoved(restore)]);
        host.step(&mut app,0.05,&[E::PointerDown]);
        host.step(&mut app,0.05,&[E::PointerUp]);
        assert!(app.restore && app.desk.player.is_none() && !app.desk.playing());
    }

}
