# ldgr brand files

These are ldgr's name, mark, and icons. They are generated files: kafkade draws them in
its private brand repository and copies them in here. Don't edit them in this repository;
ask the maintainer for a change to the mark. CI checks every file against
[`SHA256SUMS`](SHA256SUMS).

The mark is the ember dot, then an equals sign: every debit has an equal credit, and the
books balance. Both are cut from paper on ldgr's navy tile.

## What the files are

| Folder | Files |
| --- | --- |
| `assets/` | `ldgr-icon-{light,dark,tinted}.svg`: the icon on its rounded tile, for documents, websites, and presentations; `ldgr-glyph.svg`: the single-colour mark; `ldgr-wordmark.svg`: the name alone; `ldgr-lockup-horizontal-{paper,night,navy}.svg` and `ldgr-lockup-stacked-{paper,night}.svg`: mark and name together, for light, dark, and navy backgrounds |
| `assets/app-icon/` | `ldgr.icon`: the Icon Composer document the app uses, with flat layers (the system adds the light and shadows); `ldgr-appicon-{light,dark,tinted}-1024.svg` and `.png`: 1024 px full-bleed masters with the shadows drawn in, for the web and older asset catalogs; `layers/`: the equals and the dot as separate layers, back to front |
| `social/` | `banner-github-1280x640.svg` and `.png`: the repository's social preview |
| `SHA256SUMS` | The checksum of every file above, and of the app's copies of the icon (`apps/ios/ldgr/Resources/AppIcon.icon`) and wordmark (`Wordmark.imageset`) |

## Using the logo

Do:

- write the name in lowercase: **ldgr**;
- use the files as they are, with the lockup that suits the background;
- keep at least one dot diameter clear around the icon and any lockup.

Don't:

- angle or stack the equals, or add a third bar;
- recolour the mark or the ember dot, or put a ring around the dot;
- put the light icon on a navy background (use the dark icon, as the navy lockup does);
- stretch, rotate, mirror, outline, or add effects to any file;
- set the wordmark in another typeface, in capitals, or with a capital L;
- use another kafkade app's colour as ldgr's tile;
- use the name or logo to suggest that kafkade made or endorses something it didn't.

The code is licensed AGPL-3.0-only; the name, mark, wordmark, lockups, and app icon
aren't part of that licence. [`TRADEMARKS.md`](../TRADEMARKS.md) says how they may be used.
