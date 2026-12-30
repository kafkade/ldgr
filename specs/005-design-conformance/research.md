# Research: Design conformance (spec 005)

Each entry records a decision, why, and what else was considered. Sources are the current code
(`apps/ios/ldgr/Sources`), the screenshots in [mockups/current/](mockups/current/), the
mockups ([mockups/](mockups/)) and [DESIGN.md](../../DESIGN.md) /
[.impeccable/design-full.md](../../.impeccable/design-full.md).

## R1: A small shared design layer instead of per-screen styling

- **Decision**: Add `apps/ios/ldgr/Sources/Views/Design/` with the few pieces the in-scope
  screens need ([data-model.md](data-model.md)): the ground modifier, the Mac card, the iPhone
  in-form prominent button, the paper button and the night concourse container (moved out of
  `UnlockView`), the Lock Field style, the ember message, the strength meter, amount text and
  date text. In-scope screens use them; conforming screens adopt them only where code moves
  anyway (the paper button and the Mac card).
- **Rationale**: today every conforming screen styles itself inline
  (`scrollContentBackground(.hidden)` + `Color("LedgerGround")` in five files, the Mac card in
  `TransactionEditor.swift:794`, the true minus in three files). Fourteen more screens copying
  that would make the next drift likely. Small, named pieces keep the design rules in one place
  and are what DESIGN.md can point to (FR-013).
- **Alternatives**: restyle each screen inline (fastest, but repeats the drift this spec fixes);
  a full component library with tokens in code (more than the alpha needs).

## R2: True minus at display time, exact text kept for data

- **Decision**: Add `CommodityAmount.shown(_ precisions:)`, which is `display(_:)` with a
  leading `-` replaced by U+2212, and a matching `AmountText` view (ink or paper, semibold,
  monospaced digits). Keep `display` returning the exact stored text for spoken labels, tests
  and logs-free debug.
- **Rationale**: `display` already feeds VoiceOver strings and unit tests
  (`AppTests.swift:150,255,269`). Changing it would ripple into non-visual uses; the rule is
  about what's shown (DESIGN.md True Minus Rule). VoiceOver reads "−" as "minus".
- **Alternatives**: change `display` globally (breaks exact-text tests and spoken forms for no
  visual gain); format in Rust (the FFI already returns exact decimal strings by design, N-08).

## R3: One date display helper

- **Decision**: Move `TransactionListRow.day(_:locale:timeZone:)` to a shared `CivilDateText`
  with two styles: `.day` ("Dec 10", lists and registers) and `.full` ("Dec 1, 2026", price
  dates and other dates without a month header). Both use the Gregorian calendar the date is
  stored in, as the list does today, with its existing tests.
- **Rationale**: the register and Commodities show ISO strings (SC-003); the list's helper is
  already correct and tested (`TransactionDraftTests.swift:269-270`).
- **Alternatives**: `Date.formatted` at each call site (repeats the calendar and time-zone care).

## R4: Mac forms use the grouped style on the ground

- **Decision**: In-scope Mac forms use `.formStyle(.grouped)` with the hidden scroll background
  on Concourse Grey, as the statement import and export sheets do. Settings on the Mac is two
  columns of Mac cards in a 760 pt sheet (D11) rather than a `Form`; short tasks are 480 pt
  sheets with Cancel and an Accent Fill default button in the bottom bar.
- **Rationale**: the clipped labels ("k After Leaving"), inline headers, placeholders shown as
  labels and full-width grey Save bars all come from the default macOS `.columns` form style
  (screenshots 10–14, 32–33). The grouped style is what the conforming Mac sheets use.
- **Alternatives**: keep `.columns` and fix label widths (still not the design); a Settings
  window (D13: out of this spec).

## R5: Settings sub-screens keep the sheet's size on the Mac

