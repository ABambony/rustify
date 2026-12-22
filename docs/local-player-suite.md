# Local player suite

Choose **Use local player** on the welcome screen, or launch `Rustify --local`. Local mode becomes the next launch default; **Back to sign-in** unsets that preference without touching saved account credentials. `--online` overrides the local default for a launch. An existing running instance may be focused instead of opening another.

The local workspace uses the native audio output and ordinary files from the device. It does not start a Spotify session, make catalog requests, start Spotify Connect, read online caches or run the online updater. It keeps its own library, queue, last track/position and volume in the app's local data directory. Position restore does not start playback automatically.

## Local library and playlists

- Drop an audio file or directory into the window, choose **Add folder**, or enter an absolute or relative local path and choose **Import path**. Supported ordinary audio formats: MP3, M4A, AAC, WAV, FLAC and Ogg Vorbis.
- The small + button adds a track to the queue. Clicking Play on an item in Library starts that item and enqueues the library; Play in Queue retains queue order. The remove button in Queue removes only the queue entry, not the file.
- Drop or enter an M3U/M3U8 file to append its playable entries to the queue in order. Only UTF-8 local file paths are used. Comments, URLs, unsupported paths, and missing/unplayable entries are ignored. There are bounded scan and playlist limits.
- To export, enter the path of a **new** .m3u or .m3u8 file and choose **Export M3U8**. Export never overwrites an existing file. The playlist contains file paths, not the audio itself; check before sharing because paths may reveal directory names.

## Player controls

- **Mini player** uses the same native app window, lets you restore its standard layout, and carries basic transport, mute and volume. It uses bounded embedded artwork from the selected ordinary file if available, and otherwise uses a fallback.
- **A** marks the beginning of an A–B segment and **B** marks its end. At least 0.5 seconds must separate them. Press a marked button or Escape outside an editor to clear. The segment is temporary, clears on track change, and is not a sample-accurate looper. If a file has no known duration or does not support seeking, segment playback is unavailable.
- Global shortcuts are opt-in and device-local. Configure the supported Windows shortcut chords from **Global media shortcuts** in Settings. Other operating systems have no native global registration in this implementation. The app reports conflicts instead of taking over registered shortcuts.

No protected media or streaming behavior is changed. Test only ordinary generated/local audio in an isolated environment; a successful headless or software audio test does not imply physical device or native window-manager compatibility.
