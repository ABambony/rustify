# Rustify 0.1.6

## What’s new

- Spotify account sync: completed plays are reported to Recently played, play history, Listening Activity, and Last.fm/Wrapped stats. Connect runs as a regular session with device metadata, using minimal per-track reporting (two playback events, a resume point, and presence).
- System tray controls on Windows, with playback actions and close-to-tray behavior; the mouse wheel adjusts volume over the volume slider.
- Canvas on all platforms: a pure Rust MP4/H.264 decoder brings Canvas to Linux and macOS, while Windows keeps Media Foundation.
- Home parity: Liked Songs shortcut, Recents, a 4×2 quick-access grid, refresh on navigation, background facet prefetching, and immediate filter switching.
- Smoother UI transitions: subtle sequential fade/slide for Home filters, sidebar, Settings, and the profile button with matching directions, faster ease-out timing, preserved scroll position, no overbright flash, and a fixed Settings double transition.
- NixOS/Nix: added a flake with package, devShell, overlay, and `nix run` / `nix profile install` support. The existing `.deb`, `.rpm`, Arch, AppImage, and `.tar.gz` downloads remain the standard Linux packages.

## Updating from 0.1.5

Choose **Update Now** when prompted or open **Settings → Check for updates**.

## Downloads

| Platform | Files |
| --- | --- |
| Windows x64 | `Rustify-0.1.6-windows-x86_64-Setup.exe` (installer) or `Rustify-0.1.6-windows-x86_64.exe` (portable) |
| macOS 12+ (Apple Silicon and Intel) | `Rustify-0.1.6-macos-universal.dmg` or `.zip` |
| Linux x86_64 (glibc 2.39+) | `.deb`, `.rpm`, Arch `.pkg.tar.zst`, AppImage, `.tar.gz`, or the standalone binary |
| NixOS / Nix | `nix run github:Davidonchik/rustify` or `nix profile install github:Davidonchik/rustify` |

The macOS app is ad-hoc signed. See the [macOS guide](https://github.com/Davidonchik/rustify/blob/v0.1.6/MACOS.md#running-on-a-mac) for first-launch instructions.

[Full changelog](https://github.com/Davidonchik/rustify/compare/v0.1.5...v0.1.6) · [License and third-party resources](https://github.com/Davidonchik/rustify/tree/v0.1.6#license-and-third-party-resources)