- **Decision**: Give the Mac Settings sheet a fixed content size (760 × 560 pt) around its
  `NavigationStack`, so Payee Rules and CSV Profiles open inside it at that size; Done stays in
  the bottom bar.
- **Rationale**: screenshot 16 shows Payee Rules collapsing to one row: the pushed view has no
  intrinsic height inside a content-sized sheet.
- **Alternatives**: present the rules as their own sheet (a sheet on a sheet; worse on Mac).

## R6: The register route needs one field from Rust

- **Decision**: Add the other postings' account ids to each register row
  (`FfiRegisterRow.counterpart_account_ids: sequence<string>`), filled by the same query that
  builds the page in `storage::register`. Swift builds "Utilities ← Checking" (two postings,
  signed by the row's amount) or "N postings", as the list row does.
- **Rationale**: a register row carries only its own `account_id` (`ldgr.udl:178`). Fetching each
  visible transaction from Swift would be N extra calls per page and risks N-09; Rust already
  has the postings in hand. The change is additive and doesn't touch persisted data.
- **Alternatives**: date and payee only, no route (loses the list grammar the mockups and D9
  rely on); fetch transactions in Swift (slower, more FFI traffic); compute the route in Rust
  as text (puts presentation in the core).

## R7: The Mac register stays a table

- **Decision** (D9): keep `Table` with columns Date ("Dec 10"), Description (payee, then the
  route in muted text, "Pending" when pending), Account (only with sub-accounts, as today),
  Amount ("inferred" muted before the ink amount) and Balance; drop the Status column and the
  alternating backgrounds; put the balance on a Mac card above (D3).
- **Rationale**: columns, selection, double-click to edit and Load More already work and suit
  the Mac; only the cells and chrome break the rules.

## R8: Dormant sync entries are compiled out with the existing flag

- **Decision** (D2): wrap the Settings "Sync" row, the iPhone toolbar sync indicator, the Mac
  sidebar footer ("Sync off" and its button) and the Vault menu's "Sync Now" (⌘R) in
  `#if LDGR_SERVER_SYNC`, the flag that already gates the dormant server client
  (`SyncSettingsView.swift`, `SyncManager.swift`). The gear's help text becomes "Settings".
- **Rationale**: one switch for dormant sync; CloudKit sync (#379) adds its own entry points
  when it lands.
- **Alternatives**: delete the views (they belong to dormant code that stays in the repo).

## R9: Threshold screens share the night concourse with Unlock

- **Decision** (D1, D7): vault setup and the new password after recovery use a
  `NightConcourse` container extracted from `UnlockView` (navy ground, glyph, wordmark,
  subtitle, a column at most 420 pt wide, scrolling at large text, no Mac window title).
  Their fields use the Lock Field style; their primary action is the paper button. The
  recovery code and recovery unlock sheets are day sheets.
- **Rationale**: the same pieces Unlock already proves on both platforms (including today's Mac
  title fix) give the three night screens one implementation.

## R10: A source check for the colour rules

- **Decision**: Add a `design` check to `scripts/check-apple-artifacts.sh`, run inside the
  existing `project` mode: it fails when an in-scope view file uses `.red`, `.green`,
  `.orange`, `.blue`, `Color.accentColor` or `.tint(.<system colour>)` (SC-001). The list of
  in-scope files lives in the script.
- **Rationale**: SC-001 needs a repeatable check; `project` mode already runs in CI, so no
  workflow change and the aggregate `CI` job is unaffected.
- **Alternatives**: a lint rule in SwiftLint (not used in this repo); review only (no evidence).

## R11: Screenshots cover every in-scope screen

- **Decision** (FR-014): extend `ScreenshotsUITests` with the screens this spec changes, in
  light, dark and large text, on iPhone and Mac; fix `testUnlockAndImportScreens`, which taps
  `tx.importStatement` without opening the Import menu first.
- **Rationale**: the temporary capture test used for the spec shows what's needed; making it
  permanent keeps drift visible.
