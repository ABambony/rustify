# Rustify UI style guide

What the interface is built on and why, so that a change fits in. Names in `code` are in `crates/rustify/src`. Numbers that are easier to feel than to argue about live in `Look` (`ui_kit.rs`); the `lab` build changes them while the app runs.

## Idea

The library comes first. Most sessions start with something already saved, so the library is the navigation: a column that never leaves, with its own search. Everything else is a page next to it, with the player floating over the page.

- **One place for each thing.** No second entry point to Search or Settings, one name for the library.
- **The page is for content.** A page starts with its title and its songs, not with a banner. At 1340 x 844 a playlist shows at least 11 songs, at 760 x 540 at least 5. `lab::walk::every_size` fails below that.
- **Side panels push the page, they never cover it.** Only menus, the DJ and dialogs float over content.
- **Quiet until needed.** Play buttons on cards, row menus and column tools appear on hover or keyboard focus.
- **One thing plays, one thing says so.** A list marks it once, with an accent name and `bars`. In a history with repeats that is the last play (`playing_now`). The pause button takes the place of the bars under the pointer.

## Layout

`Desk::layout` in `shell.rs`, in points. At 100 % a point is 1.07 pixels (`USUAL` in `main.rs`), and more on a monitor with more than 1080 points along its short side: 1.24 on QHD and 1.51 on 4K without scaling (`display_scale`). Never enlarge a single part because it looks small on a large monitor. Walks draw one pixel per point, except `every_monitor`.

| Part | Size | Behavior |
| --- | --- | --- |
| Library column | 304 wide, from 280 to what the page leaves by its edge | Folds to a 70 wide rail of covers below 940, below 1100 with a side panel open, or by hand: with its button, or by dragging the edge past the middle between the two. A press on the edge opens it again, also in a narrow window. The rail holds places and covers, nothing else: no picture, Back or Forward |
| Page | the rest | Tables stop at 2200 (`PAGE`), text at 880 (`TEXT`), covers use the full width. Every page keeps the same left edge, only Settings are centered |
| Player | 76 high, up to 980 wide | Below 860 the volume moves into the menu, below 620 Lyrics and Queue do, and below a 560 wide page it becomes two lines, 104 high |
| Side panel | 304 wide | Queue, Lyrics and Details share it; Devices and Audio output open in it from the menu |

The edge never takes the page below 420 (`PAGE_MIN`), the narrowest one anywhere. `shelf_at` turns a dragged width into what the library becomes.

The menu next to the name of the library sorts it (`LibrarySort`) and picks one of four views (`LibraryView`): a compact or a default list, a compact or a default grid. Pinned entries stay on top in every order. An entry without the date or creator an order goes by keeps its place after those that have one. All views fit any width, so the edge and the view never depend on each other.

Margins and gaps are 12, panel corners 26. The player lies on content, so a scroll area leaves room for it at the bottom (`insets` in `Desk::content`), and rows under it must not react to the pointer (`Desk::over`).

## Color and contrast

- `WHITE` for titles and values, `MUTED` for everything secondary, `ACCENT` (violet) for what is playing or selected, `PINK` only for likes. `FAINT` is for labels on dark glass and never sits on the backdrop.
- The accent means state. Do not use it for decoration or for a button that is merely important; the one main action of a view is the light `play` or `pill(.., true)`.
- The backdrop is the blurred cover, so it can be any color. `Look::light` (54) caps how bright it may get, which keeps `MUTED` at 4.5:1 or better even on a tile over a white cover. Text that is new on the backdrop has to pass on `27-light-cover.png`.
- In the equalizer white is what you set and violet is what plays. Nothing else there has a color.
- The DJ keeps its blue, but its button stays pale until the DJ is open, speaks or is pointed at.

## Type

| Use | Size and weight |
| --- | --- |
| Page title | 30 bold, `page_title` |
| Section title | 20 bold, `section_title` |
| Name in a row or on a card | 14 to 15 semibold |
| Second line, facts | 12.5 to 13 regular, `MUTED` |
| Running text | 14 regular, `para` |
| Column headers | 12 medium, `MUTED` |

Sentence case everywhere. Facts are joined with commas: `Album, Vera Lund`, `34 songs, 2 hr 7 min`. A fact that is unknown is left out together with its comma. No dots, dashes or icons as separators.

