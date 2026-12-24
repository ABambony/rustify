# Rustify for iOS: provenance and parity

**Baseline:** [Davidonchik/rustify at 6f923f51](https://github.com/Davidonchik/rustify/tree/6f923f51baf2b7663baabc5fff155f26cfd1cf6e). The mobile target is an additive port of the **local player**. It is not the desktop client recompiled unchanged, nor a standalone Spotify streaming client.

| Desktop capability | iOS implementation |
| --- | --- |
| Local tracks | User-selected Files imports, metadata and artwork, searchable library, duplicate detection, and removal of the app copy. No library-wide scan or music-library permission. MP3, M4A, AAC, WAV/WAVE, AIFF/AIF/AIFC, CAF and FLAC must also be decodable by the device. No custom Vorbis/Opus decoder. |
| Queue and transport | Shared queue for the compact and expanded player; select, enqueue, jump, remove, reorder, shuffle, repeat all/one, pause, next, previous and seek. Queue items are occurrences; the same song can appear twice. |
| A/B repeat | The production marker rules are taken from upstream Rust. Minimum interval 500 ms. A/B applies before normal advance on EOF, constrains manual and lock-screen seeks, and resets on a new occurrence. |
| Audio engine / system integration | Rust rules plus native AVFoundation local playback, audio-session interruption and route events, lock-screen Now Playing and supported remote commands. No in-app audio capture. No claim of gapless transitions or bit-perfect output. |
| Mini player / styles | Native phone mini player, expanded player and queue sheets. Glass uses Apple’s native Liquid Glass on iOS 26+, system Material on earlier supported iOS versions, and opaque surfaces when Reduce Transparency is on. Classic uses opaque surfaces. Appearance is saved locally. Native volume and audio-route controls; no desktop Spotify fonts or Vulkan renderer. |
| Lyrics | Choose your own LRC or TXT in the expanded player. Timestamped lines follow playback; plain text is readable without timing. The selection stays tied to the current track, not a cloud or Spotify lyric source. No online or word-level lyrics. |
| Session | Restores the selected track and saved position, repeat mode and a bounded queue snapshot, without autoplay. Re-resolves persistent UUIDs against the current iOS sandbox; never restores a provider’s file path. |
| Spotify catalog and account | A pasted supported Spotify link opens only the official HTTPS destination, on explicit tap, outside the app. No Spotify authentication, account library, search, in-app streaming, cached download decryption, DJ, Discover, Connect or reporting to Spotify. No Spotify account or credentials required. |
| Desktop audio effects | The desktop EQ, limiter, spectrum, mix editor and beat matching are not ported. iOS uses AVFoundation; only local files decodable by this implementation are supported. |
| Other desktop services | No online lyrics provider, Canvas, podcasts catalog, Discord integration, desktop proxy configuration, updater or tray features. No telemetry from the mobile app. A Files provider may independently download a file the user explicitly selected. |

## Source boundaries

* Rust marker state machine: upstream `crates/rustify-player/src/ab_repeat.rs` (production portion, MIT); the Rust C bridge wraps it. Queue step and shuffle state use the corresponding upstream local behavior. See `rust-core` for sources and ABI.
* The native Swift lifecycle, AVFoundation adapters, library actor, iOS queue/session controller, UI and Xcode tooling are mobile-specific. Swift views do not run untrusted HTML and do not issue hidden provider requests.
* Icon: upstream `assets/rustify_logo.png`; exact origin in `Config/AppIcon-NOTICE.txt`. See the accompanying MIT license. No provider fonts, audio recordings, PlayPlay tables or other provider data are included in the mobile source archive.
* This is independent of Spotify and not an App Store or TestFlight release.
