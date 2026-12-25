//! Local audio files: folder scanning, `spotify:local:` URI registry and
//! conversion to playable [`Track`] values. Decoding itself lives in
//! `rustify-audio::decode_file` (Symphonia: MP3/AAC/FLAC/Ogg/WAV).

use crate::catalog::{AlbumRef, ArtistRef, Track};
use crate::error::SpotifyError;
use crate::lyrics::{parse_lrc, Lyrics};
use crate::user_data::data_dir;
use serde::{Deserialize, Serialize};
use std::collections::hash_map::DefaultHasher;
use std::collections::{HashMap, HashSet};
use std::fs;
use std::hash::{Hash, Hasher};
use std::io::ErrorKind;
use std::path::{Path, PathBuf};

const AUDIO_EXTS: &[&str] = &["mp3", "flac", "ogg", "oga", "wav", "m4a", "aac"];

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct LocalFile {
    pub uri: String,
    #[serde(with = "any_path")]
    pub path: PathBuf,
    pub title: String,
    pub artist: String,
    pub album: String,
    /// 0 when the file does not say.
    pub duration_ms: u64,
    /// Whether it could be decoded. An empty or damaged file is listed all the same.
    #[serde(default = "yes")]
    pub playable: bool,
}

fn yes() -> bool {
    true
}

/// A path as text, or as numbers when the name is not Unicode: JSON has no other way to hold it,
/// and one such file must not keep all the others from being saved.
mod any_path {
    use serde::{Deserialize, Deserializer, Serialize, Serializer};
    use std::path::{Path, PathBuf};

    #[derive(Deserialize)]
    #[serde(untagged)]
    enum Stored {
        Text(String),
        Units(Vec<u16>),
    }

    pub fn serialize<S: Serializer>(path: &Path, to: S) -> Result<S::Ok, S::Error> {
        match path.to_str() {
            Some(text) => to.serialize_str(text),
            None => units(path).serialize(to),
        }
    }

    pub fn deserialize<'de, D: Deserializer<'de>>(from: D) -> Result<PathBuf, D::Error> {
        Ok(match Stored::deserialize(from)? {
            Stored::Text(text) => text.into(),
            Stored::Units(units) => from_units(units),
        })
    }

    #[cfg(windows)]
    fn units(path: &Path) -> Vec<u16> {
        std::os::windows::ffi::OsStrExt::encode_wide(path.as_os_str()).collect()
    }

    #[cfg(windows)]
    pub fn from_units(units: Vec<u16>) -> PathBuf {
        <std::ffi::OsString as std::os::windows::ffi::OsStringExt>::from_wide(&units).into()
    }

    #[cfg(not(windows))]
    fn units(path: &Path) -> Vec<u16> {
        std::os::unix::ffi::OsStrExt::as_bytes(path.as_os_str()).iter().map(|&b| b.into()).collect()
    }

    #[cfg(not(windows))]
    pub fn from_units(units: Vec<u16>) -> PathBuf {
        let bytes = units.into_iter().map(|b| b as u8).collect();
        <std::ffi::OsString as std::os::unix::ffi::OsStringExt>::from_vec(bytes).into()
    }
}

impl LocalFile {
    pub fn as_track(&self) -> Track {
        let artists = if self.artist.is_empty() {
            Vec::new()
        } else {
            vec![ArtistRef {
                uri: String::new(),
                name: self.artist.clone(),
            }]
        };
        Track {
            uri: self.uri.clone(),
            title: self.title.clone(),
            artists,
            artist_names: if self.artist.is_empty() {
                "Unknown artist".into()
            } else {
                self.artist.clone()
            },
            album: if self.album.is_empty() {
                None
            } else {
                Some(AlbumRef {
                    uri: String::new(),
                    name: self.album.clone(),
                })
            },
            duration_ms: self.duration_ms,
            art: Default::default(),
            color: None,
            playable: self.playable,
            explicit: false,
            track_number: 0,
            disc_number: 0,
            playcount: None,
            added_at: String::new(),
            narration: None,
        }
    }
}

pub fn registry_path() -> PathBuf {
    data_dir().join("local_files.json")
}

pub fn load_registry_from(path: &Path) -> Vec<LocalFile> {
    fs::read(path)
        .ok()
        .and_then(|b| serde_json::from_slice(&b).ok())
        .unwrap_or_default()
}

pub fn load_registry() -> Vec<LocalFile> {
    load_registry_from(&registry_path())
}

