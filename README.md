# Rustify

An independent native Spotify client written in Rust, with its own playback engine and a Liquid Glass interface built on `rust-glass`.

Rustify is not affiliated with Spotify AB. Playback, login, catalog, caching, and audio processing are implemented in this project; the app does not require the official Spotify client to be installed.

## Features

- OAuth device-flow login;
- Home with filters, search, library, playlists, albums, artists, and podcasts;
- queue, shuffle, repeat, autoplay, and smooth track transitions;
- Ogg Vorbis / FLAC / local files, audio cache, and streaming for long episodes;
- Basic/Pro equalizer (6/12 bands), presets, auto preamp, limiter, spectrum, and effects: Underwater, Underwater Wave, Lo-Fi, Telephone, Echo, Chorus, Reverb;
- Lyrics, Canvas (Windows), and Discord Rich Presence with a built-in application;
- system media keys and headphone controls: SMTC on Windows, MPRIS2 on Linux, Now Playing on macOS;
- GitHub Releases auto-updates in an iOS-style sheet: **Update Now / Not Now**, download progress/pause, and SHA-256 verification;
- Windows: `Rustify.exe` with icon and version metadata; Linux: `.deb`, `.rpm`, `.pkg.tar.zst`, AppImage, `.tar.gz`; macOS: universal `.dmg` and `.zip`.

## Platforms

| OS | Build / run |
| --- | --- |
| Windows | `cargo build --release --offline --workspace`, then run `target\release\Rustify.exe` |
| Linux | Build from source with `cargo build --release --workspace`; dependencies and run notes are in [LINUX.md](LINUX.md) |
| macOS | The GitHub Actions workflow `.github/workflows/release.yml` builds universal `.app`/`.dmg`/`.zip` bundles; see [MACOS.md](MACOS.md) |

## Building from source

You need Rust (edition 2021) and the system audio/graphics libraries:

- Linux: `libasound2-dev`, `libxkbcommon-dev`, `libwayland-dev`, `libx11-dev`, `libvulkan-dev`, `pkg-config`;
- macOS: Xcode Command Line Tools (CI uses `macos-latest`);
- Windows: MSVC toolchain and Windows SDK.

```sh
cargo build --release --workspace
cargo test --offline --workspace
```

## Data and privacy

Tokens and settings are stored locally:

- Windows: `%LOCALAPPDATA%\rustify`
- Linux: `~/.local/share/rustify` (`$XDG_DATA_HOME/rustify`)
- macOS: `~/Library/Application Support/rustify`

Tokens, keys, and `session.json` are never committed to the repository.

## Limitations

- Widevine / MP4 video tracks (music videos, video podcasts) are not supported;
- audiobooks on a free account may require Premium (PlayPlay license 403);
- Canvas video is currently Windows-only;
- Connect/Jam and remote playback control are not implemented;
- play history is not sent to the server (Recents are read-only).

## License and third-party resources

The project code is licensed under [MIT](LICENSE). The binary embeds clean-room PlayPlay resources from [SpotiRip-Lossless](https://github.com/mcbabel/SpotiRip-Lossless), licensed under CC BY-NC-SA 4.0; see `crates/rustify-core/src/playplay/data/NOTICE.md` for details.
