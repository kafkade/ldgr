# Feature Specification: Design conformance for the vault, Settings, Accounts and Export screens

**Feature Branch**: `005-design-conformance`

**Created**: 2026-12-30

**Status**: Accepted

**Input**: User description: "there are some screens in ldgr that don't follow the design adopted by the app, I have noticed the settings screen, the new master password screen and some import and export screens. Take a look at those screens and propose mockups for all the screens that are currently not following the app design"

Mockups: [mockups/](mockups/) (current screenshot beside each proposal).

## User Scenarios & Testing *(mandatory)*

The app's design is "The Departure Board" ([DESIGN.md](../../DESIGN.md), full spec in
[.impeccable/design-full.md](../../.impeccable/design-full.md)). The Transactions screens,
statement and journal import, Payee Rules, CSV Profiles, Unlock and Reports follow it. The
screens below were built as plain system forms and don't. On those screens the owner meets
system grey instead of the concourse ground, system red, green and orange instead of ink and
ember, a generic shield instead of ldgr's glyph, and money shown in red with a hyphen.

### User Story 1 - The vault's threshold screens look like ldgr (Priority: P1)

Creating a vault, writing down and typing back the recovery code, opening the vault with the
recovery code, choosing a new master password after recovery, and the "Vault Can't Be
Opened" screen are the first and the most serious moments in the app. They show ldgr's glyph and
wordmark and its colours. Errors and destructive actions read in ember, and password strength is
written out in words, not shown only as a green or orange bar.

**Why this priority**: these are the first screens every owner sees (J1) and the ones where
trust matters most. The user named the master-password screen explicitly.

**Independent Test**: create a vault, lock, recover with the code and set a new password, in
light and dark appearance and at an accessibility text size. Compare each screen with its
mockup.

**Acceptance Scenarios**:

1. **Given** no vault, **When** the owner opens the app, **Then** the creation screen shows ldgr's
   glyph and wordmark (not a generic shield), the chosen threshold styling (D1), and a
   prominent Continue that reads as unavailable, in words and tone, until the form is valid.
2. **Given** a password is being typed, **When** its strength is checked, **Then** the strength
   is written as a word ("Too short", "Too easy to guess", "Good", "Strong") beside a bar that
   uses no green or orange, and a weak result uses ember text.
3. **Given** the confirmation doesn't match or the typed recovery code has a typo, **When** the
   message shows, **Then** it is in ember text with its icon, never system red.
4. **Given** the vault can't be opened, **When** the store-problem screen shows, **Then** the
   message uses ember text (not orange), and Reset… and Delete Vault Data are ember
   destructive actions.

---

### User Story 2 - Settings and its security sheets follow the design (Priority: P1)

Settings, Change Master Password (and its "changed" state) and New Recovery Code sit on
the concourse ground with white cards. Their prominent actions use ldgr's navy, and Lock
Vault is an ember destructive action. Settings shows only what the alpha ships.

**Why this priority**: the user named Settings and the master-password screen. Settings is
reached from every section of the app.

**Independent Test**: open Settings, change the master password (including a wrong current
password), and start a new recovery code, in light and dark. Compare each with its mockup.

**Acceptance Scenarios**:

1. **Given** Settings is open, **When** it shows, **Then** its ground is the concourse ground,
   its icons are ink and Lock Vault is ember text, with no system red.
2. **Given** Change Master Password, **When** the form is valid, **Then** Save is a prominent
   navy action (not a text row), and the wrong-password message is ember text.
3. **Given** the alpha build, **When** Settings shows, **Then** it lists no entry for a dormant
   feature (D2).

---

### User Story 3 - Accounts screens show money the ldgr way (Priority: P2)

The account tree, an account's register, the new/edit account form, Opening Balances, and
Commodities & Prices show amounts in ink with tabular figures and the true minus sign (−),
never in red or with a hyphen. Dates read as dates ("Dec 10"), not ISO strings. Inferred
amounts are marked by the word "inferred", not by colour.

**Why this priority**: these screens break the Ink, Not Red and True Minus rules and N-10's
"no meaning by colour alone" spirit. The user didn't name them, but they fall under "all the
screens that are currently not following the app design" (D5).

