<p align="center">
  <img src="assets/rustify_logo.png" width="104" alt="Rustify logo">
</p>

<h1 align="center">Rustify</h1>

<p align="center">
  <strong>An independent native Spotify client written in Rust — its own playback engine, catalog, and Liquid Glass UI.</strong>
</p>

<p align="center">
  <a href="https://github.com/Davidonchik/rustify/releases/latest"><img src="https://img.shields.io/github/v/release/Davidonchik/rustify?style=flat-square&label=release" alt="Latest release"></a>
  <img src="https://img.shields.io/badge/platform-Windows%20%7C%20Linux%20%7C%20macOS-5A67D8?style=flat-square" alt="Platforms: Windows, Linux, macOS">
  <img src="https://img.shields.io/badge/Rust-2021-000000?style=flat-square&logo=rust&logoColor=white" alt="Rust 2021">
  <a href="LICENSE"><img src="https://img.shields.io/github/license/Davidonchik/rustify?style=flat-square" alt="MIT license"></a>
  <a href="https://buymeacoffee.com/Davidonchik"><img src="https://img.shields.io/badge/Buy%20Me%20a%20Coffee-FFDD00?style=flat-square&amp;logo=buymeacoffee&amp;logoColor=black" alt="Buy Me a Coffee"></a>
  <a href="https://t.me/rustify_official"><img src="https://img.shields.io/badge/Telegram-@rustify__official-26A5E4?style=flat-square&amp;logo=telegram&amp;logoColor=white" alt="Telegram: @rustify_official"></a>
</p>

<p align="center">
  <a href="https://github.com/Davidonchik/rustify/releases/latest"><strong>Download latest release</strong></a>
  &nbsp;·&nbsp;
  <a href="https://buymeacoffee.com/Davidonchik"><strong>Buy me a coffee</strong></a>
  &nbsp;·&nbsp;
  <a href="https://t.me/rustify_official">Telegram</a>
  &nbsp;·&nbsp;
  <a href="LINUX.md">Linux notes</a>
  &nbsp;·&nbsp;
  <a href="MACOS.md">macOS notes</a>
</p>

<p align="center">
  <img src="docs/screenshots/home.png" alt="Rustify home screen" width="100%">
</p>

Rustify is not affiliated with Spotify AB. Playback, login, catalog, caching, and audio processing are implemented in this project; the app does not require the official Spotify client to be installed.

## Screenshots

<table>
  <tr>
    <td width="50%">
      <img src="docs/screenshots/don-toliver.png" alt="Artist page — Don Toliver">
      <br>
      <sub><b>Artist pages</b> — top tracks, albums, singles, bio and verified badges</sub>
    </td>
    <td width="50%">
      <img src="docs/screenshots/equalizer.png" alt="Equalizer — 6-band Basic mode with Underwater effect">
      <br>
      <sub><b>Equalizer &amp; effects</b> — 6/12 bands, presets, auto preamp, limiter, spectrum and effects</sub>
    </td>
  </tr>
</table>

## Features

- OAuth device-flow login;
- Home with filters, search, library, playlists, albums, artists, and podcasts;
- queue, shuffle, repeat, autoplay, and smooth track transitions;
- Ogg Vorbis / FLAC / local files, audio cache, and streaming for long episodes;
- Basic/Pro equalizer (6/12 bands), presets, auto preamp, limiter, spectrum, and effects: Underwater, Underwater Wave, Lo-Fi, Telephone, Echo, Chorus, Reverb;
- Lyrics, Canvas (Windows), and Discord Rich Presence with a built-in application;
- system media keys and headphone controls: SMTC on Windows, MPRIS2 on Linux, Now Playing on macOS;
- [Spotify Connect receiver (beta)](#spotify-connect-beta) for playback control from your phone;
- GitHub Releases auto-updates in an iOS-style sheet: **Update Now / Not Now**, download progress/pause, and SHA-256 verification;
- Windows: `Rustify.exe` with icon and version metadata; Linux: `.deb`, `.rpm`, `.pkg.tar.zst`, AppImage, `.tar.gz`; macOS: universal `.dmg` and `.zip`.

## Spotify Connect (beta)

Starting with Rustify 0.1.2, you can control desktop playback from the Spotify app on your phone.

1. Sign in to Rustify and the Spotify mobile app with the same account.
2. Check **Settings → Playback → Spotify Connect (beta)** in Rustify.
3. Start a track on your computer, then open the device picker in Spotify on your phone and select **Rustify**.

Try pausing, skipping, seeking, adjusting the volume, or choosing a different track, album, or playlist. Support can vary by account and controller. Rustify uses Spotify's servers for discovery. Local network pairing and Jam are outside the scope of this beta.

## Download

Prebuilt binaries are attached to every [GitHub Release](https://github.com/Davidonchik/rustify/releases/latest):

| Platform | Assets |
| --- | --- |
| Windows x64 | `Rustify-<version>-windows-x86_64.exe` |
| macOS universal (macOS 12+) | `Rustify-<version>-macos-universal.dmg` / `.zip` |
| Linux x86_64 (glibc ≥ 2.39) | `.deb`, `.rpm`, Arch `.pkg.tar.zst`, AppImage, `.tar.gz`, raw binary for auto-updates |

Every release includes `SHA256SUMS.txt` with checksums for all files.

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

## Support

Rustify is a free, independent project. If you find it useful, you can support development on [Buy Me a Coffee](https://buymeacoffee.com/Davidonchik).

## Community

Updates and discussion: [Telegram — @rustify_official](https://t.me/rustify_official).

## Data and privacy

Spotify Connect is enabled by default. It registers this installation with Spotify and shares playback state, including the current Spotify track, position, volume, and upcoming tracks. Local files are excluded. You can turn it off in **Settings → Playback**.

Rustify keeps a local `connect.log` in its data directory for troubleshooting. It records timestamps, connection and playback events, status codes, and retry delays. It resets at 64 KiB and excludes tokens, device IDs, and track details.

Tokens and settings are stored locally:

- Windows: `%LOCALAPPDATA%\rustify`
- Linux: `~/.local/share/rustify` (`$XDG_DATA_HOME/rustify`)
- macOS: `~/Library/Application Support/rustify`

Tokens, keys, and `session.json` are never committed to the repository.

## Limitations

- Widevine / MP4 video tracks (music videos, video podcasts) are not supported;
- audiobooks on a free account may require Premium (PlayPlay license 403);
- Canvas video is currently Windows-only;
- Connect is experimental and receive-only. Queue editing, Jam, and controlling other devices from Rustify are unavailable;
- play history is not sent to the server (Recents are read-only).

## License and third-party resources

The project code is licensed under [MIT](LICENSE). The binary embeds clean-room PlayPlay resources from [SpotiRip-Lossless](https://github.com/mcbabel/SpotiRip-Lossless), licensed under CC BY-NC-SA 4.0; see `crates/rustify-core/src/playplay/data/NOTICE.md` for details.
