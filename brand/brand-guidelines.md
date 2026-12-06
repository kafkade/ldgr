# ldgr — Brand Guidelines

ldgr is a kafkade app. It shares the kafkade app system with its siblings
[brega](https://github.com/kafkade/brega/blob/main/brand/brand-guidelines.md),
[toku](https://github.com/kafkade/toku/blob/main/brand/brand-guidelines.md), and
[fond](https://github.com/kafkade/fond/blob/main/brand/brand-guidelines.md): the
Flexoki palette, Space Grotesk and IBM Plex, a flat mark on the rounded tile, and
the ember dot as the family signature. Each app owns one colour; ldgr's is navy.

Open [preview.html](preview.html) in a browser to see every variation side by
side.

## The mark

The ember dot followed by an equals sign: the oldest rule of bookkeeping. Every debit
has an equal credit, and the books always balance.

- **The equals** is two horizontal bars of the family's 96-unit stroke with round caps,
  32 units apart. Always two, always horizontal.
- **The dot** is the kafkade signature, bare as in brega. Like brega, the dot leads and
  the shape runs to the right: dot, then arrow; dot, then equals.
- Navy is a dark tile, so the dot is the bright ember (`#D14D41`) in every appearance.

## Name

- Always lowercase: **ldgr**, including the wordmark and the app's display name.
- The endorsement line is **by kafkade**, set in IBM Plex Mono.

## Colour

| Name | Hex | Role |
| --- | --- | --- |
| Navy | `#163B66` | Light tile. ldgr's own colour (Flexoki blue-800). |
| Light blue | `#66A0C8` | Equals on the dark tile. |
| Ember, dark | `#D14D41` | The dot, in every appearance (navy is a dark tile). |
| Ember | `#AF3029` | kafkade's accent on light backgrounds; not used in the icon. |
| Night | `#1C1B1A` | Dark tile; wordmark on light backgrounds. |
| Paper | `#FFFCF0` | Equals on navy; light background; wordmark on dark. |

Paper on navy is 11 : 1, the boldest of the kafkade apps. The bright dot on navy is
2.6 : 1, about the same as brega's dot on yellow (2.7 : 1), so it needs no ring. Figures
come from `tools/contrast.py`; every app's tile colour and measured contrast are in the
[colour registry](https://github.com/kafkade/brand/blob/main/docs/colour-registry.md).

## Typography

- **Wordmark:** Space Grotesk SemiBold, tracking −0.02em, outlined in the SVGs so
  it renders without the font installed.
- **Display:** Space Grotesk. **Body:** IBM Plex Sans. **Labels and code:** IBM
  Plex Mono.
- In the app, use the platform system fonts for interface text and keep the brand
  faces for marketing surfaces.

## Variations

| Use | File |
| --- | --- |
| App icon, light (default) | `assets/ldgr-icon-light.svg` |
| App icon, dark | `assets/ldgr-icon-dark.svg` |
| App icon, tinted | `assets/ldgr-icon-tinted.svg` |
| App icon, dimensional finish (marketing only) | `assets/ldgr-icon-dimensional.svg` |
| Single-colour glyph (menu bar, templates, favicons on busy backgrounds) | `assets/ldgr-glyph.svg` |
| Wordmark only | `assets/ldgr-wordmark.svg` |
| Horizontal lockup, light backgrounds | `assets/ldgr-lockup-horizontal-paper.svg` |
| Horizontal lockup, dark backgrounds | `assets/ldgr-lockup-horizontal-night.svg` |
| Horizontal lockup, on navy | `assets/ldgr-lockup-horizontal-navy.svg` |
| Stacked lockup, light / dark | `assets/ldgr-lockup-stacked-paper.svg`, `assets/ldgr-lockup-stacked-night.svg` |
| GitHub social preview | `social/banner-github-1280x640.png` (upload in repository settings) |

`ldgr-icon-*.svg` include the rounded tile and are for documents, websites, and
presentations. Use the full-bleed sources below for the real app icon.

## App icon

`assets/app-icon/` holds full-bleed squares with no rounded corners and no
transparency; iOS and macOS apply the mask:

- `ldgr-appicon-{light,dark,tinted}-1024.svg` and `.png`: one 1024×1024 image per
  iOS 26 appearance.
- `layers/equals.svg` and `layers/dot.svg`: separate foreground layers for Icon
  Composer (`.icon`), with navy `#163B66` as the background fill. Let the system add
  the Liquid Glass highlights; don't bake shadows or gradients into the layers.

`build.py` also writes the app's Icon Composer document,
`apps/ios/ldgr/Resources/AppIcon.icon`, from these layers and the colours above;
regenerate it with the other assets. CI checks that its layers match `layers/`. In
the tinted appearance the system draws the tile, so only the equals and dot carry the
tinted master's values.

In the app, the accent colour is navy `#163B66` in light mode and light blue `#66A0C8`
in dark mode.

## Clear space and minimum size

- Keep at least one dot diameter clear around the icon and around any lockup.
- The icon holds down to 16 px. Below 24 px in a lockup, drop "by kafkade".

## Don't

- Angle, stack, or add a third bar to the equals; it is always two horizontal bars.
- Recolour the dot, put a ring around it, or use the darker ember on navy.
- Put the light icon on a navy background (use the dark icon, as in the navy lockup).
- Use brega's yellow, toku's teal, or fond's olive as ldgr's tile.
- Set the wordmark in another typeface, in capitals, or with a capital L.
- Stretch, rotate, outline, or add effects to any asset.

## Rollout

Applying the brand is tracked in two milestones:

- [Brand rollout](https://github.com/kafkade/ldgr/milestone/22): app icon and accent
  colour (#401), onboarding, unlock, and the privacy cover (#402), and the dormant
  watch, widgets, web, and CLI when they return (#403).
- The website, ldgr.kafkade.com, is built in
  [kafkade/app-sites](https://github.com/kafkade/app-sites) (milestone
  [ldgr.kafkade.com](https://github.com/kafkade/app-sites/milestone/1)) alongside the
  other kafkade app sites. Linking it from this repo stays here (#410).
- Rules shared by every kafkade app live in [kafkade/brand](https://github.com/kafkade/brand).

## Regenerating

Every SVG and `preview.html` is generated by [build.py](build.py), which outlines
the wordmark from the fonts in `fonts/`. Edit `build.py` rather than the outputs,
then run from the repository root:

```sh
python3 -m venv /tmp/ldgr-brand
/tmp/ldgr-brand/bin/pip install -r brand/requirements.txt
/tmp/ldgr-brand/bin/python brand/build.py
```

PNGs are exported from the SVGs at their native size (1024×1024 for app icons,
1280×640 for the banner) with any SVG renderer, for example
`rsvg-convert -w 1024 in.svg -o out.png`.

## Licensing

- The ldgr name, mark, and wordmark identify kafkade's app. The repository's
  Apache-2.0 and AGPL-3.0 licences cover the code and do not grant trademark rights
  (Apache-2.0 §6). Use the assets to
  refer to ldgr; don't use them for other products or in ways that suggest
  endorsement.
- The fonts in `fonts/` are distributed under the SIL Open Font License 1.1
  (`fonts/OFL-*.txt`).
