//! Color themes: style sheets in a folder of the listener's, and those that people share in the
//! `themes` folder of the repository. A theme only holds colors, see its `AGENTS.md`.

use super::*;
use crate::{css::CustomTheme, pages::TEXT};
use rust_glass::context::HostCommand;
use std::{io::Read, path::Path, rc::Rc, time::SystemTime};

/// The branch that the Themes workflow fills: all shared themes in one file, and their pictures.
const BRANCH: &str = "https://raw.githubusercontent.com/Davidonchik/rustify/theme-gallery/";
const GALLERY: &str = "themes.json";
const AVATARS: &str = "https://avatars.githubusercontent.com/";
/// Where GitHub lets anybody propose a new file.
const SHARE: &str = "https://github.com/Davidonchik/rustify/new/main/themes";
/// What people hand to an assistant that makes a theme with them, for everyone.
const GUIDE: &str = include_str!("../../../themes/AGENTS.md");
/// The same for a small change of their own.
const STYLE_GUIDE: &str = include_str!("../../../themes/CUSTOM_CSS.md");
const MOST_BYTES: u64 = 64 << 10;
const MOST_THEMES: usize = 500;
/// Seconds until the gallery is loaded again, and until that is tried again after it failed.
const FRESH: f64 = 900.;
const RETRY: f64 = 30.;
/// The least width of a card, and the space between two.
const CARD: f32 = 236.;
const GAP: f32 = 18.;
/// Height of a picture for its width.
const SHAPE: f32 = 0.625;

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Theme {
    /// The name of its file.
    pub id: String,
    pub name: String,
    pub author: String,
    pub about: String,
    pub version: String,
    /// The version of Rustify it was made for, when it uses something new.
    pub needs: String,
    pub css: String,
    pub colors: CustomTheme,
    pub facts: Facts,
}
/// What only the gallery knows about a theme.
#[derive(Clone, Debug, Default, PartialEq, serde::Deserialize)]
#[serde(default)]
pub struct Facts {
    /// The picture of the author on GitHub. Empty when nobody there has that name.
    avatar: String,
    /// Days, such as 2026-12-25.
    created: String,
    changed: String,
    /// The app in this theme, in each version of the interface.
    glass: Vec<String>,
    spotify: Vec<String>,
}
impl Facts {
    /// With full addresses. What leads elsewhere is left out.
    fn placed(mut self) -> Self {
        self.avatar = address(&self.avatar).unwrap_or_default();
        for list in [&mut self.glass, &mut self.spotify] {
            *list = list.iter().filter_map(|p| address(p)).take(8).collect()
        }
        self
    }
    /// The pictures with the version they show, the current one first.
    fn pictures(&self) -> Vec<(Skin, &str)> {
        let mut all: Vec<_> = [(Skin::Glass, &self.glass), (Skin::Spotify, &self.spotify)].into_iter().flat_map(|(skin, list)| list.iter().map(move |p| (skin, p.as_str()))).collect();
        all.sort_by_key(|(skin, _)| (*skin == Skin::Spotify) != css::spotify());
        all
    }
}
fn address(path: &str) -> Option<String> {
    #[cfg(feature = "lab")]
    if lab::fixture::active() {
        return Some(format!("fixture:{path}"));
    }
    if path.starts_with(AVATARS) {
        return Some(path.into());
    }
    let plain = path.bytes().all(|b| b.is_ascii_alphanumeric() || b"-_./?".contains(&b));
    (plain && !path.is_empty() && !path.starts_with('/') && !path.contains("..")).then(|| format!("{BRANCH}{path}"))
}

