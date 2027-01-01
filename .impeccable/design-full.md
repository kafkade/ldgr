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

## Overview

**Creative North Star: "The Departure Board".**

ldgr sets money like a station departure board: a light grey concourse of white cards, and one navy board where the figures that matter are posted in paper-coloured type. The board carries the postings; under it, a darker strip states in words whether the books balance. Everything else is native Apple: SF type, system pickers, sheets, inspectors and toolbars, Dynamic Type and Dark Mode. It must read as a competent app, never as a spreadsheet or a debit/credit grid.

The world is applied to the Transactions surfaces (list, entry sheet, Mac inspector), statement and journal import (setup, review with its manifest board, payee rules and CSV profiles), export, Reports, and, since spec 005, the vault's screens (creation, the recovery code, recovery unlock, new and changed master password, new recovery code, the store-problem screen), Settings, and the accounts screens (the account tree, the register, the account form, opening balances, commodities and prices); the conflict-review buttons use the accent with its On Accent label. Shared pieces live in `apps/ios/ldgr/Sources/Views/Design/` (see Components › Shared pieces). Since spec 008 the Dashboard that names the world is built (see Components › The Dashboard); its forecast and "Next due" rows wait for scheduled payments, after the alpha.

The colour assets and their light/dark values live in `apps/ios/ldgr/Resources/Assets.xcassets`; the frontmatter mirrors them, with `-dark` keys for the dark appearance.

**Key Characteristics:**

- Light grey ground, white grouped cards, one navy board per editor.
- Balance stated in words with a dot; colour is never the only signal.
- Every amount in tabular figures; negatives with the true minus sign.
- System font, system controls, platform containers (sheet on iPhone, inspector on Mac).
- Financial text fields never feed autocorrect, predictions or the keyboard's dictionaries.

## Colors

Navy and paper carry the system; grey holds the room; ember appears only when something needs attention.

### Primary

- **Navy** (`accent`, `ledger-board`, `ledger-ink`): ldgr's own colour (`AccentColor`). The fill of the board, the colour of amounts on light surfaces, and the fill of the Unlock and conflict-resolution buttons. In Dark Mode the accent becomes **Light Blue** (`accent-dark`), the board deepens to `ledger-board-dark`, and ink turns to the pale `ledger-ink-dark` so amounts stay readable on dark cells.
- **Accent Fill** (`accent-fill`, `accent-fill-dark`): the Mac prominent-button fill (inspector Save, sheet Add and Save) with the system white label: navy in light (11.3:1), a deeper blue in dark (5.0:1), because white on the dark-mode accent would be about 2.8:1.
- **Board Strip** (`ledger-board-strip`): the darker navy band under the board that holds the balance line, and the hairline between board rows.
- **Board Secondary** (`ledger-board-secondary`): light blue for everything secondary on the board: From/To labels, account kinds, the arrow, "Split into more postings…", "Add posting", the sign button, inferred amounts and the balanced dot. Same value in both appearances (5.4:1 on the light board, 7:1 on the dark one).

### Tertiary

- **Ember** (`ember`): the kafkade signature, as a mark only: the unbalanced dot on the navy strip (3.3:1 light, 3.9:1 dark, a non-text mark).
- **Ember Text** (`ember-text`, `ember-text-dark`): ember as words on light and dark cards: the error label, tag errors and Delete Transaction… (6.4:1 on white, 6.1:1 on dark cells). The darker light value is the brand's ember for light backgrounds.

### Neutral

