//! Platform transport controls: Windows SMTC, Linux MPRIS2 D-Bus and macOS
//! Now Playing / remote commands.
#[cfg(windows)]
use super::*;
#[cfg(not(any(target_os = "windows", target_os = "linux", target_os = "macos")))]
use super::*;

#[cfg(windows)]
use rust_glass::winit::raw_window_handle::{HasWindowHandle, RawWindowHandle};
#[cfg(windows)]
use std::sync::atomic::{AtomicI8, Ordering};
#[cfg(windows)]
use windows::{
    core::{factory, Result, HSTRING},
    Foundation::{TimeSpan, TypedEventHandler},
    Media::{
        MediaPlaybackStatus as Status, MediaPlaybackType,
        PlaybackPositionChangeRequestedEventArgs as Seek, SystemMediaTransportControls as Controls,
        SystemMediaTransportControlsButton as Button,
        SystemMediaTransportControlsButtonPressedEventArgs as Press,
        SystemMediaTransportControlsTimelineProperties as Timeline,
    },
    Win32::{Foundation::HWND, System::WinRT::ISystemMediaTransportControlsInterop},
};

#[cfg(target_os = "linux")]
mod linux {
    use rust_glass::winit::window::Window;
    use rustify_player::{Player, PlayerState, RepeatMode};
    use std::collections::HashMap;
    use std::sync::atomic::{AtomicI8, Ordering};
    use std::sync::{Arc, Mutex};
    use std::time::Instant;
    use zbus::blocking::Connection;
    use zbus::interface;
    use zbus::zvariant::{ObjectPath, OwnedObjectPath, OwnedValue, Str, Value};

    const BUS_NAME: &str = "org.mpris.MediaPlayer2.rustify";
    const OBJECT_PATH: &str = "/org/mpris/MediaPlayer2";
    const PLAYER_IFACE: &str = "org.mpris.MediaPlayer2.Player";

    struct MprisRoot;

    #[interface(name = "org.mpris.MediaPlayer2")]
    impl MprisRoot {
        #[zbus(property)]
        fn can_quit(&self) -> bool {
            false
        }
        #[zbus(property)]
        fn can_raise(&self) -> bool {
            false
        }
        #[zbus(property)]
        fn has_track_list(&self) -> bool {
            false
        }
        #[zbus(property)]
        fn identity(&self) -> String {
            "Rustify".into()
        }
        #[zbus(property)]
        fn desktop_entry(&self) -> String {
            "rustify".into()
        }
        #[zbus(property)]
        fn supported_uri_schemes(&self) -> Vec<String> {
            Vec::new()
        }
        #[zbus(property)]
        fn supported_mime_types(&self) -> Vec<String> {
            Vec::new()
        }
    }

    struct MprisState {
        status: &'static str,
        track_id: String,
        title: String,
        artists: Vec<String>,
        album: Option<String>,
        art_url: Option<String>,
        duration_ms: u64,
        shuffle: bool,
        loop_status: &'static str,
        pending_seek: Option<i64>,
    }

    impl Default for MprisState {
        fn default() -> Self {
            Self {
                status: "Stopped",
                track_id: String::new(),
                title: String::new(),
                artists: Vec::new(),
                album: None,
                art_url: None,
                duration_ms: 0,
                shuffle: false,
                loop_status: "None",
                pending_seek: None,
            }
        }
    }

    fn text_value(s: &str) -> OwnedValue {
        OwnedValue::from(Str::from(s.to_string()))
    }

    impl MprisState {
        fn metadata(&self) -> HashMap<String, OwnedValue> {
            let mut map = HashMap::new();
            if self.track_id.is_empty() {
                return map;
            }
            if let Ok(path) = OwnedObjectPath::try_from(self.track_id.clone()) {
                map.insert("mpris:trackid".into(), OwnedValue::from(path.into_inner()));
            }
            map.insert(
                "mpris:length".into(),
                OwnedValue::from(self.duration_ms.saturating_mul(1000) as i64),
            );
            map.insert("xesam:title".into(), text_value(&self.title));
            if !self.artists.is_empty() {
                if let Ok(v) = OwnedValue::try_from(Value::from(self.artists.clone())) {
                    map.insert("xesam:artist".into(), v);
                }
            }
            if let Some(album) = &self.album {
                if !album.is_empty() {
                    map.insert("xesam:album".into(), text_value(album));
                }
            }
            if let Some(art_url) = &self.art_url {
                if !art_url.is_empty() {
                    map.insert("mpris:artUrl".into(), text_value(art_url));
                }
            }
            map
        }
    }

    fn track_id(uri: &str) -> String {
        let mut hash = 0xcbf29ce484222325u64;
        for byte in uri.bytes() {
            hash ^= byte as u64;
            hash = hash.wrapping_mul(0x100000001b3);
        }
        format!("/org/rustify/track/{hash:016x}")
    }

    struct MprisPlayer {
        state: Arc<Mutex<MprisState>>,
        player: Player,
        direction: Arc<AtomicI8>,
    }