impl Theme {
    pub fn read(id: &str, css: &str) -> Self {
        let head = css.split("/*").skip(1).filter_map(|c| c.split("*/").next()).find(|c| c.contains("@name")).unwrap_or("");
        let say = |key: &str, most: usize| -> String {
            let line = head.lines().find_map(|l| {
                let rest = l.trim_start_matches(|c: char| c.is_whitespace() || c == '*').strip_prefix('@')?.strip_prefix(key)?;
                rest.strip_prefix(char::is_whitespace)
            });
            line.unwrap_or("").trim().chars().filter(|c| !c.is_control()).take(most).collect()
        };
        let name = say("name", 32);
        Self {
            id: id.into(),
            name: if name.is_empty() { id.into() } else { name },
            author: say("author", 40),
            about: say("description", 300),
            version: say("version", 16),
            needs: say("needs", 16),
            css: css.into(),
            colors: css::parse_css_with_stats(css).0,
            facts: Facts::default(),
        }
    }
    fn title(&self) -> &str {
        if self.id.is_empty() { tr("Default") } else { &self.name }
    }
    /// A new theme says "me" until its author puts a name there.
    fn is_unsigned(&self) -> bool {
        matches!(self.author.as_str(), "" | "me")
    }
    /// Whether this version of Rustify has all it needs. A preview counts as the version it leads to.
    fn fits(&self) -> bool {
        let current = updater::CURRENT_VERSION.split('-').next().unwrap_or("");
        self.needs.is_empty() || !updater::version_newer(&self.needs, current)
    }
    /// Pairs of colors that are hard to tell apart, with their contrast and what it should be.
    fn pale(&self) -> Vec<(&'static str, f32, f32)> {
        let mut out: Vec<(&'static str, f32, f32)> = Vec::new();
        let on = |ground: Color, c: Color| ground.lerp(Color { a: 1., ..c }, c.a);
        for (skin, _) in Skin::ALL {
            let t = css::resolve_in(self.colors, skin);
            let top = t.bg_top.unwrap_or(Color::hex(0x211c38));
            let panel = t.panel.map_or(top, |c| on(top, c));
            let mut grounds = vec![top, panel, on(panel, t.surface_bg.unwrap_or(Color::white(0.1)))];
            if skin == Skin::Glass {
                grounds.push(t.bg_bottom.unwrap_or(top))
            }
            let least = |c: Color| grounds.iter().map(|g| contrast(on(*g, c), *g)).fold(f32::MAX, f32::min);
            let text = t.text.unwrap_or(WHITE);
            let button = on(panel, t.button_bg.unwrap_or(Color::white(0.13)));
            let main = on(panel, t.button_active_bg.unwrap_or(Color::BLUE));
            let play = on(panel, t.play_bg.unwrap_or(text));
            for (what, ratio, need) in [
                ("Text", least(text), 4.5),
                ("Muted text", least(t.muted.unwrap_or(MUTED)), 3.),
                ("Accent", least(t.accent.unwrap_or(ACCENT)), 3.),
                ("Icons", least(t.icon_color.or(t.muted).unwrap_or(MUTED)), 3.),
                ("Button text", contrast(t.button_color.unwrap_or(text), button), 3.),
                ("Active button text", contrast(t.button_active_color.unwrap_or(WHITE), main), 3.),
                ("Play icon", contrast(t.play_color.or(t.ink).unwrap_or(INK), play), 3.),
            ] {
                if ratio < need && out.iter().all(|o| o.0 != what) {
                    out.push((what, ratio, need))
                }
            }
        }
        out
    }
}

fn luminance(c: Color) -> f32 {
    let [r, g, b] = [c.r, c.g, c.b].map(|v| if v <= 0.04045 { v / 12.92 } else { ((v + 0.055) / 1.055).powf(2.4) });
    0.2126 * r + 0.7152 * g + 0.0722 * b
}
/// From 1 to 21, as the accessibility guidelines for the web count it.
fn contrast(a: Color, b: Color) -> f32 {
    let (a, b) = (luminance(a), luminance(b));
    (a.max(b) + 0.05) / (a.min(b) + 0.05)
}

fn folder() -> PathBuf {
    user_data::data_dir().join("themes")
}
fn file(id: &str) -> PathBuf {
    folder().join(format!("{id}.css"))
}
/// The gallery as it was the last time, for a start without a network.
fn copy_of_gallery() -> PathBuf {
    user_data::data_dir().join("theme-gallery.json")
}
/// Whether a name from the gallery may become a file name.
fn is_id(id: &str) -> bool {
    (2..=40).contains(&id.len()) && !id.starts_with('-') && id.bytes().all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-')
}
/// A name for a file made of any text.
fn slug(s: &str) -> String {
    let words: String = s.to_lowercase().chars().map(|c| if c.is_ascii_alphanumeric() { c } else { '-' }).collect();
    let id = words.split('-').filter(|w| !w.is_empty()).collect::<Vec<_>>().join("-");
    let id: String = id.chars().take(36).collect();
    if is_id(&id) { id } else { "my-theme".into() }
}
/// `id`, or `id` with a number when there is such a file already.
fn free(id: &str) -> String {
    let mut names = std::iter::once(id.to_owned()).chain((2..).map(|n| format!("{id}-{n}")));
    names.find(|id| !file(id).exists()).unwrap_or_default()
}
type Stamp = (SystemTime, u64);
fn stamp(path: &Path) -> Option<Stamp> {
    let meta = std::fs::metadata(path).ok().filter(|m| m.is_file() && m.len() <= MOST_BYTES)?;
    Some((meta.modified().ok()?, meta.len()))
}
/// The theme in the listener's folder. `None` also while an editor writes it.
fn open(id: &str) -> Option<Theme> {
    let path = file(id);
    stamp(&path)?;
    let css = String::from_utf8_lossy(&std::fs::read(path).ok()?).replace("\r\n", "\n");
    (!css.trim().is_empty()).then(|| Theme::read(id, css.trim_start_matches('\u{feff}')))
}
fn files() -> Vec<(String, Stamp)> {
    let names = std::fs::read_dir(folder()).into_iter().flatten().flatten().map(|e| e.path());
    let css = names.filter(|p| p.extension().is_some_and(|e| e.eq_ignore_ascii_case("css")));
    let mut all: Vec<_> = css.filter_map(|p| Some((p.file_stem()?.to_str()?.to_owned(), stamp(&p)?))).collect();
    all.sort();
    all.truncate(MOST_THEMES);
    all
}
/// The themes of the gallery, and what it has about the usual colors.
type Shelf = (Vec<Rc<Theme>>, Facts);
/// The gallery in the form [`GALLERY`] has. What is not right about a theme leaves only that one out.
fn gallery(bytes: &[u8]) -> Option<Shelf> {
    #[derive(serde::Deserialize)]
    struct Entry {
        id: String,
        css: String,
        #[serde(flatten)]
        facts: Facts,
    }
    #[derive(serde::Deserialize)]
    struct Index {
        format: u32,
        #[serde(default)]
        usual: Facts,
        themes: Vec<Entry>,
    }
    let index: Index = serde_json::from_slice(bytes).ok().filter(|i: &Index| i.format == 1)?;
    let good = index.themes.into_iter().filter(|t| is_id(&t.id) && t.css.len() as u64 <= MOST_BYTES);
    let read = |t: Entry| Rc::new(Theme { facts: t.facts.placed(), ..Theme::read(&t.id, &t.css) });
    Some((good.take(MOST_THEMES).map(read).collect(), index.usual.placed()))
}
fn fetch() -> Option<Vec<u8>> {
    #[cfg(feature = "lab")]
    if lab::fixture::active() {
        return Some(shelf_of_the_repository());
    }
    if cfg!(test) {
        return None;
    }
    download()
}
fn download() -> Option<Vec<u8>> {
    let answer = updater::http_client(20).ok()?.get(format!("{BRANCH}{GALLERY}")).send().ok()?.error_for_status().ok()?;
    let mut bytes = Vec::new();
    answer.take(8 << 20).read_to_end(&mut bytes).ok()?;
    Some(bytes)
}
/// What the workflow would publish now.
#[cfg(any(test, feature = "lab"))]
fn shelf_of_the_repository() -> Vec<u8> {
    let folder = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../themes");
    let paths = std::fs::read_dir(folder).expect("the themes of the repository").flatten().map(|e| e.path());
    let mut themes: Vec<_> = paths
        .filter(|p| p.extension().is_some_and(|e| e == "css"))
        .map(|p| (p.file_stem().unwrap().to_str().unwrap().to_owned(), std::fs::read_to_string(&p).unwrap().replace("\r\n", "\n")))
        .collect();
    themes.sort();
    // The lab has the pictures it took itself, if it did.
    let taken = |id: &str, skin: &str| -> Vec<String> {
        let folder = std::env::var_os("RUSTIFY_FIXTURE").map(|f| PathBuf::from(f).join("art/pictures").join(id));
        let names = (1..=8).map(|n| format!("{skin}-{n}.jpg")).take_while(|n| folder.as_ref().is_some_and(|f| f.join(n).is_file()));
        names.map(|n| format!("pictures/{id}/{n}")).collect()
    };
    let facts = |id: &str| serde_json::json!({ "glass": taken(id, "glass"), "spotify": taken(id, "spotify") });
    let themes: Vec<_> = themes
        .into_iter()
        .map(|(id, css)| {
            let mut entry = facts(&id);
            entry["id"] = id.into();
            entry["css"] = css.into();
            entry["avatar"] = "avatar.jpg".into();
            entry["created"] = "2026-12-24".into();
            entry["changed"] = "2026-12-25".into();
            entry
        })
        .collect();
    serde_json::json!({ "format": 1, "usual": facts("default"), "themes": themes }).to_string().into_bytes()
}

/// Shows the chosen theme before there is a [`Desk`].
pub fn start(id: Option<&str>) {
    css::set_theme(id.and_then(open).map_or_else(Default::default, |t| t.colors), false)
}

#[derive(Clone, Copy, PartialEq)]
enum Load {
    Not,
    Running,
    Done,
    Failed,
}
pub struct Themes {
    mine: Vec<Rc<Theme>>,
    shared: Vec<Rc<Theme>>,
    /// The colors without a theme.
    usual: Rc<Theme>,
    /// What [`files`] said when `mine` was read, and when that was asked.
    files: Vec<(String, Stamp)>,
    looked: f64,
    load: Load,
    loaded: f64,
    rx: Option<mpsc::Receiver<Option<Vec<u8>>>>,
    /// The file whose colors are shown, how often it was missing, and when that was asked.
    shown: Option<Stamp>,
    missing: u32,
    checked: f64,
    only_mine: bool,
    /// The theme with a page of its own, which of its pictures is large, the one before that, and
    /// when it changed.
    view: (String, usize, usize, f64),
}
impl Default for Themes {
    fn default() -> Self {
        let never = f64::NEG_INFINITY;
        Self {
            mine: Vec::new(),
            shared: Vec::new(),
            usual: Rc::default(),
            files: Vec::new(),
            looked: never,
            load: Load::Not,
            loaded: never,
            rx: None,
            shown: None,
            missing: 0,
            checked: never,
            only_mine: false,
            view: (String::new(), 0, 0, never),
        }
    }
}
impl Themes {
    /// Looks at the folder once a second, and at the gallery now and then.
    fn refresh(&mut self, now: f64) {
        if now - self.looked > 1. {
            self.looked = now;
            let files = files();
            if files != self.files {
                self.mine = files.iter().filter_map(|(id, _)| open(id)).map(Rc::new).collect();
                self.mine.sort_by_key(|t| t.name.to_lowercase());
                self.files = files
            }
        }
        if self.load == Load::Not {
            let copy = std::fs::read(copy_of_gallery()).ok().and_then(|b| gallery(&b));
            self.fill(copy.unwrap_or_default())
        }
        if let Some(answer) = self.rx.as_ref().and_then(|rx| rx.try_recv().ok()) {
            self.rx = None;
            self.load = Load::Failed;
            if let Some((bytes, shelf)) = answer.and_then(|b| gallery(&b).map(|t| (b, t))) {
                let _ = user_data::write_settings(&copy_of_gallery(), &bytes);
                self.fill(shelf);
                self.load = Load::Done
            }
        }
        let wait = match self.load {
            Load::Not => 0.,
            Load::Running => return,
            Load::Done => FRESH,
            Load::Failed => RETRY,
        };
        if now - self.loaded > wait {
            self.load_again(now)
        }
    }
    fn fill(&mut self, (shared, facts): Shelf) {
        self.shared = shared;
        self.usual = Rc::new(Theme { facts, ..Default::default() })
    }
    fn load_again(&mut self, now: f64) {
        let (tx, rx) = mpsc::channel();
        (self.load, self.loaded, self.rx) = (Load::Running, now, Some(rx));
        std::thread::spawn(move || tx.send(fetch()));
    }
    fn mine(&self, id: &str) -> Option<&Rc<Theme>> {
        self.mine.iter().find(|t| t.id == id)
    }
    fn shared(&self, id: &str) -> Option<&Rc<Theme>> {
        self.shared.iter().find(|t| t.id == id)
    }
    /// The one in the folder goes before the one in the gallery.
    fn find(&self, id: &str) -> Option<&Rc<Theme>> {
        if id.is_empty() { Some(&self.usual) } else { self.mine(id).or(self.shared(id)) }
    }
    /// The usual colors, the listener's own themes, then the gallery in its order.
    fn listed(&self) -> Vec<Rc<Theme>> {
        let own = self.mine.iter().filter(|t| self.shared(&t.id).is_none());
        let shared = self.shared.iter().filter_map(|t| self.find(&t.id));
        std::iter::once(&self.usual).chain(own).chain(shared.filter(|t| !self.only_mine || self.mine(&t.id).is_some())).cloned().collect()
    }
    fn state(&self, theme: &Theme, chosen: Option<&str>) -> State {
        let (usual, shared) = (theme.id.is_empty(), self.shared(&theme.id));
        let here = usual || self.mine(&theme.id).is_some();
        State {
            on: chosen.unwrap_or("") == theme.id,
            here,
            own: here && !usual && shared.is_none(),
            old: here && shared.is_some_and(|s| s.fits() && updater::version_newer(&s.version, &theme.version)),
            ahead: !here && !theme.fits(),
        }
    }
    fn facts(&self, theme: &Theme) -> Facts {
        self.shared(&theme.id).unwrap_or(&self.usual).facts.clone()
    }
}

/// What was asked for with a theme.
#[derive(Clone, Copy)]
enum Act {
    Open,
    Use,
    Update,
    Remove,
    Edit,
    Share,
}
/// How a card stands to the listener's folder.
#[derive(Clone, Copy, Default)]
struct State {
    on: bool,
    here: bool,
    /// Nobody else has it.
    own: bool,
    /// The gallery has a newer one.
    old: bool,
    /// This version of Rustify cannot show it yet.
    ahead: bool,
}

/// The window in a few strokes, in the colors of a theme.
fn picture(ui: &mut Ui, a: Rect, own: CustomTheme) {
    let (t, flat) = (css::resolve(own), css::spotify());
    let k = a.width() / 100.;
    let at = |x: f32, y: f32, w: f32, h: f32| sub(a, x * k, y * k, w * k, h * k);
    // Without a background of its own the glass lies on the cover of the song.
    let top = t.bg_top.unwrap_or(Color::hex(0x5c489c));
    let bottom = if flat { top } else { t.bg_bottom.unwrap_or(Color::hex(0x1b1a3a)) };
    let (text, muted) = (t.text.unwrap_or(WHITE), t.muted.unwrap_or(MUTED));
    let accent = t.accent.unwrap_or(ACCENT);
    let panel = t.panel.unwrap_or(Color::white(0.1));
    let card = t.surface_bg.unwrap_or(Color::white(0.12));
    let (round, small) = if flat { (2.6 * k, 1. * k) } else { (4.4 * k, 1.8 * k) };
    let mut p = ui.painter();
    p.gradient(a, 10., top, bottom, vec2(0.25, 1.));
    if let Some(glow) = t.bg_glow.filter(|c| !flat && c.a > 0.) {
        let inside = p.add_mask(a, 10., false, Default::default());
        p.with_mask(inside, |p| p.shadow(at(52., -16., 40., 32.), Corner::Capsule, 26. * k, glow))
    }
    p.fill(at(4., 4., 24., 37.), round, panel);
    for n in 0..4 {
        let y = 7.5 + n as f32 * 8.;
        p.fill(at(7., y, 5.4, 5.4), small, card.lerp(accent, if n == 1 { 0.7 } else { 0.18 }).alpha(0.9));
        p.fill(at(14.6, y + 1.9, [9.6, 7.4, 10., 6.4][n], 1.6), Corner::Capsule, if n == 1 { accent } else { muted.fade(0.75) })
    }
    if flat {
        p.fill(at(31., 4., 65., 37.), round, panel)
    }
    p.fill(at(35., 8., 13., 13.), small * 1.4, accent.lerp(top, 0.25));
    p.fill(at(51., 10., 28., 4.), Corner::Capsule, text);
    p.fill(at(51., 17., 18., 1.9), Corner::Capsule, muted);
    let play = Rect::from_center_size(at(39.2, 28.2, 0., 0.).min, Vec2::splat(8.4 * k));
    p.gradient(play, Corner::Capsule, t.play_bg.unwrap_or(text), t.play_bg_bottom.or(t.play_bg).unwrap_or(text), vec2(0., 1.));
    p.icon(play.center(), 5. * k, Icon::Play, t.play_color.or(t.ink).unwrap_or(INK));
    let main = t.button_active_bg.unwrap_or(Color::BLUE);
    for (x, ground, words) in [
        (47., main, t.button_active_color.unwrap_or(WHITE)),
        (65., t.button_bg.unwrap_or(Color::white(0.15)), t.button_color.unwrap_or(text)),
    ] {
        p.fill(at(x, 25., 15.5, 6.4), Corner::Capsule, ground);
        p.fill(at(x + 4., 27.5, 7.5, 1.5), Corner::Capsule, words)
    }
    p.fill(at(35., 35.6, 44., 1.5), Corner::Capsule, muted.fade(0.55));
    let bar = at(4., 44., 92., 9.);
    if !flat {
        p.fill(bar, 4.5 * k, panel)
    }
    p.fill(at(6.4, 45.8, 5.4, 5.4), small, accent.lerp(top, 0.25));
    p.fill(at(14.4, 47.7, 11., 1.6), Corner::Capsule, text.fade(0.9));
    p.fill(at(38., 47.9, 30., 1.3), Corner::Capsule, Color::white(0.2));
    p.fill(at(38., 47.9, 13., 1.3), Corner::Capsule, if flat { text } else { accent });
    p.stroke(a, 10., 1., Color::white(0.1))
}

/// Buttons one after the other, in as many lines as they need. With `main` the first one is what the
/// place is for. Returns the one that was pressed.
fn buttons(ui: &mut Ui, key: &str, main: bool, all: &[(&'static str, Icon)]) -> Option<usize> {
    let widths: Vec<f32> = all.iter().map(|(label, _)| button_width(ui, tr(label), 14., 51., 0.)).collect();
    let places = flow(&widths, 8., ui.available_width());
    let lines = places.last().map_or(0, |p| p.1 + 1) as f32;
    let a = row(ui, lines * 44. - 8.);
    let mut pressed = None;
    for (n, (label, i)) in all.iter().enumerate() {
        let (x, line) = places[n];
        if pill(ui, (key, label), sub(a, x, line as f32 * 44., widths[n].min(a.width()), 36.), tr(label), Some(*i), main && n == 0) {
            pressed = Some(n)
        }
    }
    pressed
}

fn encoded(s: &str) -> String {
    let mut out = String::with_capacity(s.len() * 2);
    for b in s.bytes() {
        if b.is_ascii_alphanumeric() || b"-_.~".contains(&b) {
            out.push(b as char)
        } else {
            out += &format!("%{b:02X}")
        }
    }
    out
}
/// The page on GitHub that proposes this theme. `None` when it does not fit into a link.
fn proposal(theme: &Theme) -> Option<String> {
    let message = encoded(&format!("Theme: {}", theme.name));
    let url = format!("{SHARE}?filename={}.css&message={message}&value={}", slug(&theme.id), encoded(&theme.css));
    (url.len() < 7500).then_some(url)
}

/// What a new theme starts from: the colors that are shown now.
fn beginning(name: &str, from: Option<&Theme>) -> String {
    let rules = from.map(|t| t.css.split_once("*/").filter(|(head, _)| head.contains("@name")).map_or(t.css.as_str(), |(_, rest)| rest));
    let rules = rules.or_else(|| GUIDE.split("```css").nth(1)?.split("```").next()?.split_once("*/").map(|(_, rest)| rest)).unwrap_or("");
    format!("/**\n * @name {name}\n * @author me\n * @description \n * @version 1.0.0\n */\n{}\n", rules.trim())
}
/// A place on this computer, for an assistant. It has no use for the name of the account.
fn told(path: &Path) -> String {
    let path = path.display().to_string();
    let home = std::env::var(if cfg!(windows) { "USERPROFILE" } else { "HOME" }).unwrap_or_default();
    path.strip_prefix(&home).filter(|_| !home.is_empty()).map_or(path.clone(), |rest| format!("~{rest}"))
}
/// The guide for a theme, and where the file goes on this computer.
fn guide() -> String {
    format!("{}\n\nThe themes folder on this computer is `{}`.\n", GUIDE.trim(), told(&folder()))
}
/// The guide for a small change: the variables, the place of the file, and what is in it now.
fn style_guide() -> String {
    let variables = GUIDE.split_once("## All variables").map_or("", |(_, rest)| rest.split("\n## ").next().unwrap_or(""));
    let path = css::default_css_path();
    let now = std::fs::read_to_string(&path).ok().filter(|css| css::parse_css_with_stats(css).1 > 0 && css.len() < 16 << 10);
    let now = now.map_or("It is empty so far.".to_owned(), |css| format!("This is in it now, and stays unless I say otherwise:\n\n```css\n{}\n```", css.trim()));
    format!("{}\n\n## All variables{}\n\n## The file on this computer\n\nIt is `{}`. {now}\n\nWhat I would like to change: ", STYLE_GUIDE.trim(), variables.trim_end(), told(&path))
}

impl Desk {
    /// Follows the file of the chosen theme, so that it can be written while the app shows it.
    pub fn themes_tick(&mut self, ctx: &mut Context) {
        css::tick(ctx);
        if ctx.time - self.themes.checked < 0.5 {
            return;
        }
        self.themes.checked = ctx.time;
        let Some(id) = self.extra.theme.clone() else { return };
        let now = stamp(&file(&id));
        if now.is_none() {
            // Some editors take the file away for a moment when they save it.
            self.themes.missing += 1;
            if self.themes.missing > 4 {
                self.use_theme(ctx, None)
            }
            return;
        }
        self.themes.missing = 0;
        if self.themes.shown != now {
            if let Some(theme) = open(&id) {
                css::set_theme(theme.colors, true);
                self.themes.shown = now;
                ctx.request_repaint()
            }
        }
    }
    fn use_theme(&mut self, ctx: &mut Context, theme: Option<&Theme>) {
        self.extra.theme = theme.map(|t| t.id.clone());
        (self.themes.shown, self.themes.missing) = (None, 0);
        css::set_theme(theme.map_or_else(Default::default, |t| t.colors), true);
        self.save();
        ctx.request_repaint()
    }
    /// Writes a theme into the listener's folder. What it replaces is kept.
    fn keep_theme(&mut self, ctx: &mut Context, theme: &Theme) -> bool {
        let done = self.put_away(&theme.id).and_then(|_| Ok(std::fs::create_dir_all(folder())?)).is_ok()
            && user_data::write_settings(&file(&theme.id), theme.css.as_bytes()).is_ok();
        self.themes.looked = f64::NEG_INFINITY;
        if !done {
            ctx.toast(Some(Icon::Warning), tr("Couldn’t write to the themes folder"))
        }
        done
    }
    /// Takes a theme out of the folder. One that the gallery does not have like this may be work of
    /// the listener's own, and only moves to a folder below it.
    fn put_away(&mut self, id: &str) -> std::io::Result<()> {
        let path = file(id);
        if !path.exists() {
            return Ok(());
        }
        self.themes.looked = f64::NEG_INFINITY;
        if open(id).is_some_and(|mine| self.themes.shared(id).is_some_and(|t| t.css == mine.css)) {
            return std::fs::remove_file(path);
        }
        let removed = folder().join("removed");
        std::fs::create_dir_all(&removed)?;
        let mut names = std::iter::once(format!("{id}.css")).chain((2..).map(|n| format!("{id}-{n}.css"))).map(|n| removed.join(n));
        std::fs::rename(path, names.find(|to| !to.exists()).unwrap_or_default())
    }
    /// Takes a style sheet from anywhere, such as one dropped on the window.
    pub fn add_theme(&mut self, ctx: &mut Context, path: &Path) {
        let css = stamp(path).and_then(|_| std::fs::read(path).ok()).map(|b| String::from_utf8_lossy(&b).replace("\r\n", "\n"));
        let Some(css) = css.filter(|css| css::parse_css_with_stats(css).1 > 0) else {
            ctx.toast(Some(Icon::Warning), tr("There are no colors for Rustify in this file"));
            return;
        };
        let id = slug(&path.file_stem().unwrap_or_default().to_string_lossy());
        let id = if open(&id).is_some_and(|t| t.css != css) { free(&id) } else { id };
        let theme = Theme::read(&id, &css);
        if open(&id).is_some() || self.keep_theme(ctx, &theme) {
            self.use_theme(ctx, Some(&theme));
            self.visit(Route::Themes)
        }
    }
    fn new_theme(&mut self, ctx: &mut Context) {
        let current = self.extra.theme.as_deref().and_then(open);
        let id = free("my-theme");
        let name = tr("My theme");
        let name = id.strip_prefix("my-theme-").map_or(name.to_owned(), |n| format!("{name} {n}"));
        let theme = Theme::read(&id, &beginning(&name, current.as_ref()));
        if self.keep_theme(ctx, &theme) {
            self.use_theme(ctx, Some(&theme));
            if !cfg!(test) {
                css::open_file(&file(&id))
            }
        }
    }
    fn share_theme(&mut self, ctx: &mut Context, theme: &Theme) {
        // GitHub may ask to sign in or to make a fork first, and forget the text on the way.
        ctx.copy_text(theme.css.clone());
        ctx.toast(Some(Icon::Copy), tr("Theme copied. If the page is empty, paste it there."));
        ctx.host_commands.push(HostCommand::OpenUrl(proposal(theme).unwrap_or_else(|| SHARE.into())))
    }

    /// The versions of the interface, the themes, and the listener's own colors.
    pub fn themes_page(&mut self, ui: &mut Ui) {
        self.look_at_themes(ui.ctx);
        ui.spacing = 0.;
        page_title(ui, tr("Themes"));
        ui.space(14.);
        let w = ui.available_width().min(600.);
        let a = row(ui, skin::cards_height(w));
        if let Some(skin) = skin::cards(ui, Rect { max: vec2(a.left() + w, a.bottom()), ..a }, self.extra.skin.or(Some(Skin::Glass))) {
            self.set_skin(ui.ctx, skin)
        }
        // What is searched for in the settings hides nothing here.
        let query = std::mem::take(&mut self.v.settings_query);
        ui.space(28.);
        self.theme_filter(ui);
        ui.space(12.);
        if !css::spotify() {
            let w = ui.available_width().min(TEXT);
            ui.vertical(w, |ui| self.theme_backdrop(ui));
            ui.space(18.)
        }
        self.theme_cards(ui);
        ui.space(34.);
        self.suggest_theme(ui);
        ui.space(34.);
        section_title(ui, tr("Only for you"));
        ui.space(4.);
        let w = ui.available_width().min(TEXT);
        ui.vertical(w, |ui| {
            ui.spacing = 8.;
            para(ui, tr("Custom CSS is for small changes of your own, such as another accent color. It lies over every theme and stays on this computer."));
            ui.space(2.);
            self.own_style(ui, "");
            self.color_settings(ui, "")
        });
        self.v.settings_query = query;
        ui.space(12.)
    }
    fn look_at_themes(&mut self, ctx: &mut Context) {
        self.themes.refresh(ctx.time);
        if self.themes.load == Load::Running {
            ctx.request_repaint_after(Duration::from_millis(100))
        }
    }
    fn theme_filter(&mut self, ui: &mut Ui) {
        let a = row(ui, 32.);
        let (all, mine) = (tr("All"), tr("Installed"));
        let [wide, narrow] = [mine, all].map(|s| button_width(ui, s, 13., 26., 0.));
        let title = tr("Color themes");
        mark_heading(ui, a, title);
        text(ui, sub(a, 0., 0., a.width() - wide - narrow - 20., 32.), title, section_size(), Weight::Bold, WHITE);
        if chip(ui, "all", sub(a, a.width() - wide - narrow - 8., 2., narrow, 28.), all, 13., !self.themes.only_mine) {
            self.themes.only_mine = false
        }
        if chip(ui, "mine", sub(a, a.width() - wide, 2., wide, 28.), mine, 13., self.themes.only_mine) {
            self.themes.only_mine = true
        }
    }
    /// What lies behind the glass: the cover of the song, or the background of the theme.
    pub fn theme_backdrop(&mut self, ui: &mut Ui) {
        if css::spotify() {
            return;
        }
        let Some(b) = self.setting(ui, tr("Background of the window")) else { return };
        let mut choice = self.extra.theme_background as usize;
        let labels = [tr("From the music"), tr("From the theme")];
        if ui.in_rect("theme-backdrop", b, |ui| ui.add(Segmented::new(&mut choice, &labels).width(b.width()))).changed() {
            self.extra.theme_background = choice == 1;
            css::set_backdrop(choice == 1, true);
            self.save();
            ui.ctx.request_repaint()
        }
    }
    fn theme_cards(&mut self, ui: &mut Ui) {
        let themes = self.themes.listed();
        let w = ui.available_width();
        let cols = ((w + GAP) / (CARD + GAP)).floor().max(2.) as usize;
        let cell = (w + GAP) / cols as f32 - GAP;
        let mut act = None;
        for (n, a) in cells(ui, themes.len(), cols, vec2(GAP, 22.), cell * SHAPE + 52.) {
            if let Some(what) = self.theme_card(ui, a, &themes[n]) {
                act = Some((themes[n].clone(), what))
            }
        }
        match self.themes.load {
            Load::Running if self.themes.shared.is_empty() => {
                let a = row(ui, 84.);
                spinner(ui, a.center(), 1.)
            }
            Load::Failed => {
                ui.space(14.);
                para(ui, tr("The themes of other people could not be loaded."));
                ui.space(10.);
                if buttons(ui, "gallery", false, &[("Try Again", Icon::Undo)]).is_some() {
                    self.themes.load_again(ui.ctx.time)
                }
            }
            _ => (),
        }
        if let Some((theme, act)) = act {
            self.theme_act(ui.ctx, &theme, act)
        }
    }
    fn theme_act(&mut self, ctx: &mut Context, theme: &Theme, act: Act) {
        match act {
            Act::Open => self.go(Route::Theme(theme.id.clone())),
            Act::Use if theme.id.is_empty() => self.use_theme(ctx, None),
            Act::Use => {
                if self.themes.mine(&theme.id).is_some() || self.keep_theme(ctx, theme) {
                    self.use_theme(ctx, Some(theme))
                }
            }
            Act::Update => {
                if let Some(new) = self.themes.shared(&theme.id).cloned() {
                    if self.keep_theme(ctx, &new) {
                        self.use_theme(ctx, Some(&new))
                    }
                }
            }
            Act::Remove => {
                if self.extra.theme.as_deref() == Some(theme.id.as_str()) {
                    self.use_theme(ctx, None)
                }
                match self.put_away(&theme.id) {
                    Ok(()) => ctx.toast(Some(Icon::Trash), &tf("“{name}” was removed", &[("name", &theme.name)])),
                    Err(_) => ctx.toast(Some(Icon::Warning), tr("Couldn’t write to the themes folder")),
                }
            }
            Act::Edit => css::open_file(&file(&theme.id)),
            Act::Share => self.share_theme(ctx, theme),
        }
    }
    /// A theme among others. A press leads to its page, and the button on the picture wears it.
    fn theme_card(&mut self, ui: &mut Ui, a: Rect, theme: &Theme) -> Option<Act> {
        let (state, facts) = (self.themes.state(theme, self.extra.theme.as_deref()), self.themes.facts(theme));
        let name = theme.title();
        let (r, h) = hit_line(ui, ("theme", &theme.id), a, name);
        let mut act = r.clicked().then_some(Act::Open);
        let t = ui.ctx.animate_bool(r.id.with("on"), state.on, Tuning::SNAP).clamp(0., 1.);
        let down = press(ui, &r);
        let opacity = ui.opacity;
        if state.ahead {
            ui.opacity *= 0.45
        }
        let pic = sub(a, 0., 0., a.width(), a.width() * SHAPE).shrink(1.5 * down);
        // One's own has no pictures, so it is drawn.
        match facts.pictures().first().filter(|_| !state.own) {
            Some((_, url)) => self.photo(ui, pic, 10., url, false, |ui| picture(ui, pic, theme.colors)),
            None => picture(ui, pic, theme.colors),
        }
        let accent = css::resolve(theme.colors).accent.unwrap_or(ACCENT);
        ui.painter().stroke(pic, 10., 1., Color::white(0.1));
        ui.painter().stroke(pic.expand(3.), 13., 2., accent.fade(t.max(0.45 * h)));
        if t > 0.01 {
            let b = Rect::from_center_size(vec2(pic.right() - 16., pic.top() + 16.), Vec2::splat(20. * t));
            ui.painter().fill(b, Corner::Capsule, accent);
            ui.painter().icon(b.center(), 12. * t, Icon::Check, if luminance(accent) > 0.3 { Color::BLACK } else { Color::WHITE })
        }
        let wear = tf("Use “{name}”", &[("name", name)]);
        // It stays while the keyboard is on it.
        let near = self.over(ui, a) || [r.id, ui.make_id(("wear", &theme.id))].iter().any(|id| ui.ctx.shows_focus(*id));
        let near = ui.ctx.animate_bool(r.id.with("near"), near && !state.on && !state.ahead, Tuning::SNAP).clamp(0., 1.);
        if near > 0.01 {
            ui.opacity = opacity * near;
            let b = rect(pic.right() - 46., pic.bottom() - 46. + 6. * (1. - near), 36., 36.);
            let (r, _) = hit(ui, ("wear", &theme.id), b, &wear);
            let (gel, c) = bezel(ui, &r, Tone::Main, 1.);
            ui.painter().icon(gel.rect.center(), 18., Icon::Check, c);
            if r.hovered {
                tooltip(ui.ctx, r.id, b, &wear)
            }
            if r.clicked() {
                act = Some(Act::Use)
            }
            ui.opacity = opacity
        }
        let y = a.width() * SHAPE + 10.;
        let mut words = a.width() - 4.;
        if state.old {
            words -= 32.;
            if icon(ui, ("Update", &theme.id), sub(a, a.width() - 28., y + 3., 28., 28.), Icon::Download, tr("Update"), true) {
                act = Some(Act::Update)
            }
        }
        text(ui, sub(a, 2., y, words, 20.), name, 14.5, Weight::Semibold, WHITE);
        self.theme_author(ui, sub(a, 2., y + 21., words, 18.), theme, state, &facts, 12.5);
        ui.opacity = opacity;
        act
    }
    /// Who made a theme, in one line. Returns how wide that is.
    fn theme_author(&mut self, ui: &mut Ui, a: Rect, theme: &Theme, state: State, facts: &Facts, size: f32) -> f32 {
        let other = if theme.id.is_empty() {
            Some(tr("The colors of this version").to_owned())
        } else if state.ahead {
            Some(tf("Needs Rustify {version}", &[("version", &theme.needs)]))
        } else if theme.is_unsigned() {
            Some(tr("Your own theme").to_owned())
        } else {
            None
        };
        if let Some(s) = other {
            text(ui, a, &s, size, Weight::Regular, MUTED);
            return ui.ctx.measure(&s, size, Weight::Regular).x.min(a.width());
        }
        let by = tr("By|theme");
        let mut x = ui.ctx.measure(by, size, Weight::Regular).x + 6.;
        text(ui, sub(a, 0., 0., x, a.height()), by, size, Weight::Regular, MUTED);
        if !facts.avatar.is_empty() {
            let side = (size + 4.5).round();
            self.cover(ui, sub(a, x, ((a.height() - side) * 0.5).round(), side, side), &photo_of(facts), true, Icon::User);
            x += side + 6.
        }
        text(ui, sub(a, x, 0., a.width() - x, a.height()), &theme.author, size, Weight::Medium, muted_color().lerp(text_color(), 0.5));
        (x + ui.ctx.measure(&theme.author, size, Weight::Medium).x).min(a.width())
    }
    /// One theme: what it looks like, who made it and when.
    pub fn theme_page(&mut self, ui: &mut Ui, id: &str) {
        self.look_at_themes(ui.ctx);
        ui.spacing = 0.;
        let Some(theme) = self.themes.find(id).cloned() else {
            // The gallery may still be on its way after a start.
            if self.themes.load == Load::Running {
                let a = row(ui, 200.);
                return spinner(ui, a.center(), 1.);
            }
            if crate::ui_kit::state(ui, Icon::Palette, tr("This theme is no longer there"), "", Some((tr("Themes"), Icon::Palette))) {
                self.go(Route::Themes)
            }
            return;
        };
        let (state, facts) = (self.themes.state(&theme, self.extra.theme.as_deref()), self.themes.facts(&theme));
        page_title(ui, theme.title());
        ui.space(4.);
        let a = row(ui, 24.);
        let x = self.theme_author(ui, a, &theme, state, &facts, 14.);
        if state.on {
            let c = accent_color();
            ui.painter().icon(vec2(a.left() + x + 24., a.center().y), 15., Icon::Check, c);
            text(ui, sub(a, x + 36., 0., a.width() - x - 36., 24.), tr("In use"), 14., Weight::Semibold, c)
        }
        if !theme.about.is_empty() {
            ui.space(12.);
            let w = ui.available_width().min(TEXT);
            ui.vertical(w, |ui| para(ui, &theme.about))
        }
        ui.space(16.);
        let mut tools: Vec<(&'static str, Icon, Act)> = Vec::new();
        if !state.on && !state.ahead {
            tools.push(("Use theme", Icon::Check, Act::Use))
        }
        if state.old {
            tools.push(("Update", Icon::Download, Act::Update))
        }
        if state.own {
            tools.push(("Suggest for everyone", Icon::Share, Act::Share));
        }
        if state.here && !id.is_empty() {
            tools.push(("Edit theme", Icon::Pencil, Act::Edit));
            tools.push(("Remove theme", Icon::Trash, Act::Remove))
        }
        let labels: Vec<_> = tools.iter().map(|(label, i, _)| (*label, *i)).collect();
        if !labels.is_empty() {
            if let Some(n) = buttons(ui, "theme", !state.on && !state.ahead, &labels) {
                let act = tools[n].2;
                self.theme_act(ui.ctx, &theme, act);
                if state.own && matches!(act, Act::Remove) {
                    self.go(Route::Themes)
                }
            }
            ui.space(20.)
        }
        if state.own {
            let w = ui.available_width().min(TEXT);
            ui.vertical(w, |ui| faults(ui, &theme));
            ui.space(12.)
        }
        self.theme_pictures(ui, &theme, &facts, state.own);
        ui.space(26.);
        self.theme_maker(ui, &theme, &facts);
        ui.space(12.)
    }
    /// One picture large, and all of them in a line below it.
    fn theme_pictures(&mut self, ui: &mut Ui, theme: &Theme, facts: &Facts, own: bool) {
        let all = if own { Vec::new() } else { facts.pictures() };
        let full = ui.available_width();
        if all.is_empty() {
            let w = full.min(460.);
            let a = row(ui, w * SHAPE);
            return picture(ui, sub(a, 0., 0., w, a.height()), theme.colors);
        }
        if self.themes.view.0 != theme.id {
            self.themes.view = (theme.id.clone(), 0, 0, f64::NEG_INFINITY)
        }
        let (at, before, since) = (self.themes.view.1.min(all.len() - 1), self.themes.view.2.min(all.len() - 1), self.themes.view.3);
        let w = full.min((ui.ctx.screen.height() * 0.6).max(220.) / SHAPE);
        let a = row(ui, w * SHAPE);
        let a = sub(a, 0., 0., w, a.height());
        let (r, _) = hit(ui, "picture", a, tr("Next picture"));
        let t = if ui.ctx.theme.reduce_motion { 1. } else { ((ui.ctx.time - since) * 5.).clamp(0., 1.) as f32 };
        let opacity = ui.opacity;
        if t < 1. {
            self.photo(ui, a, 12., all[before].1, true, |_| ());
            ui.ctx.request_repaint()
        }
        ui.opacity = opacity * t;
        self.photo(ui, a, 12., all[at].1, true, |ui| ui.painter().fill(a, 12., Color::white(0.06)));
        ui.opacity = opacity;
        ui.painter().stroke(a, 12., 1., Color::white(0.1));
        let mut to = r.clicked().then_some((at + 1) % all.len());
        ui.space(12.);
        let gap = 10.;
        let small = ((w + gap) / all.len() as f32 - gap).min(150.);
        let line = row(ui, small * SHAPE);
        for (n, (skin, url)) in all.iter().enumerate() {
            let b = sub(line, n as f32 * (small + gap), 0., small, line.height());
            let version = Skin::ALL.iter().find(|s| s.0 == *skin).map_or("", |s| s.1);
            let number = all[..=n].iter().filter(|p| p.0 == *skin).count();
            let (r, h) = hit(ui, ("small", n), b, &format!("{version} {number}"));
            let t = ui.ctx.animate_bool(r.id.with("on"), n == at, Tuning::SNAP).clamp(0., 1.);
            self.photo(ui, b, 6., url, false, |ui| ui.painter().fill(b, 6., Color::white(0.06)));
            let mut p = ui.painter();
            p.fill(b, 6., Color::black(0.4 * (1. - t) * (1. - h)));
            p.stroke(b.expand(2.5), 8.5, 2., accent_color().fade(t));
            drop(p);
            if r.hovered {
                tooltip(ui.ctx, r.id, b, version)
            }
            if r.clicked() {
                to = Some(n)
            }
        }
        if let Some(n) = to.filter(|n| *n != at) {
            self.themes.view = (theme.id.clone(), n, at, ui.ctx.time)
        }
    }
    /// The author with a way to the page on GitHub, and the days of the theme.
    fn theme_maker(&mut self, ui: &mut Ui, theme: &Theme, facts: &Facts) {
        if theme.id.is_empty() {
            return;
        }
        if !theme.is_unsigned() {
            let known = !facts.avatar.is_empty();
            let name = ui.ctx.measure(&theme.author, 16., Weight::Semibold).x;
            let a = row(ui, 52.);
            let b = sub(a, 0., 0., (name + if known { 78. } else { 12. }).max(150.).min(a.width()), 52.);
            let mut h = 0.;
            if known {
                let (r, over) = hit_line(ui, "author", b, &theme.author);
                h = over;
                ui.painter().fill(b.expand2(vec2(6., 4.)), 14., Color::white(0.07 * h));
                self.cover(ui, sub(b, 0., 4., 44., 44.), &photo_of(facts), true, Icon::User);
                if r.clicked() {
                    ui.ctx.host_commands.push(HostCommand::OpenUrl(format!("https://github.com/{}", theme.author)))
                }
            }
            let x = if known { 58. } else { 0. };
            text(ui, sub(b, x, 5., b.width() - x, 18.), tr("Author"), 12.5, Weight::Regular, MUTED);
            text(ui, sub(b, x, 24., b.width() - x, 22.), &theme.author, 16., Weight::Semibold, text_color().lerp(accent_color(), h));
            ui.space(16.)
        }
        let mut lines: Vec<(&str, String)> = vec![(tr("Created|theme"), pages::day(&facts.created, true))];
        if facts.changed != facts.created {
            lines.push((tr("Changed|theme"), pages::day(&facts.changed, true)))
        }
        lines.push((tr("Version|theme"), theme.version.clone()));
        lines.retain(|(_, s)| !s.is_empty());
        let widths: Vec<f32> = lines.iter().map(|(what, s)| ui.ctx.measure(what, 12.5, Weight::Regular).x.max(ui.ctx.measure(s, 14.5, Weight::Medium).x) + 2.).collect();
        let places = flow(&widths, 36., ui.available_width());
        let a = row(ui, places.last().map_or(0., |p| (p.1 + 1) as f32 * 52. - 8.));
        for (((what, s), w), (x, line)) in lines.iter().zip(&widths).zip(places) {
            let b = sub(a, x, line as f32 * 52., *w, 44.);
            text(ui, sub(b, 0., 0., *w, 18.), what, 12.5, Weight::Regular, MUTED);
            text(ui, sub(b, 0., 19., *w, 22.), s, 14.5, Weight::Medium, WHITE)
        }
    }
    /// How a theme gets into the gallery, and what is wrong with the one that is being made.
    fn suggest_theme(&mut self, ui: &mut Ui) {
        section_title(ui, tr("Suggest a theme"));
        ui.space(4.);
        let w = ui.available_width().min(TEXT);
        ui.vertical(w, |ui| {
            para(ui, tr("Themes are for everyone. You suggest one on GitHub, and once it is accepted it appears here with your name. An AI assistant can do all of it: copy the guide and paste it there, and it asks what you would like. A finished file can be dropped on the window."));
            let shown = self.extra.theme.as_ref().and_then(|id| self.themes.mine(id)).filter(|t| self.themes.shared(&t.id).is_none_or(|s| s.css != t.css)).cloned();
            if let Some(theme) = shown {
                faults(ui, &theme)
            }
        });
        ui.space(14.);
        match buttons(ui, "suggest", true, &[("Copy guide for an AI", Icon::Sparkles), ("New theme", Icon::Plus), ("Open folder", Icon::Folder)]) {
            Some(0) => copied(ui.ctx, guide()),
            Some(1) => self.new_theme(ui.ctx),
            Some(_) => {
                let _ = std::fs::create_dir_all(folder());
                css::show_folder(&folder())
            }
            None => (),
        }
    }
    /// The style sheet that lies over every theme.
    pub fn own_style(&mut self, ui: &mut Ui, query: &str) {
        let searching = !query.trim().is_empty();
        if self.setting_switch(ui, tr("Custom CSS (hot-reload)"), self.extra.custom_css) {
            self.extra.custom_css ^= true;
            self.save();
        }
        if self.extra.custom_css && (!searching || library::settings_hit_any(query, &["Custom CSS", "CSS", "custom"])) {
            if searching {
                library::settings_mark();
            }
            let css_path = css::default_css_path();
            para(ui, &tf("CSS file: {path}", &[("path", &css_path.display().to_string())]));
            match buttons(ui, "own-style", false, &[("Open file", Icon::Pencil), ("Open folder", Icon::Folder), ("Copy guide for an AI", Icon::Sparkles)]) {
                Some(0) => css::open_file(&css_path),
                Some(1) => css::open_folder(&css_path),
                Some(_) => copied(ui.ctx, style_guide()),
                None => (),
            }
        }
    }
}
fn copied(ctx: &mut Context, guide: String) {
    ctx.copy_text(guide);
    ctx.toast(Some(Icon::Copy), tr("Guide copied, paste it into your assistant"))
}
fn photo_of(facts: &Facts) -> ImageSet {
    ImageSet { sources: vec![ImageSource { url: facts.avatar.clone(), width: None, height: None }] }
}
/// What has no effect in a theme, and what is hard to read.
fn faults(ui: &mut Ui, theme: &Theme) {
    let lost = css::unknown(&theme.css);
    if !lost.is_empty() {
        ui.space(8.);
        let some = lost.iter().take(4).map(|s| s.chars().take(60).collect::<String>()).collect::<Vec<_>>().join("; ");
        warn(ui, &tf("Without effect in “{name}”: {lines}", &[("name", &theme.name), ("lines", &some)]))
    }
    let pale = theme.pale();
    if !pale.is_empty() {
        ui.space(8.);
        let what = pale.iter().map(|(what, ..)| tr(what)).collect::<Vec<_>>().join(", ");
        warn(ui, &tf("Hard to read in “{name}”: {what}", &[("name", &theme.name), ("what", &what)]))
    }
}
fn warn(ui: &mut Ui, s: &str) {
    let l = ui.layout_text(s, &TextStyle::new(14.).wrap(ui.available_width() - 26.));
    let a = row(ui, l.size.y.max(20.));
    ui.painter().icon(vec2(a.left() + 8., a.top() + 10.), 16., Icon::Warning, Color::ORANGE);
    ui.painter().text(vec2(a.left() + 26., a.top()), &l, text_color())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn shelf() -> Vec<Rc<Theme>> {
        gallery(&shelf_of_the_repository()).expect("a gallery").0
    }

    #[test]
    fn every_shared_theme_is_fit_for_the_gallery() {
        let folder = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../themes");
        let files = std::fs::read_dir(folder).unwrap().flatten().filter(|f| f.path().extension().is_some_and(|e| e == "css")).count();
        let all = shelf();
        assert_eq!(all.len(), files, "file names have 2 to 40 small letters, digits and hyphens");
        let mut names = HashSet::new();
        let mut wrong = Vec::new();
        for t in &all {
            let mut say = |what: String| wrong.push(format!("themes/{}.css: {what}", t.id));
            if !t.css.contains("@name") || !names.insert(t.name.to_lowercase()) {
                say("needs an @name that no other theme has".into())
            }
            for (key, value) in [("@author", &t.author), ("@description", &t.about)] {
                if value.is_empty() || value == "me" {
                    say(format!("needs an {key}"))
                }
            }
            let name = |c: char| c.is_ascii_alphanumeric() || c == '-';
            if t.author.len() > 39 || !t.author.chars().all(name) {
                say(format!("@author is a user name on GitHub, which {:?} is not", t.author))
            }
            let numbers: Vec<_> = t.version.split('.').collect();
            if numbers.len() != 3 || numbers.iter().any(|n| n.parse::<u32>().is_err()) {
                say("needs an @version such as 1.0.0".into())
            }
            if !t.fits() {
                say(format!("@needs {} is newer than this Rustify", t.needs))
            }
            if t.css.len() > 16 << 10 {
                say("is larger than 16 KB".into())
            }
            if t.css.contains("url(") || t.css.contains("@import") {
                say("may not load anything".into())
            }
            for line in css::unknown(&t.css) {
                say(format!("has no effect: {line}"))
            }
            if [t.colors.bg_top, t.colors.bg_bottom].into_iter().flatten().any(|c| luminance(c) > 0.12 || c.a < 1.) {
                say("needs a dark background without transparency".into())
            }
            for (what, ratio, need) in t.pale() {
                say(format!("{what} is hard to read, {ratio:.1}:1 instead of {need}:1"))
            }
        }
        assert!(wrong.is_empty(), "\n{}", wrong.join("\n"));
    }
    /// Assistants and people only know what the guide says.
    #[test]
    fn the_guide_names_every_variable_and_no_other() {
        let is_name = |c: char| c.is_ascii_lowercase() || c == '-';
        let names = |s: &str| -> Vec<String> { s.split("--").skip(1).map(|r| format!("--{}", r.split(|c| !is_name(c)).next().unwrap())).filter(|n| n.len() > 3).collect() };
        // Commands have options that look the same.
        let text: String = GUIDE.lines().filter(|l| !l.starts_with("git ") && !l.starts_with("gh ")).collect::<Vec<_>>().join("\n");
        let known: HashSet<String> = names(&text).into_iter().collect();
        let source = include_str!("css.rs");
        let arms = source.lines().map(str::trim).filter(|l| l.starts_with("\"--") && l.ends_with("=> {"));
        let mut count = 0;
        for arm in arms {
            assert!(names(arm).iter().any(|n| known.contains(n)), "the guide says nothing about {arm}");
            count += 1
        }
        assert!(count > 25, "the arms of apply_var are not where they were");
        for name in known.iter().filter(|n| *n != "--pink") {
            let works = ["#123456", "0.5", "12px"].iter().any(|v| css::parse_css_with_stats(&format!(":root {{ {name}: {v} }}")).1 > 0);
            assert!(works, "{name} is in the guide and has no effect")
        }
        let example = GUIDE.split("```css").nth(1).unwrap().split("```").next().unwrap();
        let theme = Theme::read("night-drive", example);
        assert!(css::unknown(example).is_empty() && theme.pale().is_empty(), "{:?}", theme.pale());
        assert_eq!((theme.name.as_str(), theme.version.as_str()), ("Night Drive", "1.0.0"));
        // The short one has the same table, and no steps that lead to GitHub.
        let short = style_guide();
        assert!(short.contains("| `--accent` |") && short.contains("custom.css") && !short.contains("gh pr create"));
        assert!(guide().contains("gh pr create"));
    }
    #[test]
    fn a_new_theme_begins_with_what_is_shown() {
        let blank = Theme::read("my-theme", &beginning("Mine", None));
        assert_eq!((blank.name.as_str(), blank.author.as_str()), ("Mine", "me"));
        assert!(blank.colors.accent.is_some());
        let nord = shelf().into_iter().find(|t| t.id == "nord").unwrap();
        let copy = Theme::read("my-theme", &beginning("Mine", Some(&nord)));
        assert_eq!((copy.colors, copy.name.as_str()), (nord.colors, "Mine"));
        assert_eq!(copy.css.matches("@name").count(), 1);
    }
    #[test]
    fn names_from_outside_stay_in_the_folder() {
        for bad in ["", "a", "../evil", "a/b", "A", "nul.css", "-x", "a b"] {
            assert!(!is_id(bad), "{bad}")
        }
        assert_eq!(slug("Night Drive (2)"), "night-drive-2");
        assert_eq!(slug("..\\..\\x y"), "x-y");
        assert_eq!(slug("Ночь"), "my-theme");
        let index = br##"{"format":1,"more":2,"themes":[{"id":"../up","css":":root{--text:#fff}"},{"id":"good","css":":root{--text:#fff}","x":1}]}"##;
        assert_eq!(gallery(index).unwrap().0.iter().map(|t| t.id.as_str()).collect::<Vec<_>>(), ["good"]);
        assert!(gallery(b"{\"format\":2,\"themes\":[]}").is_none() && gallery(b"<html>").is_none());
    }
    #[test]
    fn a_theme_comes_with_its_pictures_and_its_author() {
        if std::env::var_os("RUSTIFY_FIXTURE").is_some() {
            return;
        }
        let index = br##"{"format":1,"usual":{"glass":["pictures/default/glass-1.jpg?0a1b"]},"themes":[{"id":"good","css":":root{--text:#fff}",
            "avatar":"https://avatars.githubusercontent.com/u/1?v=4&s=96","created":"2026-12-25","changed":"2026-12-26",
            "glass":["pictures/good/glass-1.jpg?12ab","https://example.com/x.jpg","../up.jpg","/up.jpg"],"spotify":["pictures/good/spotify-1.jpg?34cd"]},
            {"id":"other","css":":root{--text:#fff}","avatar":"https://example.com/me.png"}]}"##;
        let (themes, usual) = gallery(index).unwrap();
        assert_eq!(usual.glass, [format!("{BRANCH}pictures/default/glass-1.jpg?0a1b")]);
        let facts = &themes[0].facts;
        assert_eq!((facts.glass.len(), facts.spotify.len(), facts.created.as_str()), (1, 1, "2026-12-25"));
        assert!(facts.avatar.starts_with(AVATARS) && themes[1].facts == Facts::default());
        assert_eq!(facts.pictures().len(), 2);
    }
    #[test]
    fn a_theme_is_proposed_with_its_text() {
        for t in shelf() {
            let url = proposal(&t).expect("short enough");
            assert!(url.starts_with(&format!("{SHARE}?filename={}.css&message=Theme%3A%20", t.id)) && url.contains("&value=%2F%2A%2A%0A") && !url.contains([' ', '#', '\n']));
        }
        assert!(proposal(&Theme { css: "x".repeat(9000), ..Default::default() }).is_none());
    }
    #[test]
    #[ignore = "loads the gallery from GitHub"]
    fn the_published_gallery_can_be_read() {
        let (themes, _) = gallery(&download().expect("an answer")).expect("a gallery");
        assert!(themes.len() >= 11 && themes.iter().all(|t| t.fits() && t.colors != CustomTheme::default()));
    }
    #[test]
    fn a_theme_says_what_it_needs() {
        let of = |needs: &str| Theme { needs: needs.into(), ..Default::default() }.fits();
        let current = updater::CURRENT_VERSION.split('-').next().unwrap();
        assert!(of("") && of("0.1.0") && of(current) && !of("99.0.0"));
    }
}
