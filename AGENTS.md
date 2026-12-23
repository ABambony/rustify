Rustify is an independent native Spotify client written in Rust for Windows, Linux and macOS, with its own playback engine, catalog client and Liquid Glass UI.

## Commands

- Build: `cargo build --release --workspace`
- Test: `cargo test --offline --workspace`
- Linux build dependencies are listed in [LINUX.md](LINUX.md) (`nix develop` provides them too); macOS bundling is in [MACOS.md](MACOS.md).

## Shape

Cargo workspace in `crates/`:

- `rustify`: the desktop app (UI, Spotify Connect, tray, updater).
- `rustify-core`: Spotify client (login, spclient REST, pathfinder GraphQL, catalog, cache, PlayPlay).
- `rustify-player`: background player service; the UI sends commands and reads snapshots.
- `rustify-audio`: decoding, equalizer, spectrum and audio output.
- `rustify-proto`: protocol constants and models taken from Spotify Desktop.
- `rustify-cli`: debug CLI over the engine, handy for checking core and player changes without the UI.

The UI toolkit is a vendored, patched copy of rust-glass in `vendor/rust-glass`; its [GUIDE.md](vendor/rust-glass/GUIDE.md) explains how to use it.

## UI

Read [STYLEGUIDE.md](STYLEGUIDE.md) before changing how anything looks or behaves. `Desk` (`model.rs`) is the signed-in app, and `Desk::shell` (`shell.rs`) draws every frame from scratch. In `crates/rustify/src`:

- `shell.rs`: window layout and breakpoints, page transitions, shortcuts, the order in which Esc closes things, search field and recent searches.
- `library.rs`: library column with its orders, views and search, its rail, library page, `rows` (the one track table), local files, Settings.
- `debug_info.rs`: the build line and the text of "Copy debug info". It ends up in public issues, so every field is listed by hand and names nobody.
- `pages.rs`: all other pages, cards, and the cover that flies from a card to its page.
- `playback.rs`: floating player, its "More controls" menu, the side panel with the queue. `stage.rs`: big player, song details, devices.
- `ui_kit.rs`: `Look` (sizes and glass), colors, shared widgets, loading and caching of covers.
- `session.rs`: navigation, playback, results of background loads. `worker.rs`: the loads. `model.rs`: state, `Route`, `Page`.
- `lab/`: offline data, scripted walks and the runtime tuner, only with the `lab` feature. Never ship a build with it.

A new page needs a `Route` and a `Page` variant (`model.rs`), a load in `worker.rs`, a match arm in `Desk::page` (`pages.rs`), and data in `lab/fixture.rs`.

### Checking UI changes

- `scripts/ui-lab.sh walk` drives the app without a window on made-up data and saves a PNG of every step to `target/ui-lab/shots`. All walks take about 9 minutes, `scripts/ui-lab.sh walk every_page` about 1. Several at once are not faster. Look at the PNGs: the asserts cover behavior, not looks.
- `scripts/ui-lab.sh run` opens a window on the same data. Paste `spotify:album:offline`, `spotify:album:endless`, `spotify:playlist:empty`, `spotify:album:broken` or `spotify:playlist:huge` into the search to see a failing, endless, empty, malformed or very long page.
- Ctrl+Shift+T opens the tuner in both. "Copy values" gives JSON that `RUSTIFY_TUNE` takes back; final numbers belong in `Look::default`.
- The lab has no network, and with `RUSTIFY_FIXTURE` set a silent output that keeps time (`Output::Silent`), so a walk is never heard.
- Walks find widgets by accessible name, so renaming a control can break one. Extend a walk when you add a control that has more than one state.
- Everything else, including `cargo run`, signs in as the owner of this machine: likes, queue and playlist edits are real. Ask before you start it, and never run the ignored tests in `smoke.rs` without asking.
- Only one instance can run, and a closed window stays in the tray. A second start brings the old build to the front, so quit it from the tray first.

### Easy to trip over

- Offline builds need `--locked` next to `--offline`.
- Do not share a target dir between worktrees: cargo gives the workspace crates of both the same hash, and one silently runs the code of the other.
- Wayland cannot hide a window. `Host::hide` (`vendor/rust-glass/src/app.rs`) destroys it and `reopen` builds a new one on the same GPU device, so let go of every `Arc<Window>` in `window_dropped`.
- Tray commands run in `App::woken`, not in `update`: a window on another workspace gets no frames. What is slow on quit belongs in `App::closed`, after the window is gone.
- Spotify sends a playlist owner as `name` and `username`. The username of newer accounts is a generated id: show `owner`, link with `owner_id`.
- Artists in the library come with the subtitle `Artist`, so a line built from kind and subtitle says it twice. `item_line` handles that.
- Frame times from the walks say little: there `queue.submit` takes 10 to 30 ms on an RX 580, inside the driver's `AMDGPU_CS` ioctl (cause unknown). In a real window on the real library a moving frame takes 3.7 ms and holds 100 fps, playback alone redraws 15 times a second and an idle window about twice. Measure there, with `RUST_GLASS_TRACE=<file>`.
- Only Windows draws its title strip inside the window, so `Desk::layout` starts 42 points lower there.

## Conventions

- Most files are not rustfmt-formatted, so don't run `cargo fmt`; match the surrounding style.
- Platform-specific code sits behind `cfg(...)`. Release CI builds all three OSes, so don't break the ones you can't test locally.
- Commit messages follow Conventional Commits (`feat:`, `fix:`, `perf:`, `docs:`, `refactor:`).
- Never commit tokens, keys or `session.json`.
- If you have the `rust-guidelines` skill: it was written for another repository, so ignore its "Project-specific overrides" section.
