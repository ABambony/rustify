//! The library: the column that is always there, its cover grid, track tables, local files and settings.
use super::*;
use menus::Menu;
use rust_glass::widgets::scroll::{scroll_offset, scroll_to, set_scroll_offset};
use std::rc::Rc;

/// Library filters. At most four choices; none selected means everything.
pub const KINDS: [&str; 6] = ["Playlists", "Albums", "Artists", "Podcasts", "Audiobooks", "Folders"];
/// Height of an entry in the column, and of a cover in the rail.
const ITEM: f32 = 44.;
const RAIL_ITEM: f32 = 52.;
const SHORTCUTS: [(&str, &str); 11] = [
    ("Space", "Play or pause"),
    ("Ctrl ← →", "Previous or next"),
    ("Ctrl ↑ ↓", "Volume"),
    ("M", "Mute"),
    ("Ctrl K", "Search"),
    ("L", "Lyrics"),
    ("Q", "Queue"),
    ("F11", "Full screen"),
    ("Esc", "Close"),
    ("Ctrl + −", "Zoom"),
    ("Ctrl 0", "Usual size"),
];

/// The filtered library, kept until the library, the kind or the query changes.
pub struct Found {
    page: Arc<Page>,
    kind: Option<usize>,
    q: String,
    items: Rc<Vec<LibraryItem>>,
}
/// A track table.
pub struct Rows<'a> {
    pub name: &'a str,
    pub uri: &'a str,
    pub tracks: &'a [Track],
    /// Set for the listener's own playlist: its rows can be moved and removed from the menu.
    pub own: Option<&'a PlaylistPage>,
    pub limit: usize,
    /// Album pages leave covers out, they would all be the same.
    pub art: bool,
}
pub fn item_route(i: &LibraryItem) -> Option<Route> {
    match i.kind {
        LibraryKind::YourEpisodes => Some(Route::item(&format!("spotify:playlist:{YOUR_EPISODES_PLAYLIST_ID}"))),
        LibraryKind::Folder => Some(Route::Library(i.uri.clone())),
        _ => Route::link(&i.uri),
    }
}
/// "Album, Vera Lund": the kind first, then whatever is known.
pub fn item_line(i: &LibraryItem) -> String {
    use LibraryKind::*;
    let kind = match i.kind {
        Playlist => "Playlist",
        Album => "Album",
        Artist => "Artist",
        Show | YourEpisodes | Episode => "Podcast",
        Audiobook => "Audiobook",
        Folder => "Folder",
        LikedSongs | Other => "",
    };
    let count = i.count.filter(|_| i.kind == LikedSongs && i.subtitle.is_empty()).map(|n| format!("{n} songs"));
    let more = count.as_deref().unwrap_or(&i.subtitle);
    // Spotify repeats the kind for artists.
    let more = if more == kind || !readable(more) { "" } else { more };
    [kind, more].into_iter().filter(|s| !s.is_empty()).collect::<Vec<_>>().join(", ")
}
/// Owners who never chose a name come as a generated id, which tells a reader nothing.
pub fn readable(name: &str) -> bool {
    let generated = |b: u8| b.is_ascii_lowercase() || b.is_ascii_digit();
    !(name.len() >= 20 && name.bytes().all(generated) && name.bytes().any(|b| b.is_ascii_digit()))
}
fn item_icon(i: &LibraryItem) -> Icon {
    match i.kind {
        LibraryKind::LikedSongs => Icon::Heart,
        LibraryKind::Folder => Icon::Folder,
        LibraryKind::Artist => Icon::User,
        LibraryKind::Show | LibraryKind::YourEpisodes | LibraryKind::Episode => Icon::Mic,
        _ => Icon::Music,
    }
}
fn item_card(i: &LibraryItem) -> Card {
    let round = i.kind == LibraryKind::Artist;
    let uri = item_route(i).map_or_else(|| i.uri.clone(), |r| r.uri().to_owned());
    Card { uri, kind: if round { EntityKind::Artist } else { EntityKind::Other }, title: i.name.clone(), subtitle: item_line(i), art: i.art.clone(), color: i.color, round, track: None }
}
/// Whether an entry belongs under `kind`, an index into [`KINDS`]. Folders hold playlists, so
/// they are under both.
fn fits(i: &LibraryItem, kind: usize) -> bool {
    use LibraryKind::*;
    match kind {
        0 => matches!(i.kind, Playlist | LikedSongs | Folder),
        1 => i.kind == Album,
        2 => i.kind == Artist,
        3 => matches!(i.kind, Show | YourEpisodes | Episode),
        4 => i.kind == Audiobook,
        _ => i.kind == Folder,
    }
}
/// Entries of one kind that match `q`, pinned ones first.
fn filter(all: &[LibraryItem], kind: Option<usize>, q: &str) -> Vec<LibraryItem> {
    let q = q.trim().to_lowercase();
    let mut out: Vec<_> = all
        .iter()
        .filter(|i| {
            kind.is_none_or(|k| fits(i, k)) && (q.is_empty() || i.name.to_lowercase().contains(&q) || i.subtitle.to_lowercase().contains(&q))
        })
        .cloned()
        .collect();
    out.sort_by_key(|i| !i.pinned);
    out
}