/// The registry for a change that is saved afterwards. One that cannot be read is an error, because
/// saving would leave only what the change knows of. A damaged one is copied first.
fn registry_to_update_from(path: &Path) -> Result<Vec<LocalFile>, SpotifyError> {
    let bytes = match fs::read(path) {
        Ok(bytes) => bytes,
        Err(e) if e.kind() == ErrorKind::NotFound => return Ok(Vec::new()),
        Err(e) => return Err(e.into()),
    };
    match serde_json::from_slice(&bytes) {
        Ok(files) => Ok(files),
        Err(_) => {
            fs::write(path.with_extension("json.bak"), &bytes)?;
            Ok(Vec::new())
        }
    }
}

/// Reads the registry, changes it and saves it. Another Rustify, as `rustify-cli` is, waits
/// meanwhile: it would save without what was added here.
pub fn change_registry<T>(
    change: impl FnOnce(&mut Vec<LocalFile>) -> Result<T, SpotifyError>,
) -> Result<T, SpotifyError> {
    change_registry_at(&registry_path(), change)
}

fn change_registry_at<T>(
    path: &Path,
    change: impl FnOnce(&mut Vec<LocalFile>) -> Result<T, SpotifyError>,
) -> Result<T, SpotifyError> {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)?;
    }
    let lock = fs::File::create(path.with_extension("lock"))?;
    // Some network drives have no locks. There it goes on as before.
    let _ = lock.lock();
    let mut files = registry_to_update_from(path)?;
    let done = change(&mut files)?;
    save_registry_to(path, &files)?;
    Ok(done)
}

pub fn save_registry_to(path: &Path, files: &[LocalFile]) -> Result<(), SpotifyError> {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)?;
    }
    let bytes = serde_json::to_vec_pretty(files)?;
    let tmp = path.with_extension("json.tmp");
    fs::write(&tmp, bytes)?;
    fs::rename(&tmp, path)?;
    Ok(())
}

pub fn save_registry(files: &[LocalFile]) -> Result<(), SpotifyError> {
    save_registry_to(&registry_path(), files)
}

fn enc_component(s: &str) -> String {
    let mut out = String::new();
    for b in s.bytes() {
        if b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.' | b'~') {
            out.push(b as char);
        } else {
            out.push_str(&format!("%{b:02X}"));
        }
    }
    out
}

fn path_hash(path: &Path) -> String {
    let mut h = DefaultHasher::new();
    path.to_string_lossy().hash(&mut h);
    format!("{:08x}", h.finish() as u32)
}

fn parse_stem(stem: &str) -> (String, String) {
    if let Some((artist, title)) = stem.split_once(" - ") {
        let artist = artist.trim();
        let title = title.trim();
        if !artist.is_empty() && !title.is_empty() {
            return (artist.to_string(), title.to_string());
        }
    }
    ("Local Files".to_string(), stem.trim().to_string())
}

fn make_uri(artist: &str, album: &str, title: &str, duration_ms: u64) -> String {
    format!(
        "spotify:local:{}:{}:{}:{}",
        enc_component(artist),
        enc_component(album),
        enc_component(title),
        duration_ms
    )
}

/// Whether the name is that of a format [`scan_and_register`] takes.
pub fn is_audio_file(path: &Path) -> bool {
    path.extension()
        .and_then(|e| e.to_str())
        .is_some_and(|ext| AUDIO_EXTS.iter().any(|x| ext.eq_ignore_ascii_case(x)))
}

/// Finds the audio files below `dir`. What could not be looked at goes to `unread`.
fn collect_files(dir: &Path, out: &mut Vec<PathBuf>, unread: &mut Vec<PathBuf>) {
    let read = match fs::read_dir(dir) {
        Ok(read) => read,
        Err(e) => {
            if e.kind() != ErrorKind::NotFound {
                unread.push(dir.to_path_buf())
            }
            return;
        }
    };
    for entry in read {
        let Ok(entry) = entry else {
            unread.push(dir.to_path_buf());
            continue;
        };
        let path = entry.path();
        let Ok(kind) = entry.file_type() else {
            unread.push(path);
            continue;
        };
        if kind.is_symlink() { continue; }
        #[cfg(windows)]
        if kind.is_dir() {
            use std::os::windows::fs::MetadataExt;
            // Do not descend into directory junctions (including loops).
            if entry.metadata().is_ok_and(|m| m.file_attributes() & 0x400 != 0) { continue; }
        }
        if kind.is_dir() {
            collect_files(&path, out, unread);
        } else if is_audio_file(&path) {
            out.push(path);
        }
    }
}