    impl MprisPlayer {
        fn with_state<R>(&self, f: impl FnOnce(&MprisState) -> R) -> R {
            let guard = self.state.lock().unwrap_or_else(|e| e.into_inner());
            f(&guard)
        }
        fn lock_state(&self) -> std::sync::MutexGuard<'_, MprisState> {
            self.state.lock().unwrap_or_else(|e| e.into_inner())
        }
    }

    #[interface(name = "org.mpris.MediaPlayer2.Player")]
    impl MprisPlayer {
        #[zbus(property)]
        fn playback_status(&self) -> String {
            self.with_state(|s| s.status.to_string())
        }
        #[zbus(property)]
        fn loop_status(&self) -> String {
            self.with_state(|s| s.loop_status.to_string())
        }
        #[zbus(property)]
        fn set_loop_status(&self, value: String) {
            let (mode, name) = match value.as_str() {
                "Playlist" => (RepeatMode::Context, "Playlist"),
                "Track" => (RepeatMode::Track, "Track"),
                _ => (RepeatMode::Off, "None"),
            };
            self.lock_state().loop_status = name;
            self.player.set_repeat(mode);
        }
        #[zbus(property)]
        fn rate(&self) -> f64 {
            1.0
        }
        #[zbus(property)]
        fn shuffle(&self) -> bool {
            self.with_state(|s| s.shuffle)
        }
        #[zbus(property)]
        fn set_shuffle(&self, value: bool) {
            self.lock_state().shuffle = value;
            self.player.set_shuffle(value);
        }
        #[zbus(property)]
        fn metadata(&self) -> HashMap<String, OwnedValue> {
            self.with_state(|s| s.metadata())
        }
        #[zbus(property)]
        fn volume(&self) -> f64 {
            f64::from(self.player.snapshot().volume.clamp(0.0, 1.0))
        }
        #[zbus(property)]
        fn position(&self) -> i64 {
            self.player.snapshot().position_ms.saturating_mul(1000) as i64
        }
        #[zbus(property)]
        fn can_play(&self) -> bool {
            true
        }
        #[zbus(property)]
        fn can_pause(&self) -> bool {
            true
        }
        #[zbus(property)]
        fn can_seek(&self) -> bool {
            true
        }
        #[zbus(property)]
        fn can_go_next(&self) -> bool {
            true
        }
        #[zbus(property)]
        fn can_go_previous(&self) -> bool {
            true
        }
        #[zbus(property)]
        fn can_control(&self) -> bool {
            true
        }

        fn next(&self) {
            self.direction.store(1, Ordering::Relaxed);
            self.player.next();
        }
        fn previous(&self) {
            self.direction.store(-1, Ordering::Relaxed);
            self.player.previous();
        }
        fn pause(&self) {
            let a = self.player.snapshot();
            if a.is_playing() {
                self.player.toggle_pause();
            }
        }
        fn play(&self) {
            let a = self.player.snapshot();
            if a.paused && a.now_playing.is_some() {
                self.player.toggle_pause();
            }
        }
        fn play_pause(&self) {
            let a = self.player.snapshot();
            if a.now_playing.is_some() {
                self.player.toggle_pause();
            }
        }
        fn stop(&self) {
            self.player.stop();
        }
        fn seek(&self, offset: i64) {
            let a = self.player.snapshot();
            let current = a.position_ms as i64;
            let maximum = a.duration_ms as i64;
            let target = current
                .saturating_add(offset / 1000)
                .clamp(0, maximum.max(0));
            self.player.seek_ms(target as u64);
            self.lock_state().pending_seek = Some(target.saturating_mul(1000));
        }
        fn set_position(&self, track_id: ObjectPath<'_>, position: i64) {
            let duration_ms = {
                let state = self.lock_state();
                if state.track_id != track_id.as_str() {
                    return;
                }
                state.duration_ms
            };
            let maximum = duration_ms.saturating_mul(1000) as i64;
            let target = position.clamp(0, maximum.max(0));
            self.player.seek_ms((target / 1000) as u64);
            self.lock_state().pending_seek = Some(target);
        }
    }

    pub struct Media {
        conn: Connection,
        state: Arc<Mutex<MprisState>>,
        last_uri: Option<String>,
        last_pos_ms: u64,
        last_at: Instant,
        pub direction: Arc<AtomicI8>,
    }

    impl Media {
        pub fn start(_w: &Window, player: &Player) -> Option<Self> {
            Self::attach(player)
        }

        fn attach(player: &Player) -> Option<Self> {
            let direction = Arc::new(AtomicI8::new(0));
            let state = Arc::new(Mutex::new(MprisState::default()));
            let iface = MprisPlayer {
                state: state.clone(),
                player: player.clone(),
                direction: direction.clone(),
            };
            let conn = zbus::blocking::connection::Builder::session()
                .ok()?
                .name(BUS_NAME)
                .ok()?
                .serve_at(OBJECT_PATH, MprisRoot)
                .ok()?
                .serve_at(OBJECT_PATH, iface)
                .ok()?
                .build()
                .ok()?;
            Some(Self {
                conn,
                state,
                last_uri: None,
                last_pos_ms: 0,
                last_at: Instant::now(),
                direction,
            })
        }

        fn notify(&self, props: &[&'static str]) -> Result<(), ()> {
            let iface_ref = self
                .conn
                .object_server()
                .interface::<_, MprisPlayer>(OBJECT_PATH)
                .map_err(|_| ())?;
            let iface = iface_ref.get();
            for name in props {
                let result = match *name {
                    "PlaybackStatus" => {
                        zbus::block_on(iface.playback_status_changed(iface_ref.signal_emitter()))
                    }
                    "Metadata" => {
                        zbus::block_on(iface.metadata_changed(iface_ref.signal_emitter()))
                    }
                    "LoopStatus" => {
                        zbus::block_on(iface.loop_status_changed(iface_ref.signal_emitter()))
                    }
                    "Shuffle" => zbus::block_on(iface.shuffle_changed(iface_ref.signal_emitter())),
                    _ => Ok(()),
                };
                result.map_err(|_| ())?;
            }
            Ok(())
        }

        pub fn sync(&mut self, a: &PlayerState) -> Result<(), ()> {
            let now = Instant::now();
            let elapsed_ms = now.duration_since(self.last_at).as_millis() as i64;
            let mut changed: Vec<&'static str> = Vec::new();
            let mut seek_signal: Option<i64> = None;
            let uri = a.now_playing.as_ref().map(|s| s.uri.clone());
            let track_changed = uri != self.last_uri;
            {
                let mut state = self.state.lock().unwrap_or_else(|e| e.into_inner());
                let status = if a.now_playing.is_none() {
                    "Stopped"
                } else if a.is_playing() || a.audio_loading {
                    "Playing"
                } else if a.paused {
                    "Paused"
                } else {
                    "Stopped"
                };
                if state.status != status {
                    state.status = status;
                    changed.push("PlaybackStatus");
                }
                let loop_status = match a.repeat {
                    RepeatMode::Off => "None",
                    RepeatMode::Context => "Playlist",
                    RepeatMode::Track => "Track",
                };
                if state.loop_status != loop_status {
                    state.loop_status = loop_status;
                    changed.push("LoopStatus");
                }
                if state.shuffle != a.shuffle {
                    state.shuffle = a.shuffle;
                    changed.push("Shuffle");
                }
                if track_changed {
                    state.track_id = uri.as_deref().map(track_id).unwrap_or_default();
                    if let Some(song) = &a.now_playing {
                        state.title = song.title.clone();
                        state.artists = if !song.artists.is_empty() {
                            song.artists.iter().map(|x| x.name.clone()).collect()
                        } else if !song.artist_names.is_empty() {
                            vec![song.artist_names.clone()]
                        } else {
                            Vec::new()
                        };
                        state.album = song.album.as_ref().map(|x| x.name.clone());
                        state.art_url = song.art.pick(640).filter(|u| !u.is_empty());
                        state.duration_ms = song.duration_ms;
                    } else {
                        state.title.clear();
                        state.artists.clear();
                        state.album = None;
                        state.art_url = None;
                        state.duration_ms = 0;
                    }
                    changed.push("Metadata");
                } else if let Some(song) = &a.now_playing {
                    let art_url = song.art.pick(640).filter(|u| !u.is_empty());
                    if state.duration_ms != song.duration_ms || state.art_url != art_url {
                        state.duration_ms = song.duration_ms;
                        state.art_url = art_url;
                        changed.push("Metadata");
                    }
                }
                if let Some(pos) = state.pending_seek.take() {
                    seek_signal = Some(pos);
                }
            }
            if seek_signal.is_none() && !track_changed {
                let actual = a.position_ms as i64 - self.last_pos_ms as i64;
                let expected = if a.is_playing() { elapsed_ms } else { 0 };
                if (actual - expected).abs() > 1500 {
                    seek_signal = Some(a.position_ms.saturating_mul(1000) as i64);
                }
            }
            self.last_uri = uri;
            self.last_pos_ms = a.position_ms;
            self.last_at = now;
            if !changed.is_empty() {
                self.notify(&changed)?;
            }
            if let Some(pos) = seek_signal {
                self.conn
                    .emit_signal(None::<&str>, OBJECT_PATH, PLAYER_IFACE, "Seeked", &(pos,))
                    .map_err(|_| ())?;
            }
            Ok(())
        }
    }

    #[cfg(test)]
    mod tests {
        use super::*;

        #[test]
        fn metadata_has_mpris_fields() {
            let state = MprisState {
                track_id: track_id("spotify:track:abc"),
                title: "Title".into(),
                artists: vec!["A".into(), "B".into()],
                album: Some("Album".into()),
                art_url: Some("https://i.scdn.co/image/abc".into()),
                duration_ms: 61_000,
                ..Default::default()
            };
            let m = state.metadata();
            assert!(m.contains_key("mpris:trackid"));
            assert!(m.contains_key("xesam:title"));
            assert!(m.contains_key("xesam:artist"));
            assert!(m.contains_key("xesam:album"));
            assert_eq!(
                String::try_from(m["mpris:artUrl"].try_clone().unwrap()).unwrap(),
                "https://i.scdn.co/image/abc"
            );
            assert!(m.contains_key("mpris:length"));

            let without_art = MprisState {
                art_url: None,
                ..state
            };
            assert!(!without_art.metadata().contains_key("mpris:artUrl"));
        }

        #[test]
        fn track_ids_are_object_paths_and_unique() {
            let a = track_id("spotify:track:abc");
            let b = track_id("spotify:track:def");
            assert!(a.starts_with("/org/rustify/track/"));
            assert_ne!(a, b);
            assert!(OwnedObjectPath::try_from(a).is_ok());
        }

        #[test]
        #[ignore = "requires a D-Bus session bus and a dummy token"]
        fn live_mpris_service() {
            use rustify_core::catalog::{AlbumRef, ArtistRef, ImageSource, Track};
            let data = std::env::temp_dir().join(format!("rustify-mpris-{}", std::process::id()));
            std::env::set_var("XDG_DATA_HOME", &data);
            std::env::set_var("SPOTIFY_ACCESS_TOKEN", "test-token");
            let rt = tokio::runtime::Builder::new_current_thread()
                .enable_all()
                .build()
                .unwrap();
            let session = rt
                .block_on(rustify_core::AuthSession::from_default())
                .expect("test session");
            let player = Player::spawn(session);
            let mut media = Media::attach(&player).expect("session bus");
            let mut state = PlayerState::default();
            let mut song = Track::default();
            song.uri = "spotify:track:rustifytest".into();
            song.title = "Test Title".into();
            song.artist_names = "Test Artist".into();
            song.artists = vec![ArtistRef {
                uri: "spotify:artist:1".into(),
                name: "Test Artist".into(),
            }];
            song.album = Some(AlbumRef {
                uri: "spotify:album:1".into(),
                name: "Test Album".into(),
            });
            song.art.sources.push(ImageSource {
                url: "https://i.scdn.co/image/testcover".into(),
                width: Some(640),
                height: Some(640),
            });
            song.duration_ms = 123_000;
            state.now_playing = Some(song);
            state.playing = true;
            state.duration_ms = 123_000;
            state.position_ms = 5_000;
            state.repeat = RepeatMode::Context;
            state.shuffle = true;
            media.sync(&state).unwrap();

            let conn = Connection::session().unwrap();
            let reply = conn
                .call_method(
                    Some("org.freedesktop.DBus"),
                    "/org/freedesktop/DBus",
                    Some("org.freedesktop.DBus"),
                    "GetNameOwner",
                    &(BUS_NAME,),
                )
                .unwrap();
            let owner: String = reply.body().deserialize().unwrap();
            assert!(owner.starts_with(':'));

            let reply = conn
                .call_method(
                    Some(BUS_NAME),
                    OBJECT_PATH,
                    Some("org.freedesktop.DBus.Properties"),
                    "GetAll",
                    &(PLAYER_IFACE,),
                )
                .unwrap();
            let props: HashMap<String, OwnedValue> = reply.body().deserialize().unwrap();
            let text = |v: &OwnedValue| String::try_from(v.try_clone().unwrap()).unwrap();
            assert_eq!(text(&props["PlaybackStatus"]), "Playing");
            assert!(bool::try_from(&props["Shuffle"]).unwrap());
            assert_eq!(text(&props["LoopStatus"]), "Playlist");
            let metadata: HashMap<String, OwnedValue> =
                HashMap::try_from(props["Metadata"].try_clone().unwrap()).unwrap();
            assert_eq!(text(&metadata["xesam:title"]), "Test Title");
            assert_eq!(
                text(&metadata["mpris:artUrl"]),
                "https://i.scdn.co/image/testcover"
            );
            assert_eq!(
                i64::try_from(&metadata["mpris:length"]).unwrap(),
                123_000_000
            );
            assert!(metadata.contains_key("mpris:trackid"));

            let reply = conn
                .call_method(
                    Some(BUS_NAME),
                    OBJECT_PATH,
                    Some("org.freedesktop.DBus.Properties"),
                    "Get",
                    &("org.mpris.MediaPlayer2", "Identity"),
                )
                .unwrap();
            let identity: OwnedValue = reply.body().deserialize().unwrap();
            assert_eq!(String::try_from(identity).unwrap(), "Rustify");

            conn.call_method(
                Some(BUS_NAME),
                OBJECT_PATH,
                Some(PLAYER_IFACE),
                "PlayPause",
                &(),
            )
            .unwrap();
            state.playing = false;
            state.paused = true;
            media.sync(&state).unwrap();
            let reply = conn
                .call_method(
                    Some(BUS_NAME),
                    OBJECT_PATH,
                    Some("org.freedesktop.DBus.Properties"),
                    "Get",
                    &(PLAYER_IFACE, "PlaybackStatus"),
                )
                .unwrap();
            let status: OwnedValue = reply.body().deserialize().unwrap();
            assert_eq!(String::try_from(status).unwrap(), "Paused");
            let _ = std::fs::remove_dir_all(&data);
        }
    }
}