## Covers

- Corners come from `cover_radius`: 5% of the width, between 6 and 20. Spotify prints labels into the corners of its own mixes, and larger corners cut them off. `Daily Mix 5` in the lab has such a cover.
- Artists and people are circles, everything else is square. The compact grid (`entry`: top of Home, Recents) is square for artists too, so it keeps one left edge.
- A cover that is missing shows an icon on a gradient, never an empty box.
- Which file is loaded is up to `Art::picture`: by the longer side in physical pixels and the artwork quality from Settings. Do not call `ImageSet::pick` to draw a cover. Low never enlarges a file more than 2.5 times, Highest loads the original above 230 points, and small rows are the same in Default and Highest.

## Controls

Use what `ui_kit.rs` has before drawing something new: `icon`, `play`, `pill`, `action`, `chip` (a choice in a line of choices), `state`, `skeleton`, `cells` (a grid), `clamp` (text cut to a number of lines), `beside` (a tooltip), `right`, `center`. Songs are always `Desk::rows`, covers are `Desk::tile` in shelves and grids and `Desk::entry` in the compact grid.

- `hit` takes a label: it is the name for screen readers and for the lab walks. A control without a name fails `every_page`.
- `icon` shows its label as a tooltip. In the rail use `beside`, which puts it to the right and off the neighbor.
- The spectrum is the mark of the app: five capsules for each band, the third on its frequency. It shows real samples or rests as dots, and never moves on its own.
- A plot lies straight on its panel, without a fill, a border or a glow.
- Switches are `ACCENT` when on (`setting_switch`). There is no green.
- Click targets are at least 30 high, in the player 34 to 36.

## States

Every page has four, and all four are designed:

- **Loading:** `skeleton` in the shape of the page. No spinner in the middle of a page.
- **Empty:** `state` with what is missing and the next step as a button: `No songs here yet`, `Find songs`.
- **Failed:** `state` with the reason and `Try again` right below it, never in another corner.
- **Broken data:** the row stays and says `Untitled`; a missing duration is `–`.

Text for people: what happened, then what to do. No error codes, no internal ids. A playlist owner is shown by name; Spotify also sends a generated username, which is only good for links (`owner_id`).

## Motion

- `Tuning::SNAP` for hover and selection, `PRESS` for pressing, `SLIDE` in `shell.rs` for panels. Pages and the flying cover take 0.26 s.
- Motion explains where something came from: a cover flies from its card to the head of the page and back, a panel slides from its edge. Nothing moves only to look alive.
- Everything can be interrupted and reversed halfway. Never wait for an animation before taking the next input.
- Nothing the listener sees waits for the network: on quit the window goes first.
- `theme.reduce_motion` turns movement off and `Quality::Low` saves energy. New motion has to respect both.

## Input

- Everything works without a mouse, with a visible focus ring. Arrows move inside the library list, Tab moves between groups.
- Esc closes one thing per press, the topmost first. The order is in `Desk::escape`; anything new that opens has to be added there.
- Shortcuts are in `Desk::keys` and listed in Settings by `SHORTCUTS` (`library.rs`). Change both.
- Shift with the arrows seeks 5 seconds (`Desk::seek_by`), also when held. Ctrl S shuffles and Ctrl R repeats, except while the DJ decides the order.
- Zoom has seven steps, 70 to 130 % (`ZOOM`), the same in Settings and for Ctrl + and − (`Desk::rescale`). The layout never notices: a zoomed window is one with fewer or more points, and it stops at the smallest window the layout is made for (`MIN_SIZE`).
- Typing filters the library at once and searches Spotify after 0.31 s. A pasted Spotify link opens right away. The magnifier next to the library searches only there, folders included, and leaves the page alone.
- Scroll bars are hidden on purpose (`theme.scroll_bars`). Edges fade to show that there is more, and shelves have arrows.

## Do not

- Add a control to the player bar. It is full; the menu behind `…` is the place.
- Put a card inside a card, or a border around something that spacing already separates.
- Hide a control behind a sideways scroll. Bars are hidden, so a mouse would not get there: wrap the line (`flow`), or add arrows as shelves have.
- Truncate a title while there is free space next to it.
- Hard-code a size that `Look` has.
- Do work per frame that grows with the library. Lists lay out only what is in view, and `Found` caches the filter.