**Independent Test**: with the reports fixture, open Accounts, a register, New Account, Opening
Balances and Commodities & Prices. Check every amount's colour and sign, and every date's format.

**Acceptance Scenarios**:

1. **Given** an account with a negative total, **When** the tree shows, **Then** the total is
   ink with "−", and no amount on these screens is red or green.
2. **Given** a register row whose amount was inferred, **When** it shows, **Then** it reads
   "−120.00 USD" in ink with the word "inferred" in muted text, and its date reads "Dec 10".
3. **Given** a price dated 2026-12-01, **When** Commodities & Prices shows it, **Then** the
   date reads "Dec 1, 2026" (in the owner's locale).

---

### User Story 4 - Export finishes the job (Priority: P3)

Export already follows the design. Its reconciliation amounts become ink, its account
checkmarks use ldgr's navy instead of the system accent, and its "What to export" choice no
longer truncates.

**Why this priority**: small, visible slips on a screen that otherwise conforms.

**Independent Test**: export with chosen dates and accounts, in light and dark, and at an
accessibility text size.

**Acceptance Scenarios**:

1. **Given** the export review, **When** reconciliation shows, **Then** every amount is ink and
   tabular.
2. **Given** "What to export", **When** shown on the narrowest supported iPhone, **Then** no
   option label is truncated (D4).

---

### Edge Cases

- Accessibility text sizes: rows stack (amount under the name) instead of truncating, as the
  Transactions list does. Threshold screens scroll rather than squeeze, like Unlock.
- Dark appearance: every changed colour uses its dark value (ink, ember text, accent fill),
  never system white on the dark-mode accent (#432).
- Mac: the same screens open as sheets or panes. Prominent buttons in Mac sheets use Accent
  Fill with a white label (#432). Mac UI tests still find dialog buttons by title.
- Disabled prominent actions step down in fill and label tone, not only by opacity, and the
  reason is written nearby (FR-008).
- Multi-commodity totals in the account tree stack one amount per line, all ink.
- A long vault name, account name or error message wraps; nothing is clipped.

## Requirements *(mandatory)*

### Functional Requirements

- **FR-001**: Every in-scope screen (listed in [contracts/ui.md](contracts/ui.md)) MUST show the concourse
  ground behind white grouped cards in both appearances, like the conforming screens. Mac form
  sheets keep the system's grouped-form section fill on the ground (D10 as revised).
- **FR-002**: No in-scope screen MAY use system red, green, orange or blue, or the system
  accent, for text, icons, bars or fills. Errors and destructive actions MUST use ember text,
  and accents MUST use ldgr's navy assets.
- **FR-003**: Every amount on an in-scope screen MUST be ink (paper on a board), use tabular
  figures and show negatives with the true minus sign (−), whatever its sign or origin.
- **FR-004**: Inferred amounts MUST be marked by the word "inferred" in muted text, never by
  colour alone.
- **FR-005**: Dates on in-scope screens MUST be shown in the owner's locale, never as ISO
  `YYYY-MM-DD` strings: abbreviated month and day ("Dec 5", as the Transactions list) in lists
  and registers, and with the year ("Dec 1, 2026") where nothing else on screen gives the year.
  Dates that are typed keep the system date picker.
- **FR-006**: Password strength MUST be stated in words. Any bar beside it MUST carry no
  meaning by colour alone and use no green or orange.
- **FR-007**: Vault creation and the new master password after recovery MUST show ldgr's glyph
  and wordmark instead of a generic system symbol or a navigation title, with the styling
  chosen in D1. Neither the recovery-code sheets nor the recovery unlock sheet (D7) may show a
  generic system symbol. On the Mac, the night screens draw no window title over the navy, as
  Unlock now does. This absorbs the vault-creation and recovery-kit scope of #402.
- **FR-008**: The primary in-form action of each in-scope form (Continue, Save, Save and
  Continue, Confirm and Create Vault, Open Vault) MUST be a prominent ldgr action, not a plain
  text row. Its unavailable state MUST differ in fill and label tone, not by opacity alone, and
  the reason it's unavailable MUST be on screen in words (for example the strength word, "Passwords
  don't match", or "30 of 30 characters").
- **FR-009**: Mac sheets on in-scope screens MUST use Accent Fill with a white label for their
  default action in both appearances (#432).
- **FR-010**: No screen, toolbar, sidebar or menu MAY show entries for features that are dormant
  in the alpha (D2).
- **FR-011**: Behaviour, copy, accessibility identifiers and VoiceOver labels MUST stay as they
  are, except the copy changes listed under "Copy changes the mockups propose" (Decisions) and
  labels that must change because an element changes.
- **FR-012**: Every in-scope screen MUST meet the accessibility baseline (N-10): VoiceOver
  labels, Dynamic Type up to accessibility sizes without truncating names or amounts, and text
  contrast of at least 4.5:1 in both appearances.
- **FR-013**: The design system document MUST describe every pattern this spec adds (for
  example the threshold screens, the strength indicator and the in-form prominent action),
  so later screens can follow it.
- **FR-014**: The opt-in design screenshots MUST cover every in-scope screen in light, dark and
  large text, so later drift is visible in review.
- **FR-015**: On the Mac, in-scope sheets and windows MUST be sized so that none of their content
  is cut off (fitted to their content, or a fixed size that fits it, such as Settings and its
  sub-screens), MUST NOT clip labels or show placeholders as labels, and MUST lay out cards on
  the ground like the Mac Transactions surfaces.

### Key Entities

No persisted entities. One read-only field is added for display: each register row also lists
the accounts of the transaction's other postings, so the register can show its route
("Utilities ← Checking"); see [data-model.md](data-model.md).

## Success Criteria *(mandatory)*

### Measurable Outcomes

- **SC-001**: 0 occurrences of system red, green, orange or blue, or the system accent, in the
  in-scope screens, checked in the sources and on their screenshots.
- **SC-002**: 100% of the amounts shown on in-scope screens are ink and tabular with "−" for
  negatives, in both appearances.
- **SC-003**: 0 ISO-formatted dates shown on in-scope screens.
- **SC-004**: Every in-scope screen matches its approved mockup in light and dark, as judged
  by the maintainer from the screenshot set.
- **SC-005**: Every in-scope screen passes the iPhone accessibility audit in its UI tests, with
  no new findings.
- **SC-006**: Existing UI tests pass unchanged, apart from tests updated for a copy change listed
  under "Copy changes the mockups propose".

## Assumptions

- The Departure Board world in DESIGN.md is the reference. This is a refinement within it, not
  a redesign, so tokens and patterns come from the conforming screens.
- Both platforms are in scope (N-06). Each screen has an iPhone mockup (boards 01–05) and a Mac
  mockup (boards 06–09). The Mac uses the same tokens in its own containers: sheets, panes and
  the inspector.
- Copy stays as it is unless a decision names a change.
- The Sync screen behind Settings is dormant (AGENTS.md). D2 removes its entry from the alpha.
- #431 (thousands grouping) stays separate. Amounts here keep the app-wide display rule.

## Traceability *(mandatory)*

- **Release requirements**: N-10 (accessibility, no meaning by colour alone), R-01 (vault
  creation), R-03 (store safety screen), R-17 (recovery and key changes), R-02 (Settings: unlock
  and lock), R-04 (accounts and opening balances), R-06 (register), R-11 (commodities and
  prices), R-13 (export).
- **Issue**: none yet. Overlaps #402 (glyph and wordmark on vault creation, recovery kit and
  unlock; this spec absorbs vault creation and the recovery kit) and #432 (Mac sheet default
  buttons in dark mode).
- **Related ADRs**: ADR-012 (iPhone + Mac alpha). No new ADR expected.

## Current behavior and evidence *(mandatory)*

Screenshots: iPhone 17 Pro simulator (iOS 26) and the Mac app (macOS 26, 1024×674 test window),
light appearance, 2026-12-30, from the opt-in screenshot UI tests plus a temporary capture test.
They are in [mockups/current/](mockups/current/) (`iphone-…` and `mac-…`).

| Surface | Current behavior | Source |
| --- | --- | --- |
| Vault creation | System grey ground, large "ldgr" navigation title, SF shield symbol, plain text Continue; strength bar green/orange; mismatch in system red | `apps/ios/ldgr/Sources/Views/VaultSetupView.swift` (`StrengthView`), `current/iphone-light-01-setup-empty.png` |
| Recovery code (show, type back) | System grey ground, plain text Continue and Confirm; typo error in system red | `RecoveryCodeView.swift`, `current/iphone-light-15-new-code-shown.png` |
| Recovery unlock | Error in system red | `RecoveryUnlockView.swift` (source only) |
| New / Change Master Password | System grey ground, "Save" as a text row, strength bar green, errors in system red | `NewPasswordView.swift`, `current/iphone-light-12-change-password.png`, `-13-…typed.png` |
| New Recovery Code | System grey ground, error in system red | `NewRecoveryCodeFlow.swift`, `current/iphone-light-14-new-code.png` |
| Settings | System grey ground; Lock Vault in system red; a "Sync" entry for the dormant sync screen | `SettingsView.swift`, `current/iphone-light-10-settings.png`, `-11-settings-bottom.png` |
| Vault Can't Be Opened | Orange warning icon and message; Reset… in system red; plain text field | `StoreProblemView.swift`, `current/iphone-light-40-store-problem.png` |
| Accounts | Negative totals in system red with "-"; other amounts black | `Accounts/AccountListView.swift`, `current/iphone-light-30-accounts.png` |
| Account register | ISO dates; red "-120.00 USD (inferred)"; grey check-circle icons | `Accounts/AccountRegisterView.swift`, `current/iphone-light-31-register.png` |
| New / Edit Account | System grey ground, plain fields | `Accounts/AccountFormView.swift`, `current/iphone-light-32-new-account.png` |
| Opening Balances | System grey ground; amount not ink; footer example "-250.00" | `Accounts/OpeningBalancesView.swift`, `current/iphone-light-33-opening-balances.png` |
| Commodities & Prices | System grey ground; ISO price dates; black price | `Commodities/CommoditiesView.swift`, `current/iphone-light-34-commodities.png` |
| Export | Conforms, except black reconciliation amounts, system-accent checkmarks and the truncated "Choose dates and accou…" | `Export/ExportFlow.swift` (`Color.accentColor`), `current/iphone-light-export-*.png` |
| Conforming (out of scope) | Transactions, statement and journal import, Payee Rules, CSV Profiles, Unlock, Reports | `current/iphone-light-16-…`, `-17-…`, `-20-…`, `-21-…` |
| Mac: Settings | Default columns-style form in a sheet: labels clipped at the left edge ("k After Leaving"), every action a bordered push button, Lock Vault not ember, no ground or cards; "Sync" entry | `SettingsView.swift`, `current/mac-light-10-settings.png`, `-11-…` |
| Mac: Payee Rules from Settings | Opens as a sheet about one row tall; its content is cut off | `Import/ImportRulesView.swift`, `current/mac-light-16-payee-rules.png` |
| Mac: Change Master Password, New Recovery Code | Columns-style form; Save is a grey bar inside the form while the bottom bar has only Cancel; green strength bar | `NewPasswordView.swift`, `NewRecoveryCodeFlow.swift`, `current/mac-light-12-…`, `-13-…`, `-14-…` |
| Mac: vault setup | Placeholders shown as left-edge labels, fields run to the window edge, generic shield, green bar | `VaultSetupView.swift`, `current/mac-light-01-…`, `-02-…`, `-03-…` |
| Mac: recovery code, recovery unlock, new password after recovery | Same views as iPhone in Mac sheets and windows | `current/mac-light-04-…`, `-06-…`, `-07-…` |
| Mac: Accounts | No ground or cards; negative totals red with "-"; "Sync off" in the sidebar footer | `Accounts/AccountListView.swift`, `Mac/MacRootView.swift`, `current/mac-light-30-accounts.png` |
| Mac: register | Table with ISO dates, a "Cleared" status column, red "-120.00 USD (inferred)", black amounts, empty zebra rows | `Accounts/AccountRegisterView.swift`, `current/mac-light-31-register.png` |
| Mac: New Account, Opening Balances, Commodities | Columns-style forms with labels at the sheet edge; ISO dates and black prices; no ground | `current/mac-light-32-…`, `-33-…`, `-34-…` |
| Mac: Vault Can't Be Opened | Orange message and a plain Reset… button in an empty window | `StoreProblemView.swift`, `current/mac-light-40-store-problem.png` |
| Mac: conforming | Statement import review, export | `current/mac-light-23-…`, `mac-light-export-*.png` |
| Mac: Unlock | The window title "ldgr" was drawn in dark text on the navy. Fixed on this branch (2026-12-30, the maintainer's request): the title is removed from the toolbar on Unlock, and the window keeps it for the Window menu and VoiceOver | `UnlockView.swift`, `current/mac-light-05-unlock.png` (before) |

## Data, security, and recovery *(mandatory)*

- **Persisted data and migrations**: Unchanged; presentation only.
- **Encryption, keys, and secrets**: Unchanged. The recovery code keeps its protections: it
  can't be selected or copied, has no copy or share button and stays privacy-sensitive.
- **Interruption and recovery**: Unchanged. Locking mid-flow still discards what was typed.
- **Privacy**: Unchanged; no new logs, notifications or side channels (N-03). Financial fields
  stay privacy-sensitive.

## Out of scope

- Screens that already conform: Transactions, statement and journal import, Payee Rules, CSV
  Profiles, Unlock, Reports.
- Dormant screens (Budget, Investments, Dashboard, Home, Sync, Conflicts, Emergency Kit).
- The app-switcher privacy cover from #402, and the Dashboard (#427).
- Thousands grouping (#431).
- New behaviour, flows or copy beyond the named decisions.

## Decisions

### D1: Styling of the vault's threshold screens

- **Options**: A: night concourse, the Unlock screen's navy ground with Lock Field inputs and a
  paper capsule, so every screen before the ledger opens looks the same; B: day concourse, the
  light ground with the glyph on its navy tile, white cards and an Accent Fill button, like
  Settings.
- **Recommendation**: A for vault creation and the new password after recovery: night means the
  ledger is closed, day means it's open. Change Master Password and New Recovery Code run inside
  an open vault and are day screens either way. The recovery-code and recovery unlock sheets are
  D7. Board `mockups/01-vault-threshold.png`.
- **Status**: Decided 2026-12-30 by the maintainer: the recommendation.

### D2: Dormant sync in Settings and the main toolbar

- **Options**: A: remove every way into dormant sync from the alpha build, since sync is dormant
  (AGENTS.md): the Settings "Sync" row, the crossed-out cloud icon in the iPhone toolbar, and on
  the Mac the sidebar's "Sync off" footer and its button and the Vault menu's "Sync Now" (⌘R);
  B: keep them.
- **Recommendation**: A. Both lead to a dormant feature; the rest of the dormant client is
  already kept out of the alpha (`server-sync`). Boards `02-settings-security.png`,
  `03-accounts.png`.
- **Status**: Decided 2026-12-30 by the maintainer: the recommendation.

### D3: The register's balance header

- **Options**: A: a white card with the balance in the entry sheet's light amount-display
  figure; B: the navy board with a strip ("5 transactions · 3 amounts inferred", a new
  sentence).
- **Recommendation**: A. The board would hold a single figure while the postings sit below it,
  spending the screen's only navy on a header. Board `03-accounts.png`.
- **Status**: Decided 2026-12-30 by the maintainer: the recommendation.

### D4: The "What to export" choice

- **Options**: A: keep the segmented control with "Everything" / "Dates and accounts" (copy
  change), falling back to B's list at accessibility text sizes; B: a two-row list that keeps
  "Choose dates and accounts".
- **Recommendation**: A. The Dates and Accounts sections appear right under it, so the shorter
  label explains itself. UI tests that tap the old label follow. Board `04-export.png`.
- **Status**: Decided 2026-12-30 by the maintainer: the recommendation.

### D5: Accounts screens in scope

- **Options**: A: include Accounts, the register, the account form, Opening Balances and
  Commodities & Prices (they break the Ink, Not Red and True Minus rules); B: only the screens
  the request named (Settings, master password, import and export).
- **Recommendation**: A. The request asks for "all the screens that are currently not
  following the app design".
- **Status**: Decided 2026-12-30 by the maintainer: the recommendation.

### D6: Row icons in Settings, and one card per account type

- **Options**: Settings: A: drop the row icons (only some rows have them, so labels start at two
  edges); B: an icon on every row. Accounts: A: one card per account type; B: one long card.
- **Recommendation**: A for both. Order, collapsing and totals don't change.
- **Status**: Decided 2026-12-30 by the maintainer: the recommendation.

### D7: Recovery unlock and recovery code, day sheet or night

- **Options**: A: day sheets over the navy Unlock or setup screen; B: night, like Unlock.
- **Recommendation**: A. They are short tasks over a navy screen that stays visible behind
  them, and the code reads best in ink on white.
- **Status**: Decided 2026-12-30 by the maintainer: the recommendation.

### D8: Mac Accounts in two columns

- **Options**: A: two columns of type cards when the window is wide enough, falling back to one
  (as Reports does); B: always one column.
- **Recommendation**: A. One column scrolls at 1024 pt and leaves about 600 pt between a name and
  its amount. Board `08-mac-accounts.png`.
- **Status**: Decided 2026-12-30 by the maintainer: the recommendation.

### D9: Mac register as a table

- **Options**: A: keep the native table, with cells that follow the rules ("Dec 10", ink
  amounts with "−", "inferred" in muted text), no Status column ("Pending" written beside the
  payee when it applies), and no empty stripes; B: a list in the transaction row grammar.
- **Recommendation**: A. Columns, selection, double-click to edit and the running balance
  column suit a Mac. Search, filters and Load More stay. Board `08-mac-accounts.png`.
- **Status**: Decided 2026-12-30 by the maintainer: the recommendation.

### D10: Card fill in Mac sheets

- **Options**: A: white cards with a hairline on the concourse ground in every in-scope Mac
  sheet, and the import and export sheets (grey cells today) follow; B: keep the system's grey
  cells in sheets.
- **Recommendation**: A, so every Mac sheet matches Reports and the inspector. It widens scope
  slightly to the import and export sheets' card fill.
- **Status**: Decided 2026-12-30 by the maintainer: the recommendation. Revised 2026-12-31 by
  the maintainer to B for form sheets: on the Mac, SwiftUI's grouped form draws its own section
  fill and no SwiftUI API makes it white (`listRowBackground` and `backgroundStyle` were tried),
  so form sheets keep the system's section fill on the concourse ground. Settings, Accounts,
  the register and the inspector, which lay out their own cards, keep white `MacCard`s.

### D11: Mac sheet widths

- **Options**: A: 760 pt in two columns for Settings and Opening Balances, 480 pt for short tasks
  (passwords, recovery code, New Account); B: 760 pt for every sheet, as the new-transaction
  sheet uses.
- **Recommendation**: A. A single password field in a 760 pt sheet would look empty. Boards 06–08.
- **Status**: Decided 2026-12-30 by the maintainer: the recommendation.

### D12: The export label on the Mac

- **Options**: A: "Dates and accounts" on both platforms; B: keep the long label on the Mac,
  where it fits.
- **Recommendation**: A: one wording, and one set of UI tests.
- **Status**: Decided 2026-12-30 by the maintainer: the recommendation.

### D13: A Settings window on the Mac (⌘,)

- **Options**: A: keep Settings as a sheet in this spec and open a separate issue for a Settings
  window; B: build a Settings window here.
- **Recommendation**: A. It changes behaviour, not just design.
- **Status**: Decided 2026-12-30 by the maintainer: the recommendation.

### Copy changes the mockups propose

Each needs the maintainer's OK: "Dates and accounts" (D4); a visible "Amount" label in Opening Balances and visible "Name" / "Commodity
(optional)" labels in the account form (already the fields' titles in the source); the
duplicate-name error without its technical "Conflict:" prefix. On the Mac: column headings
"Opening, Increases, Decreases, Closing" in the export review (the iPhone's words); no visible
"Commodity" label in Opening Balances (VoiceOver keeps it); the gear's tooltip "Settings"
instead of "Sync & Settings".

## Approval

| Date | Gate | Decision |
| --- | --- | --- |
| 2026-12-30 | Spec | Accepted by the maintainer (D1–D13 decided: the recommendations) |