#[cfg(target_os = "linux")]
pub use linux::Media;

#[cfg(target_os = "macos")]
mod macos {
    use block2::RcBlock;
    use objc2::rc::Retained;
    use objc2::runtime::AnyObject;
    use objc2::AnyThread;
    use objc2_app_kit::NSImage;
    use objc2_foundation::{NSData, NSDictionary, NSNumber, NSSize, NSString};
    use objc2_media_player::{
        MPChangePlaybackPositionCommandEvent, MPMediaItemArtwork, MPMediaItemPropertyAlbumTitle,
        MPMediaItemPropertyArtist, MPMediaItemPropertyArtwork, MPMediaItemPropertyPlaybackDuration,
        MPMediaItemPropertyTitle, MPNowPlayingInfoCenter,
        MPNowPlayingInfoPropertyElapsedPlaybackTime, MPNowPlayingInfoPropertyPlaybackRate,
        MPNowPlayingPlaybackState, MPRemoteCommand, MPRemoteCommandCenter, MPRemoteCommandEvent,
        MPRemoteCommandHandlerStatus,
    };
    use rust_glass::winit::window::Window;
    use rustify_player::{Player, PlayerState};
    use std::io::Read;
    use std::ptr::NonNull;
    use std::sync::atomic::{AtomicI8, Ordering};
    use std::sync::{mpsc, Arc};
    use std::time::{Duration, Instant};