- **Concourse Grey** (`ledger-ground`, `ledger-ground-dark`): the screen ground behind the iPhone list and form, and the Mac list, sheet and inspector (scroll backgrounds are hidden so it shows).
- **Paper** (`ledger-paper`): all primary text on the board and strip (11:1 on the light board).
- **Lock Ground** and **Lock Field** (`lock-ground`, `lock-field`): the unlock screen's navy and its field and disabled-button tone. Unlike the board assets they keep one value in both appearances, so the locked screen is the same navy whatever the system appearance (the screen asks for the dark scheme only for a light status bar, caret and system controls).
- **On Accent** (`on-accent`, `on-accent-dark`): the label on an `AccentColor` fill (conflict resolution): paper in light, night on the dark-mode light blue. Not used on the transaction surfaces.
- **Muted** (`ledger-muted`, `ledger-muted-dark`): list subtitles, the "Pending" mark and report headings (5.1:1 on white, 4.7:1 on Ledger Ground).
- **Chip Tint** (`ledger-chip`, `ledger-chip-dark`): tag chip fill, with ink text (9.5:1 light, 8:1 dark).
- Card fills are system colours, not assets: grouped cells on iPhone, `controlBackgroundColor` with a 50% `separatorColor` hairline on the Mac.

### Named Rules

**The One Board Rule.** A screen has at most one navy board, and it carries postings or departures, nothing else. Details, notes and tags sit on white cards.

**The Ember Means Attention Rule.** Ember marks what needs the owner: an unbalanced strip, an error, a destructive action. Never a fill, a decoration or a sign colour.

**The Ember Text Rule.** Ember words use Ember Text; the bright Ember is only ever the dot on navy. Body-size ember text must reach 4.5:1 on its card in both appearances.

**The Brand Accent Rule.** Use ldgr's assets, never `Color.accentColor`, so a Mac user's system accent can't replace navy. A prominent fill is either Accent Fill with the system white label, or the accent with `Color.onAccent`; never system white on the dark-mode accent. That covers every Mac default button (`.macDefaultAction()` / `.ledgerDefaultAction()`) and a segmented picker's selected segment on the Mac (`.ledgerSegments()`), whose white label is about 2.8:1 on the system accent in dark mode and 4.8:1 on Accent Fill.

## Typography

**Display Font:** SF Pro (system), via Dynamic Type text styles
**Body Font:** SF Pro (system)
**Label/Mono Font:** none; figures use SF's monospaced digits, not a mono face

**Character:** one native family in light, regular, medium and semibold; hierarchy comes from size and weight, and figures line up in columns. Space Grotesk and IBM Plex stay on marketing surfaces (brand guidelines).

### Hierarchy

- **Amount display** (light 300, 44 pt scaled from Large Title on iPhone, 34 pt on Mac, tabular): the figure in the entry sheet's Amount card, in ink, sized to its content and centred with its commodity.
- **Body emphasis** (semibold 600, 17 pt): payees in the list, account names on the board.
- **Amount** (semibold 600, 17 pt, tabular): amounts in list rows (ink) and on the board (paper).
- **Body** (regular 400, 17 pt): form fields and rows.
- **Section label** (semibold 600, 15 pt Subheadline, secondary): Mac section headers ("Postings", "Note and tags").
- **Chip** (regular 400, 15 pt Subheadline): tag chips.
- **Footnote** (regular 400, 13 pt): list subtitles, the "Amount" label, commodity on board rows.
- **Strip** (medium 500, 13 pt): the balance sentence.
- **Caption** (regular 400, 12 pt): From/To labels, account kinds, saved-date notes.
- **Caption strong** (semibold 600, 11 pt): the "Pending" mark in list rows.

### Named Rules

**The Tabular Figures Rule.** Every amount, typed or shown, uses monospaced digits (`.monospacedDigit()`, or `monospacedDigitSystemFont` inside `LedgerTextField`).

**The Text Styles Rule.** Sizes come from text styles and scale with Dynamic Type; the wrapped fields scale through `UIFontMetrics`. No fixed point sizes in app UI.

## Layout

**iPhone.** A tab bar holds the sections. Transactions is an inset grouped list on the ground, grouped by month ("December 2026"). Tapping a row opens the editor in a sheet: inline title, Cancel and Add (or Save). The sheet is a grouped `Form` with its scroll background hidden; the board is built from form rows whose row background is the board colour, the strip is the last row, and separators are tinted with the strip colour. Order: Amount card, board, details (Payee, Date, Status), Note and tags, error, Delete.

