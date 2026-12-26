# Rustify for iOS

Rustify for iPhone is a native SwiftUI client. Its default interface is Spotify-inspired; native Liquid Glass and Music layouts are optional in Settings → Appearance. Playback and catalog requests use the existing Rust engine through `rustify-ios`. The desktop `rust-glass` UI and CSS do not run on iOS. The 0.2.1 port incorporates the shared upstream catalog, audio and player changes from main at `984dc761f0c36113f5929a67898b561be88cd60e`, with a targeted iOS overlay on that main revision; current desktop sources, release workflow and desktop app isolation remain intact.

## Build on a Mac

1. Install Xcode with an iOS 27 or newer SDK (the deployment target remains iOS 26.0), and the Rust toolchain.
2. Run `rustup target add aarch64-apple-ios aarch64-apple-ios-sim` (and `x86_64-apple-ios` on an Intel Mac).
3. Open `ios/Rustify.xcodeproj`. Select your Apple development team and a unique bundle identifier if needed.
4. Build and run on an iPhone. The Xcode build phase compiles the Rust static library for the selected destination.

Device login opens Spotify's HTTPS approval page. Only the app's own explicitly approved device session is used on iOS, stored in its Keychain. iOS never imports a desktop session or environment token. Sign-in has separate approval/accept/cancel steps; approval remains in memory until acceptance, and failed acceptance guards restoration and removes staged credentials. Account changes invalidate queued work and old session credentials. Sign-out removes the stored session; if secure deletion fails, the app warns and remains locally signed out. The app configures a playback audio session and the `audio` background mode, and publishes track metadata to Now Playing.

## Native features

The app includes device login, Home with catalog filters, paginated search, Browse genres, profiles with recent/top artists and name editing, track credits, library actions, playlist editing and visibility, albums, artists, podcast episode pagination, Liked Songs, playback controls, queue editing, A–B repeat, auto-advance, blocked artists and a sleep timer, synchronized lyrics with line/word/progressive-letter highlighting, timing and size controls, furigana and offline romanization, transpose settings for all songs and individual tracks, a saved 6/12-band equalizer with presets, preamp and effects, a spectrum display, audio quality selection, local audio import, Canvas preview, DJ requests, voice skip and automatic DJ continuation. Provider offline downloads and legacy unscoped offline library/cache access are intentionally unavailable on iOS. Legacy files are left untouched; no provider-media downloader is exposed by the iOS bridge. Existing player staging is isolated in a fresh app-temporary directory per playback session rather than reopening another session's cache. User-imported local audio remains supported. Account-directed catalog reads retain current-session cached UI data during transient failures.

Mix settings for a playlist or album are edited on the phone; device-local presets are keyed by the current account and context; unattributed legacy preferences are not adopted by another account, and there is no per-account cloud sync. The Rust engine computes transitions from Spotify tempo and beat-grid data, with global and per-pair presets, bar count, beatmatch, effects, loops, beat shifts, blend shapes, exact start positions and hand-shaped curves. The iOS pair editor displays waveforms and beats; positions can be dragged on the waveform, adjusted by sliders or nudged by 10 ms. It can audition the transition using the shared Rust player. The app includes proxy settings. Provider offline playback is unavailable in this port.

## Spotify Connect

After a valid sign-in the existing shared Rust receiver can register the phone with the account. Connect is opt-out in Settings; disabling it stops registration and public state fetches without disabling local playback. The app uses the observed current target and capability flags; it is not a certified Spotify hardware receiver and registration alone does not prove that a device can accept or play a transfer.

A healthy native device/state snapshot satisfies regular player polling without public Web API requests. Opening the device chooser may request the official available-device inventory, cached for one minute; reopening it is cache-only while fresh. If native state is unavailable, a single public playback-state read can supplement it no more than once per 30 seconds of foreground observation. Queue reads are separate and lazy, only when remote queue UI requests missing data; same-track repeated occurrences cannot inherit another occurrence's queue. A public 204/no-playback response does not remove a healthy native receiver, nor does an inventory list invent active playback.

The public controller uses only supported Web API operations for remote writes: play/pause, next/previous, seek, volume, shuffle, repeat, append to queue and transfer where target capabilities and Spotify permissions permit. It does not emulate unsupported remote queue reordering, A–B repeat, local DSP, DJ or local media. A pending transfer preserves play/pause and requires observed target ownership; handoff back to the phone also requires the matching native track/context/position/status. If target ownership changed, the stale command is rejected rather than sent to a different device. Selecting an idle output is only a preference for the next start.

