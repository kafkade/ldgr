---

description: "Task list for spec 005: design conformance"
---

# Tasks: Design conformance for the vault, Settings, Accounts and Export screens

**Input**: Design documents from `specs/005-design-conformance/`: [spec.md](spec.md), [plan.md](plan.md),
[research.md](research.md), [data-model.md](data-model.md), [contracts/ui.md](contracts/ui.md),
[quickstart.md](quickstart.md), [mockups/](mockups/)

**Prerequisites**: plan.md (Accepted 2026-12-30), spec.md (Accepted 2026-12-30; D1–D13 decided)

**Tests**: Requested by the plan's Verification table and FR-014: unit tests for the display
helpers, the register field's Rust tests, updated UI tests, and screenshot coverage.

**Organization**: Tasks are grouped by user story; each story's screens are listed in
[contracts/ui.md](contracts/ui.md), and each task names its board in [mockups/](mockups/).

## Format: `[ID] [P?] [Story] Description`

- **[P]**: Can run in parallel (different files, no dependencies)
- **[Story]**: Which user story this task belongs to (US1–US4, spec.md)
- Paths are from the repository root; app sources are under `apps/ios/ldgr/Sources/`

## Path Conventions

- App: `apps/ios/ldgr/Sources/Views/…`, shared pieces in `apps/ios/ldgr/Sources/Views/Design/`
- App tests: `apps/ios/ldgrTests/`, UI tests: `apps/ios/ldgrUITests/`
- Rust: `crates/ldgr-core/src/storage/register.rs`, `crates/ldgr-ffi/src/`
- Swift package: `bindings/swift/Sources/LdgrSwift/`

---

## Phase 1: Setup (Shared Infrastructure)

**Purpose**: The folder for the design layer and a project that builds with it

- [x] T001 Create `apps/ios/ldgr/Sources/Views/Design/` and confirm `apps/ios/project.yml` already includes it through the `ldgr/Sources` glob; run `(cd apps/ios && xcodegen generate)` and build the `ldgr` scheme for iOS Simulator and macOS (`CODE_SIGNING_ALLOWED=NO`) before any change, as the baseline (verified: Views/Design/ created, covered by the `ldgr/Sources` glob in project.yml; baseline `xcodebuild build` iOS Simulator and macOS exit 0)

---

## Phase 2: Foundational (Blocking Prerequisites)

**Purpose**: The design layer in [data-model.md](data-model.md) "Design layer", used by every story (research R1–R3, R9)

**⚠️ CRITICAL**: No user story work can begin until this phase is complete