**Mac.** A split view with a sidebar. Transactions shows the list with the editor in a native inspector beside it (340 pt min, 380 ideal, 520 max), with Revert and a prominent Save (⌘S) in the toolbar. The inspector puts details first, then the postings board (always as posting rows), then Note and tags and Delete. New transactions open a sheet (at least 760 pt wide, 440 pt tall) in two equal columns: the Amount card and board on the left; details, note and tags on the right, so nothing scrolls. Its Add (or Save) is the prominent Accent Fill button. Padding is 16 pt around, 14 pt between cards, 16 pt between columns.

**Rhythm.** Card rows pad 12 × 9 pt; board rows 14 × 10 pt; the strip 14 × 9 pt; chips 10 × 4 pt on the Mac (10 pt leading on iPhone, where the remove target sets the height) with 6 pt between them, wrapping.

**Dynamic Type.** At accessibility sizes, rows stack instead of squeezing: on the board the amount goes under the account name, and in the list the amount goes under the payee and subtitle, with the payee allowed two lines and the subtitle unlimited.

## Elevation & Depth

Flat. Depth is tonal: ground, then white cards, then the navy board, then the darker strip under it. There are no shadows; Mac cards carry a hairline instead. The only glass is what the system draws for tab bars, toolbars and sheet chrome.

**The Tonal Step Rule.** Separate layers by tone, never by shadow: the strip is one step darker than the board, the board's row hairlines are the strip colour.

## Shapes

Gently rounded: cards and the board share a 10 pt radius (on iPhone, the system's grouped section shape). Tag chips are capsules. On the Mac, `LedgerTextField` turns AppKit's focus ring off (it hugs the borderless field and clips its text) and draws its own: a 1.5 pt stroke at 70% opacity of the style's ring colour (the accent on cards, board secondary on the board), 6 pt radius, 5 pt outside the field horizontally and 4 pt vertically. A label or icon beside a field keeps 11 pt from it (`LedgerTextField.ringClearance`) so the ring clears it.

## Components

### Shared pieces (`Views/Design/`)

Screens use these rather than styling themselves (spec 005):

- **Ground:** `.ledgerGround()` puts Concourse Grey behind a list, form or scroll view; `.ledgerForm()` adds the grouped form style on the Mac, whose default columns style clips labels and shows placeholders as labels. On the Mac, a grouped form keeps the system's section fill (SwiftUI can't make it white; spec 005 D10); screens that need white cards lay out `MacCard`s themselves.
- **Mac cards:** `MacCard` (control background, 10 pt radius, 50% separator hairline, 12 × 9 pt rows) and `MacSectionHeader` (Subheadline semibold, secondary); `MacRowLabeledContentStyle` and `MacRowSwitchStyle` put a card row's value or switch at its trailing edge, as a grouped form does.
- **Prominent actions:** `ProminentFormButtonStyle` on iPhone, `.ledgerDefaultAction()` / `.macDefaultAction()` on the Mac, `PaperButtonStyle` on the navy, and `PrimaryActionLabel` for the title or "Saving…" with a spinner (see Buttons).
- **Night concourse:** `NightConcourse` (see The Night Concourse), with `.lockField()`, `lockPrompt(_:)` and `NightLabel`.
- **Messages:** `EmberMessage`, an error or attention message as one accessibility element whose label is the message: icon and text in Ember Text on day screens; paper text after an ember dot on the navy.
- **Strength:** `StrengthMeter`, the password's strength in words ("Too short", "Too easy to guess", "Good", "Strong") with four segments that only repeat them: ink on day screens with a weak word in Ember Text, paper on the navy with an ember dot when weak. No green or orange.
- **Figures and dates:** `AmountText` shows a `CommodityAmount` as `shown(_:)` (the true minus, tabular, semibold, ink or paper, the commodity optionally muted); `CivilDateText` shows a civil date as "Dec 10" in lists and registers and "Dec 1, 2026" where nothing else on screen gives the year. `display(_:)` stays the exact text for VoiceOver labels and tests.

### Buttons