    type Event = NonNull<MPRemoteCommandEvent>;
    type Status = MPRemoteCommandHandlerStatus;

    const MAX_ART_BYTES: usize = 8 * 1024 * 1024;
    const SEEK_DRIFT_MS: i64 = 1500;

    struct CommandTarget {
        command: Retained<MPRemoteCommand>,
        target: Retained<AnyObject>,
    }

    #[derive(Clone, Debug, Default, PartialEq, Eq)]
    struct PublishedState {
        uri: Option<String>,
        title: String,
        artist: String,
        album: String,
        duration_ms: u64,
        status: u8,
        pos_ms: u64,
        at: Option<Instant>,
    }

    #[derive(Clone, Debug, PartialEq, Eq)]
    struct TrackSnapshot<'a> {
        uri: &'a str,
        title: &'a str,
        artist: &'a str,
        album: &'a str,
        duration_ms: u64,
        status: u8,
        position_ms: u64,
    }

    fn playback_status(a: &PlayerState) -> u8 {
        if a.is_playing() && !a.audio_loading {
            1
        } else if a.paused || a.audio_loading {
            2
        } else {
            0
        }
    }

    fn should_push_update(
        prev: &PublishedState,
        next: &TrackSnapshot<'_>,
        now: Instant,
        artwork_changed: bool,
    ) -> bool {
        let metadata_changed = prev.uri.as_deref() != Some(next.uri)
            || prev.title != next.title
            || prev.artist != next.artist
            || prev.album != next.album
            || prev.duration_ms != next.duration_ms;
        if metadata_changed || prev.status != next.status || artwork_changed {
            return true;
        }
        let elapsed_ms = prev
            .at
            .map_or(0, |t| now.saturating_duration_since(t).as_millis() as i64);
        let expected_delta = if prev.status == 1 { elapsed_ms } else { 0 };
        let actual_delta = next.position_ms as i64 - prev.pos_ms as i64;
        (actual_delta - expected_delta).abs() > SEEK_DRIFT_MS
    }

    fn normalize_art_url(raw: &str) -> Option<String> {
        let raw = raw.trim();
        if let Some(id) = raw.strip_prefix("spotify:image:") {
            if !id.is_empty() {
                return Some(format!("https://i.scdn.co/image/{id}"));
            }
            return None;
        }
        if raw.starts_with("https://") || raw.starts_with("http://") {
            return Some(raw.to_string());
        }
        if raw.len() >= 32 && raw.bytes().all(|b| b.is_ascii_hexdigit()) {
            return Some(format!("https://i.scdn.co/image/{raw}"));
        }
        None
    }

    fn spawn_art_worker() -> (Option<mpsc::Sender<String>>, mpsc::Receiver<(String, Vec<u8>)>) {
        let (req_tx, req_rx) = mpsc::channel::<String>();
        let (res_tx, res_rx) = mpsc::channel::<(String, Vec<u8>)>();
        let spawned = std::thread::Builder::new()
            .name("macos-now-playing-art".into())
            .spawn(move || {
                let Ok(client) = reqwest::blocking::Client::builder()
                    .timeout(Duration::from_secs(10))
                    .build()
                else {
                    return;
                };
                while let Ok(mut url) = req_rx.recv() {
                    // Rapid skips only need the latest track's artwork.
                    while let Ok(newer) = req_rx.try_recv() {
                        url = newer;
                    }
                    let Ok(resp) = client.get(&url).send() else {
                        continue;
                    };
                    if !resp.status().is_success() {
                        continue;
                    }
                    if resp
                        .content_length()
                        .is_some_and(|len| len > MAX_ART_BYTES as u64)
                    {
                        continue;
                    }
                    let mut bytes = Vec::new();
                    if resp
                        .take((MAX_ART_BYTES + 1) as u64)
                        .read_to_end(&mut bytes)
                        .is_err()
                    {
                        continue;
                    }
                    if bytes.is_empty() || bytes.len() > MAX_ART_BYTES {
                        continue;
                    }
                    if res_tx.send((url, bytes)).is_err() {
                        break;
                    }
                }
            });
        (spawned.ok().map(|_| req_tx), res_rx)
    }

    fn build_artwork(bytes: &[u8]) -> Option<Retained<MPMediaItemArtwork>> {
        let data = NSData::with_bytes(bytes);
        let image = NSImage::initWithData(NSImage::alloc(), &data)?;
        let size = image.size();
        if size.width <= 0.0 || size.height <= 0.0 {
            return None;
        }
        let block: RcBlock<dyn Fn(NSSize) -> NonNull<NSImage>> =
            RcBlock::new(move |_requested: NSSize| NonNull::from(&*image));
        Some(unsafe {
            MPMediaItemArtwork::initWithBoundsSize_requestHandler(
                MPMediaItemArtwork::alloc(),
                size,
                &block,
            )
        })
    }

    pub struct Media {
        center: Retained<MPNowPlayingInfoCenter>,
        targets: Vec<CommandTarget>,
        published: PublishedState,
        art_tx: Option<mpsc::Sender<String>>,
        art_rx: mpsc::Receiver<(String, Vec<u8>)>,
        art_requested: Option<String>,
        art_ready_url: Option<String>,
        artwork: Option<Retained<MPMediaItemArtwork>>,
        pub direction: Arc<AtomicI8>,
    }

    impl Drop for Media {
        fn drop(&mut self) {
            for t in &self.targets {
                unsafe {
                    t.command.removeTarget(Some(&t.target));
                    t.command.setEnabled(false);
                }
            }
            unsafe {
                self.center.setNowPlayingInfo(None);
                self.center
                    .setPlaybackState(MPNowPlayingPlaybackState::Stopped);
            }
        }
    }

    impl Media {
        fn attach<F>(&mut self, command: Retained<MPRemoteCommand>, handler: F)
        where
            F: Fn(Event) -> Status + 'static,
        {
            let block: RcBlock<dyn Fn(Event) -> Status> = RcBlock::new(handler);
            unsafe {
                let target = command.addTargetWithHandler(&block);
                command.setEnabled(true);
                self.targets.push(CommandTarget { command, target });
            }
        }

        fn clear(&mut self) {
            if self.published.status != 0 {
                unsafe {
                    self.center.setNowPlayingInfo(None);
                    self.center
                        .setPlaybackState(MPNowPlayingPlaybackState::Stopped);
                }
                self.published = PublishedState::default();
            }
            self.art_requested = None;
            self.art_ready_url = None;
            self.artwork = None;
        }

        pub fn start(_w: &Window, player: &Player) -> Option<Self> {
            let center = unsafe { MPRemoteCommandCenter::sharedCommandCenter() };
            let info = unsafe { MPNowPlayingInfoCenter::defaultCenter() };
            let (art_tx, art_rx) = spawn_art_worker();
            let mut media = Self {
                center: info,
                targets: Vec::new(),
                published: PublishedState::default(),
                art_tx,
                art_rx,
                art_requested: None,
                art_ready_url: None,
                artwork: None,
                direction: Arc::new(AtomicI8::new(0)),
            };

            let p = player.clone();
            media.attach(unsafe { center.playCommand() }, move |_| {
                let a = p.snapshot();
                if a.paused && a.now_playing.is_some() {
                    p.toggle_pause();
                }
                Status::Success
            });

            let p = player.clone();
            media.attach(unsafe { center.pauseCommand() }, move |_| {
                let a = p.snapshot();
                if a.is_playing() {
                    p.toggle_pause();
                }
                Status::Success
            });

            let p = player.clone();
            media.attach(unsafe { center.togglePlayPauseCommand() }, move |_| {
                let a = p.snapshot();
                if a.now_playing.is_some() {
                    p.toggle_pause();
                }
                Status::Success
            });

            let p = player.clone();
            let dir = media.direction.clone();
            media.attach(unsafe { center.nextTrackCommand() }, move |_| {
                dir.store(1, Ordering::Relaxed);
                p.next();
                Status::Success
            });

            let p = player.clone();
            let dir = media.direction.clone();
            media.attach(unsafe { center.previousTrackCommand() }, move |_| {
                dir.store(-1, Ordering::Relaxed);
                p.previous();
                Status::Success
            });

            let p = player.clone();
            media.attach(
                unsafe { center.changePlaybackPositionCommand().into_super() },
                move |event| {
                    let event = unsafe { event.as_ref() };
                    let Some(event) = event.downcast_ref::<MPChangePlaybackPositionCommandEvent>()
                    else {
                        return Status::CommandFailed;
                    };
                    let duration = p.snapshot().duration_ms;
                    let target = (unsafe { event.positionTime() }.max(0.0) * 1000.0).round();
                    p.seek_ms(target.min(duration as f64) as u64);
                    Status::Success
                },
            );

            Some(media)
        }

        pub fn sync(&mut self, a: &PlayerState) -> Result<(), ()> {
            let Some(song) = &a.now_playing else {
                self.clear();
                return Ok(());
            };
            let status = playback_status(a);
            if status == 0 {
                self.clear();
                return Ok(());
            }

            let mut artwork_changed = false;
            let art_url = song.art.pick(640).and_then(|raw| normalize_art_url(&raw));
            if self.art_requested != art_url {
                self.art_requested = art_url.clone();
                if self.art_ready_url != art_url {
                    if self.artwork.take().is_some() {
                        artwork_changed = true;
                    }
                    if let (Some(url), Some(tx)) = (art_url, &self.art_tx) {
                        let _ = tx.send(url);
                    }
                }
            }
            let mut latest_art = None;
            while let Ok(item) = self.art_rx.try_recv() {
                latest_art = Some(item);
            }
            if let Some((url, bytes)) = latest_art {
                if self.art_requested.as_deref() == Some(url.as_str()) {
                    if let Some(artwork) = build_artwork(&bytes) {
                        self.art_ready_url = Some(url);
                        self.artwork = Some(artwork);
                        artwork_changed = true;
                    }
                }
            }

            let album = song
                .album
                .as_ref()
                .map(|x| x.name.as_str())
                .unwrap_or("");
            let next = TrackSnapshot {
                uri: &song.uri,
                title: &song.title,
                artist: &song.artist_names,
                album,
                duration_ms: a.duration_ms.max(song.duration_ms),
                status,
                position_ms: a.position_ms,
            };
            let now = Instant::now();
            if should_push_update(&self.published, &next, now, artwork_changed) {
                let playing = status == 1;
                let title = NSString::from_str(next.title);
                let artist = NSString::from_str(next.artist);
                let duration = NSNumber::numberWithDouble(next.duration_ms as f64 / 1000.0);
                let elapsed = NSNumber::numberWithDouble(
                    next.position_ms.min(next.duration_ms) as f64 / 1000.0,
                );
                let rate = NSNumber::numberWithDouble(if playing { 1.0 } else { 0.0 });
                let mut keys: Vec<&NSString> = unsafe {
                    vec![
                        &*MPMediaItemPropertyTitle,
                        &*MPMediaItemPropertyArtist,
                        &*MPMediaItemPropertyPlaybackDuration,
                        &*MPNowPlayingInfoPropertyElapsedPlaybackTime,
                        &*MPNowPlayingInfoPropertyPlaybackRate,
                    ]
                };
                let mut values: Vec<Retained<AnyObject>> = vec![
                    title.into(),
                    artist.into(),
                    duration.into(),
                    elapsed.into(),
                    rate.into(),
                ];
                if !next.album.is_empty() {
                    keys.push(unsafe { &*MPMediaItemPropertyAlbumTitle });
                    values.push(NSString::from_str(next.album).into());
                }
                if let Some(artwork) = &self.artwork {
                    keys.push(unsafe { &*MPMediaItemPropertyArtwork });
                    values.push(artwork.clone().into());
                }
                let info: Retained<NSDictionary<NSString, AnyObject>> =
                    NSDictionary::from_retained_objects(&keys, &values);
                unsafe {
                    self.center.setNowPlayingInfo(Some(&info));
                    self.center.setPlaybackState(if playing {
                        MPNowPlayingPlaybackState::Playing
                    } else {
                        MPNowPlayingPlaybackState::Paused
                    });
                }
                self.published = PublishedState {
                    uri: Some(next.uri.to_string()),
                    title: next.title.to_string(),
                    artist: next.artist.to_string(),
                    album: next.album.to_string(),
                    duration_ms: next.duration_ms,
                    status,
                    pos_ms: next.position_ms,
                    at: Some(now),
                };
            }
            Ok(())
        }
    }

    #[cfg(test)]
    mod tests {
        use super::*;

        fn sample_state(at: Instant) -> PublishedState {
            PublishedState {
                uri: Some("spotify:track:abc".into()),
                title: "Song".into(),
                artist: "Artist".into(),
                album: "Album".into(),
                duration_ms: 180_000,
                status: 1,
                pos_ms: 10_000,
                at: Some(at),
            }
        }

        fn sample_next<'a>(status: u8, position_ms: u64) -> TrackSnapshot<'a> {
            TrackSnapshot {
                uri: "spotify:track:abc",
                title: "Song",
                artist: "Artist",
                album: "Album",
                duration_ms: 180_000,
                status,
                position_ms,
            }
        }

        #[test]
        fn normal_playback_does_not_spam_updates() {
            let t0 = Instant::now();
            let prev = sample_state(t0);
            let t1 = t0 + Duration::from_secs(1);
            assert!(!should_push_update(&prev, &sample_next(1, 11_000), t1, false));
            let t2 = t0 + Duration::from_secs(45);
            assert!(!should_push_update(&prev, &sample_next(1, 55_200), t2, false));
        }

        #[test]
        fn seek_or_drift_triggers_update() {
            let t0 = Instant::now();
            let prev = sample_state(t0);
            let t1 = t0 + Duration::from_secs(1);
            assert!(should_push_update(&prev, &sample_next(1, 30_000), t1, false));
            let paused = PublishedState {
                status: 2,
                ..sample_state(t0)
            };
            assert!(!should_push_update(&paused, &sample_next(2, 10_000), t1, false));
            assert!(should_push_update(&paused, &sample_next(2, 12_000), t1, false));
        }

        #[test]
        fn metadata_change_on_same_uri_triggers_update() {
            let t0 = Instant::now();
            let prev = sample_state(t0);
            let next = TrackSnapshot {
                title: "Updated Song",
                ..sample_next(1, 10_500)
            };
            assert!(should_push_update(
                &prev,
                &next,
                t0 + Duration::from_millis(500),
                false
            ));
        }

        #[test]
        fn artwork_arrival_triggers_update() {
            let t0 = Instant::now();
            let prev = sample_state(t0);
            assert!(should_push_update(
                &prev,
                &sample_next(1, 10_500),
                t0 + Duration::from_millis(500),
                true
            ));
        }

        #[test]
        fn buffering_uses_paused_rate_until_playing() {
            let mut state = PlayerState {
                now_playing: Some(rustify_core::catalog::Track {
                    uri: "spotify:track:abc".into(),
                    ..Default::default()
                }),
                playing: true,
                audio_loading: true,
                ..PlayerState::default()
            };
            assert_eq!(playback_status(&state), 2);
            state.audio_loading = false;
            assert_eq!(playback_status(&state), 1);
            state.playing = false;
            state.paused = true;
            assert_eq!(playback_status(&state), 2);
            state.paused = false;
            assert_eq!(playback_status(&state), 0);
        }

        #[test]
        fn normalize_art_url_handles_spotify_uris_and_https() {
            assert_eq!(
                normalize_art_url("spotify:image:ab67616d0000b273"),
                Some("https://i.scdn.co/image/ab67616d0000b273".into())
            );
            assert_eq!(
                normalize_art_url("https://i.scdn.co/image/test"),
                Some("https://i.scdn.co/image/test".into())
            );
            assert_eq!(
                normalize_art_url("0123456789abcdef0123456789abcdef"),
                Some("https://i.scdn.co/image/0123456789abcdef0123456789abcdef".into())
            );
            assert_eq!(normalize_art_url("spotify:image:"), None);
            assert_eq!(normalize_art_url("not-a-url"), None);
        }
    }
}