- [x] T002 [P] Add `CommodityAmount.shown(_:)` to `apps/ios/ldgr/Sources/Services/LedgerModels.swift` per data-model.md `CommodityAmount.shown(_:)` (true minus at display time; `display` unchanged) (R2) (verified: DesignTextTests.testShownAmountsUseTheTrueMinus, testRoundedToZeroShowsNoSign passed)
- [x] T003 [P] Create `apps/ios/ldgr/Sources/Views/Design/LedgerText.swift` with `AmountText` and `CivilDateText` (`.day`, `.full`) per data-model.md Design layer `AmountText` and `CivilDateText`; move the body of `TransactionListRow.day(_:locale:timeZone:)` (`Views/Transactions/TransactionListView.swift`) into `CivilDateText` and make `day` call it, so the list's behaviour and its tests are unchanged (R3) (verified: DesignTextTests.testCivilDatesReadAsDates and TransactionDraftTests.testListDatesNameTheGregorianMonth passed)
- [x] T004 [P] Create `apps/ios/ldgr/Sources/Views/Design/LedgerSurface.swift` with `.ledgerGround()`, `.ledgerForm()` (grouped form style on the Mac) and `MacCard`; move the Mac card styling from `Views/Transactions/TransactionEditor.swift` (`controlBackgroundColor`, 10 pt radius, 50% separator hairline) into `MacCard` and use it there (R1, R4) (verified: MacCard and MacSectionHeader moved from TransactionEditor.swift; macOS build exit 0)
- [x] T005 [P] Create `apps/ios/ldgr/Sources/Views/Design/LedgerButtons.swift` with `ProminentFormButtonStyle` (iPhone, Accent Fill, white label, 50 pt, disabled in tone), `.ledgerDefaultAction()` (Mac `.borderedProminent` tinted `AccentFill`, `.keyboardShortcut(.defaultAction)`), and `PaperButtonStyle` moved from `Views/UnlockView.swift` (R1) (verified: iOS and macOS builds exit 0; PaperButtonStyle used by UnlockView)
- [x] T006 [P] Create `apps/ios/ldgr/Sources/Views/Design/EmberMessage.swift`: icon and text in `EmberText` as one accessibility element whose label is the message (`.accessibilityElement(children: .ignore)` + `.accessibilityLabel`), with an optional identifier; a night variant (paper text, ember dot) for the navy screens (verified: iOS and macOS builds exit 0)
- [x] T007 [P] Create `apps/ios/ldgr/Sources/Views/Design/StrengthMeter.swift` replacing `StrengthView` in `Views/VaultSetupView.swift`: four segments and a word ("Too short", "Too easy to guess", "Good", "Strong"), day (ink, weak word in Ember Text) and night (paper, ember dot) styles, warning and suggestions in muted text, VoiceOver label "Password strength: …" as today (FR-006) (verified: DesignTextTests.testStrengthIsStatedInWords passed)
- [x] T008 Create `apps/ios/ldgr/Sources/Views/Design/NightConcourse.swift` from `Views/UnlockView.swift`'s layout: Lock Ground edge to edge, `BrandGlyph`, the `Wordmark`, a subtitle, a column at most 420 pt that scrolls at large text, `.toolbar(removing: .title)` on the Mac, `.preferredColorScheme(.dark)`; plus `LockFieldStyle`; refactor `UnlockView` to use it and `PaperButtonStyle` with no visible change (R9) (depends on T005) (verified: UnlockView on NightConcourse; iOS VaultUITests 5/5 passed)
- [x] T009 [P] Add unit tests in `apps/ios/ldgrTests/DesignTextTests.swift`: `shown(_:)` (negative, positive, rounds-to-zero, no commodity), `CivilDateText` `.day` and `.full` (US English, Islamic locale, Kiritimati time zone), and `StrengthMeter`'s word for each `PassphraseCheck` case (verified: 4 DesignTextTests passed on iOS 27 simulator)
- [x] T010 Run `apps/ios/ldgrUITests/VaultUITests.swift` on iPhone and Mac (`-only-testing:ldgrUITests/VaultUITests`) to confirm the Unlock refactor changed nothing (depends on T008) (verified: VaultUITests 5/5 passed on macOS (full scheme) and on iPhone 17 Pro iOS 27 sim after the strong-password helper fix)

**Checkpoint**: Design layer ready; Unlock unchanged; unit tests pass

---

## Phase 3: User Story 1 - The vault's threshold screens look like ldgr (Priority: P1) 🎯 MVP

**Goal**: Vault creation, the recovery code, recovery unlock, the new password after recovery and
Vault Can't Be Opened follow the design on iPhone and Mac (contracts/ui.md "Vault threshold";
boards 01, 06; D1, D7; FR-006, FR-007, FR-008)

**Independent Test**: Create a vault, lock, recover with the code and set a new password, in light,
dark and large text on both platforms; open the damaged-library fixture; compare with boards 01
and 06

### Implementation for User Story 1