/// The tags of a file, and where it has none its name and folder. `known` is the
/// uri it had before: history and queues refer to it, so new tags do not change it.
fn local_file_from_path(path: &Path, known: Option<&String>, existing: &HashSet<String>) -> LocalFile {
    let stem = path
        .file_stem()
        .map_or_else(|| "Unknown".into(), |s| s.to_string_lossy().into_owned());
    let info = rustify_audio::probe_info(path).unwrap_or_default();
    let (artist, title) = match (info.artist.is_empty(), info.title.is_empty()) {
        (false, false) => (info.artist, info.title),
        (true, true) => parse_stem(&stem),
        (true, false) => (parse_stem(&stem).0, info.title),
        (false, true) => (info.artist, parse_stem(&stem).1),
    };
    let album = if info.album.is_empty() {
        path.parent()
            .and_then(|p| p.file_name())
            .map_or_else(|| "Local Files".into(), |n| n.to_string_lossy().into_owned())
    } else {
        info.album
    };
    let duration_ms = info.duration_ms;
    let uri = known.cloned().unwrap_or_else(|| {
        let uri = make_uri(&artist, &album, &title, duration_ms);
        if existing.contains(&uri) { format!("{uri}:{}", path_hash(path)) } else { uri }
    });
    LocalFile {
        uri,
        path: path.to_path_buf(),
        title,
        artist,
        album,
        duration_ms,
        // One that another program holds right now says nothing about itself.
        playable: rustify_audio::local::playable(path) || fs::File::open(path).is_err(),
    }
}

/// Scans `folders` recursively, replaces registry entries for those folders and
/// persists the merged registry. Returns the complete updated registry, and why
/// one of the folders could not be read. Single audio files may stand among the
/// folders.
pub fn scan_and_register(folders: &[PathBuf]) -> Result<Scanned, SpotifyError> {
    change_registry(|files| {
        let (found, missed) = scan(std::mem::take(files), folders)?;
        *files = found.clone();
        Ok((found, missed))
    })
}

type Scanned = (Vec<LocalFile>, Option<SpotifyError>);

fn scan(mut existing: Vec<LocalFile>, folders: &[PathBuf]) -> Result<Scanned, SpotifyError> {
    let mut paths: Vec<PathBuf> = Vec::new();
    // A disconnected drive or a locked folder keeps what is known of it.
    let mut unread: Vec<PathBuf> = Vec::new();
    let mut missed: Option<SpotifyError> = None;
    let mut read = false;
    // A folder may be called "Live.flac". One that is gone is still known by its files.
    let single = |p: &Path| is_audio_file(p) && !p.is_dir() && !existing.iter().any(|f| f.path != p && f.path.starts_with(p));
    // A single file that is gone is no reason to fail. On a disconnected drive it stays known.
    let folders: Vec<&PathBuf> = folders
        .iter()
        .filter(|p| {
            !single(p)
                || p.exists()
                || p.parent().is_some_and(Path::exists)
                || cfg!(windows) && p.ancestors().last().is_some_and(Path::exists)
        })
        .collect();
    // Windows finds "C:\Music" as "c:\music" too. What is inside another folder comes with it.
    let real: Vec<_> = folders.iter().map(|p| p.canonicalize().ok()).collect();
    let covered = |i: usize| {
        real.iter().enumerate().any(|(j, other)| match (&real[i], other) {
            (Some(path), Some(other)) if i != j => path.starts_with(other) && (path != other || j < i),
            _ => false,
        })
    };
    for (i, &folder) in folders.iter().enumerate() {
        if covered(i) {
            continue;
        }
        if single(folder) {
            if folder.is_file() {
                paths.push(folder.clone())
            }
            read = true;
            continue;
        }
        if let Err(e) = fs::read_dir(folder) {
            unread.push(folder.clone());
            missed.get_or_insert(e.into());
            continue;
        }
        read = true;
        collect_files(folder, &mut paths, &mut unread);
    }
    if !read {
        if let Some(e) = missed {
            return Err(e);
        }
    }
    paths.sort();
    paths.dedup();
    let mut known: HashMap<PathBuf, LocalFile> = existing.iter().map(|f| (f.path.clone(), f.clone())).collect();
    // Remove old entries that belong to the rescanned folders.
    existing.retain(|f| {
        paths.binary_search(&f.path).is_err()
            && (unread.iter().any(|gone| f.path.starts_with(gone))
                || !folders.iter().any(|folder| f.path.starts_with(folder)))
    });
    let mut ids: HashSet<_> = existing.iter().map(|f| f.uri.clone()).collect();
    // Known files keep their uri, also when a new one with the same tags sorts before them.
    for path in &paths {
        if known.get(path).is_some_and(|f| !ids.insert(f.uri.clone())) {
            known.remove(path);
        }
    }
    for path in paths {
        let entry = match known.get(&path) {
            // While another program holds it, its tags are what they were.
            Some(old) if fs::File::open(&path).is_err() => old.clone(),
            old => local_file_from_path(&path, old.map(|f| &f.uri), &ids),
        };
        ids.insert(entry.uri.clone());
        existing.push(entry);
    }
    existing.sort_by(|a, b| {
        a.artist
            .to_lowercase()
            .cmp(&b.artist.to_lowercase())
            .then_with(|| a.album.to_lowercase().cmp(&b.album.to_lowercase()))
            .then_with(|| a.title.to_lowercase().cmp(&b.title.to_lowercase()))
    });
    Ok((existing, missed))
}

