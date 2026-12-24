# RustifyCore

This small library is shared **playback policy**, not an alternate audio engine.
The iOS app gives it the position and duration of a locally imported file; the
native player performs seeks and owns audio, interrupts, routing and Now Playing.
There are no network calls, external crate dependencies, credentials, file-system
callbacks or allocator ownership across the interface.

## What's actually reused

- [Rustify's A/B repeat state machine](https://github.com/Davidonchik/rustify/blob/6f923f51baf2b7663baabc5fff155f26cfd1cf6e/crates/rustify-player/src/ab_repeat.rs)
  is in `src/ab_repeat.rs`, with its two pure unit tests. Its optional Linux
  sound-output fixture is not part of this crate. Mark A and B at least
  500 ms apart; keeping B exclusive matches the desktop player.
- `rustify_queue_step` adapts the sequential, playable-context branch of
  [QueueModel::next_context_index / previous_track and natural repeat-one](https://github.com/Davidonchik/rustify/blob/6f923f51baf2b7663baabc5fff155f26cfd1cf6e/crates/rustify-player/src/lib.rs).
  It steps an already ordered set of occurrences. It does not represent a
  Spotify queue or implement the desktop's online DJ/autoplay or mixing.
- `rustify_shuffle_next_seed` preserves that source file's xorshift step used
  for the rest of a context after placing the current occurrence first.
- Code based on Rustify is MIT licensed; see [LICENSE](LICENSE). The Swift
  host owns the library IDs and UI. No desktop crates are linked transitively.

## Targets and commands

1. Install Rust (tested with 1.88.0) and a full Xcode on macOS.
   `xcode-select -p` should point at Xcode.app, not just CommandLineTools.
2. In the repository root run:

   ```sh
   rustup target add aarch64-apple-ios aarch64-apple-ios-sim x86_64-apple-ios
   bash ios/rust-core/test.sh
   bash ios/rust-core/build-xcframework.sh
   ```

3. The last command runs Cargo offline, uses Apple's lipo for the simulator
   archive, then `xcodebuild -create-xcframework`. Result:
   `ios/rust-core/build/RustifyCore.xcframework`, **static, link only; do not
   embed**. Both slice directories contain the matching modular headers. Swift
   uses `import RustifyCore`. Default minimum OS is iOS 16.0.

On Linux, `bash ios/rust-core/test.sh` runs the pure state tests plus an actual
C ABI consumer. With the three Rust targets installed, `cargo build --target
<target> --release --locked --offline` in this directory also builds the Rust
archives. This is not the xcodebuild / application / real-device test.

## Wiring notes

The C ABI is documented in [RustifyCore.h](include/RustifyCore.h). The only
record is a plain by-value marker pair with a fixed layout; initialize it to
zero. Never reuse marker state after the playing occurrence changes (two
copies of one song in the queue are distinct). Submit positions as finite,
nonnegative integer milliseconds; duration zero means unknown. An active loop
returns a seek target or `UInt64.max`. At natural EOF pass the pre-EOF play
intent; if a seek is returned, restart that occurrence before advancing.

For queue navigation, repeat mode 2 restarts the current occurrence only on a
natural advance. A manual Next is separate. A negative returned index means
there is no eligible item; never subscript the queue with it.
