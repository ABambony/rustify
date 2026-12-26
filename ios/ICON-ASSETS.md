# iOS app icons

The iOS icon sets and in-app previews are generated from Rustify's existing artwork:

- **Glass** (primary): `assets/rustify_logo.png`.
- **Dark, Graphite, Silver, Midnight, Classic**: the corresponding PNGs under `assets/icons/`.

The artwork is part of the Rustify project and is distributed under the repository's [MIT license](../LICENSE), copyright Rustify contributors. No Apple Music or Spotify artwork is included.

Regenerate the checked-in assets from a repository checkout on macOS with Xcode installed:

```sh
xcrun swift scripts/build-ios-icons.swift
```

The generator resolves the original artwork relative to the script, not the current working directory or a Git ref. It uses Core Graphics and ImageIO to composite the source artwork onto matching opaque sRGB backgrounds and resize it to 1024×1024 app icons and 256×256 in-app previews. The artwork is not redrawn; iOS supplies the Home Screen icon mask. Xcode compiles the primary and five alternate sets listed in the project build settings.

To regenerate into a separate directory without changing the checked-in catalog:

```sh
xcrun swift scripts/build-ios-icons.swift --output-catalog /path/to/generated.xcassets
```

The system API `setAlternateIconName` is used for selection; the app displays the system-reported `alternateIconName`, and a failed request does not invent a new selection.