pub fn path_for_uri(uri: &str) -> Option<PathBuf> {
    load_registry()
        .into_iter()
        .find(|f| f.uri == uri)
        .map(|f| f.path)
}

pub fn entry_for_uri(uri: &str) -> Option<LocalFile> {
    load_registry().into_iter().find(|f| f.uri == uri)
}

pub fn track_for_uri(uri: &str) -> Option<Track> {
    entry_for_uri(uri).map(|f| f.as_track())
}

pub fn all_tracks() -> Vec<Track> {
    load_registry().iter().map(LocalFile::as_track).collect()
}

/// Probe embedded artwork only on a caller-selected local path.
pub fn embedded_cover(path: &Path) -> Option<Vec<u8>> {
    rustify_audio::local::probe_embedded_cover(path)
}

/// Reads the lyrics beside a local file with the guarded local-artwork file policy. No network or
/// folder scan. A file without any lyrics in it does not hide the next one.
pub fn lyrics(path: &Path) -> Option<Lyrics> {
    rustify_audio::local::read_lyric_sidecar(path, |timed, bytes| {
        parse_lrc(timed, rustify_audio::text::decode(&bytes).as_bytes()).filter(|l| !l.lines.is_empty())
    })
}

/// True for local-file URIs handled without any Spotify network request.
pub fn is_local_uri(uri: &str) -> bool {
    uri.starts_with("spotify:local:")
}

