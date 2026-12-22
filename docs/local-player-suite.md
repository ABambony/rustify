# Local player suite

Choose **Use local player** on the welcome screen, or launch `Rustify --local`. Local mode becomes the next launch default; **Back to sign-in** unsets that preference without touching saved account credentials. `--online` overrides the local default for a launch. An existing running instance may be focused instead of opening another.

The local workspace uses the native audio output and ordinary files from the device. It does not start a Spotify session, make catalog requests, start Spotify Connect, read online caches or run the online updater. It keeps its own library, queue, last track/position and volume in the app's local data directory. Position restore does not start playback automatically.

## Local library and playlists

- Drop an audio file or directory into the window, choose **Add folder**, or enter an absolute or relative local path and choose **Import path**. Supported ordinary audio formats: MP3, M4A, AAC, WAV, FLAC and Ogg Vorbis.
- The small + button adds a track to the queue. Clicking Play on an item in Library starts that item and enqueues the library; Play in Queue retains queue order. The remove button in Queue removes only the queue entry, not the file.
- Drop or enter an M3U/M3U8 file to append its playable entries to the queue in order. Only UTF-8 local file paths are used. Comments, URLs, unsupported paths, and missing/unplayable entries are ignored. There are bounded scan and playlist limits.
- To export, enter the path of a **new** .m3u or .m3u8 file and choose **Export M3U8**. Export never overwrites an existing file. The playlist contains file paths, not the audio itself; check before sharing because paths may reveal directory names.

## Mix local files into the signed-in desktop queue

The regular desktop workspace can play its existing service entries and your ordinary local files in the same queue. In **Local Files**, use the queue icon on a row or the **Add local files to queue** button to append the visible filtered entries in order, up to 100 per action. This keeps the current track and existing queue. A **Local file** badge distinguishes those entries in the queue. If no track is active, Play uses the explicit queue before choosing a fallback.

Local files remain on this device. They are not added to service playlists, and the app does not send them to an active remote device. Existing ordinary Spotify playback stays subject to the account, device, and source's own availability. This does not import downloads from an official Spotify client, export cached media, or make unavailable files playable. The account-free workspace still plays only local files.

## Player controls

- **Mini player** uses the same native app window and offers standard-window restore, basic transport, seek, volume, and A–B markers where supported. It follows the current desktop or compatible remote track, uses already-loaded artwork or bounded embedded artwork from an ordinary local file when available, and otherwise uses a fallback.
- **Lyrics** expands the mini player. For a service track, it displays the already-loaded lyrics for that track; open Lyrics in the main player first if needed. The mini player does not fetch lyrics. For local tracks, choose **Load local lyrics** to read a UTF-8 `.lrc` or `.txt` file with the same basename beside the current audio file (for example, `Track.mp3` and `Track.lrc`). Timed lines follow the playhead; plain text is scrollable.
- **A** marks the beginning of an A–B segment and **B** marks its end. At least 0.5 seconds must separate them. Press a marked button or Escape outside an editor to clear. The segment is temporary, clears on track change, and is not a sample-accurate looper. It works for active audio with known duration and seek support, whether ordinary local or already playable on the signed-in desktop. A compatible remote player uses the existing seek control only, one bounded request at a time. Non-seekable audio, narration and devices that disallow seek are not forced to loop.
- In **Settings**, Liquid Glass can be switched off, or adjusted with separate tint transparency and optical intensity controls. The software renderer uses a flat tint, not GPU blur or distortion. The setting is device-local and is shared by both player modes. Reset restores the prior default or custom CSS tint.
- Global shortcuts are opt-in and device-local. Configure the supported Windows shortcut chords from **Global media shortcuts** in Settings. Other operating systems have no native global registration in this implementation. The app reports conflicts instead of taking over registered shortcuts.

No protected media or streaming behavior is changed. Test only ordinary generated/local audio in an isolated environment; a successful headless or software audio test does not imply physical device or native window-manager compatibility.