One process-scoped HTTP coordinator serializes Spotify authenticated API requests, receiver HTTP, authentication and optional reporting, checks cooldown and current account/target/occurrence again after acquiring the permit, bounds the queue and request time, and records only operation class, HTTP status, numerical deadline, quota flag and whether the status was from the server or a local hold. It persists only numerical cooldown/quota information across restart; replacing the receiver, proxy or session does not reset it. HTTP 429 stops request transmission until the reported Retry-After (or a conservative delay if absent); no command is automatically replayed or routed through another endpoint to avoid 429. Existing healthy socket pushes may continue during an HTTP hold. Real public API quota exhaustion stops all automatic public requests. One explicit playback-state probe is allowed only when a server-provided deadline has elapsed (and a conservative minimum pause); a successful response clears the hold. When no valid reset deadline was supplied, the quota remains terminal rather than guessing or switching client identity. Spotify's Premium, account authorization, scopes, device capabilities and service quotas are still required. A service-side 429 cannot be guaranteed never to occur.


## iOS limits

The shared Rust player includes independent autoplay continuation and episode playback speed. Ordinary music retains normal speed; local DSP settings are distinct from remote device controls. Desktop Discord RPC, global hotkeys, tray/window behavior and GitHub Releases updates are not iOS features.

The sleep timer uses the app's player-state polling loop. Its end-of-track option may pause just after a mixed transition starts; exact behavior and background execution need device testing.

Appearance separates the **Spotify / Liquid Glass / Music** interfaces from their colors: choose a bundled native palette, change the accent or save a custom palette. Alternate icons use the project's own upstream artwork; see [icon asset generation and attribution](ICON-ASSETS.md). The editor changes the native app's colors, not the desktop layout or CSS.

## Lyrics timing and privacy

Exact word and syllable timing is used only when the supplied timed-lyrics metadata contains it. If missing or contradictory cue endpoints require estimation, the result is marked estimated. If only line timestamps exist, the optional progressive-letter display estimates intra-line timing by grapheme clusters and marks it as **Estimated timing**; it does not advertise fabricated provider word timings as exact. Unsynced text does not acquire a fake timestamp. The standalone Swift test uses synthetic text and verifies the actual pure timing module, including Unicode clusters and overlap.

The bundled `PrivacyInfo.xcprivacy` declares app-local preferences, app/user-authorized file metadata, and timer APIs. No tracking or advertising SDK has been added. Account-directed identity, device registration, playlist/search and playback interaction data may be transmitted to Spotify to provide requested functionality; this does not imply that third-party providers' own retention practices are controlled by Rustify. Rate-control logs contain no tokens, URL parameters, music, usernames or account IDs. The manifest is not an App Store approval or a substitute for the maintainer's review of provider policy, third-party data disclosures and distribution rights.

## Verification and clean contribution

The iOS candidate is based on original main at `984dc761f0c36113f5929a67898b561be88cd60e`; only scoped iOS/shared changes belong in a contribution, not build output, signed packages, developer provisioning, private files, simulator recordings or unrelated desktop history. The earlier 0.2.0 development builds were installed on a registered iPhone; that installation does not prove the current candidate or a live cross-device playback transfer. Current tests use offline synthetic metadata, loopback HTTP, local generated test signals and a native simulator fixture. Do not run ignored tests that require a real provider account, Keychain or media.

To reproduce the offline host regressions (after obtaining the locked project dependencies):

```sh
cargo test --locked --offline -p rustify-core --lib http_gate::tests
cargo test --locked --offline -p rustify-core --lib client::tests::connect_
cargo test --locked --offline -p rustify-core --lib device_session_tests
cargo test --locked --offline -p rustify-core --lib actions::tests
cargo test --locked --offline -p rustify-core --lib catalog::tests
cargo test --locked --offline -p rustify-core --lib podcast::tests
cargo test --locked --offline -p rustify-connect -p rustify-ios --lib
cargo test --locked --offline -p rustify-player --lib
cargo test --locked --offline -p rustify-audio --lib
bash ios/Tests/run-lyric-timing.sh
bash ios/Tests/run-account-boundary.sh
cargo check --locked --offline -p rustify --features lab
```

Fixtures cover ordinary and quota-exhausted 429, concurrent suppression, deadline persistence in a new process, unknown quota reset, canceled queued HTTP, stale generations, exact device/queue/occurrence routing, account epoch isolation, and local playback controls. They do not prove a live Spotify playback transfer or a server quota reset. Some receiver operations rely on the inherited desktop project protocol and are not a certified Spotify hardware or iOS SDK integration. Do not treat the new client as permission to evade provider restrictions or extract content.

The `iOS` GitHub Actions workflow checks an unsigned Simulator build on `macos-26`, scoped Rust and Swift regression tests, without personal signing assets. A device-installable IPA requires an Apple development or distribution signature appropriate for the target device; unsigned builds run only in the Simulator.