/// True for local-file URIs or `file://` paths.
pub fn is_playable_local(uri: &str) -> bool {
    is_local_uri(uri) || uri.starts_with("file://")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_artist_title_and_makes_uri() {
        let (artist, title) = parse_stem("Daft Punk - Instant Crush");
        assert_eq!(artist, "Daft Punk");
        assert_eq!(title, "Instant Crush");
        assert_eq!(parse_stem("Untitled"), ("Local Files".into(), "Untitled".into()));
        assert_eq!(
            make_uri("A B", "Alb", "T:1", 1234),
            "spotify:local:A%20B:Alb:T%3A1:1234"
        );
        assert!(is_local_uri("spotify:local:A:Alb:T:1234"));
    }

    #[test]
    fn tags_come_before_the_file_name() {
        let frame = |id: &[u8], text: &[u8]| [id, &(text.len() as u32 + 1).to_be_bytes(), &[0, 0, 0], text].concat();
        let tagged = |tag: Vec<u8>| {
            let samples = [0u8; 1600];
            let mut wav = [b"ID3\x03\0\0\0\0\0".as_slice(), &[tag.len() as u8], &tag].concat();
            wav.extend_from_slice(b"RIFF");
            wav.extend_from_slice(&(36 + samples.len() as u32).to_le_bytes());
            wav.extend_from_slice(b"WAVEfmt \x10\0\0\0\x01\0\x01\0\x40\x1f\0\0\x80\x3e\0\0\x02\0\x10\0data");
            wav.extend_from_slice(&(samples.len() as u32).to_le_bytes());
            wav.extend_from_slice(&samples);
            wav
        };
        let dir = std::env::temp_dir().join(format!("rustify-local-tags-{}", std::process::id())).join("Folder");
        fs::create_dir_all(&dir).unwrap();
        let path = dir.join("Someone - Something.wav");
        let read = |tag, known: Option<&String>| {
            fs::write(&path, tagged(tag)).unwrap();
            local_file_from_path(&path, known, &HashSet::new())
        };
        let names = |f: &LocalFile| [f.artist.clone(), f.title.clone(), f.album.clone()];

        let plain = read(vec![], None);
        assert!(!plain.playable, "a tag of no length");
        assert_eq!(names(&plain), ["Someone", "Something", "Folder"]);
        let title = read(frame(b"TIT2", b"Real title"), None);
        assert_eq!(names(&title), ["Someone", "Real title", "Folder"]);
        assert!(title.playable);
        let full = [frame(b"TIT2", b"Title"), frame(b"TPE1", b"Artist"), frame(b"TALB", b"Album")].concat();
        let full = read(full, Some(&plain.uri));
        assert_eq!(names(&full), ["Artist", "Title", "Album"]);
        assert_eq!((full.uri, full.duration_ms), (plain.uri, 100), "the history still finds it");
        let _ = fs::remove_dir_all(dir.parent().unwrap());
    }

    #[test]
    fn lyrics_in_windows_1251_are_read() {
        let dir = std::env::temp_dir().join(format!("rustify-local-lyrics-{}", std::process::id()));
        fs::create_dir_all(&dir).unwrap();
        let audio = dir.canonicalize().unwrap().join("song.mp3");
        fs::write(&audio, b"").unwrap();
        fs::write(audio.with_extension("lrc"), b"[00:01.00]\xc3\xf0\xf3\xef\xef\xe0 \xea\xf0\xee\xe2\xe8").unwrap();
        // A verbatim path, which canonicalize gives on Windows, is refused.
        #[cfg(windows)]
        let audio = dir.join("song.mp3");
        let found = lyrics(&audio).unwrap();
        assert_eq!((found.lines[0].start_ms, found.lines[0].words.as_str()), (1000, "Группа крови"));
        for empty in ["", " \n", "<song><lyrics></lyrics></song>"] {
            fs::write(audio.with_extension("xml"), empty).unwrap();
            assert_eq!(lyrics(&audio).unwrap().lines[0].words, "Группа крови", "{empty:?} hides nothing");
        }
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_name_that_is_not_unicode_is_saved() {
        let dir = std::env::temp_dir().join(format!("rustify-local-name-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        let registry = dir.join("local_files.json");
        let odd = any_path::from_units(vec![if cfg!(windows) { 0xd800 } else { 0xff }, 0x2e, 0x6d, 0x70, 0x33]);
        assert!(odd.to_str().is_none() && is_audio_file(&odd));
        let files = [odd, "plain.mp3".into()].map(|path: PathBuf| local_file_from_path(&path, None, &HashSet::new()));
        save_registry_to(&registry, &files).unwrap();
        let loaded: Vec<_> = load_registry_from(&registry).into_iter().map(|f| f.path).collect();
        assert_eq!(loaded, files.map(|f| f.path));
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn changes_at_the_same_time_are_all_kept() {
        let dir = std::env::temp_dir().join(format!("rustify-local-lock-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        let registry = dir.join("local_files.json");
        std::thread::scope(|s| {
            for n in 0..8 {
                let registry = &registry;
                s.spawn(move || {
                    change_registry_at(registry, |files| {
                        let path = PathBuf::from(format!("{n}.mp3"));
                        std::thread::sleep(std::time::Duration::from_millis(5));
                        files.push(local_file_from_path(&path, None, &HashSet::new()));
                        Ok(())
                    })
                    .unwrap()
                });
            }
        });
        assert_eq!(load_registry_from(&registry).len(), 8);
        assert!(change_registry_at(&registry, |files| -> Result<(), _> {
            files.clear();
            Err(std::io::Error::other("no").into())
        })
        .is_err());
        assert_eq!(load_registry_from(&registry).len(), 8, "a failed change is not saved");
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn single_files_are_scanned_among_folders() {
        let dir = std::env::temp_dir().join(format!("rustify-local-single-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        let folder = dir.join("Folder");
        let [inside, single, other] = [folder.join("in.mp3"), dir.join("Someone - Single.MP3"), dir.join("other.mp3")];
        fs::create_dir_all(&folder).unwrap();
        for path in [&inside, &single, &other] {
            fs::write(path, b"").unwrap();
        }
        let paths = |files: &[LocalFile]| {
            let mut all: Vec<_> = files.iter().map(|f| f.path.clone()).collect();
            all.sort();
            all
        };

        let wanted = [folder.clone(), single.clone()];
        let scan = |old: Vec<LocalFile>, folders: &[PathBuf]| scan(old, folders).map(|(files, _)| files);
        let found = scan(vec![], &wanted).unwrap();
        assert!(found.iter().all(|f| !f.playable), "there is nothing in them");
        assert_eq!(paths(&found), paths(&scan(found.clone(), &wanted).unwrap()), "nothing comes twice");
        assert_eq!(paths(&found), [inside.clone(), single.clone()], "and its neighbour is left alone");

        // Deleted, and the folder is still scanned.
        fs::remove_file(&single).unwrap();
        assert_eq!(paths(&scan(found.clone(), &wanted).unwrap()), [inside.clone()]);
        // With its whole drive gone it stays known.
        let drive = match cfg!(windows) {
            true => ('A'..='Z').map(|c| PathBuf::from(format!("{c}:\\"))).find(|p| !p.exists()).unwrap(),
            false => dir.join("away"),
        };
        let away = LocalFile { path: drive.join("x.mp3"), ..found[0].clone() };
        let kept = scan(vec![away.clone()], &[away.path.clone()]).unwrap();
        assert_eq!(paths(&kept), [away.path]);
        assert!(scan(vec![], &[dir.join("missing")]).is_err());
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_missing_folder_keeps_its_files_and_the_others_are_scanned() {
        let dir = std::env::temp_dir().join(format!("rustify-local-missing-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        let [here, gone] = [dir.join("here"), dir.join("gone")];
        for folder in [&here, &gone] {
            fs::create_dir_all(folder).unwrap();
            fs::write(folder.join("One.mp3"), b"").unwrap();
        }
        let wanted = [gone.clone(), here.clone()];
        let (found, missed) = scan(vec![], &wanted).unwrap();
        assert!(found.len() == 2 && missed.is_none());

        fs::remove_dir_all(&gone).unwrap();
        fs::write(here.join("Two.mp3"), b"").unwrap();
        let (found, missed) = scan(found, &wanted).unwrap();
        let mut all: Vec<_> = found.iter().map(|f| f.path.clone()).collect();
        all.sort();
        assert_eq!(all, [gone.join("One.mp3"), here.join("One.mp3"), here.join("Two.mp3")]);
        assert!(missed.is_some(), "and the user hears of it");
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_missing_folder_with_the_name_of_a_file_keeps_its_files() {
        let dir = std::env::temp_dir().join(format!("rustify-local-named-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        let [concert, away] = [dir.join("Concert.flac"), dir.join("Renamed")];
        fs::create_dir_all(&concert).unwrap();
        fs::write(concert.join("One.mp3"), b"").unwrap();
        let (found, _) = scan(vec![], &[concert.clone()]).unwrap();
        assert_eq!(found.len(), 1);
        fs::rename(&concert, &away).unwrap();
        fs::create_dir(dir.join("Other")).unwrap();
        let (found, missed) = scan(found, &[concert, dir.join("Other")]).unwrap();
        assert!(found.len() == 1 && missed.is_some());
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_file_that_cannot_be_opened_keeps_its_tags() {
        let dir = std::env::temp_dir().join(format!("rustify-local-held-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        let path = dir.join("Someone - Something.mp3");
        fs::write(&path, b"").unwrap();
        let (mut found, _) = scan(vec![], &[dir.clone()]).unwrap();
        (found[0].title, found[0].duration_ms) = ("From its tags".into(), 1234);
        #[cfg(windows)]
        let held = {
            use std::os::windows::fs::OpenOptionsExt;
            fs::OpenOptions::new().read(true).share_mode(0).open(&path).unwrap()
        };
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            fs::set_permissions(&path, fs::Permissions::from_mode(0)).unwrap()
        };
        // Nothing is locked for root.
        if fs::File::open(&path).is_err() {
            let (again, _) = scan(found, &[dir.clone()]).unwrap();
            assert_eq!((again[0].title.as_str(), again[0].duration_ms), ("From its tags", 1234));
        }
        #[cfg(windows)]
        drop(held);
        let _ = fs::remove_dir_all(&dir);
    }

    #[cfg(not(target_os = "macos"))]
    #[test]
    fn one_file_under_two_spellings_comes_once() {
        let dir = std::env::temp_dir().join(format!("rustify-local-case-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        let folder = dir.join("Music");
        fs::create_dir_all(folder.join("Sub")).unwrap();
        fs::write(folder.join("One.mp3"), b"").unwrap();
        fs::write(folder.join("Sub").join("Two.mp3"), b"").unwrap();
        let other = dir.join("music");
        // Where the case counts, these are different folders.
        let same = other.exists();
        let (found, missed) = scan(vec![], &[other.join("sub"), folder.clone(), other.join("one.mp3")]).unwrap();
        assert_eq!((found.len(), missed.is_none()), (2, same));
        assert!(found.iter().all(|f| f.path.starts_with(&folder)));
        let _ = fs::remove_dir_all(&dir);
    }

    #[cfg(unix)]
    #[test]
    fn a_locked_folder_inside_keeps_its_files() {
        use std::os::unix::fs::PermissionsExt;
        let dir = std::env::temp_dir().join(format!("rustify-local-locked-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        let inner = dir.join("inner");
        fs::create_dir_all(&inner).unwrap();
        fs::write(inner.join("One.mp3"), b"").unwrap();
        let (found, _) = scan(vec![], &[dir.clone()]).unwrap();
        fs::set_permissions(&inner, fs::Permissions::from_mode(0)).unwrap();
        // Nothing is locked for root.
        if fs::read_dir(&inner).is_err() {
            assert_eq!(scan(found, &[dir.clone()]).unwrap().0.len(), 1);
        }
        fs::set_permissions(&inner, fs::Permissions::from_mode(0o755)).unwrap();
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_new_file_does_not_take_the_uri_of_another() {
        let dir = std::env::temp_dir().join(format!("rustify-local-uri-{}", std::process::id())).join("Album");
        let _ = fs::remove_dir_all(dir.parent().unwrap());
        // The same name and folder name, so both ask for the same uri.
        let [old, new] = [dir.join("z").join("Album"), dir.join("a").join("Album")];
        for folder in [&old, &new] {
            fs::create_dir_all(folder).unwrap();
        }
        fs::write(old.join("Song.mp3"), b"").unwrap();
        let (found, _) = scan(vec![], &[dir.clone()]).unwrap();
        let uri = found[0].uri.clone();
        fs::write(new.join("Song.mp3"), b"").unwrap();
        for _ in 0..2 {
            let (found, _) = scan(found.clone(), &[dir.clone()]).unwrap();
            let of = |folder: &Path| found.iter().find(|f| f.path.starts_with(folder)).unwrap().uri.clone();
            assert_eq!(of(&old), uri);
            assert_ne!(of(&new), uri);
        }
        let _ = fs::remove_dir_all(dir.parent().unwrap());
    }

    #[test]
    fn a_registry_that_cannot_be_read_is_not_replaced() {
        let dir = std::env::temp_dir().join(format!("rustify-local-damaged-{}", std::process::id()));
        let path = dir.join("local_files.json");
        let _ = fs::remove_dir_all(&dir);
        assert!(registry_to_update_from(&path).unwrap().is_empty());
        // Reading a folder fails on every system.
        fs::create_dir_all(&path).unwrap();
        assert!(registry_to_update_from(&path).is_err());
        fs::remove_dir(&path).unwrap();
        fs::write(&path, "[{").unwrap();
        assert!(registry_to_update_from(&path).unwrap().is_empty());
        assert_eq!(fs::read(path.with_extension("json.bak")).unwrap(), b"[{");
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn registry_roundtrip() {
        let dir = std::env::temp_dir().join(format!("rustify-local-test-{}", std::process::id()));
        let path = dir.join("local_files.json");
        let _ = fs::remove_dir_all(&dir);
        let files = vec![LocalFile {
            uri: "spotify:local:A:Alb:T:100".into(),
            path: PathBuf::from("C:/music/a.mp3"),
            title: "T".into(),
            artist: "A".into(),
            album: "Alb".into(),
            duration_ms: 100,
            playable: true,
        }];
        save_registry_to(&path, &files).unwrap();
        let loaded = load_registry_from(&path);
        assert_eq!(loaded.len(), 1);
        assert_eq!(loaded[0].uri, "spotify:local:A:Alb:T:100");
        let _ = fs::remove_dir_all(&dir);
    }
}
