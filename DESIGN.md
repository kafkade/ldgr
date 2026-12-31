---
name: ldgr
description: Private double-entry bookkeeping for iPhone and Mac, set as a departure board.
colors:
  accent: "#163B66"
  accent-dark: "#66A0C8"
  on-accent: "#FFFCF0"
  on-accent-dark: "#1C1B1A"
  accent-fill: "#163B66"
  accent-fill-dark: "#3D73A6"
  label-on-fill: "#FFFFFF"
  ember: "#D14D41"
  ember-text: "#AF3029"
  ember-text-dark: "#EA7A6F"
  ledger-ground: "#F6F6F4"
  ledger-ground-dark: "#111214"
  ledger-board: "#163B66"
  ledger-board-dark: "#0F2A4A"
  ledger-board-strip: "#0F2A4A"
  ledger-board-strip-dark: "#0A1E36"
  ledger-board-secondary: "#9FB6D0"
  ledger-paper: "#FFFCF0"
  ledger-ink: "#163B66"
  ledger-ink-dark: "#C9D8EA"
  ledger-muted: "#676E7C"
  ledger-muted-dark: "#9AA1AC"
  ledger-chip: "#E3ECF6"
  ledger-chip-dark: "#1E3A5C"
  lock-ground: "#163B66"
  lock-field: "#0F2A4A"
typography:
  amount-display:
    fontFamily: "SF Pro, -apple-system, system-ui"
    fontSize: "44px"
    fontWeight: 300
    fontFeature: "tnum"
  body:
    fontFamily: "SF Pro, -apple-system, system-ui"
    fontSize: "17px"
    fontWeight: 400
  body-emphasis:
    fontFamily: "SF Pro, -apple-system, system-ui"
    fontSize: "17px"
    fontWeight: 600
  amount:
    fontFamily: "SF Pro, -apple-system, system-ui"
    fontSize: "17px"
    fontWeight: 600
    fontFeature: "tnum"
  section-label:
    fontFamily: "SF Pro, -apple-system, system-ui"
    fontSize: "15px"
    fontWeight: 600
  chip:
    fontFamily: "SF Pro, -apple-system, system-ui"
    fontSize: "15px"
    fontWeight: 400
  footnote:
    fontFamily: "SF Pro, -apple-system, system-ui"
    fontSize: "13px"
    fontWeight: 400
  strip:
    fontFamily: "SF Pro, -apple-system, system-ui"
    fontSize: "13px"
    fontWeight: 500
  caption:
    fontFamily: "SF Pro, -apple-system, system-ui"
    fontSize: "12px"
    fontWeight: 400
  caption-strong:
    fontFamily: "SF Pro, -apple-system, system-ui"
    fontSize: "11px"
    fontWeight: 600
rounded:
  field-ring: "6px"
  card: "10px"
  full: "9999px"
spacing:
  2xs: "2px"
  xs: "4px"
  sm: "6px"
  md: "8px"
  lg: "12px"
  stack: "14px"
  gutter: "16px"
components:
  board:
    backgroundColor: "{colors.ledger-board}"
    textColor: "{colors.ledger-paper}"
    rounded: "{rounded.card}"
    padding: "10px 14px"
  board-strip:
    backgroundColor: "{colors.ledger-board-strip}"
    textColor: "{colors.ledger-paper}"
    typography: "{typography.strip}"
    padding: "9px 14px"
  card:
    rounded: "{rounded.card}"
    padding: "9px 12px"
  amount-field:
    textColor: "{colors.ledger-ink}"
    typography: "{typography.amount-display}"
  tag-chip:
    backgroundColor: "{colors.ledger-chip}"
    textColor: "{colors.ledger-ink}"
    typography: "{typography.chip}"
    rounded: "{rounded.full}"
    padding: "4px 10px"
  button-prominent:
    backgroundColor: "{colors.accent-fill}"
    textColor: "{colors.label-on-fill}"
  button-prominent-dark:
    backgroundColor: "{colors.accent-fill-dark}"
    textColor: "{colors.label-on-fill}"
  lock-screen:
    backgroundColor: "{colors.lock-ground}"
    textColor: "{colors.ledger-paper}"
  button-paper:
    backgroundColor: "{colors.ledger-paper}"
    textColor: "{colors.lock-ground}"
    rounded: "{rounded.full}"
  manifest-board:
    backgroundColor: "{colors.ledger-board}"
    textColor: "{colors.ledger-paper}"
    rounded: "{rounded.card}"
  button-prominent-unlock:
    backgroundColor: "{colors.accent}"
    textColor: "{colors.on-accent}"
  button-prominent-unlock-dark:
    backgroundColor: "{colors.accent-dark}"
    textColor: "{colors.on-accent-dark}"
  list-row-amount:
    textColor: "{colors.ledger-ink}"
    typography: "{typography.amount}"
  destructive-action:
    textColor: "{colors.ember-text}"
  destructive-action-dark:
    textColor: "{colors.ember-text-dark}"
---

# Design System: ldgr

<!-- impeccable:design-map -->
Name: ldgr
Colors: primary: accent #163B66; tertiary: ember #D14D41; neutral: on-accent #FFFCF0; primary: accent-dark #66A0C8; primary: accent-fill #163B66; primary: accent-fill-dark #3D73A6 (+18 more in the sidecar)
Fonts: SF Pro (amount-display, body, body-emphasis, amount, section-label, chip, footnote, strip, caption, caption-strong)
Spacing: 2xs 2px, xs 4px, sm 6px, md 8px, lg 12px, stack 14px, gutter 16px
Radius: field-ring 6px, card 10px, full 9999px
North Star: "The Departure Board".
Rules:

- The One Board Rule. A screen has at most one navy board, and it carries postings or departures, nothing else.
- The Ember Means Attention Rule. Ember marks what needs the owner: an unbalanced strip, an error, a destructive action.
- The Ember Text Rule. Ember words use Ember Text; the bright Ember is only ever the dot on navy.
- The Brand Accent Rule. Use ldgr's assets, never `Color.accentColor`, so a Mac user's system accent can't replace navy.
- The Tabular Figures Rule. Every amount, typed or shown, uses monospaced digits (`.monospacedDigit()`, or `monospacedDigitSystemFont` inside `LedgerTextField`).
- The Text Styles Rule. Sizes come from text styles and scale with Dynamic Type; the wrapped fields scale through `UIFontMetrics`.
- The Tonal Step Rule. Separate layers by tone, never by shadow: the strip is one step darker than the board, the board's row hairlines are the strip colour.
- The True Minus Rule. Shown negatives use the minus sign U+2212 (−), never a hyphen; amount parsing accepts both.
- The Ink, Not Red Rule. Amounts are ink (paper on the board) whatever their sign; direction is the sign and the arrow, never a red/green colour.
- (+1 more)
Don't:
- Don't use SwiftUI `TextField` for financial text; it can't turn off predictions and completions.
- Don't lay out transactions as a debit/credit grid or spreadsheet register.
- Don't colour amounts red or green, or use ember for anything but attention.
- Don't set text in the bright Ember on light or dark cards.
- Don't add a second navy board to a screen, or shadows to cards.
- Don't use `Color.accentColor`, or put system white on the dark-mode accent.
- Don't use Space Grotesk or IBM Plex in app UI.
Map: apps/ios/ldgr/Resources/Assets.xcassets
Code: apps/ios/ldgr/Sources/Views/Design (shared pieces: ground, Mac cards, prominent actions, night concourse, ember message, strength meter, amount and date text)
Full: .impeccable/design-full.md (read a section when you need its detail)
