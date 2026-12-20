# Rustify 0.1.1

A micro update adding system media controls, the GitHub Releases auto-updater, and additional equalizer effects.

## New in 0.1.1

- **Linux: MPRIS2** — `org.mpris.MediaPlayer2.rustify` (`/org/mpris/MediaPlayer2`).
  Keyboard media keys and headphone buttons work (Play/Pause, Next/Previous,
  Stop, Seek/SetPosition), and desktop widgets/panels show playback status,
  track metadata, position, Shuffle, and LoopStatus.
- **macOS: Now Playing** — `MPNowPlayingInfoCenter` and `MPRemoteCommandCenter`.
  Media keys and AirPods/headphone controls drive playback, and the track with
  progress appears in Control Center and on the Lock Screen.
- Windows already used SMTC; the Settings option is now labelled **Media keys**
  with a **Media session ready** status on all platforms.
- **GitHub Releases auto-update**: the app checks the latest release on startup and shows an iOS-style **Update Now / Not Now** sheet. After Update Now, the asset is downloaded with progress (pause/cancel supported), verified against `SHA256SUMS.txt`, installed, and the app restarts.
  - Windows: replaces `Rustify.exe` with a backup copy.
  - Linux: updates AppImage or raw binary; for distro packages, installs a user-level binary in `~/.local/share/rustify/updates` plus a `.desktop` entry.
  - macOS: unpacks the new `Rustify.app` and swaps it through a helper script that relaunches the app.
- **Equalizer effects**: Underwater (static muffled low-pass), Underwater Wave, Lo-Fi, Telephone, Echo, Chorus, Reverb.
- Faster track start and prefetch (shared SpClient caches, persistent prefetch worker).
- CI now builds Windows, Linux, and macOS and publishes every asset plus `SHA256SUMS.txt` to GitHub Releases; the macOS DMG is built as HFS+ for reliable `hdiutil` packaging on current runners.

## Builds

- Windows x64: `Rustify-0.1.1-windows-x86_64.exe`.
- macOS universal: `Rustify-0.1.1-macos-universal.dmg` / `.zip` (macOS 12+). Ad-hoc signed: on first launch right-click → Open, or run `xattr -dr com.apple.quarantine /Applications/Rustify.app`.
- Linux x86_64 (built on Ubuntu 24.04, **glibc ≥ 2.39**):
  - `rustify_0.1.1_amd64.deb` — `sudo apt install ./rustify_0.1.1_amd64.deb`
  - `rustify-0.1.1-1.x86_64.rpm` — `sudo dnf install ./rustify-0.1.1-1.x86_64.rpm`
  - `rustify-0.1.1-1-x86_64.pkg.tar.zst` — `sudo pacman -U ./rustify-0.1.1-1-x86_64.pkg.tar.zst`
  - `Rustify-0.1.1-x86_64.AppImage`
  - `rustify-0.1.1-linux-x86_64.tar.gz`
  - `Rustify-0.1.1-linux-x86_64` — raw binary for the in-app updater.
- `SHA256SUMS.txt` — checksums for all files.

## Limitations

- Widevine / MP4 video tracks are not supported;
- Canvas video is currently Windows-only;
- audiobooks on a free account may require Premium.

Code: https://github.com/Davidonchik/rustify (MIT; PlayPlay clean-room resources — CC BY-NC-SA 4.0).