- **Prominent (iPhone forms):** a form's primary action (Continue, Save, Save and Continue, Open Vault, Confirm and Create Vault) is a full-width row in Accent Fill with the white label, 50 pt tall, 12 pt radius. Unavailable, it steps down to Chip Tint with a Muted label, and the reason is written nearby ("Passwords don't match", the strength word, "30 of 30 characters"). iPhone sheets otherwise keep the system's toolbar buttons.
- **Prominent (Mac sheets):** the primary action is the sheet's default button in its bottom bar, beside Cancel: bordered prominent in Accent Fill with the system white label, on Return. Never a grey bar inside the form.
- **Prominent (Mac transactions):** system bordered prominent tinted Accent Fill, default white label. Used for the inspector Save (⌘S) and the sheet's Add or Save. iPhone sheets keep the system toolbar buttons.
- **Prominent (conflict resolution):** bordered prominent tinted `brandAccent`, label in `onAccent`, falling back to secondary while disabled.
- **Paper (unlock):** a full-width paper capsule with a semibold Lock Ground label, 50 pt tall. Disabled, it steps down to Lock Field with a board-secondary label, so the state reads in tone and words.
- **Toolbar and form actions:** system buttons (Cancel, Add, Revert). Board actions ("Split into more postings…", "Add posting", sign toggle, remove posting) are borderless in board secondary.
- **Destructive:** "Delete Transaction…" is a borderless Ember Text action at the end of the editor and always asks first ("Delete this transaction?", "This can't be undone").

### Chips

