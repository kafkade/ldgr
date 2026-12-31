# Implementation Plan: Design conformance for the vault, Settings, Accounts and Export screens

**Branch**: `005-design-conformance` | **Date**: 2026-12-30 | **Spec**: [spec.md](spec.md)

**Input**: Feature specification from `specs/005-design-conformance/spec.md` (Accepted
2026-12-30; D1–D13 decided: the recommendations)

**Status**: Accepted

## Summary

Bring the screens that don't follow the Departure Board design onto it, on iPhone and Mac, as
the mockups in [mockups/](mockups/) show: vault creation, the recovery code, recovery unlock, the
new and changed master password, New Recovery Code, Settings with Payee Rules and CSV Profiles,
Vault Can't Be Opened, Accounts, the account register, New / Edit Account, Opening Balances,
Commodities & Prices, and the remaining slips in Export. The work is presentation: a small shared
design layer ([research R1](research.md#r1-a-small-shared-design-layer-instead-of-per-screen-styling),
[data-model.md](data-model.md)), the grouped form style and right-sized sheets on the Mac (R4,
R5), the night concourse for the threshold screens (R9), true minus and readable dates at display
time (R2, R3), and dormant sync compiled out (R8). One additive FFI field gives the register its
route (R6). A source check enforces the colour rules (R10), the screenshot tests cover every
changed screen (R11), and DESIGN.md documents the new pieces (FR-013). The per-screen contract
is [contracts/ui.md](contracts/ui.md).

## Technical Context

**Language/Version**: Swift 6.0 (app), swift-tools 5.9 (`LdgrSwift`); Rust 1.100.1 (edition 2024,
MSRV 1.95) for the one register field

**Primary Dependencies**: SwiftUI (iOS 26, macOS 26), UniFFI (`ldgr.udl`); no new dependencies

**Storage**: SQLCipher working store, read-only here; no schema change
(`storage::schema` unchanged)

**Testing**: XCTest app-hosted (`ldgrTests`) for amount, date and strength text; XCUITest
(`ldgrUITests`) on iOS Simulator and macOS, including the opt-in `ScreenshotsUITests` and the
iPhone accessibility audit; `cargo test -p ldgr-core -p ldgr-ffi` for the register field;
`scripts/check-apple-artifacts.sh project` for the colour rules

**Target Platform**: iOS 26 and macOS 26, one multiplatform SwiftUI target

**Project Type**: Mobile and desktop app over a shared Rust core (FFI)

**Performance Goals**: no regression of N-09: register pages still load in one query (the
counterpart ids come from the same scan); lists render under 100 ms with 50,000 transactions

**Constraints**: presentation only (FR-011): behaviour, accessibility identifiers and VoiceOver
labels stay, apart from the named copy changes; exact decimals (N-08) with display-only true
minus; Dynamic Type and contrast (N-10, FR-012); no plaintext side channels (N-03); the
DESIGN.md rules

**Scale/Scope**: 14 screens on two platforms, about 20 Swift files, one FFI field, one script
check, DESIGN.md, the changelog

No NEEDS CLARIFICATION items remain; [research.md](research.md) R1–R11 records each.

## Constitution Check

*GATE: Must pass before Phase 0 research. Re-check after Phase 1 design.*

| Principle / `AGENTS.md` section | How this plan complies | Result |
| --- | --- | --- |
| I. `AGENTS.md` governs | Follows the sections below | Pass |
| II. Product truth and scope | Traces to N-10, R-01, R-02, R-03, R-04, R-06, R-11, R-13, R-17; dormant screens and #431 stay out (spec Out of scope) | Pass |
| III. Approval gates | Spec accepted 2026-12-30; this plan awaits approval; implementation needs separate authorization. The Mac Unlock title fix was done on the maintainer's direct request (spec evidence table) | Pass |
| IV. Evidence over claims | Verification table names a command or procedure per FR and SC; maintainer judgement (SC-004) is marked as such | Pass |
| V. Git and tracker boundaries | No commits; issues #402 and #432 are referenced, not changed | Pass |
| VI. Specs are not releases | `Unreleased` changelog entries only | Pass |
| Key Design Constraints 1, 2, 5 (no I/O in core; Rust owns plaintext; atomic transactions) | The register field is computed in Rust from postings already read; Swift only formats | Pass |
| Key Design Constraint 4 (no plaintext side channels) | No new storage, logs or clipboard; the recovery code keeps `textSelection(.disabled)` and `.privacySensitive()`; financial fields keep `LedgerTextField` | Pass |
| Conventions (Decimal, amounts in text) | Amounts stay exact strings from Rust; true minus is a display substitution only (R2) | Pass |
| Conventions (UniFFI / Swift) | The new field is on an existing export inside the panic guard; `LdgrClient` stays the store's single owner | Pass |
| Apple build invariants | No change to SQLCipher linking, floors, vault creation or store safety; `UITestHooks` stay under `#if DEBUG` | Pass |
| Spec-Driven Workflow | A `ldgr.udl` change and the `LdgrSwift` `RegisterRow` are cross-language surface, covered by this feature | Pass |
| CI / Infrastructure Dependency | No workflow change; the design check runs inside the existing `project` mode; the aggregate `CI` name unchanged | Pass |

Post-design re-check (after Phase 1): unchanged, all Pass.

## Project Structure

### Documentation (this feature)

```text
specs/005-design-conformance/
├── spec.md
├── plan.md              # this file
├── research.md          # R1–R11
├── data-model.md        # the design layer's pieces and the register field
├── quickstart.md        # how to check the result
├── contracts/
│   └── ui.md            # per-screen contract: structure, copy, identifiers
├── mockups/             # boards 01–09 and current/ screenshots
├── checklists/requirements.md
└── tasks.md             # /speckit-tasks
```

### Source Code (repository root)

```text
apps/ios/ldgr/Sources/
├── Views/Design/                      # new (R1)
│   ├── LedgerSurface.swift            # .ledgerGround(), .ledgerForm(), MacCard
│   ├── LedgerButtons.swift            # ProminentFormButtonStyle, PaperButtonStyle (moved), .ledgerDefaultAction()
│   ├── NightConcourse.swift           # container + LockFieldStyle (from UnlockView)
│   ├── EmberMessage.swift             # error and attention label, one accessibility element
│   ├── StrengthMeter.swift            # replaces StrengthView (VaultSetupView.swift)
│   └── LedgerText.swift               # AmountText, CivilDateText
├── Services/LedgerModels.swift        # CommodityAmount.shown(_:) (R2)
├── Views/UnlockView.swift             # uses NightConcourse, PaperButtonStyle
├── Views/VaultSetupView.swift         # night (D1)
├── Views/RecoveryCodeView.swift       # day sheet (D7)
├── Views/RecoveryUnlockView.swift     # day sheet (D7)
├── Views/NewPasswordView.swift        # after recovery: night; change: day
├── Views/NewRecoveryCodeFlow.swift
├── Views/StoreProblemView.swift
├── Views/SettingsView.swift           # iPhone grouped; Mac two columns (D11)
├── Views/Import/ImportRulesView.swift # sized inside Settings on the Mac (R5)
├── Views/Accounts/AccountListView.swift      # cards per type (D6), two columns on Mac (D8)
├── Views/Accounts/AccountRegisterView.swift  # row grammar (iPhone), table cells (Mac, D9), balance card (D3)
├── Views/Accounts/AccountFormView.swift
├── Views/Accounts/OpeningBalancesView.swift
├── Views/Commodities/CommoditiesView.swift
├── Views/Export/ExportFlow.swift      # ink amounts, checkmarks, "Dates and accounts" (D4, D12)
├── Views/MainTabView.swift            # sync indicator under LDGR_SERVER_SYNC (D2)
├── Views/Mac/MacRootView.swift        # sync footer under LDGR_SERVER_SYNC, help "Settings" (D2)
└── Views/Mac/MacCommands.swift        # "Sync Now" under LDGR_SERVER_SYNC (D2)
apps/ios/ldgrTests/                    # shown(_:), CivilDateText, StrengthMeter words
apps/ios/ldgrUITests/                  # ScreenshotsUITests (R11), AccountsUITests, ExportUITests
crates/ldgr-core/src/storage/register.rs           # counterpart account ids per row (R6)
crates/ldgr-ffi/src/ldgr.udl, src/lib.rs           # FfiRegisterRow.counterpart_account_ids
bindings/swift/Sources/LdgrSwift/LdgrClient.swift  # RegisterRow.counterpartAccountIds
scripts/check-apple-artifacts.sh       # design check in project mode (R10)
DESIGN.md, .impeccable/design-full.md  # new pieces (FR-013)
CHANGELOG.md
```

**Structure Decision**: one multiplatform app target; shared presentation pieces in a new
`Views/Design/` folder; platform differences behind `#if os(...)` inside each screen, as today.

## Complexity Tracking

No constitution violations.

## Architecture decisions

- None. The design layer is internal presentation code documented in DESIGN.md; the register
  field is an additive FFI change within this feature.

## Data, security, and recovery design *(mandatory)*

- **Migrations and compatibility**: Unchanged; no persisted data or format changes. The FFI
  record gains a field; the app and the XCFramework are built together, so there is no mixed
  version.
- **Failure and interruption handling**: Unchanged. Every flow keeps its lock and cancellation
  behaviour (vault creation's pending attempt, the recovery unlock's generation check, the
  sheets' `interactiveDismissDisabled`).
- **Security boundaries**: Unchanged. Secure fields stay secure fields; the recovery code view
  keeps no copy, no selection and `.privacySensitive()`; financial text stays in
  `LedgerTextField`. Night screens use `.preferredColorScheme(.dark)` only for system control
  contrast, as Unlock does.
- **Unchanged guarantees**: amounts stored and exchanged exactly (N-08); no new network, logs
  or side channels (N-03, N-04); accessibility identifiers and VoiceOver labels.

## Verification *(mandatory)*

| Criterion | Command or procedure | Result | Evidence |
| --- | --- | --- | --- |
| FR-001 | `ScreenshotsUITests` (light, dark) on iPhone and Mac: each in-scope screen shows the ground behind cards | Pass, as revised | iPhone and Mac screenshot sets (light, dark, large) from the final full runs; Mac form sheets keep the system section fill on the ground (D10 revised 2026-12-31) |
| FR-002 | `scripts/check-apple-artifacts.sh project` (design check, R10) | Pass | `scripts/check-apple-artifacts.sh project`: "design colours … ok" |
| FR-003 | `ldgrTests` for `shown(_:)` and `AmountText`; `AccountsUITests` expects "−1284.33 USD"; screenshots | Pass | DesignTextTests.testShownAmountsUseTheTrueMinus, testRoundedToZeroShowsNoSign; accounts and register screenshots; AccountsUITests unchanged by design (Revisions 1) |
| FR-004 | Register screenshots (iPhone and Mac) show "inferred" as a muted word | Pass | iPhone and Mac register screenshots: "inferred" muted beside the amount |
| FR-005 | `ldgrTests` for `CivilDateText` (`.day`, `.full`, Islamic locale, Kiritimati); register and Commodities screenshots | Pass | DesignTextTests.testCivilDatesReadAsDates and TransactionDraftTests; register ("Dec 10") and Commodities ("Dec 1, 2026") screenshots |
| FR-006 | `ldgrTests` for the strength meter's words; setup and change-password screenshots | Pass | DesignTextTests.testStrengthIsStatedInWords; setup-mismatch and change-password screenshots ("Strong") |
| FR-007 | Setup and new-password-after-recovery screenshots on iPhone and Mac (glyph, wordmark, no Mac window title) | Pass | setup-empty and new-password-after-recovery screenshots on iPhone and Mac (glyph, wordmark, no Mac window title) |
| FR-008 | Screenshots of each form's primary action, enabled and disabled | Pass | recovery-code (disabled Continue), recovery-unlock (Open Vault), change-password-ready and new-account screenshots |
| FR-009 | Mac dark screenshots of every in-scope sheet's default button | Pass | Mac dark screenshots of the in-scope sheets; white on Accent Fill 11.3:1 light, 5.0:1 dark (computed from the assets) |
| FR-010 | Alpha build: no Sync row, toolbar indicator, sidebar footer or "Sync Now" (screenshots; `xcodebuild` with and without `LDGR_SERVER_SYNC`) | Pass (alpha); dormant build blocked | Alpha screenshots show no Sync row, indicator, footer or Sync Now; the `LDGR_SERVER_SYNC` build stops at a pre-existing error in dormant LdgrSwift `ingestBatch` (not this spec) |
| FR-011 | Full `ldgrUITests` on iPhone and Mac pass with only the named copy updates | Pass | Full scheme on iOS 27 sim: 52 unit + 45 UI tests, 0 failures; macOS: 51 unit + 42 UI, 0 failures; copy changes as named |
| FR-012 | iPhone accessibility audits for the in-scope screens; large-text screenshots | Pass | iPhone audits: VaultUITests.testVaultScreensPassAccessibilityAudit, AccountsUITests.testAccountsPassAccessibilityAudit, ExportUITests audit pass; large-text screenshots; asset contrast pairs ≥ 4.7:1 in both appearances (computed; no Accessibility Inspector pass) |
| FR-013 | DESIGN.md and design-full.md describe the new pieces; `npx markdownlint-cli2` | Pass | DESIGN.md and .impeccable/design-full.md updated; `npx markdownlint-cli2` 0 issues |
| FR-014 | `TEST_RUNNER_LDGR_SCREENSHOTS=1 … -only-testing:ldgrUITests/ScreenshotsUITests` on iPhone and Mac produces every in-scope screen in three looks | Pass | `TEST_RUNNER_LDGR_SCREENSHOTS=1 … ScreenshotsUITests` in the final full runs: 110 iPhone and 108 Mac screenshots in three looks |
| FR-015 | Mac screenshots: Settings, Payee Rules, CSV Profiles, password sheets, New Account and Opening Balances show nothing clipped | Pass | Mac Settings, Payee Rules, change-password, New Account and Opening Balances screenshots: nothing clipped; values trailing |
| SC-001 | Design check (R10) passes | Pass | Design check in `check-apple-artifacts.sh project` passes |
| SC-002 | Screenshots in both appearances; `shown(_:)` tests | Pass | Screenshots in both appearances; `shown(_:)` tests |
| SC-003 | Register and Commodities screenshots; `CivilDateText` tests | Pass | Register and Commodities screenshots; `CivilDateText` tests |
| SC-004 | The maintainer compares the screenshot set with the mockups | Pending | Maintainer judgement: compare the final screenshot sets with boards 01–09 |
| SC-005 | iPhone accessibility audits (UI tests) pass with no new findings | Pass | The three iPhone audits pass; findings fixed (footers, register header, Use Recovery Code target), the rest attached for review (Revisions 10) |
| SC-006 | Full UI suites pass on both platforms | Pass | Full UI suites pass on iPhone (iOS 27) and Mac |
| Register field (R6) | `cargo test -p ldgr-core storage::register` and `cargo test -p ldgr-ffi`; `swift test` in `bindings/swift` | Pass | `cargo test -p ldgr-core --all-features` 770 passed; `cargo test -p ldgr-ffi -p uniffi-bindgen` 141 passed; `swift test` 38 passed |
| Gating checks | `cargo fmt`, both `cargo clippy`, `cargo test -p ldgr-core --all-features`, `cargo test -p ldgr-ffi -p uniffi-bindgen`, `./build-xcframework.sh && swift test`, `xcodegen generate`, `check-apple-artifacts.sh project`, markdownlint | Pass | `cargo fmt --check`, both clippy runs, core and FFI tests, `build-xcframework.sh && swift test`, `xcodegen generate`, `check-apple-artifacts.sh project`, `npx markdownlint-cli2`: all pass |

## Revisions

- **2026-12-30, after `/speckit-analyze`** (the maintainer approved the remediation): spec
  FR-001, FR-005, FR-008, FR-010, FR-011, FR-015, SC-006 and Key Entities reworded to match the
  decisions and this plan (dates with the year where needed, the unavailable state's words, every
  dormant entry, the full list of copy changes, fixed-size sheets that fit, the register field);
  contracts/ui.md names the account swipe-action tints, the Ember Text marks for partial totals
  and unknown amounts, and D10's Mac cards in the export and import sheets; data-model.md says
  what `AmountText` exposes to accessibility. tasks.md gains T037 (D10 for the import and export
  sheets; T037–T042 became T038–T043), long-name screenshots (T016, T033), a Mac contrast check
  (T043), and folds the changelog into T042 (TV02) and D13's issue into TV03.

- **2026-12-30, during implementation** (recorded for the maintainer's review):
  1. `AccountsUITests` keeps "-1284.33 USD": it reads the row's VoiceOver label, which stays
     the exact text (FR-011); the shown amount uses the true minus. T033 and data-model.md's
     note on `AmountText` apply to the shown text and its own label, not to rows that build
     their label from `display`.
  2. A register row with more than one other account reads "N accounts" (the counterparts are
     distinct accounts, not postings), not "N postings".
  3. `LedgerTextField` gains a `.signedAmount` kind (digits and punctuation keyboard on iPhone)
     so Opening Balances' amounts move into it without losing the minus key.
  4. `readableError(_:)` drops the core's technical prefixes ("conflict: ", "invalid input: ",
     "not found: ") in the account and commodity forms (the named "Conflict:" copy change).
  5. On the Mac, a screen pushed inside the Settings sheet doesn't show its toolbar items, so
     Payee Rules' "Add Rule" sits in a bottom bar (`MacSheetBar`).
  6. `EmberMessage` carries the static-text trait, so it reads as text (and UI tests find
     messages by their words) on the Mac as on iPhone.
  7. UI tests: `LdgrUITestCase.actionButton(_:)` finds a form's primary action (in the Mac
     sheet's bottom bar); new identifiers `setup.mismatch`, `accountForm.name`,
     `accountForm.save` for the screenshot tests.
  8. D10 revised by the maintainer (2026-12-31): Mac form sheets keep the grouped form's own
     section fill, which SwiftUI can't make white; `macCardRows()` was dropped. Mac Settings
     rows put values, menus and the switch at the trailing edge (`MacRowLabeledContentStyle`,
     `MacRowSwitchStyle`).
  9. iPhone verification fixes: on the night concourse iOS offers "Use Strong Password?" over
     the keyboard for the new-password fields (the old Form layout didn't), so the UI tests'
     typing helper closes that sheet; the app is unchanged. `readableError` also unwraps the
     binding's `InvalidInput(message: "…")` text, which `LdgrClientError` carries today. Day
     sheet footers that used the system secondary (Recovery Code, iPhone Settings, the
     commodity forms) and the register's section header use Ledger Muted, which the audits
     need; "Use Recovery Code" on Unlock has a 44 pt target.
  10. T040's audits share `LdgrUITestCase.audit(_:into:)`: contrast hits under a bar's edge
     effect, under the keyboard, on disabled controls or without an element are attached for
     review, like the existing Export and Reports audits.
  11. Mac register columns: Description gets the spare width (Date, Amount and Balance have
     maximums), and the route truncates before the payee.

## Approval

| Date | Gate | Decision |
| --- | --- | --- |
| 2026-12-30 | Plan | Accepted by the maintainer |
| 2026-12-30 | Implementation | Authorized by the maintainer (`/speckit-implement`) |