impl Desk {
    /// What the column and the grid show, or the `whole` library for the rail.
    pub fn found(&mut self, whole: bool) -> Option<Rc<Vec<LibraryItem>>> {
        let page = self.pages.get(&Route::library())?.clone();
        let (kind, q) = if whole { (None, "") } else { (self.v.kind, self.v.query.as_str()) };
        if let Some(f) = self.v.found[whole as usize].as_ref().filter(|f| Arc::ptr_eq(&f.page, &page) && f.kind == kind && f.q == q) {
            return Some(f.items.clone());
        }
        let items = Rc::new(filter(self.library(), kind, q));
        self.v.found[whole as usize] = Some(Found { page, kind, q: q.to_owned(), items: items.clone() });
        Some(items)
    }
    fn places(&self) -> [(Icon, &'static str, Route, bool); 3] {
        [
            (Icon::Home, "Home", Route::home(), matches!(self.route, Route::Home(_))),
            (Icon::Clock, "Recents", Route::Recents(0), matches!(self.route, Route::Recents(_))),
            (Icon::Folder, "Local files", Route::Files, self.route == Route::Files),
        ]
    }
    fn visit(&mut self, route: Route) {
        let index = sidebar_index(&route).unwrap_or_default();
        self.navigate_side(route, index)
    }
    fn fold_library(&mut self, compact: bool) {
        self.extra.compact = compact;
        self.save()
    }
    /// The library column: search, places, and everything saved, by name or as a grid of covers.
    pub fn shelf(&mut self, ui: &mut Ui, grid: bool) {
        let a = ui.available();
        let w = a.width() - 32.;
        self.history_buttons(ui, sub(a, 8., 12., 68., 36.));
        self.dj_button(sub(a, a.width() - 90., 13., 34., 34.));
        self.me(ui, sub(a, a.width() - 46., 15., 30., 30.));
        ui.in_rect("find", sub(a, 16., 60., w, 36.), |ui| self.search_box(ui, w, if w < 250. { "Search" } else { "Search library and Spotify" }));
        let b = sub(a, 16., 108., w, 48.);
        let cell = (w - 8.) / 3.;
        for (n, (i, label, route, on)) in self.places().into_iter().enumerate() {
            let c = sub(b, n as f32 * (cell + 4.), 0., cell, 48.);
            let (r, h) = hit(ui, label, c, label);
            let t = ui.ctx.animate_bool(r.id.with("on"), on, Tuning::SNAP);
            let color = MUTED.lerp(WHITE, h.max(t));
            ui.painter().fill(c, 14., Color::white(0.13 * t + 0.07 * h * (1. - t)));
            ui.painter().icon(vec2(c.center().x, c.top() + 17.), 18., i, color);
            center(ui, sub(c, 0., 27., cell, 16.), label, 12., Weight::Medium, color);
            if r.clicked() {
                self.visit(route)
            }
        }
        let b = sub(a, 16., 172., w, 28.);
        text(ui, sub(b, 0., 0., 72., 28.), "Library", 17., Weight::Bold, WHITE);
        let name = ui.ctx.measure("Library", 17., Weight::Bold).x;
        if icon(ui, "fold", sub(b, name + 4., 0., 28., 28.), Icon::ChevronLeft, "Show covers only", false) {
            self.fold_library(true)
        }
        let page = self.route == Route::library();
        if icon(ui, "grid", sub(b, w - 64., 0., 28., 28.), Icon::Grid, if grid { "Show names" } else { "Open as a grid" }, grid || page) {
            if !self.v.grid_fits {
                // The grid takes the place of the page then.
                self.visit(Route::library())
            } else {
                self.extra.library_grid = !grid;
                self.save();
                // One grid is enough.
                if page && !grid {
                    self.history_back()
                }
            }
        }
        if icon(ui, "create", sub(b, w - 28., 0., 28., 28.), Icon::Plus, "Create playlist or folder", false) {
            self.popup(ui.ctx, Menu::Create)
        }
        let kinds = self.kinds(ui, sub(a, 16., 208., w, 28.));
        self.items(ui, Rect { min: vec2(a.left(), a.top() + 216. + kinds), max: a.max }, false, grid)
    }
    /// Filters for the kinds the library has, in as many lines as they need. Returns their height.
    fn kinds(&mut self, ui: &mut Ui, a: Rect) -> f32 {
        let size = 12.5;
        // The chosen one stays even when nothing is left of its kind, so it can be turned off.
        let all = self.library();
        let shown: Vec<usize> = (0..KINDS.len()).filter(|k| self.v.kind == Some(*k) || all.iter().any(|i| fits(i, *k))).collect();
        let words: Vec<f32> = shown.iter().map(|k| ui.ctx.measure(KINDS[*k], size, Weight::Semibold).x).collect();
        let spare = (a.width() + 4. - words.iter().map(|w| w + 4.).sum::<f32>()) / words.len().max(1) as f32;
        let pad = if spare < 14. { 22. } else { spare.min(28.) };
        let widths: Vec<f32> = words.iter().map(|w| w + pad).collect();
        let at = flow(&widths, 4., a.width());
        for (n, i) in shown.into_iter().enumerate() {
            let on = self.v.kind == Some(i);
            if chip(ui, ("kind", i), sub(a, at[n].0, at[n].1 as f32 * 32., widths[n], 28.), KINDS[i], size, on) {
                self.v.kind = (!on).then_some(i)
            }
        }
        28. + 32. * at.last().map_or(0, |p| p.1) as f32
    }
    fn items(&mut self, ui: &mut Ui, a: Rect, rail: bool, grid: bool) {
        let route = Route::library();
        let line = sub(a, 16., 4., a.width() - 32., 36.);
        let Some(items) = self.found(rail) else {
            if self.errors.contains_key(&route) {
                if !rail {
                    text(ui, line, "Couldn’t load your library", 13., Weight::Regular, MUTED);
                }
                if icon(ui, "again", sub(a, a.width() * 0.5 - 18., 40., 36., 36.), Icon::Repeat, "Try again", false) {
                    self.reload(route)
                }
            } else {
                ui.in_rect("wait", a.shrink2(vec2(16., 4.)), |ui| skeleton(ui, 0., ITEM));
            }
            return;
        };
        if items.is_empty() {
            let q = self.v.query.trim();
            let what = self.v.kind.map_or("Nothing".into(), |k| format!("No {}", KINDS[k].to_lowercase()));
            let s = if q.is_empty() { format!("{what} in your library yet") } else { format!("{what} in your library for “{q}”") };
            text(ui, line, &s, 13., Weight::Regular, MUTED);
            return;
        }
        let h = if rail { RAIL_ITEM } else { ITEM };
        self.v.shelf_row = self.v.shelf_row.min(items.len() - 1);
        let mut moved = None;
        ui.in_rect("list", a, |ui| {
            ui.spacing = 0.;
            let key = ui.make_id("filter");
            let now = if rail { Id::new("all") } else { Id::new((self.v.kind, &self.v.query)) };
            if ui.ctx.try_get::<Id>(key) != Some(now) {
                ui.ctx.set(key, now);
                set_scroll_offset(ui, if grid { "covers" } else { "items" }, Vec2::ZERO);
            }
            if grid {
                // The filter stays, so several matches can be opened in a row.
                let q = self.v.query.clone();
                ScrollArea::new().id("covers").content_width(a.width() - 32.).fade(8., 24.).insets(6., 16.).show(ui, |ui| self.covers(ui, &items));
                self.v.query = q;
                return;
            }
            ScrollArea::new().id("items").fade(8., 24.).insets(0., 12.).show_rows(ui, h, items.len(), |ui, range| {
                for n in range {
                    let b = row(ui, h);
                    if let Some(step) = self.item(ui, b, &items[n], n, rail) {
                        let next = n.saturating_add_signed(step).min(items.len() - 1);
                        self.v.shelf_row = next;
                        ui.ctx.set_focus(Some(ui.make_id(("item", &items[next].uri))));
                        moved = Some(next as f32 * h)
                    }
                }
            });
            if let Some(y) = moved {
                let at = scroll_offset(ui, "items").y;
                scroll_to(ui, "items", vec2(0., at.clamp((y + h * 2. - a.height()).max(0.), y)))
            }
        })
    }
    /// One library entry. Returns a step when the arrow keys leave it.
    fn item(&mut self, ui: &mut Ui, b: Rect, i: &LibraryItem, n: usize, rail: bool) -> Option<isize> {
        let id = ui.make_id(("item", &i.uri));
        let c = b.shrink2(vec2(8., 0.));
        self.v.right_targets.push((c, Menu::library_item(i)));
        let r = ui.interact(id, c, Sense::Click);
        if let Some(node) = ui.access(id, rust_glass::accessibility::Role::Button, c) {
            node.label(&i.name);
        }
        if n == self.v.shelf_row {
            ui.ctx.focusable(id)
        }
        let h = ui.ctx.animate_bool(id.with("hover"), r.hovered, Tuning::SNAP);
        let route = item_route(i);
        let open = route.as_ref().is_some_and(|x| x.uri() == self.route.uri());
        let t = ui.ctx.animate_bool(id.with("on"), open, Tuning::SNAP);
        let plays = self.audio.is_context_active(route.as_ref().map_or(&i.uri, |r| r.uri()));
        ui.painter().fill(c, 12., Color::white(0.14 * t + 0.07 * h * (1. - t)));
        let z = if rail { 44. } else { 34. };
        let art = if rail { Rect::from_center_size(b.center(), Vec2::splat(z)) } else { sub(c, 8., 5., z, z) };
        if i.kind == LibraryKind::Folder {
            folder_art(ui, art)
        } else {
            self.cover(ui, art, &i.art, i.kind == LibraryKind::Artist, item_icon(i))
        }
        if rail {
            if plays {
                let m = Rect::from_center_size(art.max - vec2(9., 9.), vec2(20., 20.));
                ui.painter().fill(m, 6., INK.fade(0.9));
                bars(ui, m.center(), 11., self.audio.is_playing())
            }
            if r.hovered {
                beside(ui, id, c, &i.name)
            }
        } else {
            let w = c.width() - 52. - if plays { 32. } else { 8. };
            let line = item_line(i);
            // Without a second line the name sits in the middle.
            let y = if line.is_empty() && !i.pinned { 12. } else { 4. };
            text(ui, sub(c, 52., y, w, 20.), &i.name, 14., Weight::Semibold, if plays { ACCENT } else { WHITE });
            let pin = if i.pinned { 16. } else { 0. };
            if i.pinned {
                ui.painter().icon(vec2(c.left() + 58., c.top() + 32.), 13., Icon::Pin, ACCENT)
            }
            text(ui, sub(c, 52. + pin, 23., w - pin, 17.), &line, 12., Weight::Regular, MUTED);
            if plays {
                bars(ui, vec2(c.right() - 18., c.center().y), 14., self.audio.is_playing())
            }
        }
        ui.focus_ring(id, c.shrink(3.), 10.);
        if r.hovered {
            ui.ctx.cursor = rust_glass::context::Cursor::Pointer
        }
        if r.clicked() {
            self.v.shelf_row = n;
            match route {
                Some(route) => {
                    // The filter stays, so several matches can be opened in a row.
                    let q = self.v.query.clone();
                    self.navigate_side(route, 5 + n);
                    self.v.query = q
                }
                None => self.open(ui.ctx, &i.uri),
            }
        } else if r.secondary_clicked {
            self.popup(ui.ctx, Menu::library_item(i))
        }
        if !r.focused {
            return None;
        }
        [(Key::Down, 1), (Key::Up, -1)].into_iter().find(|(k, _)| ui.ctx.input.take_key(*k)).map(|(_, step)| step)
    }
    /// The library when only covers fit. `unfold` offers the way back to names.
    pub fn rail(&mut self, ui: &mut Ui, unfold: bool) {
        let a = ui.available();
        self.history_buttons(ui, sub(a, 8., 12., 52., 32.));
        let find = (Icon::Search, "Search", Route::Search(String::new()), matches!(self.route, Route::Search(_)));
        let all = (Icon::Library, "Library", Route::library(), matches!(self.route, Route::Library(_)));
        let places = std::iter::once(find).chain(self.places()).chain([all]);
        for (n, (i, label, route, on)) in places.enumerate() {
            let b = sub(a, 12., 48. + n as f32 * 36., 44., 34.);
            let (r, h) = hit(ui, label, b, label);
            let t = ui.ctx.animate_bool(r.id.with("on"), on, Tuning::SNAP);
            ui.painter().fill(b, 12., Color::white(0.14 * t + 0.07 * h * (1. - t)));
            ui.painter().icon(b.center(), 19., i, MUTED.lerp(WHITE, h.max(t)));
            if r.hovered {
                beside(ui, r.id, b, label)
            }
            if r.clicked() {
                self.v.focus_search = i == Icon::Search;
                self.visit(route)
            }
        }
        let dj = self.dj_access == Some(true);
        let mut low = a.height() - 42.;
        self.me(ui, sub(a, 19., low, 30., 30.));
        if dj {
            low -= 42.
        }
        self.dj_button(sub(a, 17., low, 34., 34.));
        if unfold {
            low -= 38.;
            let b = sub(a, 12., low, 44., 34.);
            if icon(ui, "unfold", b, Icon::ChevronRight, "", false) {
                self.fold_library(false)
            }
            let id = ui.make_id("unfold");
            ui.ctx.access_label(id, "Show names");
            if ui.ctx.input.pointer.is_some_and(|p| b.contains(p)) {
                beside(ui, id, b, "Show names")
            }
        }
        self.items(ui, Rect { min: vec2(a.left(), a.top() + 236.), max: vec2(a.right(), a.top() + low - 4.) }, true, false)
    }
    /// The library as covers, for people who search by eye. It follows the filters of the column.
    pub fn library_page(&mut self, ui: &mut Ui, route: &Route, l: &LibraryV3) {
        ui.spacing = 0.;
        let root = route.uri().is_empty();
        let name = self.library().iter().find(|i| i.uri == route.uri()).map_or("Library".into(), |i| i.name.clone());
        page_title(ui, &name);
        ui.space(12.);
        if root && self.v.rail {
            let a = Rect::from_min_size(ui.next_pos(), vec2(ui.available_width(), 32.));
            let kinds = self.kinds(ui, sub(a, 0., 0., (a.width() - 44.).min(480.), 28.));
            row(ui, kinds);
            if icon(ui, "create", sub(a, a.width() - 32., -2., 32., 32.), Icon::Plus, "Create playlist or folder", false) {
                self.popup(ui.ctx, Menu::Create)
            }
            ui.space(16.);
        }
        let found = if root { self.found(false).unwrap_or_default() } else { Rc::default() };
        let items = if root { &found[..] } else { &l.items[..] };
        if items.is_empty() {
            let (title, hint) = if root { ("Nothing here", "Choose another filter, or clear the search") } else { ("This folder is empty", "Move playlists here from their menu") };
            state(ui, if root { Icon::Library } else { Icon::Folder }, title, hint, None);
            return;
        }
        self.covers(ui, items)
    }
    fn covers(&mut self, ui: &mut Ui, items: &[LibraryItem]) {
        let w = ui.available_width();
        let cols = ((w + 18.) / (self.look.card + 18.)).round().max(2.) as usize;
        let z = (w + 18.) / cols as f32 - 18.;
        for (n, b) in cells(ui, items.len(), cols, vec2(18., 20.), z + 46.) {
            let i = &items[n];
            if i.kind != LibraryKind::Folder {
                self.tile(ui, ("tile", &i.uri), b, &item_card(i), Menu::library_item(i));
                continue;
            }
            let (r, h) = hit(ui, ("tile", &i.uri), b, &i.name);
            self.v.right_targets.push((b, Menu::library_item(i)));
            folder_art(ui, sub(b, 0., 0., z, z));
            text(ui, sub(b, 1., z + 7., z - 2., 21.), &i.name, 14.5, Weight::Semibold, WHITE.lerp(ACCENT, h));
            text(ui, sub(b, 1., z + 27., z - 2., 19.), &item_line(i), 13., Weight::Regular, MUTED);
            if r.clicked() {
                self.go(Route::Library(i.uri.clone()))
            } else if r.secondary_clicked {
                self.popup(ui.ctx, Menu::library_item(i))
            }
        }
    }
    pub fn current(&self, u: &str) -> bool {
        self.audio.now_playing.as_ref().is_some_and(|t| t.uri == u)
    }
    pub fn playing(&self, u: &str) -> bool {
        self.audio.is_playing() && (self.current(u) || self.audio.is_context_active(u))
    }
    /// Pressing this row pauses or resumes instead of starting over.
    fn is_here(&self, u: &str, t: &Track, idx: usize) -> bool {
        self.current(&t.uri) && self.audio.context_uri == u && self.audio.context_index == idx
    }
    pub fn play_index(&mut self, name: &str, u: &str, ts: &[Track], idx: usize) {
        if ts.get(idx).is_none_or(|t| self.track_blocked(t)) {
            return;
        }
        if self.is_here(u, &ts[idx], idx) {
            self.toggle()
        } else {
            self.start(name, u, ts, idx)
        }
    }
    pub fn rows(&mut self, ui: &mut Ui, list: Rows) {
        let (w, h) = (ui.available_width(), self.look.row);
        let ts = list.tracks;
        let album = w > 640.
            && !list.uri.starts_with("spotify:album:")
            && ts.iter().take(30).any(|t| t.album.as_ref().is_some_and(|a| !a.name.is_empty()));
        let plays = w > 860. && ts.iter().take(30).any(|t| t.playcount.is_some());
        let time_x = w - 92.;
        let plays_x = time_x - 40. - if plays { 96. } else { 0. };
        let text_x = if list.art { 46. + h } else { 46. };
        let free = plays_x - text_x - 8.;
        let title_w = (if album { free * 0.57 } else { free }).max(60.);
        let album_x = text_x + title_w + 18.;
        if album || plays {
            let a = row(ui, 26.);
            text(ui, sub(a, text_x, 0., 120., 26.), "Title", 12., Weight::Medium, MUTED);
            if album {
                text(ui, sub(a, album_x, 0., 120., 26.), "Album", 12., Weight::Medium, MUTED);
            }
            if plays {
                right(ui, sub(a, plays_x, 0., 92., 26.), "Plays", 12., Weight::Medium, MUTED);
            }
            right(ui, sub(a, time_x, 0., 50., 26.), "Time", 12., Weight::Medium, MUTED);
        }
        let n = list.limit.min(ts.len());
        let area = row(ui, h * n as f32);
        // Only rows in view are laid out, so three thousand cost the same as twenty.
        let first = ((ui.clip.top() - area.top()) / h).floor().max(0.) as usize;
        let last = (((ui.clip.bottom() - area.top()) / h).ceil().max(0.) as usize).min(n);
        for (i, t) in ts.iter().enumerate().take(last).skip(first) {
            let b = sub(area, 0., h * i as f32, w, h - 2.);
            let mid = |x: f32, w: f32| sub(b, x, 0., w, b.height());
            let id = ui.make_id(("row", list.limit, i, &t.uri));
            let source = list.own.and_then(|l| l.uids.get(i).filter(|x| !x.is_empty()).map(|x| (list.uri.to_owned(), x.clone())));
            self.v.right_targets.push((b, Menu::track(t.clone(), source.clone())));
            let name = if t.title.is_empty() { "Untitled" } else { &t.title };
            let (r, _) = hit(ui, id, b, name);
            let menu_open = matches!(&self.v.menu, Some(Menu::Song(song, _)) if song.uri == t.uri);
            let inside = r.hovered || self.over(ui, b) || ui.ctx.shows_focus(id) || menu_open;
            let hover = ui.ctx.animate_bool(id.with("inside"), inside, Tuning::SNAP);
            let on = self.current(&t.uri);
            ui.painter().fill(b, h * 0.24, Color::white(0.075 * hover).lerp(ACCENT.fade(0.13), if on { 1. } else { 0. }));
            let index = mid(0., 42.);
            if hover > 0.01 {
                let glyph = if self.audio.is_playing() && self.is_here(list.uri, t, i) { Icon::Pause } else { Icon::Play };
                ui.painter().icon(index.center(), 17., glyph, WHITE.fade(hover));
            }
            if on && hover < 0.99 {
                let old = ui.opacity;
                ui.opacity *= 1. - hover;
                bars(ui, index.center(), 15., self.audio.is_playing());
                ui.opacity = old;
            } else if hover < 0.99 {
                center(ui, index, &(i + 1).to_string(), 13., Weight::Regular, MUTED.fade(1. - hover));
            }
            if list.art {
                let z = h - 10.;
                self.cover(ui, sub(b, 42., 4., z, z), &t.art, false, Icon::Music);
            }
            let artists = !t.artist_names.is_empty();
            let y = b.height() * 0.5;
            let title = sub(b, text_x, if artists { y - 20. } else { y - 11. }, title_w, 22.);
            text(ui, title, name, 14.5, Weight::Semibold, if on { ACCENT } else { WHITE });
            let mut on_artist = false;
            if artists {
                on_artist = self.artist_line(ui, id.with("by"), sub(b, text_x, y, title_w, 18.), t, 12.5);
            }
            if let Some(al) = t.album.as_ref().filter(|_| album) {
                let a = mid(album_x, plays_x - album_x - 14.);
                if link_text_ex(ui, id.with("album"), a, &al.name, 13.5, Weight::Regular, MUTED).0 && !al.uri.is_empty() {
                    self.open(ui.ctx, &al.uri)
                }
            }
            if let Some(n) = t.playcount.filter(|_| plays) {
                right(ui, mid(plays_x, 92.), &format_count(n), 13., Weight::Regular, MUTED);
            }
            self.heart(ui, id.with("like"), sub(b, time_x - 34., y - 17., 34., 34.), t, hover);
            let time = if t.duration_ms == 0 { "–".into() } else { format_ms(t.duration_ms) };
            right(ui, mid(time_x, 50.), &time, 13., Weight::Regular, MUTED);
            let old = ui.opacity;
            ui.opacity *= hover;
            let dots = icon(ui, id.with("dots"), sub(b, w - 38., y - 17., 34., 34.), Icon::Ellipsis, "Song options", false);
            ui.opacity = old;
            if dots || r.secondary_clicked && !on_artist {
                self.popup(ui.ctx, Menu::track(t.clone(), source))
            } else if r.clicked() {
                if self.track_blocked(t) {
                    ui.ctx.toast(Some(Icon::Warning), "This artist is blocked.")
                } else {
                    if let Route::Search(q) = &self.route {
                        let q = q.clone();
                        self.extra.remember(&q);
                        self.remember_history(recent_item_from_track(t));
                    }
                    self.play_index(list.name, list.uri, ts, i)
                }
            }
        }
    }
    pub fn files(&mut self, ui: &mut Ui, ts: &[Track]) {
        ui.spacing = 0.;
        page_title(ui, "Local files");
        let folders = self.prefs.local_folders.clone();
        if folders.is_empty() && ts.is_empty() {
            if state(ui, Icon::Folder, "No music folders yet", "Add one or drop it here: MP3, M4A, AAC, FLAC, Ogg, WAV", Some(("Add folder", Icon::Plus))) {
                self.jobs.pick_folder()
            }
            return;
        }
        ui.space(12.);
        for (i, path) in folders.iter().enumerate() {
            let a = row(ui, 36.);
            let (_, h) = hit(ui, ("folder", i), a, path);
            ui.painter().fill(a, 10., Color::white(0.05 * h));
            ui.painter().icon(vec2(a.left() + 14., a.center().y), 17., Icon::Folder, MUTED);
            text(ui, sub(a, 34., 0., a.width() - 76., 36.), path, 14., Weight::Regular, MUTED.lerp(WHITE, h));
            if !self.v.scanning && icon(ui, ("remove", i), sub(a, a.width() - 34., 1., 34., 34.), Icon::Close, "Remove folder", false) {
                self.forget_folder(path)
            }
        }
        ui.space(8.);
        let a = row(ui, 36.);
        if pill(ui, "add", sub(a, 0., 0., 126., 36.), "Add folder", Some(Icon::Plus), false) {
            self.jobs.pick_folder()
        }
        if pill(ui, "rescan", sub(a, 134., 0., 118., 36.), if self.v.scanning { "Scanning…" } else { "Rescan" }, Some(Icon::Repeat), false) {
            self.scan()
        }
        let w = (a.width() - 268.).clamp(120., 320.);
        self.v.editing |= ui.in_rect("local-filter", sub(a, a.width() - w, 0., w, 36.), |ui| ui.add(TextEdit::new(&mut self.v.local_filter).search().hint("Filter").width(w)).focused);
        ui.space(12.);
        let q = self.v.local_filter.trim().to_lowercase();
        let filter: Vec<Track> = if q.is_empty() {
            vec![]
        } else {
            ts.iter().filter(|t| t.title.to_lowercase().contains(&q) || t.artist_names.to_lowercase().contains(&q)).cloned().collect()
        };
        let songs = if q.is_empty() { ts } else { &filter };
        if songs.is_empty() {
            let (title, hint) = if q.is_empty() { ("No songs in these folders", "Add another one, or rescan after copying music here") } else { ("No songs match the filter", "Try part of a title or an artist") };
            state(ui, Icon::Music, title, hint, None);
        } else {
            self.rows(ui, Rows { name: "Local files", uri: LOCAL, tracks: songs, own: None, limit: usize::MAX, art: ui.available_width() >= pages::TIGHT })
        }
    }
    fn forget_folder(&mut self, path: &str) {
        self.prefs.local_folders.retain(|p| p != path);
        self.save();
        let root = PathBuf::from(path);
        let jobs = self.jobs.clone();
        self.v.scanning = true;
        let keep: Vec<_> = self.prefs.local_folders.iter().map(PathBuf::from).collect();
        tokio::task::spawn_blocking(move || {
            let mut files = local_files::load_registry();
            files.retain(|f| !f.path.starts_with(&root) || keep.iter().any(|k| f.path.starts_with(k)));
            jobs.send(Event::Scanned(local_files::save_registry(&files).is_ok()))
        });
    }
    pub fn settings(&mut self, ui: &mut Ui) {
        page_title(ui, "Settings");
        let a = row(ui, 94.);
        surface(ui, a, 23., 0.);
        if let Some(p) = self.pages.get(&Route::Profile).cloned() {
            if let Page::Profile(user) = p.as_ref() {
                self.cover(
                    ui,
                    sub(a, 15., 14., 66., 66.),
                    &user.avatar,
                    true,
                    Icon::User,
                );
                text(
                    ui,
                    sub(a, 98., 14., a.width() - 255., 36.),
                    &user.display_name,
                    22.,
                    Weight::Bold,
                    WHITE,
                );
                let status = if self.v.plan.is_empty() {
                    "Signed in with Spotify".into()
                } else {
                    format!("Spotify {}, {}", self.v.plan, self.v.market)
                };
                text(
                    ui,
                    sub(a, 98., 49., a.width() - 255., 25.),
                    &status,
                    14.,
                    Weight::Regular,
                    MUTED,
                )
            }
        } else {
            text(
                ui,
                a.shrink(18.),
                "Spotify account",
                19.,
                Weight::Semibold,
                WHITE,
            )
        }
        if pill(
            ui,
            "exit",
            sub(a, a.width() - 137., 28., 118., 38.),
            "Sign out",
            None,
            false,
        ) {
            self.popup(ui.ctx, Menu::Logout)
        }
        group(ui, "Playback");
        let a = self.setting(ui, "Volume");
        self.volume(ui, a);
        let b = self.setting(ui, "Audio output");
        if pill(ui, "output", b, "Choose device", Some(Icon::Devices), false) {
            self.v.pane = Pane::AudioOutput;
            self.jobs.outputs()
        }
        let b = self.setting(ui, "Streaming quality");
        let mut quality = self.extra.audio_quality.index();
        let labels: Vec<&str> = AudioQuality::ALL.iter().map(|q| q.label()).collect();
        let picked = ui.in_rect("streaming-quality", b, |ui| {
            ComboBox::new(&mut quality, &labels)
                .width(b.width())
                .max_height(220.)
                .show(ui)
        });
        if picked {
            self.extra.audio_quality = AudioQuality::from_index(quality);
            rustify_core::spclient::set_audio_quality(self.extra.audio_quality);
            self.save();
        }
        para(ui, "Auto picks the best quality available. Lossless requires Spotify Premium.");
        self.equalizer(ui);
        let enabled = ui.enabled;
        if self.audio.context_uri == rustify_core::dj::URI {
            para(ui, "DJ controls the order of this set. Your playback settings return when you play something else.");
            ui.enabled = false;
        }
        let mut mode = match self.audio.repeat {
            RepeatMode::Off => 0,
            RepeatMode::Context => 1,
            RepeatMode::Track => 2,
        };
        let b = self.setting(ui, "Repeat");
        if ui
            .in_rect("rep", b, |ui| {
                ui.add(Segmented::new(&mut mode, &["Off", "All", "One"]).width(b.width()))
            })
            .changed()
        {
            self.set_repeat_active(
                [RepeatMode::Off, RepeatMode::Context, RepeatMode::Track][mode],
            )
        }
        if self.setting_switch(ui, "Shuffle", self.audio.shuffle) {
            self.toggle_shuffle_active()
        }
        if self.setting_switch(ui, "Auto-advance", self.audio.auto_advance) {
            self.player.set_auto_advance(!self.audio.auto_advance)
        }
        ui.enabled = enabled;
        if self.setting_switch(ui, "Canvas in Now Playing", self.extra.canvas) {
            self.extra.canvas ^= true
        }
        if self.setting_switch(ui, "Media keys", !self.extra.no_keys) {
            self.extra.no_keys ^= true
        }
        if !self.extra.no_keys {
            para(
                ui,
                if self.media.is_some() && !self.v.media_error {
                    "Media session ready"
                } else {
                    "Media session unavailable. Toggle to retry."
                },
            )
        }
        if self.setting_switch(ui, "Spotify Connect (beta)", !self.extra.no_connect) {
            self.extra.no_connect ^= true;
            self.connect.enable(!self.extra.no_connect);
            self.save();
        }
        if !self.extra.no_connect {
            para(ui, &self.connect.status());
            para(
                ui,
                "Connect uses a private Spotify session, so Discord shows only Rustify.",
            );
        }
        group(ui, "Appearance");
        if self.setting_switch(ui, "Blurred artwork", !self.extra.plain) {
            self.extra.plain ^= true
        }
        let b = self.setting(ui, "Frame rate limit");
        let mut limit = match self.extra.fps_limit {
            FpsLimit::Fps60 => 0,
            FpsLimit::Fps90 => 1,
            FpsLimit::Adaptive => 2,
        };
        if ui
            .in_rect("fps-limit", b, |ui| {
                ui.add(
                    Segmented::new(&mut limit, &["60 fps", "90 fps", "Adaptive"])
                        .width(b.width()),
                )
            })
            .changed()
        {
            self.extra.fps_limit = match limit {
                0 => FpsLimit::Fps60,
                1 => FpsLimit::Fps90,
                _ => FpsLimit::Adaptive,
            };
            self.save();
        }
        para(ui, "Adaptive follows the display refresh rate.");
        if self.setting_switch(ui, "Energy saver · 30 fps", self.extra.eco) {
            self.extra.eco ^= true
        }
        let close_to_tray = self.extra.close_behavior == CloseBehavior::MinimizeToTray;
        if self.setting_switch(ui, "Close to tray", close_to_tray) {
            self.extra.close_behavior = if close_to_tray {
                CloseBehavior::Quit
            } else {
                CloseBehavior::MinimizeToTray
            };
            self.save();
        }
        para(ui, "Keep Rustify in the tray when the window is closed. Turn off to quit immediately.");
        if self.setting_switch(ui, "Reduce motion", self.extra.reduce) {
            self.extra.reduce ^= true
        }
        if self.setting_switch(ui, "Library as covers only", self.extra.compact) {
            self.extra.compact ^= true
        }
        group(ui, "Lyrics");
        let b = self.setting(ui, "Text size");
        ui.in_rect("text-size", b, |ui| {
            ui.add(
                Segmented::new(&mut self.extra.lyric_size, &["Small", "Normal", "Large"])
                    .width(b.width()),
            )
        });
        if self.setting_switch(ui, "Progressive highlight", !self.extra.no_sweep) {
            self.extra.no_sweep ^= true
        }
        let b = self.setting(ui, "Timing adjustment");
        if icon(
            ui,
            "earlier",
            sub(b, 0., 0., 34., 34.),
            Icon::Minus,
            "Delay by 100 ms",
            false,
        ) {
            self.extra.offset = (self.extra.offset - 100).max(-5000)
        }
        if icon(
            ui,
            "later",
            sub(b, b.width() - 34., 0., 34., 34.),
            Icon::Plus,
            "Advance by 100 ms",
            false,
        ) {
            self.extra.offset = (self.extra.offset + 100).min(5000)
        }
        if pill(
            ui,
            "offset-reset",
            b.shrink2(vec2(42., 0.)),
            &format!("{:+} ms", self.extra.offset),
            None,
            false,
        ) {
            self.extra.offset = 0
        }
        group(ui, "Discord Rich Presence");
        if self.setting_switch(ui, "Share listening activity", self.extra.discord) {
            self.extra.discord ^= true;
            if self.extra.discord {
                self.presence = discord::spawn()
            } else if let Some(p) = self.presence.take() {
                p.clear()
            }
            self.v.last_presence = None;
            self.save();
        }
        para(
            ui,
            if let Some(p) = &self.presence {
                if self.v.last_presence.is_none() {
                    "Ready to share when you play music."
                } else if p.connected() {
                    "Discord accepted your listening activity."
                } else {
                    "Waiting for the Discord desktop app."
                }
            } else if self.extra.discord {
                "Waiting for the Discord desktop app."
            } else {
                "Sharing is off."
            },
        );
        para(
            ui,
            "Uses the Rustify Discord application. The GitHub button is visible to other viewers; Discord hides it from your own profile.",
        );
        group(ui, "Storage");
        let a = self.setting(ui, "Cache limit after restart");
        let limits = [128, 256, 512, 1024, 2048];
        let mut i = limits
            .iter()
            .position(|v| *v == self.prefs.audio_cache_limit_mb)
            .unwrap_or(2);
        if ui
            .in_rect("limit", a, |ui| {
                ui.add(Segmented::new(&mut i, &["128", "256", "512", "1G", "2G"]).width(a.width()))
            })
            .changed()
        {
            self.prefs.audio_cache_limit_mb = limits[i]
        }
        ui.horizontal(|ui| {
            if action(
                ui,
                &format!(
                    "Clear cache, {} MB",
                    self.v.cache_bytes.unwrap_or(0) / 1048576
                ),
                Icon::Trash,
                false,
            ) {
                self.popup(ui.ctx, Menu::Clear)
            }
        });
        group(ui, "Keyboard");
        let half = ui.available_width() * 0.5;
        for pair in SHORTCUTS.chunks(2) {
            let a = row(ui, 26.);
            for (n, (key, what)) in pair.iter().enumerate() {
                let x = n as f32 * half;
                text(ui, sub(a, x + 2., 0., 96., 26.), key, 14., Weight::Medium, WHITE);
                text(ui, sub(a, x + 102., 0., half - 110., 26.), what, 14., Weight::Regular, MUTED);
            }
        }
        group(ui, "About Rustify");
        let about = format!(
            "Rustify {} is independent of Spotify AB. PlayPlay resources by SpotiRip-Lossless, CC BY-NC-SA 4.0.",
            updater::CURRENT_VERSION
        );
        para(ui, &about);
        let u = row(ui, 42.);
        text(
            ui,
            sub(u, 2., 0., u.width() - 180., 42.),
            &self.updater.summary(),
            14.,
            Weight::Medium,
            MUTED,
        );
        if pill(
            ui,
            "check-update",
            sub(u, u.width() - 176., 2., 176., 38.),
            "Check for updates",
            Some(Icon::Download),
            false,
        ) {
            self.updater.check_now();
        }
        #[cfg(windows)]
        crate::setup::portable_action(ui, &mut self.setup_child);
        ui.hyperlink(
            "View license",
            "https://creativecommons.org/licenses/by-nc-sa/4.0/",
        );
    }
    fn setting(&self, ui: &mut Ui, label: &str) -> Rect {
        let a = row(ui, 48.);
        let w = a.width();
        let size = (w * 0.47).min(266.);
        ui.painter().fill(a, 13., Color::white(0.044));
        text(
            ui,
            sub(a, 15., 0., w - size - 35., 48.),
            label,
            15.,
            Weight::Medium,
            WHITE,
        );
        sub(a, w - size - 14., 7., size, 34.)
    }
    fn setting_switch(&self, ui: &mut Ui, label: &str, mut value: bool) -> bool {
        let a = self.setting(ui, label);
        ui.in_rect(label, sub(a, a.width() - 56., 1., 56., 32.), |ui| {
            ui.add(Toggle::new(&mut value).scale(0.86))
        })
        .changed()
    }
}

fn group(ui: &mut Ui, s: &str) {
    ui.space(14.);
    section_title(ui, s)
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn library_lines_say_each_thing_once_and_hide_generated_names() {
        let line = |kind, subtitle: &str| item_line(&LibraryItem { kind, subtitle: subtitle.into(), ..Default::default() });
        assert_eq!(line(LibraryKind::Artist, "Artist"), "Artist");
        assert_eq!(line(LibraryKind::Playlist, "31abcdefghijklmnopqrstuvw0xy"), "Playlist");
        assert_eq!(line(LibraryKind::Playlist, "Loop Collective"), "Playlist, Loop Collective");
        assert_eq!(line(LibraryKind::Album, "Vera Lund"), "Album, Vera Lund");
        let counted = |kind| item_line(&LibraryItem { kind, count: Some(4), ..Default::default() });
        assert_eq!(counted(LibraryKind::LikedSongs), "4 songs");
        assert_eq!(counted(LibraryKind::Folder), "Folder");
    }
    #[test]
    fn filters_by_kind_and_text_and_keeps_pins_on_top() {
        let item = |name: &str, kind, pinned| LibraryItem { name: name.into(), kind, pinned, ..Default::default() };
        let all = [item("Ochre", LibraryKind::Album, false), item("Road", LibraryKind::Playlist, false), item("Дорога", LibraryKind::Playlist, true)];
        let names = |kind, q| filter(&all, kind, q).into_iter().map(|i| i.name).collect::<Vec<_>>();
        assert_eq!(names(None, ""), ["Дорога", "Ochre", "Road"]);
        assert_eq!(names(Some(0), ""), ["Дорога", "Road"]);
        assert_eq!(names(None, " дОРо "), ["Дорога"]);
        assert!(names(Some(2), "").is_empty());
    }
}
