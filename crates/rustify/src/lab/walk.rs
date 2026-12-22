//! Scripted walks through the app: fixtures in, PNGs out. `LAB_OUT` names the folder.
//!
//! Widgets are found by their accessible name, so the scripts survive changes of layout, and
//! a control that loses its name fails them.
use super::*;
use fixture::{BAD_EMPTY, BAD_ENDLESS, BAD_FIELDS, BAD_HUGE, BAD_OFFLINE};
use rust_glass::{accessibility::Node, headless::Headless, input::{Event as E, Modifiers}};

const NORMAL: (u32, u32) = (1340, 844);
const SMALL: (u32, u32) = (760, 540);
const WIDE: (u32, u32) = (1904, 1026);

struct Demo(Desk, ImageId);
impl App for Demo {
    fn zoom(&self) -> f32 {
        zoom(self.0.extra.zoom)
    }
    fn update(&mut self, ctx: &mut Context, _: &FrameInfo) {
        self.0.tick(ctx);
        self.0.shell(ctx, self.1);
    }
}
struct Walk {
    host: Headless,
    app: Demo,
    size: (u32, u32),
    out: PathBuf,
}
fn list(id: &str) -> Route {
    Route::item(&format!("spotify:playlist:{id}"))
}
impl Walk {
    async fn new(size: (u32, u32)) -> Self {
        std::env::set_var("SPOTIFY_ACCESS_TOKEN", "fixture");
        assert!(fixture::active(), "set RUSTIFY_FIXTURE, or this test would sign in for real");
        let mut host = Headless::new(size.0, size.1, 1.).expect("a GPU");
        // The same look as `Rustify::setup`.
        host.ctx.theme.dark = true;
        host.ctx.theme.accent = ACCENT;
        host.ctx.theme.body_size = 15.;
        host.ctx.theme.scroll_bars = false;
        host.ctx.set_accessibility(true);
        let mut desk = Desk::new(AuthSession::from_default().await.expect("fixture session"));
        desk.v.restore = None;
        desk.news = None;
        desk.player.set_volume(0.);
        let glow = glow(&mut host.ctx);
        let out = PathBuf::from(std::env::var("LAB_OUT").unwrap_or("target/ui-lab/shots".into()));
        std::fs::create_dir_all(&out).expect("output folder");
        let mut walk = Self { host, app: Demo(desk, glow), size, out };
        walk.events(&[E::Focus(true)]);
        walk.wait().await;
        walk
    }
    /// A window with the second song of an album paused at 1:14.
    async fn playing(size: (u32, u32)) -> Self {
        let mut w = Self::new(size).await;
        w.play("water", 1, 74_000, true).await;
        w
    }
    fn desk(&mut self) -> &mut Desk {
        &mut self.app.0
    }
    fn events(&mut self, events: &[E]) {
        self.host.step(&mut self.app, 1. / 60., events);
    }
    fn frames(&mut self, n: usize) {
        for _ in 0..n {
            self.events(&[]);
        }
    }
    /// Steps until pages and covers have arrived and motion has settled.
    async fn wait(&mut self) {
        let start = Instant::now();
        loop {
            self.frames(3);
            tokio::time::sleep(Duration::from_millis(15)).await;
            let d = &self.app.0;
            let loading = d.loading.keys().any(|r| r.uri() != BAD_ENDLESS);
            if start.elapsed().as_millis() > 450 && !loading && d.art.idle() && !d.audio.audio_loading {
                break;
            }
            assert!(start.elapsed().as_secs() < 20, "still loading: {:?}", d.loading.keys());
        }
        self.host.settle(&mut self.app, 1.2);
    }
    async fn go(&mut self, r: Route) {
        self.app.0.go(r);
        self.wait().await;
    }
    /// Plays a fixture album and freezes it at `ms`, so the seek line is the same on every run.
    async fn play(&mut self, album: &str, index: usize, ms: u64, paused: bool) {
        let r = Route::item(&format!("spotify:album:{album}"));
        self.app.0.ensure(&r);
        self.wait().await;
        let page = self.app.0.pages[&r].clone();
        let (label, uri, tracks) = page.playback().expect("a playable page");
        self.app.0.start(label, uri, tracks, index);
        self.wait().await;
        self.app.0.player.seek_ms(ms);
        self.wait().await;
        assert!(self.app.0.audio.now_playing.is_some(), "playback did not start: {:?}", self.app.0.audio.error);
        if paused {
            self.app.0.player.send(PlayerCommand::SetPaused(true));
            self.wait().await;
        }
    }
    fn node(&self, label: &str) -> Option<&Node> {
        let on = Rect::from_min_size(Vec2::ZERO, vec2(self.size.0 as f32, self.size.1 as f32));
        self.host.ctx.access_nodes().iter().rev().find(|n| n.label == label && on.contains(n.rect.center()))
    }
    /// Center of the topmost widget with this accessible name. The player is drawn after the page.
    fn find(&self, label: &str) -> Option<Vec2> {
        self.node(label).map(|n| n.rect.center())
    }
    fn at(&mut self, p: Vec2) {
        self.events(&[E::PointerMoved(p)]);
    }
    fn press(&mut self, p: Vec2) {
        self.at(p);
        self.events(&[E::PointerDown]);
        self.events(&[E::PointerUp]);
    }
    fn right_press(&mut self, p: Vec2) {
        self.at(p);
        self.events(&[E::SecondaryDown]);
        self.frames(2);
    }
    fn click(&mut self, label: &str) {
        let p = self.find(label).unwrap_or_else(|| panic!("no widget named {label:?}"));
        self.press(p);
    }
    fn key(&mut self, key: Key, command: bool, shift: bool) {
        self.events(&[E::Modifiers(Modifiers { ctrl: command, command, shift, ..Default::default() }), E::Key(key)]);
        self.events(&[E::Modifiers(Modifiers::default())]);
    }
    fn tap(&mut self, key: Key) {
        self.key(key, false, false)
    }
    /// Drags the edge of the library by `dx`, bit by bit like a hand does.
    async fn pull(&mut self, dx: f32) {
        let p = self.find("Library width").expect("an edge to drag");
        self.at(p);
        self.events(&[E::PointerDown]);
        for n in 1..=12 {
            self.at(p + vec2(dx * n as f32 / 12., 0.))
        }
        self.events(&[E::PointerUp]);
        self.wait().await;
    }
    fn text(&mut self, s: &str) {
        self.events(&[E::Text(s.into())]);
    }
    fn uri(&mut self) -> String {
        self.desk().route.uri().to_owned()
    }
    fn save(&self, name: &str) {
        let image = image::RgbaImage::from_raw(self.size.0, self.size.1, self.host.pixels()).expect("a full frame");
        image.save(self.out.join(format!("{name}.png"))).expect("a writable folder");
    }
    /// Named rows that start left of `x` and react to the pointer at both their top and bottom
    /// edge, so a row that is cut off, or lies under the player, does not count.
    fn seen(&mut self, labels: &HashSet<String>, x: f32) -> usize {
        let nodes = self.host.ctx.access_nodes();
        let rows: HashMap<i32, Rect> = nodes
            .iter()
            .filter(|n| labels.contains(&n.label) && n.rect.left() < x && n.rect.height() > 30.)
            .map(|n| (n.rect.top() as i32, n.rect))
            .collect();
        let player = self.app.0.v.floating[0];
        rows.into_values()
            .filter(|r| !r.intersects(&player))
            .filter(|r| {
                [r.top() + 3., r.bottom() - 3.].into_iter().all(|y| {
                    self.at(vec2(r.left() + 20., y));
                    self.frames(2);
                    self.host.ctx.cursor == rust_glass::context::Cursor::Pointer
                })
            })
            .count()
    }
}