- **Tag chip:** capsule in chip tint, ink text, `key: value` or `key`, with an `xmark.circle.fill` remove button (a 44 pt target on iPhone, which sets the chip's height there). One accessibility element per chip, "Tag key: value", with a Remove action. A tag too long for the line wraps, keeping its remove button.

### Cards / Containers

- **Corner style:** 10 pt (system grouped sections on iPhone).
- **Background:** system cell colour; Mac `controlBackgroundColor`.
- **Border:** Mac only, a 50% separator hairline; dividers between rows.
- **Internal padding:** 12 × 9 pt per row.

### Inputs / Fields

- **LedgerTextField:** every field that takes financial text (payee, amount, commodity, note, tag) wraps `UITextField` / `NSTextField` with autocorrection, spell checking, predictions, completion, smart quotes, dashes and insert/delete, and data detection off, no text content type, and `.privacySensitive()` (release-alpha N-03). Kinds: words (sentence caps), amount (decimal keypad), code (no caps). Borderless, no fill; style (size, weight, alignment, asset colour, placeholder colour, italic placeholder, ring colour) is set through its `Style`.
- **Pickers:** account, date and status use system menus and pickers. The account picker lists active accounts grouped by type; its label is the account name in body emphasis (paper, or board secondary for "Choose account").

### Navigation

- iPhone: tab bar and sheets; swipe or long-press to delete a row. Mac: sidebar, inspector, toolbar with ⌘N / + for new, ⌘S to save; switching rows with unsaved changes asks Save / Discard Changes / Keep Editing.

### The Board (signature)

The navy panel that carries money. Simple mode shows From (amount with a leading −) and To with an arrow between, then "Split into more postings…". Split mode shows one row per posting: account picker, account kind in caption, a ± sign button (the decimal keypad has no minus), the amount trailing in semibold paper, and the commodity in footnote. A blank amount that Rust can infer shows its value as an italic light-blue placeholder followed by the word "inferred". "Add posting" closes the rows.

### The Balance Strip (signature)

The last band of the board. A dot (an SF Symbol in the text's font, so it scales and sits on the first line when the text wraps) and one sentence computed in Rust: "Balanced", "Balanced · one amount inferred: −1950.00 USD", "Doesn't balance: off by 12.50 USD", or "Choose an account for every posting". The dot is board secondary when balanced and ember when not; it is hidden from VoiceOver, and the sentence carries the state.

### The Night Concourse (unlock, vault creation, new password after recovery)

The screens before the ledger opens share the night concourse: Unlock, vault creation and the new master password after a recovery-code unlock (spec 005 D1). Creation adds "Create Your Vault" under the wordmark and its fields under board-secondary labels ("Vault Name", "Master Password"), with the strength meter and messages in their night forms and a paper Continue. On the Mac the window draws no title over the navy; the wordmark names the app. The recovery-code and recovery-unlock sheets over it stay day sheets (D7): instruction on the ground, the code on a white card in ink.

The locked screen is the one place navy is the ground: Lock Ground edge to edge, with no bar band. Centred, at most 420 pt wide: the glyph (`BrandGlyph`, the brand's cut-paper ember dot and paper equals with the app icon's light and shadows), the wordmark (the template `Wordmark` brand image, tinted paper), "Locked. Enter your master password." in board secondary, then the password field (Lock Field, 10 pt radius, paper text and caret, board-secondary placeholder), the paper Unlock button and, when device unlock is on, a borderless board-secondary Face ID / Touch ID action with a 44 pt target. Nothing from the ledger appears. At large text it scrolls rather than squeezing.

### The Manifest Board (statement and journal import)

The import review's one board, at the top: the route ("checking-december.csv → Checking · USD") in board secondary, then three figures for what's checked (To import, Money out with −, Money in with +), labels in caption board secondary and figures in title semibold paper, padded to the rows' decimal places. Its strip states readiness in words: "1 possible duplicate needs a choice" (ember dot), "Ready to import 2" or "Nothing checked to import" (board-secondary dot), adding unreadable rows ("· 1 row can't be read"). On iPhone it scrolls as the first row of the inset grouped list; on the Mac it sits above a grouped form. At accessibility sizes the figures stack.

Below it, white cards in sections: Possible Duplicate(s) (each with "looks like …" and an Import / Skip segmented choice, none chosen until the owner picks), New and Already Imported (a check toggle, then the transaction list row's grammar: payee in body emphasis, "Dec 6 · Unknown ← Checking" in muted footnote, the amount trailing in ink signed by direction), and a "Change account" menu that also offers "Always Use … for This Payee" (a payee rule). Rows that can't be read are listed by line. The import setup is a grouped form on the ground: file, account and currency, columns (pickers whose chosen value shows only the column heading), and format.

Journal review uses the same board with a file-to-vault route and figures for Transactions, New accounts and Prices. The strip says whether the journal is ready or whether problems block the whole import. Below it, problems are shown by line, with expected and actual balances for failed assertions; separate sections explain likely duplicates and list account and commodity changes.

### The Dashboard (spec 008)

The first screen after unlock, on the ground, at most 1100 pt wide. iPhone: the glyph and "ldgr" with "December · day 5" in muted footnote, then one column. Mac: the date alone (the sidebar names the app), the hero across the top, Next due beside Recent, and four tiles a row. At accessibility sizes everything is one column.

- **Hero card:** "Net worth" in muted caption over one title-size figure per commodity (the commodity muted), never converted; the change trailing ("+1,375.58 USD", the true minus, unsigned when zero) over "this month". Under them "Checking through December" in muted footnote and the chart.
- **The chart:** the followed account's balance as a solid 2.5 pt ink step line, from the balance the month opened with to today's end; the x-axis spans the month. Today is the one Ember point, labelled "Today"; the lowest day has an ink point labelled "Lowest 4,820.15 · Dec 1". Nothing is drawn after today: no dashes, no forecast, no bill markers until scheduled payments exist. A day whose balance can't be read breaks the line, and a muted note says why or which commodities aren't drawn. VoiceOver reads the chart as one sentence, with each day in its chart details.
- **Next due board:** the screen's one board. A header row in caption-strong uppercase board secondary (Due, Payee, From on the Mac, Amount), the strip colour as its rule, and one footnote line in board secondary, "Scheduled payments come in a later version.", with no ember dot until there is a departure.
- **Recent:** a white card of the five newest transaction list rows, with an "All transactions" link (44 pt target) in the accent.
- **Tiles:** white cards with the leaf name in muted caption and the balance in ink, ledger-signed as on the Accounts screen; each opens the register.
- **Empty states:** a new vault shows one card with Add Account (accent fill) and Import…; no asset account named "…:Checking" replaces the chart with a muted sentence saying how one is followed.

### Settings and sheets

- **Settings:** iPhone, a grouped list on the ground with no row icons; actions in ink; Lock Vault an Ember Text action at the end. Mac, a 760 × 560 pt sheet of two columns of Mac cards (Security and Statement Import; Data, Vault and Lock Vault) with Done as the default button; Payee Rules and CSV Profiles open inside it at that size.
- **Mac sheet widths:** 760 pt for Settings, Opening Balances (two columns) and the new-transaction sheet; 480 pt for short tasks (a password, a recovery code, one account).
- **Store problem:** the message as an ember message on a card, Reset… and Delete Vault Data in Ember Text, Cancel in ink; a 520 pt column of cards on the Mac.

### Accounts and the register

- **Account tree:** one card per account type, totals in ink with the true minus and the commodity muted, stacked one per line; the partial-total mark is the word "Incomplete" in Ember Text. Mac, two columns of cards when the content is at least 700 pt wide. iPhone swipe actions: Restore in Accent Fill, Archive in Muted.
- **Register:** the balance on a card in the light amount-display figure. iPhone rows follow the transaction list's grammar ("Dec 10 · Utilities ← Checking", "Pending" beside the payee), the amount trailing in ink with "inferred" as a muted word before it and the running balance muted under it. Mac, a native table (Date, Description with the route, Account with sub-accounts, Amount, Balance) without a status column or stripes. The route comes from each row's counterpart accounts.
- **Commodities:** the symbol, its precision in muted text, the latest price in ink with its date ("Dec 1, 2026").

### Transaction List Row

Payee in body emphasis (one line), with "Pending" beside it when pending. Under it, in muted footnote: abbreviated date, then the route as leaf account names "To ← From" ("Dec 5 · Groceries ← Visa"). The amount trails in ink, tabular, rounded to the commodity's display precision without changing what is stored. A two-posting transfer is signed by direction: + when money comes into an asset or liability from income, expenses or equity, − when it goes out of them to income, expenses or equity, unsigned between two of your own accounts. Other shapes show "N postings" and no amount. The row reads as one accessibility element.

**The True Minus Rule.** Shown negatives use the minus sign U+2212 (−), never a hyphen; amount parsing accepts both.

**Grouping.** Amounts are shown ungrouped everywhere in the app ("1950.00", the R-11 display rule), with the locale's decimal separator. Thousands grouping is a tracked open item (#431), not a design rule.

**The Ink, Not Red Rule.** Amounts are ink (paper on the board) whatever their sign; direction is the sign and the arrow, never a red/green colour.

**The Words First Rule.** State, balance and inference are always written out ("Balanced", "inferred", "Pending"); dots and tints only repeat what the words say.

## Do's and Don'ts

### Do

- **Do** use `LedgerTextField` for every field that holds payees, amounts, commodities, notes or tags.
- **Do** keep amounts in tabular figures, ink on light surfaces and paper on the board, with the true minus (−).
- **Do** put postings on the board and state the balance in the strip in words, with the dot as a repeat.
- **Do** stack rows vertically at accessibility type sizes rather than truncating account names or amounts.
- **Do** fill Mac prominent buttons with Accent Fill and the system white label.
- **Do** set ember words in Ember Text and keep the bright Ember for the dot on navy.
- **Do** use native containers: a sheet for entry on iPhone and for new transactions on the Mac, the inspector for editing beside the Mac list.

### Don't

- **Don't** use SwiftUI `TextField` for financial text; it can't turn off predictions and completions.
- **Don't** lay out transactions as a debit/credit grid or spreadsheet register.
- **Don't** colour amounts red or green, or use ember for anything but attention.
- **Don't** set text in the bright Ember on light or dark cards.
- **Don't** add a second navy board to a screen, or shadows to cards.
- **Don't** use `Color.accentColor`, or put system white on the dark-mode accent.
- **Don't** use Space Grotesk or IBM Plex in app UI.