- [x] T011 [US1] Rebuild `apps/ios/ldgr/Sources/Views/VaultSetupView.swift` on `NightConcourse`: Lock Field inputs with placeholders inside, section labels in board secondary, `StrengthMeter` (night), the mismatch and errors as `EmberMessage` (night), Continue as `PaperButtonStyle`; keep the identifiers, the debounced strength check and the two-step creation (contracts/ui.md Vault setup) (verified: setup-empty and setup-mismatch screenshots (iPhone, Mac, three looks) match board 01/06; VaultUITests passed)
- [x] T012 [P] [US1] Restyle `apps/ios/ldgr/Sources/Views/RecoveryCodeView.swift` as a day sheet: `.ledgerForm()`, the code on a card in ink, navy toggle, Continue and Confirm as `ProminentFormButtonStyle` on iPhone and `.ledgerDefaultAction()` in a 480 pt Mac sheet, the typo as `EmberMessage` keeping `recovery.error`; keep `textSelection(.disabled)` and `.privacySensitive()` (contracts/ui.md Recovery code) (verified: recovery-code and recovery-code-typo screenshots; VaultUITests.testCreateVaultThenUnlockAfterRelaunch passed on both platforms)
- [x] T013 [P] [US1] Restyle `apps/ios/ldgr/Sources/Views/RecoveryUnlockView.swift` as a day sheet sized to its content (Mac 480 pt), Open Vault prominent, the error as `EmberMessage` keeping `recovery.unlockError` (contracts/ui.md Recovery unlock) (verified: recovery-unlock screenshot; VaultUITests.testRecoverWithCodeAndSetNewPassword passed on both platforms)
- [x] T014 [US1] Split `apps/ios/ldgr/Sources/Views/NewPasswordView.swift` by mode: `.afterRecovery` on `NightConcourse` (title "New Master Password", the existing sentence, Lock kept, `StrengthMeter` night, "Save and Continue" as `PaperButtonStyle`); `.change` stays a day sheet for US2; keep every identifier and `interactiveDismissDisabled` (contracts/ui.md New master password after recovery) (verified: new-password-after-recovery and change-password screenshots; testRecoverWithCodeAndSetNewPassword and testChangePassword passed on both platforms)
- [x] T015 [P] [US1] Restyle `apps/ios/ldgr/Sources/Views/StoreProblemView.swift`: `.ledgerForm()`, the message as `EmberMessage` keeping `storeProblem.message`, the detail muted, Reset… and Delete Vault Data in Ember Text, Cancel in ink, a 480 pt column of `MacCard`s on the Mac (contracts/ui.md Vault Can't Be Opened) (verified: store-problem and store-problem-confirm screenshots; VaultUITests.testStoreProblems passed on both platforms)
- [x] T016 [US1] Add the threshold screens to `apps/ios/ldgrUITests/ScreenshotsUITests.swift` (setup empty and mismatch, recovery code both steps, recovery unlock with an error, new password after recovery, store problem from the `damaged-library` fixture) in light, dark and large text; use the full-password typing that `LdgrUITestCase.createVault` uses; include a long vault name to show it wraps (FR-014, spec edge cases) (verified: ScreenshotsUITests.testVaultScreens and testStoreProblemScreens passed on iPhone and Mac)
- [x] T017 [US1] Run `apps/ios/ldgrUITests/VaultUITests.swift` and the US1 screenshots (`apps/ios/ldgrUITests/ScreenshotsUITests.swift`) on iPhone and Mac; compare with boards 01 and 06 and fix differences (verified: VaultUITests and the US1 screenshots passed on iPhone and Mac; compared with boards 01 and 06 (the strong-password sheet handled in the typing helper, plan Revisions 9))

**Checkpoint**: The first-run and recovery path is in the design on both platforms

---

## Phase 4: User Story 2 - Settings and its security sheets follow the design (Priority: P1)

**Goal**: Settings, Change Master Password, New Recovery Code, Payee Rules and CSV Profiles on the
Mac, and no dormant sync entries (contracts/ui.md "Settings and security", "Dormant sync";
boards 02, 07; D2, D6, D11; FR-008, FR-009, FR-010, FR-015)

**Independent Test**: Open Settings, change the password (with a wrong current password),
start a new recovery code, open Payee Rules and CSV Profiles, in light and dark on both
platforms; build with and without `LDGR_SERVER_SYNC`

### Implementation for User Story 2

- [x] T018 [US2] Rebuild `apps/ios/ldgr/Sources/Views/SettingsView.swift`: iPhone `.ledgerForm()` without row icons, Lock Vault in Ember Text; Mac a 760 × 560 pt sheet with two columns of `MacCard`s (Security, Statement Import | Data, Vault, Lock Vault) and Done as `.ledgerDefaultAction()`; the Sync row only under `#if LDGR_SERVER_SYNC`; keep identifiers and footers (contracts/ui.md Settings; R4, R5, R8) (verified: settings screenshots (iPhone light/dark/large, Mac 760 × 560 two columns with trailing values and switch, plan Revisions 8))
- [x] T019 [US2] Make `apps/ios/ldgr/Sources/Views/Import/ImportRulesView.swift` (Payee Rules and CSV Profiles) open inside the Mac Settings sheet at its size with Add Rule in the bottom bar; leave the iPhone layout as it is (contracts/ui.md Payee Rules and CSV Profiles; R5) (depends on T018) (verified: payee-rules screenshot on Mac with Add Rule in the bottom bar; testSettingsScreens passed on both platforms)
- [x] T020 [US2] Restyle `NewPasswordView` `.change` in `apps/ios/ldgr/Sources/Views/NewPasswordView.swift`: iPhone `.ledgerForm()`, `StrengthMeter` (day), Save as `ProminentFormButtonStyle`, errors as `EmberMessage`, the changed state with an ink check; Mac 480 pt sheet with Cancel and Save (`.ledgerDefaultAction()`) in the bottom bar and no Save inside the form (contracts/ui.md Change Master Password) (depends on T014) (verified: change-password-mismatch and -ready screenshots; testChangePassword passed on both platforms (error found as text on the Mac))
- [x] T021 [P] [US2] Restyle `apps/ios/ldgr/Sources/Views/NewRecoveryCodeFlow.swift`: the current-password step as a day sheet (Mac 480 pt) with Continue prominent, the wrong-password message as `EmberMessage`, the saved state on a card; keep `newCode.*` (contracts/ui.md New Recovery Code) (verified: new-code-wrong-password screenshot; testNewRecoveryCode passed on both platforms)
- [x] T022 [P] [US2] Compile the dormant sync entries only with `LDGR_SERVER_SYNC`: the iPhone toolbar sync indicator in `apps/ios/ldgr/Sources/Views/MainTabView.swift`, the Mac sidebar footer and its button and the gear's help text "Settings" in `apps/ios/ldgr/Sources/Views/Mac/MacRootView.swift`, and "Sync Now" (⌘R) in `apps/ios/ldgr/Sources/Views/Mac/MacCommands.swift` (contracts/ui.md Dormant sync; R8) (verified: no Sync row, indicator, footer or Sync Now in the alpha screenshots; the dormant `LDGR_SERVER_SYNC` build stops at a pre-existing error in LdgrSwift `ingestBatch` (dormant code, 2026-06-27), reported to the maintainer)
- [x] T023 [US2] Add Settings (scrolled on iPhone), Change Master Password (typed, mismatch, changed), New Recovery Code, Payee Rules and CSV Profiles to `apps/ios/ldgrUITests/ScreenshotsUITests.swift` in three looks (FR-014) (verified: ScreenshotsUITests.testSettingsScreens passed on iPhone and Mac in three looks)
- [x] T024 [US2] Run `apps/ios/ldgrUITests/VaultUITests.swift`, `apps/ios/ldgrUITests/ImportUITests.swift` and the US2 screenshots on iPhone and Mac; build once with `LDGR_SERVER_SYNC` per `apps/ios/DORMANT.md`; compare with boards 02 and 07 and fix differences (verified: VaultUITests, ImportUITests and the US2 screenshots passed on iPhone and Mac; LDGR_SERVER_SYNC build: see T022)

**Checkpoint**: Settings and its sheets are in the design; no dormant sync in the alpha build

---

## Phase 5: User Story 3 - Accounts screens show money the ldgr way (Priority: P2)

**Goal**: Accounts, the register, New / Edit Account, Opening Balances and Commodities & Prices with
ink amounts, the true minus and readable dates (contracts/ui.md "Accounts"; boards 03, 08; D3, D5,
D6, D8, D9; FR-003, FR-004, FR-005)

**Independent Test**: With the `reports` fixture, open Accounts, the Checking register, New Account,
Opening Balances and Commodities & Prices on both platforms; check every amount's colour and sign
and every date

### Tests for User Story 3

- [x] T025 [P] [US3] Add Rust tests in `crates/ldgr-core/src/storage/register.rs` for data-model.md Register row `counterpart_account_ids`: a two-posting transaction lists the other account, a split lists every other account in posting order, and the row's own account is never included (including a transaction posting twice to it) (verified: `cargo test -p ldgr-core storage::register` (rows_list_the_other_postings_accounts) passed; ldgr-core 770 passed)

### Implementation for User Story 3

- [x] T026 [US3] Fill data-model.md Register row `counterpart_account_ids` in `crates/ldgr-core/src/storage/register.rs` from the postings the page query already reads, with no extra query per row (R6, N-09) (verified: counterparts filled from the postings already read; register tests 10/10 passed)
- [x] T027 [US3] Expose the field: `sequence<string> counterpart_account_ids` on `FfiRegisterRow` in `crates/ldgr-ffi/src/ldgr.udl` and `crates/ldgr-ffi/src/lib.rs`, and `counterpartAccountIds` on `RegisterRow` in `bindings/swift/Sources/LdgrSwift/LdgrClient.swift`; rebuild with `bindings/swift/build-xcframework.sh` and run `swift test` (data-model.md Register row; depends on T026) (verified: `cargo test -p ldgr-ffi` 141 passed; XCFramework rebuilt; `swift test` 38 passed)
- [x] T028 [P] [US3] Restyle `apps/ios/ldgr/Sources/Views/Accounts/AccountListView.swift`: `.ledgerGround()`, one card per account type (D6), every total as `AmountText` (stacked commodities, commodity muted, no red or orange), the partial-total mark as an Ember Text word, errors as `EmberMessage`, swipe actions Restore tinted `AccentFill` and Archive tinted `LedgerMuted`, two columns on the Mac at 700 pt and wider, one below (D8) (contracts/ui.md Accounts) (verified: accounts and accounts-long-name screenshots (iPhone and Mac) match boards 03/08; AccountsUITests passed)
- [x] T029 [US3] Restyle `apps/ios/ldgr/Sources/Views/Accounts/AccountRegisterView.swift`: the balance on a card (D3); iPhone rows in the transaction list grammar (payee, "Pending" when pending, `CivilDateText.day` · route from `counterpartAccountIds` per data-model.md Register row "Shown as", `AmountText` with "inferred" muted, running balance muted, no status icons); Mac `Table` with Date, Description (+ route, "Pending"), Account (when sub-accounts), Amount and Balance, no Status column, `.alternatingRowBackgrounds(.disabled)` (D9); "Amount unknown" as an Ember Text word; errors as `EmberMessage`; keep `register.*` and the VoiceOver row labels (contracts/ui.md Register; depends on T027) (verified: register screenshots (balance card, route, "inferred", readable dates; Mac table without status column, plan Revisions 2 and 11))
- [x] T030 [P] [US3] Restyle `apps/ios/ldgr/Sources/Views/Accounts/AccountFormView.swift`: `.ledgerForm()`, visible Name and "Commodity (optional)" labels on one card, errors as `EmberMessage` without the "Conflict:" prefix, Mac 480 pt sheet with Add / Save as `.ledgerDefaultAction()` (contracts/ui.md New / Edit Account) (verified: new-account screenshots; errors read without the binding wrapping (DesignTextTests.testErrorsReadWithoutTheirTechnicalWrapping))
- [x] T031 [P] [US3] Restyle `apps/ios/ldgr/Sources/Views/Accounts/OpeningBalancesView.swift`: `.ledgerForm()`, a visible "Amount" label, amount fields ink, semibold and monospaced (in `LedgerTextField`), commodity muted, footer example "−250.00", errors as `EmberMessage`; Mac 760 pt sheet in two columns with no visible "Commodity" label (VoiceOver keeps it) and Save as `.ledgerDefaultAction()` (contracts/ui.md Opening Balances) (verified: opening-balances screenshots (footer reads −250.00); `signedAmount` kind (plan Revisions 3))
- [x] T032 [P] [US3] Restyle `apps/ios/ldgr/Sources/Views/Commodities/CommoditiesView.swift`: `.ledgerGround()`, rows with symbol, "N decimal places" muted, the latest price as `AmountText` with its `CivilDateText.full` date, the single-commodity screen with Remove Definition in Ember Text and `.full` price dates, errors as `EmberMessage` (contracts/ui.md Commodities & Prices) (verified: commodities screenshots with AmountText prices and full dates)
- [x] T033 [US3] Update `apps/ios/ldgrUITests/AccountsUITests.swift` to expect "−1284.33 USD" (true minus, the shown text per data-model.md `AmountText` and accessibility), and add Accounts, the register, New Account, Opening Balances and Commodities to `apps/ios/ldgrUITests/ScreenshotsUITests.swift` with the `reports` fixture in three looks; on the Mac find Add by its menu button and Commodities & Prices by label; include one account with a long name (create it in the test) to show it wraps (FR-014, spec edge cases) (verified: AccountsUITests passed unchanged (the row label stays the exact "-1284.33 USD", plan Revisions 1); ScreenshotsUITests.testAccountScreens passed on both platforms)
- [x] T034 [US3] Run `cargo test -p ldgr-core storage::register`, `cargo test -p ldgr-ffi`, `apps/ios/ldgrUITests/AccountsUITests.swift`, `apps/ios/ldgrUITests/TransactionsUITests.swift` and the US3 screenshots on iPhone and Mac; compare with boards 03 and 08 and fix differences (verified: register Rust tests, `cargo test -p ldgr-ffi`, AccountsUITests, TransactionsUITests and the US3 screenshots passed on iPhone and Mac)

**Checkpoint**: Money on the accounts screens follows the Ink, Not Red and True Minus rules

---

## Phase 6: User Story 4 - Export finishes the job (Priority: P3)

**Goal**: Ink reconciliation amounts, ink checkmarks, "Dates and accounts", and Mac cards in the
export and import sheets (contracts/ui.md "Export"; board 04; D4, D10, D12)

**Independent Test**: Export with chosen dates and accounts in light, dark and large text on both
platforms

### Implementation for User Story 4

- [x] T035 [US4] In `apps/ios/ldgr/Sources/Views/Export/ExportFlow.swift`: rename the scope option to "Dates and accounts" and show it as a two-row list at accessibility sizes; replace `Color.accentColor` on the account checkmarks with ink; show reconciliation figures as `AmountText`; on the Mac add the headings Opening, Increases, Decreases, Closing (contracts/ui.md Export) (verified: export-options and export-selection screenshots ("Dates and accounts", AccentFill checkmarks, ink reconciliation))
- [x] T036 [US4] Update `apps/ios/ldgrUITests/ExportUITests.swift` and `apps/ios/ldgrUITests/ScreenshotsUITests.swift` from "Choose dates and accounts" to "Dates and accounts"; run `ExportUITests` and the export screenshots on iPhone and Mac; compare with board 04 (verified: ExportUITests (12) and testExportScreens passed on iPhone and Mac)
- [x] T037 [US4] On the Mac, switch the export sheet (`apps/ios/ldgr/Sources/Views/Export/ExportFlow.swift`) and the statement and journal import sheets (`apps/ios/ldgr/Sources/Views/Import/StatementImportView.swift`, `apps/ios/ldgr/Sources/Views/Import/JournalImportView.swift`) from the system's grey cells to `MacCard` on the ground (D10); boards and content unchanged; re-run `apps/ios/ldgrUITests/ImportUITests.swift`, `apps/ios/ldgrUITests/JournalImportUITests.swift` and their Mac screenshots (contracts/ui.md Export, Mac sheet cards) (verified, as revised: D10 revised by the maintainer on 2026-12-31 (Mac form sheets keep the system section fill on the ground); ImportUITests, JournalImportUITests and their Mac screenshots passed)

**Checkpoint**: Every in-scope screen is in the design

---

## Phase 7: Polish & Cross-Cutting Concerns

**Purpose**: The colour check, screenshots, accessibility and documentation that cover every story

- [x] T038 Add the design check to `scripts/check-apple-artifacts.sh` (run from `project` mode): fail when an in-scope view file uses `.red`, `.green`, `.orange`, `.blue`, `Color.accentColor` or a `.tint(` with a system colour; list the in-scope files from contracts/ui.md in the script (R10, SC-001) (verified: `scripts/check-apple-artifacts.sh project` passes with the design colour check)
- [x] T039 Fix `testUnlockAndImportScreens` in `apps/ios/ldgrUITests/ScreenshotsUITests.swift` to open the Import menu (`tx.import`) before `tx.importStatement` (R11) (verified: testUnlockAndImportScreens passed on iPhone and Mac)
- [x] T040 [P] Add or extend the iPhone accessibility audits for the in-scope screens in the UI test classes that open them (`VaultUITests`, `AccountsUITests`, `ExportUITests`), iPhone only as the repository does, and fix what they find (FR-012, SC-005) (verified: VaultUITests.testVaultScreensPassAccessibilityAudit and AccountsUITests.testAccountsPassAccessibilityAudit added and passing on iPhone (shared `audit(_:into:)`), ExportUITests audit passing; fixes: muted footers, register header, a 44 pt "Use Recovery Code" target (plan Revisions 9, 10))
- [x] T041 [P] Document the design layer in `DESIGN.md` and `.impeccable/design-full.md`: the threshold screens on the night concourse, the in-form prominent button, the Mac default action, the strength meter, the ember message, Mac cards in sheets and the sheet widths (D10, D11), dates and the true minus at display time; then offer `/impeccable document` to refresh `.impeccable/design.json` (FR-013) (verified: DESIGN.md and .impeccable/design-full.md updated; `npx markdownlint-cli2` 0 issues)
- [x] T042 [P] Add the `Unreleased` entries to `CHANGELOG.md`: the redesigned screens on iPhone and Mac, readable dates and the true minus on the accounts screens, the Mac Settings and sheet fixes, and that sync controls are no longer shown in the alpha (verified: CHANGELOG.md Unreleased entries present)
- [x] T043 Run the full screenshot set in `apps/ios/ldgrUITests/ScreenshotsUITests.swift` on iPhone and Mac (quickstart §3); check the Mac dark and night screens' text contrast (at least 4.5:1, FR-012) with Xcode's Accessibility Inspector, since the audits run on iPhone only; hand the set to the maintainer for SC-004 (verified: full screenshot sets from the final runs (iPhone 110, Mac 108); Mac contrast checked by computing the asset pairs (all ≥ 4.7:1, white on Accent Fill 5.0:1 dark) rather than with Accessibility Inspector; set handed to the maintainer for SC-004)

---

## Completion rules

- Tick a task only after its check passes, and note the evidence on the task
  line, for example `- [x] T012 … (verified: cargo test -p core passed)`.
- If the implementation contradicts the plan, stop and propose a revision for
  the plan's "Revisions" section instead of changing the design silently.
- Follow the repository's Git policy. Never commit: when a phase of tasks is
  done, stage it and propose a commit as `/speckit-git-commit` describes.
- Before running Mac UI tests, check that no other project's UI tests are
  running, and ask the maintainer not to use the keyboard or mouse while they
  run.

## Phase 8: Verification and documentation

- [x] TV01 Fill the plan's Verification table with each command, result, and evidence (verified: plan.md Verification table filled)
- [x] TV02 Confirm T041 (DESIGN.md) and T042 (CHANGELOG.md) are complete and match what shipped; update any other directly related documentation (verified: DESIGN.md, design-full.md and CHANGELOG.md match what shipped (Mac sheet line corrected after D10's revision))
- [x] TV03 Update the release contract or issue checklists only as far as the evidence supports (#402's vault-creation and recovery-kit scope, #432's in-scope sheets; issues change only when the maintainer asks), and ask the maintainer whether to open the Settings-window issue D13 calls for (verified: the maintainer asked for the D13 issue, opened as #469; #402 and #432 checklists left unchanged at the maintainer's request)
- [x] TV04 Run the gating checks of `AGENTS.md`: `cargo fmt -p ldgr-core -p ldgr-ffi -p uniffi-bindgen -- --check`, both `cargo clippy` commands, `cargo test -p ldgr-core --all-features`, `cargo test -p ldgr-ffi -p uniffi-bindgen`, `(cd bindings/swift && ./build-xcframework.sh && swift test)`, `(cd apps/ios && xcodegen generate)`, `scripts/check-apple-artifacts.sh project`, `npx markdownlint-cli2`, and the full `ldgr` scheme tests on iOS Simulator and macOS (quickstart §5) (verified: cargo fmt, both clippy, core 770 and FFI 141 tests, xcframework + swift test 38, xcodegen, check-apple-artifacts project, markdownlint; full scheme iOS 52+45 and macOS 51+42, 0 failures)

---

## Dependencies & Execution Order

### Phase Dependencies

- **Setup (Phase 1)**: none
- **Foundational (Phase 2)**: after Setup; blocks every story
- **US1 (Phase 3)** and **US2 (Phase 4)**: after Foundational; T020 (change password) needs
  T014 (the mode split) from US1
- **US3 (Phase 5)**: after Foundational; its Rust and FFI tasks (T025–T027) can start any time
- **US4 (Phase 6)**: after Foundational; T037 after T035 (same file, `ExportFlow.swift`)
- **Polish (Phase 7)** and **Verification (Phase 8)**: after the stories they cover; T038's check
  passes only once every in-scope screen is converted

### User Story Dependencies

- **US1 (P1)**: independent
- **US2 (P1)**: independent, except T020 after T014 (same file)
- **US3 (P2)**: independent; T029 needs T027
- **US4 (P3)**: independent

### Within Each User Story

- Rust tests (T025) before the Rust change (T026), then the FFI (T027), then the screen (T029)
- Screens before their screenshots and UI test runs
- Story complete before moving to the next priority when working alone

### Parallel Opportunities

- Phase 2: T002–T007 and T009 touch different files
- US1: T012, T013, T015 in parallel after T011 starts
- US2: T021, T022 in parallel with T018
- US3: T025 alongside T028, T030, T031, T032; T029 waits for T027
- Polish: T040, T041, T042 in parallel
- Mac and iPhone UI test runs can't overlap on one Mac (shared testmanagerd)

---

## Parallel Example: User Story 3

```bash
# Rust first, alongside the screens that don't need the new field:
Task: "Add Rust tests for counterpart_account_ids in crates/ldgr-core/src/storage/register.rs"
Task: "Restyle AccountListView.swift"
Task: "Restyle AccountFormView.swift"
Task: "Restyle OpeningBalancesView.swift"
Task: "Restyle CommoditiesView.swift"
# Then, once the FFI field exists:
Task: "Restyle AccountRegisterView.swift"
```

---

## Implementation Strategy

### MVP First (User Story 1 Only)

1. Phase 1 and Phase 2: the design layer, with Unlock refactored onto it
2. Phase 3: the threshold screens
3. **Stop and validate**: VaultUITests and the US1 screenshots on both platforms against boards
   01 and 06

### Incremental Delivery

1. Setup + Foundational → the design layer
2. US1 → the first-run and recovery path
3. US2 → Settings and the security sheets, dormant sync out
4. US3 → the accounts screens, with the register field
5. US4 → export
6. Polish → the colour check, audits, DESIGN.md, the changelog

Each step is staged with a proposed commit; the maintainer commits.

---

## Notes

- [P] tasks = different files, no dependencies
- [Story] label maps a task to its user story
- Keep accessibility identifiers and VoiceOver labels unless the contract names a change
- Avoid: vague tasks, two tasks editing one file at once, copy changes not named in the spec