#[tokio::test(flavor = "multi_thread")]
#[ignore = "needs RUSTIFY_FIXTURE and a GPU"]
async fn every_page() {
    let mut w = Walk::new(NORMAL).await;
    w.save("00-idle");
    w.play("water", 1, 74_000, true).await;
    for (name, route) in [
        ("01-home", Route::home()),
        ("02-playlist", list("m_road")),
        ("03-album", Route::item("spotify:album:water")),
        ("04-artist", Route::item("spotify:artist:juno")),
        ("05-library", Route::library()),
        ("06-search", Route::Search("ода".into())),
        ("07-no-results", Route::Search("zzzz".into())),
        ("08-error", Route::item(BAD_OFFLINE)),
        ("09-loading", Route::item(BAD_ENDLESS)),
        ("10-empty", Route::item(BAD_EMPTY)),
        ("11-broken", Route::item(BAD_FIELDS)),
        ("12-show", Route::item("spotify:show:pod_city")),
        ("13-episode", Route::item("spotify:episode:pod_city0")),
        ("14-song", Route::item("spotify:track:arcade1")),
        ("15-browse", Route::Search(String::new())),
        ("16-recents", Route::Recents(0)),
        ("17-folder", Route::Library("spotify:user:mira:folder:trips".into())),
        ("18-listener", Route::User("spotify:user:loop".into())),
        ("19-files", Route::Files),
        ("20-settings", Route::Settings),
        ("21-no-category", Route::Home("audiobooks".into())),
    ] {
        w.go(route).await;
        w.save(name);
        let mut ids = HashSet::new();
        let twice = w.host.ctx.access_nodes().iter().find(|n| !ids.insert(n.id)).map(|n| n.label.clone());
        assert!(twice.is_none(), "{name}: two widgets share the state of {twice:?}");
    }
    w.go(Route::home()).await;
    for (name, pane) in [("22-queue", Pane::Queue), ("23-lyrics", Pane::Lyrics), ("24-details", Pane::Details), ("25-devices", Pane::Connect), ("26-output", Pane::AudioOutput)] {
        w.desk().v.pane = pane;
        w.wait().await;
        w.save(name);
    }
    w.desk().v.pane = Pane::None;
    w.play("harbor", 1, 74_000, true).await;
    w.save("27-light-cover");
    // Everything that can be pressed has a name for a screen reader.
    let nameless: Vec<_> = w.host.ctx.access_nodes().iter().filter(|n| n.role.clickable() && n.label.is_empty()).map(|n| n.rect).collect();
    assert!(nameless.is_empty(), "controls without a name at {nameless:?}");
}
#[tokio::test(flavor = "multi_thread")]
#[ignore = "needs RUSTIFY_FIXTURE and a GPU"]
async fn every_size() {
    let titles: HashSet<String> = fixture::all_tracks().into_iter().map(|t| t.title).collect();
    for (size, tag, rows) in [(SMALL, "small", 5), ((1000, 640), "medium", 6), (NORMAL, "normal", 11), (WIDE, "wide", 15), ((2560, 1400), "huge", 22)] {
        let mut w = Walk::playing(size).await;
        w.save(&format!("30-{tag}-home"));
        w.go(list("m_road")).await;
        let seen = w.seen(&titles, f32::MAX);
        assert!(seen >= rows, "{tag}: {seen} tracks are in view, {rows} have to be");
        w.at(Vec2::ZERO);
        w.save(&format!("31-{tag}-playlist"));
        w.desk().v.pane = Pane::Queue;
        w.wait().await;
        w.save(&format!("32-{tag}-queue"));
        // Somebody else's playlist has the most buttons in its head.
        w.go(list("m_rain")).await;
        let more = w.node("More options").expect("the menu of the page").rect;
        assert!(more.right() <= size.0 as f32 - w.desk().look.side - w.desk().look.gap, "{tag}: the menu of the page is under the queue");
        w.save(&format!("39-{tag}-someones-playlist"));
        w.desk().v.pane = Pane::None;
        w.go(Route::item("spotify:artist:juno")).await;
        w.save(&format!("33-{tag}-artist"));
        w.go(Route::Search("vera".into())).await;
        w.save(&format!("34-{tag}-search"));
        w.go(Route::Settings).await;
        w.save(&format!("35-{tag}-settings"));
        w.desk().expand_player();
        w.wait().await;
        w.save(&format!("36-{tag}-stage"));
        w.tap(Key::Char('l'));
        w.wait().await;
        w.save(&format!("37-{tag}-stage-lyrics"));
        w.tap(Key::F11);
        w.wait().await;
        w.save(&format!("38-{tag}-full-screen"));
        w.tap(Key::Escape);
        w.tap(Key::Escape);
        w.wait().await;
        assert!(!w.desk().v.expanded && !w.desk().v.fullscreen);
    }
}
#[tokio::test(flavor = "multi_thread")]
#[ignore = "needs RUSTIFY_FIXTURE and a GPU"]
async fn search_answers_twice() {
    let mut w = Walk::playing(NORMAL).await;
    w.go(list("m_rain")).await;
    w.desk().extra.local_recent = vec![recent_item_from_track(&fixture::all_tracks()[0])];
    w.click("Search");
    w.wait().await;
    assert!(w.desk().v.search_history_open);
    w.save("40-recent-searches");
    // Typing filters the library at once and searches Spotify a moment later.
    w.text("ve");
    w.frames(4);
    assert!(!w.desk().v.search_history_open, "a query replaces the recent searches");
    assert!(w.desk().found(false).is_some_and(|f| f.len() < 10), "the library filters before the search runs");
    assert_eq!(w.uri(), "spotify:playlist:m_rain");
    w.text("ra");
    w.wait().await;
    assert_eq!(w.desk().route, Route::Search("vera".into()));
    w.save("41-typed");
    // Two matches in a row, without typing again.
    for name in ["Long Way Down to Water", "Vera Lund"] {
        let p = w.host.ctx.access_nodes().iter().find(|n| n.label == name && n.rect.left() < 320.).expect("a match in the library").rect.center();
        w.press(p);
        w.wait().await;
    }
    assert_eq!(w.uri(), "spotify:artist:vera");
    assert_eq!(w.desk().v.query, "vera");
    w.tap(Key::Escape);
    w.wait().await;
    assert_eq!(w.desk().v.query, "");
    assert_eq!(w.uri(), "spotify:artist:vera", "Esc clears the filter and leaves the page alone");
    // Ctrl+K keeps the page until something is typed, and Esc on the results returns to it.
    w.key(Key::Char('k'), true, false);
    w.wait().await;
    assert_eq!(w.uri(), "spotify:artist:vera");
    w.text("ода");
    w.wait().await;
    w.click("Songs");
    w.wait().await;
    w.save("42-only-songs");
    assert!(w.find("Artists").is_some_and(|p| p.x > 320.), "found kinds stay in reach");
    w.click("All");
    w.key(Key::Char('k'), true, false);
    w.tap(Key::Escape);
    w.wait().await;
    assert_eq!(w.uri(), "spotify:artist:vera");
    // A pasted link opens at once.
    w.click("Search");
    w.text("https://open.spotify.com/album/oda?si=x");
    w.wait().await;
    assert_eq!(w.uri(), "spotify:album:oda");
    assert!(w.desk().v.query.is_empty() && !w.desk().v.searching);
    // The rail has no field, so the shortcut leads to the page that has one.
    let mut w = Walk::playing(SMALL).await;
    w.key(Key::Char('k'), true, false);
    w.text("ода");
    w.wait().await;
    assert_eq!(w.desk().route, Route::Search("ода".into()), "the field keeps the focus while results change");
    w.save("43-small-search");
    // Esc returns to the page, and then closes other things again: the field is gone with its focus.
    w.tap(Key::Escape);
    w.wait().await;
    assert!(!matches!(w.desk().route, Route::Search(_)) && !w.desk().v.searching);
    w.tap(Key::Char('q'));
    w.wait().await;
    w.tap(Key::Escape);
    assert!(w.desk().v.pane == Pane::None, "Esc closes the queue after a search");
    // The shortcut leaves the big player, which hides the field.
    w.go(Route::Search("vera".into())).await;
    w.desk().expand_player();
    w.wait().await;
    w.key(Key::Char('k'), true, false);
    w.wait().await;
    assert!(!w.desk().v.expanded && w.desk().v.searching);
}
#[tokio::test(flavor = "multi_thread")]
#[ignore = "needs RUSTIFY_FIXTURE and a GPU"]
async fn pointer_and_menus() {
    let mut w = Walk::playing(NORMAL).await;
    w.at(vec2(500., 164.));
    w.wait().await;
    w.save("50-hover-entry");
    w.at(vec2(600., 340.));
    w.wait().await;
    w.save("51-hover-tile");
    w.go(list("m_rain")).await;
    w.at(vec2(600., 382.));
    w.wait().await;
    w.save("52-hover-row");
    // A row under the player does not react to a pointer that is over the player.
    let bar = w.desk().v.floating[0];
    w.at(vec2(bar.left() + 300., bar.top() + 6.));
    w.wait().await;
    w.save("53-pointer-over-player");
    // The menu closes on Esc and keeps the panel open behind it.
    w.desk().v.pane = Pane::Details;
    w.wait().await;
    w.click("More controls");
    w.wait().await;
    w.save("54-player-menu");
    w.tap(Key::Escape);
    w.wait().await;
    assert!(w.desk().v.pane == Pane::Details && w.find("Full screen").is_none());
    w.click("More controls");
    w.wait().await;
    w.click("Devices");
    w.wait().await;
    assert!(w.desk().v.pane == Pane::Connect);
    w.tap(Key::Escape);
    w.wait().await;
    assert!(w.desk().v.pane == Pane::None);
    // Three thousand rows.
    w.go(Route::item(BAD_HUGE)).await;
    w.at(vec2(800., 500.));
    w.events(&[E::Scroll(vec2(0., -90_000.))]);
    w.wait().await;
    w.save("55-three-thousand");
    // With a menu open, a press on the player reaches the player and not the row behind it.
    let bar = w.desk().v.floating[0];
    w.right_press(vec2(800., 300.));
    assert!(matches!(w.desk().v.menu, Some(menus::Menu::Song(..))));
    w.wait().await;
    w.right_press(vec2(bar.right() - 250., bar.center().y));
    w.wait().await;
    assert!(w.desk().v.menu.is_none(), "the menu of a hidden row opened");
    // A playlist in a folder has the menu it has in the column, not the short one of a card.
    w.go(Route::Library("spotify:user:mira:folder:trips".into())).await;
    let tile = w.host.ctx.access_nodes().iter().find(|n| n.rect.left() > 320. && n.rect.height() > 150.).expect("a playlist in the folder").rect.center();
    w.right_press(tile);
    w.wait().await;
    assert!(matches!(w.desk().v.menu, Some(menus::Menu::Library(_))));
    w.save("58-folder-menu");
    w.tap(Key::Escape);
    w.wait().await;
    // The big player: a press on the cover plays or pauses, and the song has its menu there.
    w.click("Expand player");
    w.wait().await;
    let art = w.host.ctx.access_nodes().iter().filter(|n| n.label == "Play" || n.label == "Pause").max_by(|a, b| a.rect.height().total_cmp(&b.rect.height())).expect("the cover").rect.center();
    let playing = w.desk().audio.is_playing();
    w.press(art);
    w.wait().await;
    assert_ne!(w.desk().audio.is_playing(), playing);
    w.press(art);
    w.wait().await;
    w.right_press(art);
    w.wait().await;
    assert!(matches!(w.desk().v.menu, Some(menus::Menu::Song(..))));
    w.save("59-song-menu");
    w.tap(Key::Escape);
    w.wait().await;
    w.click("More controls");
    w.wait().await;
    w.click("Song options");
    w.wait().await;
    assert!(matches!(w.desk().v.menu, Some(menus::Menu::Song(..))), "the same menu without a mouse");
    w.tap(Key::Escape);
    w.wait().await;
    w.tap(Key::Escape);
    w.wait().await;
    w.go(Route::item(BAD_HUGE)).await;
    // The library folds to covers and back, and remembers it.
    w.click("Show covers only");
    w.wait().await;
    assert!(w.desk().extra.compact && w.desk().v.rail);
    w.save("56-rail");
    w.go(Route::library()).await;
    w.save("56-rail-library");
    w.click("Show names");
    w.wait().await;
    assert!(!w.desk().extra.compact && !w.desk().v.rail);
    // The DJ button is at the top, so its panel opens downwards and stays on screen.
    for i in 0..4 {
        let p = w.desk().dj.anchor.center();
        w.press(p);
        w.frames(3);
        assert_eq!(w.desk().dj.open, i % 2 == 0, "rapid DJ press {i}");
    }
    w.desk().open_dj();
    w.wait().await;
    let b = w.desk().dj.bounds;
    assert!(b.top() >= 0. && b.bottom() <= 844. && b.left() >= 0., "{b:?}");
    w.save("57-dj");
}
#[tokio::test(flavor = "multi_thread")]
#[ignore = "needs RUSTIFY_FIXTURE and a GPU"]
async fn the_library_resizes() {
    let mut w = Walk::playing(NORMAL).await;
    w.go(list("m_rain")).await;
    let usual = w.desk().look.side;
    w.at(w.find("Library width").expect("an edge to drag"));
    w.wait().await;
    assert!(w.host.ctx.cursor == rust_glass::context::Cursor::ResizeHorizontal);
    w.save("64-library-edge");
    w.pull(60.).await;
    assert_eq!(w.desk().extra.library_width, usual + 60., "it follows the pointer");
    w.pull(110.).await;
    assert_eq!(w.desk().extra.library_width, 420., "and stops where names have enough room");
    w.save("65-library-widest");
    w.pull(900.).await;
    assert!(w.desk().extra.library_grid, "further out it opens to a grid");
    assert_eq!(w.desk().v.floating[0].width(), 420., "and stops long before the right side");
    w.save("67-library-grid-widest");
    w.pull(-1000.).await;
    assert!(w.desk().extra.compact && w.desk().v.rail, "far to the left it folds to covers");
    w.pull(60.).await;
    assert!(w.desk().extra.compact, "a nudge is not enough to open it");
    w.pull(160.).await;
    assert!(!w.desk().extra.compact && w.desk().extra.library_width == 280.);
    // The same without a mouse.
    let edge = w.node("Library width").expect("an edge").id;
    w.host.ctx.set_focus(Some(edge));
    for (key, compact, width) in [(Key::Right, false, 300.), (Key::Left, false, 280.), (Key::Left, true, 280.), (Key::Right, false, 280.)] {
        w.tap(key);
        w.frames(2);
        assert_eq!((w.desk().extra.compact, w.desk().extra.library_width), (compact, width), "{key:?}");
    }
    // With a side panel in the narrowest window that has names, the page still keeps its share.
    let mut w = Walk::playing((1100, 700)).await;
    w.desk().v.pane = Pane::Queue;
    w.desk().extra.library_width = 420.;
    w.wait().await;
    w.pull(200.).await;
    assert!(w.desk().v.floating[0].width() >= 420., "{:?}", w.desk().v.floating[0]);
    w.save("66-library-and-queue");
    // Where only a rail fits, there is nothing to drag.
    let w = Walk::playing(SMALL).await;
    assert!(w.find("Library width").is_none());
}
#[tokio::test(flavor = "multi_thread")]
#[ignore = "needs RUSTIFY_FIXTURE and a GPU"]
async fn the_library_opens_to_a_grid() {
    let mut w = Walk::playing(NORMAL).await;
    w.go(list("m_rain")).await;
    w.click("Open as a grid");
    w.wait().await;
    assert_eq!(w.uri(), "spotify:playlist:m_rain", "the page stays next to it");
    w.at(Vec2::ZERO);
    w.save("68-library-grid");
    // A filter stays while its matches are opened one after the other.
    w.click("Search");
    w.text("vera");
    w.wait().await;
    let tile = |w: &Walk, name: &str| w.host.ctx.access_nodes().iter().find(|n| n.label == name && n.rect.left() < 600. && n.rect.height() > 150.).unwrap_or_else(|| panic!("no cover of {name:?}")).rect.center();
    let p = tile(&w, "Long Way Down to Water");
    w.press(p);
    w.frames(4);
    w.save("69-grid-opens-page");
    w.wait().await;
    assert_eq!(w.uri(), "spotify:album:water");
    let p = tile(&w, "Vera Lund");
    w.press(p);
    w.wait().await;
    assert_eq!((w.uri().as_str(), w.desk().v.query.as_str()), ("spotify:artist:vera", "vera"));
    w.save("69-grid-filtered");
    w.click("Search");
    w.tap(Key::Escape);
    w.wait().await;
    // A side panel takes the room for the grid, and gives it back.
    w.tap(Key::Char('q'));
    w.wait().await;
    assert!(w.find("Open as a grid").is_some());
    w.save("69-grid-and-queue");
    w.tap(Key::Char('q'));
    w.wait().await;
    // From the grid to covers and back.
    w.click("Show covers only");
    w.wait().await;
    w.click("Show names");
    w.wait().await;
    assert!(w.desk().extra.library_grid);
    w.click("Show names");
    w.wait().await;
    assert!(!w.desk().extra.library_grid && w.find("Open as a grid").is_some());
    // The page with the same grid makes way for it.
    w.go(Route::library()).await;
    w.click("Open as a grid");
    w.wait().await;
    assert_eq!(w.uri(), "spotify:artist:vera");
    // Without room next to the page the grid is the page.
    let mut w = Walk::playing((1000, 700)).await;
    w.click("Open as a grid");
    w.wait().await;
    assert_eq!(w.desk().route, Route::library());
}
#[tokio::test(flavor = "multi_thread")]
#[ignore = "needs RUSTIFY_FIXTURE and a GPU"]
async fn zoom_by_keys() {
    let mut w = Walk::playing(NORMAL).await;
    w.go(list("m_rain")).await;
    for (key, scale) in [('+', 1.1), ('=', 1.25), ('+', 1.5)] {
        w.key(Key::Char(key), true, key == '+');
        w.frames(2);
        assert_eq!(w.host.ctx.pixels_per_point, scale);
    }
    w.wait().await;
    w.save("76-zoom-in");
    // Another step would leave less than the smallest window.
    w.key(Key::Char('+'), true, true);
    w.frames(2);
    assert_eq!(w.host.ctx.pixels_per_point, 1.5);
    assert!(w.host.ctx.screen.width() >= MIN_SIZE.0 && w.host.ctx.screen.height() >= MIN_SIZE.1);
    // It works while something is typed, and types nothing.
    w.key(Key::Char('0'), true, false);
    w.wait().await;
    assert_eq!(w.host.ctx.pixels_per_point, 1.);
    w.click("Search");
    for _ in 0..7 {
        w.key(Key::Char('-'), true, false);
    }
    w.frames(2);
    assert_eq!((w.host.ctx.pixels_per_point, w.desk().v.query.as_str()), (0.5, ""), "and stops at half the size");
    w.tap(Key::Escape);
    w.wait().await;
    w.save("77-zoom-out");
}
#[tokio::test(flavor = "multi_thread")]
#[ignore = "needs RUSTIFY_FIXTURE and a GPU"]
async fn keyboard_alone() {
    let mut w = Walk::playing(NORMAL).await;
    // Back and Forward are off, so: avatar, search, three places, three buttons, six kinds, list.
    for _ in 0..15 {
        w.tap(Key::Tab);
    }
    for _ in 0..16 {
        w.tap(Key::Down);
        w.frames(2);
    }
    w.wait().await;
    w.save("60-list-by-key");
    w.tap(Key::Enter);
    w.wait().await;
    assert!(w.uri().starts_with("spotify:"), "Enter opens the entry");
    for _ in 0..6 {
        w.tap(Key::Tab);
    }
    w.wait().await;
    w.save("61-tab-in-page");
}
#[tokio::test(flavor = "multi_thread")]
#[ignore = "needs RUSTIFY_FIXTURE and a GPU"]
async fn a_song_in_the_history_pauses() {
    let mut w = Walk::new(NORMAL).await;
    w.play("water", 1, 74_000, false).await;
    w.go(Route::Recents(0)).await;
    w.save("62-recents-playing");
    // The song is there three times. The pointer wakes only the one below it.
    let song = |w: &Walk, n: usize| w.host.ctx.access_nodes().iter().filter(|n| n.label == "Long Way Down to Water" && n.rect.left() > 320. && n.rect.height() > 50.).nth(n).expect("the song and its album").rect;
    let last = song(&w, 0);
    w.at(vec2(last.right() - 28., last.center().y));
    w.wait().await;
    w.save("63-recents-hover");
    let list = w.desk().audio.context_uri.clone();
    w.press(vec2(last.right() - 28., last.center().y));
    w.wait().await;
    let audio = w.desk().audio.clone();
    assert!(audio.paused && audio.context_uri == list, "the button says Pause");
    w.press(vec2(last.right() - 28., last.center().y));
    w.wait().await;
    assert!(w.desk().audio.is_playing() && w.desk().audio.context_uri == list && w.desk().audio.position_ms > 70_000);
}
/// Fast and out-of-order input. Nothing here waits for motion or loading to finish.
#[tokio::test(flavor = "multi_thread")]
#[ignore = "needs RUSTIFY_FIXTURE and a GPU"]
async fn impatient() {
    let mut w = Walk::new(NORMAL).await;
    w.play("water", 0, 1_000, false).await;
    for n in 0..6 {
        w.click("Next");
        if n == 3 {
            w.frames(5);
            w.save("70-cover-turns");
        }
    }
    w.wait().await;
    assert_eq!(w.desk().audio.now_playing.as_ref().map(|t| t.uri.as_str()), Some("spotify:track:water6"), "six presses, six songs");
    // Panels, faster than they open.
    for key in ['q', 'l', 'q', 'q', 'l', 'l', 'q'] {
        w.tap(Key::Char(key));
    }
    assert!(w.desk().v.pane == Pane::Queue, "the last key wins");
    w.wait().await;
    w.tap(Key::Escape);
    assert!(w.desk().v.pane == Pane::None);
    // Pages, before the previous one has loaded.
    for r in ["spotify:album:oda", "spotify:artist:teo", "spotify:playlist:m_gym"] {
        w.desk().go(Route::item(r));
        w.frames(1);
    }
    w.desk().history_back();
    w.frames(1);
    w.desk().history_back();
    w.desk().history_forward();
    w.wait().await;
    assert_eq!(w.uri(), "spotify:artist:teo");
    // The cover flies from the card to the head, there and back, also when interrupted.
    w.go(Route::home()).await;
    w.click("Daily Mix 3");
    w.frames(6);
    w.save("71-cover-flies");
    w.desk().history_back();
    w.frames(4);
    w.save("72-cover-returns");
    w.desk().history_forward();
    w.wait().await;
    w.save("73-cover-landed");
    assert!(w.desk().v.cover_morph.is_none(), "the flight ends");
    // An artist is square in the top grid and a circle on the page.
    w.go(Route::home()).await;
    let tile = w.host.ctx.access_nodes().iter().find(|n| n.label == "Juno Vale" && n.rect.left() > 320.).expect("an artist in the grid").rect.center();
    w.press(tile);
    w.frames(5);
    w.save("75-artist-flies");
    w.wait().await;
    // A query typed letter by letter, replaced and submitted before any answer.
    w.key(Key::Char('k'), true, false);
    for s in ["н", "о", "ч", "ь"] {
        w.text(s);
    }
    w.key(Key::Char('a'), true, false);
    w.text("glass");
    w.tap(Key::Enter);
    w.wait().await;
    assert_eq!(w.desk().route, Route::Search("glass".into()));
    // The big player in and out.
    for _ in 0..3 {
        w.tap(Key::F11);
        w.frames(4);
    }
    for _ in 0..3 {
        w.tap(Key::Escape);
    }
    w.wait().await;
    assert!(!w.desk().v.expanded);
    w.save("74-after-all");
}
#[tokio::test(flavor = "multi_thread")]
#[ignore = "needs RUSTIFY_FIXTURE and a GPU"]
async fn tuner_changes_the_layout_while_it_runs() {
    let mut w = Walk::playing(NORMAL).await;
    assert!(w.find("Glass blur").is_none(), "closed until asked for");
    w.key(Key::Char('t'), true, true);
    w.wait().await;
    w.save("80-tuner");
    let row = w.find("Row height").expect("a named slider");
    w.at(row);
    w.events(&[E::PointerDown]);
    w.at(row + vec2(60., 0.));
    w.events(&[E::PointerUp]);
    w.wait().await;
    assert!(w.desk().look.row > Look::default().row);
    w.click("Reset");
    w.frames(2);
    assert_eq!(w.desk().look, Look::default());
    // The far ends of the sliders still give a usable window.
    w.key(Key::Char('t'), true, true);
    w.desk().look = Look { side: 240., gap: 28., row: 64., card: 260., radius: 40., ..Default::default() };
    w.go(list("m_rain")).await;
    w.save("81-loose");
    w.desk().look = Look { side: 420., gap: 4., row: 38., card: 120., radius: 8., ..Default::default() };
    w.go(Route::home()).await;
    w.save("82-tight");
}
