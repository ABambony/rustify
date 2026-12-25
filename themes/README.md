# Themes

Every `.css` file in this folder is in the gallery of the app, on its **Themes** page. There people look at
pictures of a theme, read who made it, and put it on with one click.

## Suggest one

**With an AI assistant.** Open **Themes** in Rustify, press **Copy guide for an AI** under **Suggest a
theme**, and paste it into the assistant you use. It asks what you would like, writes the theme, tries it
with you and opens the pull request. The guide is [AGENTS.md](AGENTS.md), and an assistant that can read
links only needs its address.

**By hand.**

1. Press **New theme**. A copy of the colors you have now opens in your editor, and the app changes with
   every save. [AGENTS.md](AGENTS.md) lists everything a theme can change.
2. Put your user name on GitHub after `@author`. It is shown under the theme, with your picture.
3. Press **Suggest for everyone** on the page of your theme. GitHub opens with the file filled in, and the
   theme is on your clipboard too, in case the page comes up empty. Press **Commit changes**, and GitHub
   guides you to a pull request. You can also add `themes/<name>.css` in a pull request yourself, with the
   title `Theme: <name>`.

The **Test** workflow checks that the file is complete, easy to read and has no line without effect. The
**Themes** workflow takes the pictures: they are at the end of its page, under **Artifacts**. Once the pull
request is merged, the theme is in the gallery of everybody, without a new version of the app.

To change your theme later, raise its `@version` in the same way. People who have it see an update.

## Only for yourself

A color or two that nobody else needs belong into **Custom CSS**, under **Only for you** on the same page.
It lies over every theme and stays on your computer. [CUSTOM_CSS.md](CUSTOM_CSS.md) is the guide for it.

## How it works

The app reads one file, `themes.json` on the `theme-gallery` branch, and loads the pictures next to it. The
**Themes** workflow builds both from this folder: it starts Rustify with an invented library, puts on one
theme after the other and takes a picture of a playlist, Home and the lyrics in each version of the
interface. The dates come from the history of the file.

A theme only holds colors: the app reads the variables it knows and nothing else, so a theme cannot run
code, load pictures or reach the network.