#[cfg(target_os = "macos")]
pub use macos::Media;

#[cfg(not(any(target_os = "windows", target_os = "linux", target_os = "macos")))]
pub struct Media {
    pub direction: Arc<std::sync::atomic::AtomicI8>,
}

#[cfg(not(any(target_os = "windows", target_os = "linux", target_os = "macos")))]
impl Media {
    pub fn start(_w: &Window, _player: &Player) -> Option<Self> {
        None
    }
    pub fn sync(&mut self, _a: &PlayerState) -> Result<(), ()> {
        Ok(())
    }
}

#[cfg(windows)]
pub struct Media {
    controls: Controls,
    keys: i64,
    seek: Option<i64>,
    last: Option<(String, Status)>,
    at: u64,
    pub direction: Arc<AtomicI8>,
}
#[cfg(windows)]
impl Drop for Media {
    fn drop(&mut self) {
        let _ = self.controls.RemoveButtonPressed(self.keys);
        if let Some(token) = self.seek {
            let _ = self.controls.RemovePlaybackPositionChangeRequested(token);
        }
        let _ = self.controls.SetIsEnabled(false);
        if let Ok(d) = self.controls.DisplayUpdater() {
            let _ = d.ClearAll();
            let _ = d.Update();
        }
    }
}
#[cfg(windows)]
impl Media {
    pub fn start(w: &Window, player: &Player) -> Option<Self> {
        let RawWindowHandle::Win32(handle) = w.window_handle().ok()?.as_raw() else {
            return None;
        };
        Self::attach(HWND(handle.hwnd.get() as _), player).ok()
    }
    fn attach(hwnd: HWND, player: &Player) -> Result<Self> {
        let api = factory::<Controls, ISystemMediaTransportControlsInterop>()?;
        // The winit host owns this HWND for the entire media session.
        let controls: Controls = unsafe { api.GetForWindow(hwnd)? };
        controls.SetIsPlayEnabled(true)?;
        controls.SetIsPauseEnabled(true)?;
        controls.SetIsPreviousEnabled(true)?;
        controls.SetIsNextEnabled(true)?;
        controls.SetIsStopEnabled(true)?;
        let p = player.clone();
        let direction = Arc::new(AtomicI8::new(0));
        let dir = direction.clone();
        let keys = controls.ButtonPressed(&TypedEventHandler::<Controls, Press>::new(
            move |_, args| {
                if let Some(event) = args.as_ref() {
                    if let Some(cmd) = command(event.Button()?, p.snapshot().is_playing()) {
                        match cmd {
                            PlayerCommand::Next => dir.store(1, Ordering::Relaxed),
                            PlayerCommand::Previous => dir.store(-1, Ordering::Relaxed),
                            _ => (),
                        }
                        p.send(cmd)
                    }
                }
                Ok(())
            },
        ))?;
        let p = player.clone();
        let seek = controls
            .PlaybackPositionChangeRequested(&TypedEventHandler::<Controls, Seek>::new(
                move |_, args| {
                    if let Some(e) = args.as_ref() {
                        p.seek_ms(
                            (e.RequestedPlaybackPosition()?.Duration.max(0) as u64 / 10000)
                                .min(p.snapshot().duration_ms),
                        )
                    }
                    Ok(())
                },
            ))
            .ok();
        Ok(Self {
            controls,
            keys,
            seek,
            last: None,
            at: 0,
            direction,
        })
    }
    pub fn sync(&mut self, a: &PlayerState) -> Result<()> {
        let Some(song) = &a.now_playing else {
            if self.last.take().is_some() {
                self.controls.SetPlaybackStatus(Status::Stopped)?;
                self.controls.SetIsEnabled(false)?
            }
            return Ok(());
        };
        let status = if a.is_playing() {
            Status::Playing
        } else {
            Status::Paused
        };
        let changed = self.last.as_ref().is_none_or(|(u, _)| u != &song.uri);
        if changed {
            let d = self.controls.DisplayUpdater()?;
            d.ClearAll()?;
            d.SetType(MediaPlaybackType::Music)?;
            let m = d.MusicProperties()?;
            m.SetTitle(&HSTRING::from(&song.title))?;
            m.SetArtist(&HSTRING::from(&song.artist_names))?;
            if let Some(album) = &song.album {
                m.SetAlbumTitle(&HSTRING::from(&album.name))?
            }
            d.Update()?;
            self.controls.SetIsEnabled(true)?;
        }
        if changed || self.last.as_ref().is_none_or(|(_, s)| *s != status) {
            self.controls.SetPlaybackStatus(status)?;
            self.last = Some((song.uri.clone(), status))
        } else if self.at.abs_diff(a.position_ms) < 1000 {
            return Ok(());
        }
        self.at = a.position_ms;
        let t = Timeline::new()?;
        let span = |n: u64| TimeSpan {
            Duration: n as i64 * 10000,
        };
        t.SetStartTime(span(0))?;
        t.SetMinSeekTime(span(0))?;
        t.SetEndTime(span(a.duration_ms))?;
        t.SetMaxSeekTime(span(a.duration_ms))?;
        t.SetPosition(span(a.position_ms.min(a.duration_ms)))?;
        self.controls.UpdateTimelineProperties(&t)
    }
}
#[cfg(windows)]
fn command(button: Button, running: bool) -> Option<PlayerCommand> {
    Some(match button {
        Button::Play if !running => PlayerCommand::TogglePause,
        Button::Pause if running => PlayerCommand::TogglePause,
        Button::Next => PlayerCommand::Next,
        Button::Previous => PlayerCommand::Previous,
        Button::Stop => PlayerCommand::Stop,
        _ => return None,
    })
}
#[cfg(windows)]
#[test]
fn transport_commands_are_idempotent() {
    use PlayerCommand::*;
    assert!(command(Button::Play, true).is_none());
    assert!(command(Button::Pause, false).is_none());
    assert!(matches!(command(Button::Pause, true), Some(TogglePause)));
    assert!(matches!(command(Button::Play, false), Some(TogglePause)));
    assert!(matches!(command(Button::Next, true), Some(Next)));
    assert!(matches!(command(Button::Previous, true), Some(Previous)));
    assert!(matches!(command(Button::Stop, true), Some(Stop)));
}
