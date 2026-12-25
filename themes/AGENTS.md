# How to make a theme for Rustify

This guide is for an AI assistant that somebody asked for a theme, and for people who write one
themselves. Rustify is a desktop app that plays Spotify. A theme gives it other colors. Themes are for
everyone: a finished one is proposed as a pull request, and once that is merged, all listeners find it
on the **Themes** page of the app, with pictures and the name of its author.

This text comes with the app, and a test compares it with what the app reads, so it always fits the
version it was copied from. Whatever is not named here has no effect.

The way there: ask, write, look, propose. Answer in the language the person writes in.

## 1. Ask first

Do not start with colors of your own. Ask this in one message, and leave out what you know already:

- **What is it about?** A mood, a place, a season, a film, a picture, or a palette that exists.
- **Which colors must be in it**, and which must not? One main color is enough.
- **What should it be called?**
- **Which version do they use**, Liquid Glass or Spotify? The theme works in both, but look at theirs
  first.
- **What is their user name on GitHub?** It is shown under the theme with their picture. `gh api user`
  knows it when they are signed in.
- **Is it for everyone?** If it stays with them, stop after step 3. If they only want one or two colors
  changed, this is the wrong guide: **Themes > Only for you > Copy guide for an AI** has the right one.

If they say "surprise me", decide yourself and tell them the idea in one sentence before you write.
Look through the other themes in [`themes`](https://github.com/Davidonchik/rustify/tree/main/themes)
too: a new one needs a name of its own and should not look like one of them.

## 2. What you need

| What | Why | Without it |
| --- | --- | --- |
| The themes folder on their computer | To save the file. **Themes > Open folder** shows it | Answer with the whole file in one code block. They save it as `name.css` and drop it on the window |
| Rustify, open and signed in, with a song on | To see the theme on real pages | Ask them to open it |
| A look at its window, by screenshots or control of the computer | To judge the colors | Ask them for screenshots of the pages in step 3 |
| GitHub, by `gh` or a browser they are signed in to | To propose the theme | They press **Suggest for everyone** on the page of the theme, which opens GitHub with the file filled in |

You need nothing from their Spotify account. Never ask for a password, a token or a code, and do not
open the other files Rustify keeps next to the themes folder.

## 3. Write it, and look at it

A theme is one CSS file with a comment in front and variables in `:root`. It only holds colors and a few
numbers. Rustify does not draw a web page: there are no elements to select, no layout, no fonts, no
images, no `url()`, no `@import`, no scripts.

```css
/**
 * @name Night Drive
 * @author your name
 * @description One short sentence about it.
 * @version 1.0.0
 */
:root {
  --bg-top: #1b1830;
  --bg-bottom: #0c0b16;
  --bg-glow: rgba(255, 90, 160, 0.22);

  --accent: #ff7ab8;
  --text: #f5eefc;
  --muted: #b3a8c9;
  --faint: #83799b;
  --ink: #160f22;

  --surface-bg: rgba(120, 100, 180, 0.22);
  --surface-border: rgba(255, 255, 255, 0.08);

  --button-active-bg: #ff7ab8;
  --button-active-color: #160f22;
  --play-bg: #ff7ab8;
  --play-color: #160f22;
}
```

- `@name` has up to 32 letters. The file has the same name in small letters with hyphens:
  `night-drive.css`.
- `@author` is a user name on GitHub, without `@`.
- `@description` says what the theme is about, in one or two sentences and up to 300 letters.
- `@version` starts at `1.0.0` and grows with every change that is proposed.

The same file colors both versions of the interface:

- **Liquid Glass**: panels of glass float over the background. By default the blurred cover of the song
  lies over the background of the theme. **Background of the window > From the theme** on the Themes page
  shows the one of the theme.
- **Spotify**: flat panels with gaps between them. The gaps have the color of `--bg-top`, and the
  panels that of `--surface-bg` over it.

Save the file in the themes folder. It appears on the Themes page at once, and **Use theme** puts it on.
From then on the app changes its colors with every save. The page of the theme lists lines without effect
and colors that are hard to read. Nothing may be left there.

Then look at these, with the background from the theme: **Home**, a **playlist** with a song playing, the
**lyrics**, the **queue**, a **menu** by right click, the **settings**. Do it in both versions. Ask
yourself:

- Is every line of text easy to read, the grey ones too?
- Does the song that is playing stand out in its list?
- Can the main button be told from the others?
- Is it still what they asked for?

Show it to them, and go on when they like it.

## All variables

Colors are `#rgb`, `#rrggbb`, `#rrggbbaa`, `rgb()`, `rgba()`, `hsl()` or `hsla()`. Every variable may
be left out, and then the look of the version stays.

| Variable | Value | What it colors |
| --- | --- | --- |
| `--bg-top` | color | Top of the window. The gaps between panels in the Spotify version. |
| `--bg-bottom` | color | Bottom of the window, Liquid Glass. |
| `--bg-color` | color or `linear-gradient(a, b)` | Both of them at once. |
| `--bg-glow` | color | A soft light at the top right, Liquid Glass. |
| `--wallpaper-opacity` | 0 to 1 | How much of the blurred cover is seen over the background of the theme, Liquid Glass. Nothing of it without this. |
| `--bg-overlay-opacity` | 0 to 1 | How much that cover is darkened, 1 is usual. |
| `--accent` | color | The current song, switches, sliders, whatever is on. |
| `--text` | color | Titles and names. |
| `--muted` | color | Second lines: artists, notes. |
| `--faint` | color | The least important text. |
| `--ink` | color | Words on a chip filled with `--text`, so nearly the background. |
| `--surface-bg` | color or `linear-gradient(a, b)` | Cards and lines on the glass. The panels of the Spotify version. Best half transparent. |
| `--surface-border` | color | The edge of cards. |
| `--surface-opacity` | 0 to 1 | Opacity of both. |
| `--button-bg` | color or `linear-gradient(a, b)` | Buttons. Without it the buttons of Liquid Glass stay real glass, which looks best. |
| `--button-bg-bottom` | color | The lower end of that. |
| `--button-hover-bg` | color | A button under the pointer, together with `--button-bg`. |
| `--button-color` | color | Words on buttons. |
| `--button-border` | color | The edge of buttons, together with `--button-bg`. |
| `--button-opacity` | 0 to 1 | Opacity of buttons. |
| `--button-active-bg` | color or `linear-gradient(a, b)` | The main button of a page or dialog. |
| `--button-active-color` | color | Words on it. |
| `--play-bg` | color or `linear-gradient(a, b)` | The round play button. |
| `--play-color` | color | The sign on it. |
| `--icon-color` | color | Icons, `--muted` otherwise. |
| `--icon-hover-bg` | color | The circle behind an icon under the pointer. |
| `--glass-tint` | 0 to 1 | From clear to milky glass, 0.22 is usual. `--glass-opacity` is an older name for it. |
| `--blur` | pixels | Blur of the glass, `28px` is usual. |

Other names are fine when `var()` uses them, such as `--pink: #ff7ab8; --accent: var(--pink);`.

## Rules for a good theme

A test checks these, and a theme that breaks one cannot join the gallery:

1. The background is dark. Lines and lights are drawn in white over it, so a light theme does not
   work.
2. `--text` has a contrast of at least 4.5:1 against the background, the panels and the cards.
3. `--muted`, `--accent`, `--icon-color`, `--button-color` and the pairs `--button-active-color` on
   `--button-active-bg` and `--play-color` on `--play-bg` have at least 3:1.
4. Nothing in the file is without effect.
5. The file is not larger than 16 KB.

And some advice:

- Take three or four colors that belong together: a dark one, one a little lighter for the cards, a
  bright one for `--accent`, and maybe a second bright one for `--play-bg`.
- Give `--muted` and `--faint` a touch of the color of the background instead of plain grey.
- Keep `--bg-bottom` darker than `--bg-top`, and `--bg-glow` below 0.35.
- Leave `--wallpaper-opacity` out, or keep it at 0.1 or less. Covers have any color, and more of them
  hides the colors of the theme.
- Set `--bg-top`, `--bg-bottom`, `--accent`, `--text`, `--muted`, `--ink`, `--surface-bg`,
  `--button-active-bg`, `--button-active-color`, `--play-bg` and `--play-color`. That is enough for a
  whole theme.

## 4. Propose it

Ask them before you publish anything in their name. Then open **one pull request with one file**:

```sh
gh repo fork Davidonchik/rustify --clone
cd rustify
git switch -c theme/night-drive
cp /path/to/themes/night-drive.css themes/
git add themes/night-drive.css
git commit -m "Theme: Night Drive"
git push -u origin theme/night-drive
gh pr create --repo Davidonchik/rustify --title "Theme: Night Drive" --body-file description.md
```

- **Title**: `Theme: Night Drive`. For a change to a theme that is there already, with the new version:
  `Theme: Night Drive 1.1.0`.
- **Description**: two to four plain sentences. What the theme is about, where its colors come from, with
  a link if it is a palette of somebody else, and that an assistant wrote it, if one did. For a change,
  what is different and why.
- Nothing else belongs into the pull request: no other files, no pictures, no changes to the app. The
  project takes the pictures for the gallery itself, in both versions of the interface, and adds the
  picture of the author and the dates.
- With Rust installed, `cargo test -p rustify themes` runs the same checks as GitHub.

Give them the link to the pull request. If a check fails there, its message names the line that is wrong:
correct the file and push again. Once it is merged, the theme is in the gallery within about half an hour.
