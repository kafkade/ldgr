---

description: "Tasks for spec 006: amounts shown in the owner's number format"
---

# Tasks: Amounts shown in the owner's number format

**Input**: Design documents from `specs/006-grouped-amounts/`

**Prerequisites**: [plan.md](plan.md), [spec.md](spec.md), [research.md](research.md),
[data-model.md](data-model.md), [contracts/showing-amounts.md](contracts/showing-amounts.md),
[quickstart.md](quickstart.md)

**Tests**: Included. The spec's success criteria and the plan's Verification table name a test
for every requirement.

**Organization**: Tasks are grouped by user story so each story can be implemented and tested on
its own.

## Format: `[ID] [P?] [Story] Description`

- **[P]**: Can run in parallel (different files, no dependencies)
- **[Story]**: Which user story this task belongs to (US1–US4)
- Paths are from the repository root

---

## Phase 1: Setup

**Purpose**: A known baseline before anything changes

- [x] T001 Record the baseline: run `cargo test -p ldgr-core --all-features && cargo test -p ldgr-ffi -p uniffi-bindgen` and `(cd bindings/swift && ./build-xcframework.sh && swift test)`, and note any failure that exists before this feature in the plan's Revisions (none expected on `787b14c`) (verified 2026-12-31 on 787b14c: ldgr-core 770 passed, ldgr-ffi 141 passed, swift test 38 passed; no failure before this feature)

---

## Phase 2: Foundational (the one rule, across the FFI)

**Purpose**: `display_localized`, the `show_amount` export and `LdgrSwift.NumberFormat` /
`LdgrAmount.shown`. Every story depends on these.

**⚠️ CRITICAL**: No user story work can begin until this phase is complete.

- [x] T002 Add `minimum_grouping_digits: u8` to `LocaleSeparators` in `crates/ldgr-core/src/accounting/quantity.rs` (data-model.md `NumberFormat.minimum grouping digits`; 0 is read as 1) and to every place that builds one (the `quantity` tests and `normalize_localized_amount` in `crates/ldgr-ffi/src/lib.rs`); `normalize_localized` ignores it. Run `cargo test -p ldgr-core --all-features accounting::quantity`: unchanged results (verified: cargo test -p ldgr-core --all-features accounting::quantity, existing entry tests unchanged)
- [x] T003 Write the failing tests for `display_localized` in the `tests` module of `crates/ldgr-core/src/accounting/quantity.rs`: the quickstart §1 cases (en_US, de_DE, fr_FR with U+202F, en_IN 3/2, es_ES and pl_PL with minimum grouping 2, de_CH apostrophe, no grouping), no display precision (stored decimals kept, never grouped), U+2212 for negatives, `0.00` for −0.004 at two places, the largest 28-digit amount, and `Err(LocalizedAmountError::Separators)` for clashing or digit separators; plus a proptest that removing the grouping separators, writing `-` for U+2212 and calling `normalize_localized` gives the rounded value (data-model.md `Shown amount` invariants) (verified: shown_amounts_follow_the_number_format, shown_amounts_refuse_unusable_separators, proptest shown_amounts_read_back_as_the_rounded_value)
- [x] T004 Implement `pub fn display_localized(q: Decimal, decimal_places: Option<u32>, separators: LocaleSeparators) -> Result<String, LocalizedAmountError>` in `crates/ldgr-core/src/accounting/quantity.rs` per data-model.md `Shown amount` (steps) and `NumberFormat.decimal`, `NumberFormat.grouping`, `NumberFormat.primary group`, `NumberFormat.secondary group`, `NumberFormat.minimum grouping digits`: round through `display` when a precision is given; move `normalize_localized`'s separator checks into one private `validate` both functions call (research R3). T003's tests pass (verified: cargo test -p ldgr-core --all-features accounting::quantity, 17 passed; separator checks shared through LocaleSeparators::validate)
- [x] T005 In `crates/ldgr-ffi/src/ldgr.udl` and `crates/ldgr-ffi/src/lib.rs`: add `u8 minimum_grouping_digits = 1;` to `FfiNumberFormat`; add `[Throws=LdgrError] string show_amount(string amount, u32? decimal_places, FfiNumberFormat format)` inside the panic guard, with a private `separators(&FfiNumberFormat) -> Result<LocaleSeparators, LdgrError>` shared with `normalize_localized_amount`; remove `format_amount` and replace its test with `show_amount` tests (rounding, no precision, a de_DE format, an unreadable amount, clashing separators) (contracts/showing-amounts.md FFI) (verified: cargo test -p ldgr-ffi -- localized_amounts_and_postings_check commodit, 2 passed)
- [x] T006 Regenerate the bindings and XCFramework with `(cd bindings/swift && ./build-xcframework.sh)` (updates `bindings/swift/Sources/LdgrFFI/ldgr.swift`) (verified: build-xcframework.sh exit 0; ldgr.swift has showAmount and minimumGroupingDigits)
- [x] T007 In `bindings/swift/Sources/LdgrSwift/LdgrClient.swift`: add `public struct NumberFormat` with `init(locale:)` (research R2: separators and group sizes from `NumberFormatter`, minimum grouping digits from formatting 10^p and 10^(p+1)), `static let canonical` and an internal `FfiNumberFormat` conversion (data-model.md `NumberFormat` fields); add `LdgrAmount.shown(_:decimalPlaces:format:)`, falling back to `.canonical` when `show_amount` reports unusable separators (research R3); remove `LdgrAmount.display`; make `normalize(_:locale:)` and `localized(_:locale:)` use `NumberFormat` instead of the per-call `numberFormat(_:)` (verified: swift test, 38 passed)
- [x] T008 In `bindings/swift/Tests/LdgrSwiftTests/LdgrSwiftTests.swift`: replace the `LdgrAmount.display` assertions with `LdgrAmount.shown` ones and add `NumberFormat(locale:)` checks for en_US, de_DE, fr_FR, en_IN, es_ES, pl_PL and de_CH (the research R2 table), then run `(cd bindings/swift && swift test)` (verified: swift test, 38 passed, including NumberFormat for en_US, de_DE, fr_FR, en_IN, es_ES, pl_PL, de_CH)

**Checkpoint**: `cargo test -p ldgr-core --all-features accounting::quantity`, `cargo test -p ldgr-ffi -- show_amount` and `swift test` pass; the app doesn't build yet (`LdgrAmount.display` is gone), which US1 fixes.

---

## Phase 3: User Story 1 - Read large amounts at a glance, the same on every screen (Priority: P1) 🎯 MVP

**Goal**: Every read-only amount in the app shows in the owner's number format, identically on
every screen.

**Independent Test**: In US English, Germany, France and India, the balance sheet, Accounts,
Checking's register and the transactions list show the expected text, and Checking's balance
reads the same on all four (spec User Story 1).

### Tests for User Story 1

- [x] T009 [P] [US1] Add `LDGR_FIXTURE=grouping` to `apps/ios/ldgr/Sources/Services/UITestHooks.swift` (documented in the file's header list): the demo ledger plus `Assets:Bank:Reserve` with an opening deposit of 1234567.89 USD, so Indian grouping (`12,34,567.89`) shows; keep it inside `#if DEBUG` and cross-check its totals with hledger 1.52 in a comment, as the other fixtures do (verified: `LDGR_FIXTURE=grouping`, 5 transactions; hledger 1.52: Checking 4820.15, Reserve 1234567.89, Assets 1289750.52)
- [x] T010 [P] [US1] Create `apps/ios/ldgrUITests/NumberFormatUITests.swift` (class `NumberFormatUITests: LdgrUITestCase`, a `start(region:)` helper adding `-AppleLocale <region>` and `-AppleLanguages (en)` to the launch arguments) with `testGermanAmountsReadTheSameOnEveryScreen` (`55.182,63` on the balance sheet; Checking `4.820,15` on Reports, Accounts, its register and the transactions list), `testFrenchGroupingUsesNarrowSpaces` (`55 182,63` with U+202F) and `testIndianGroupingOnTheGroupingFixture` (`12,34,567.89`), on iOS and macOS (verified: NumberFormatUITests passed on iOS Simulator (iPhone 17, iOS 26.5) and macOS)
- [x] T011 [P] [US1] Update the hosted tests for the new text: `apps/ios/ldgrTests/AppTests.swift` (`testDisplayPrecisionOnlyChangesWhatIsShown`: grouped and U+2212 output, plus `DisplayPrecisions` with de_DE, fr_FR, en_IN and es_ES formats) and `apps/ios/ldgrTests/DesignTextTests.swift` (verified: hosted tests on macOS and iOS, 56 run, 0 failures; testAmountsFollowTheOwnersNumberFormat added)

### Implementation for User Story 1

- [x] T012 [US1] In `apps/ios/ldgr/Sources/Services/LedgerModels.swift`: give `DisplayPrecisions` a `format: NumberFormat` (default `.canonical`) and make `number(_:commodity:)` call `LdgrAmount.shown(amount, decimalPlaces: places[commodity], format: format)` (no precision for an undefined commodity), returning the stored text if that fails; add `exact(_:commodity:)` (no rounding, for the editor); make `CommodityAmount.isNegative` recognise U+2212; keep `CommodityAmount.display` (no argument) as the exact stored text, without going through the format (verified: hosted tests; isNegative reads U+2212; `display` stays the stored text)
- [x] T013 [US1] Inject the format at the roots: in `apps/ios/ldgr/Sources/Views/MainTabView.swift` and `apps/ios/ldgr/Sources/Views/Mac/MacRootView.swift`, read `@Environment(\.locale)`, build `NumberFormat(locale:)` once per locale change (and on `NSLocale.currentLocaleDidChangeNotification`), and pass `store.displayPrecisions` with that format into `\.displayPrecisions` (research R2) (verified: `AmountFormatting` modifier in LedgerModels.swift, used by both roots; German, French and Indian UI tests passed)
- [x] T014 [P] [US1] In `apps/ios/ldgr/Sources/Views/Import/StatementImportView.swift` (`signed(_:sign:)`), drop the `LdgrAmount.localized` step and use `precisions.number` alone (verified: ImportUITests passed on iOS and macOS)
- [x] T015 [P] [US1] In `apps/ios/ldgr/Sources/Views/Commodities/CommoditiesView.swift`, write the precision example (`e.g. 1,234.50`) through `DisplayPrecisions` with the environment's format instead of `LdgrAmount.display` (verified: builds; the example goes through `LdgrAmount.shown` with the environment format)
- [x] T016 [US1] Check every surface in the contract table (contracts/showing-amounts.md App) reads through `DisplayPrecisions`, including `ReportComponents.swift`, `NetWorthReportView.swift`, `AccountListView.swift`, `AccountRegisterView.swift`, `TransactionListView.swift` (its sign plus magnitude), `LedgerText.swift` and `ExportFlow.swift`; fix any that doesn't, and confirm with `rg 'LdgrAmount\.(display|localized)' apps/ios/ldgr/Sources` that only editable fields remain (FR-002) (verified: AmountText and the transactions list row now read the environment, plan Revisions 2; `LdgrAmount.localized` only in TransactionDraft.swift)
- [x] T017 [US1] Update the US English expectations to grouped text in `apps/ios/ldgrUITests/ReportsUITests.swift` (13, e.g. `55,182.63`, and the precision test's `55,183`) and `apps/ios/ldgrUITests/AccountsUITests.swift` (5), then run `ReportsUITests`, `AccountsUITests` and `NumberFormatUITests` on the iOS Simulator and macOS (quickstart §3) (verified: ReportsUITests and AccountsUITests passed on iOS and macOS)

**Checkpoint**: US1 works on its own; the app builds and shows grouped amounts in four regions.

---

## Phase 4: User Story 2 - Entry stays exact and familiar (Priority: P1)

**Goal**: The editor's read-only parts follow the format; editable fields stay ungrouped and save
back unchanged.

**Independent Test**: In each of the four regions, open and save each demo transaction without
edits and find every stored amount unchanged; in Germany the Rent field reads `1950,00` and the
board `1.950,00` (spec User Story 2).

### Tests for User Story 2

- [x] T018 [P] [US2] In `apps/ios/ldgrTests/TransactionDraftTests.swift`, add a test that builds each demo transaction's draft in en_US, de_DE, fr_FR and en_IN, checks each field holds the stored amount with only the region's decimal separator, and that saving the unchanged draft yields the stored amounts (FR-005, SC-004) (verified: testUntouchedDraftsSaveUnchangedInEveryRegion passed on iOS and macOS)
- [x] T019 [P] [US2] Add `testEditorFieldStaysUngrouped` to `apps/ios/ldgrUITests/NumberFormatUITests.swift`: in de_DE, open Rent, see the field `1950,00` and the board `1.950,00`, save, and find Checking's balance unchanged (verified: testEditorFieldStaysUngrouped passed on iOS and macOS; checks the field on both and the strip on the Mac, plan Revisions 1)

### Implementation for User Story 2

- [x] T020 [US2] In `apps/ios/ldgr/Sources/Views/Transactions/TransactionEditor.swift`, show the board, balance strip and inferred amounts through `precisions.exact` instead of `LdgrAmount.localized`; leave the editable fields (`TransactionDraft.swift`) on `LdgrAmount.localized` (research R5) (verified: Mac strip reads "one amount inferred: −1.950,00 USD"; inferred placeholder `−1.950,00 inferred`)

**Checkpoint**: US1 and US2 both work; nothing stored changes.

---

## Phase 5: User Story 3 - Find a transaction by the amount as it's shown (Priority: P2)

**Goal**: The register's search finds amounts written as shown in the owner's region.

**Independent Test**: In each of the four regions, searching Checking's register for the rent
written as shown finds it; `12.50` in Germany is matched as text only (spec User Story 3).

### Tests for User Story 3

- [x] T021 [P] [US3] In the `tests` module of `crates/ldgr-core/src/storage/register.rs`, add failing tests: with de_DE separators `1.950,00` and `1950` find 1950.00 and `12.50` matches descriptions only; with en_US separators `1,950.00` finds it; with no separators today's canonical search is unchanged (verified: search_reads_amounts_in_the_owners_number_format)

### Implementation for User Story 3

- [x] T022 [US3] Add `search_separators: Option<LocaleSeparators>` to `RegisterQuery` in `crates/ldgr-core/src/storage/register.rs` (data-model.md `Register query.search_separators`), include it in the redacting `Debug`, make `Search::new` use `normalize_localized` when it's set (research R6), and update every other `RegisterQuery` constructor (`crates/ldgr-core/src/storage/account_tree.rs`, the register tests); T021 passes (verified: cargo test -p ldgr-core --all-features, 774 passed; `Debug` unchanged, plan Revisions 5)
- [x] T023 [US3] In `crates/ldgr-ffi/src/ldgr.udl` and `crates/ldgr-ffi/src/lib.rs`: add `FfiNumberFormat? search_format = null;` to `FfiRegisterQuery`, map it with the `separators` helper (an unusable format is `InvalidInput`), and add an FFI register test searching `1.950,00` with a de_DE format; then regenerate with `(cd bindings/swift && ./build-xcframework.sh)` (verified: register_search_reads_the_owners_number_format; XCFramework rebuilt)
- [x] T024 [US3] In `bindings/swift/Sources/LdgrSwift/LdgrClient.swift`, add `RegisterQuery.searchFormat: NumberFormat?` (default nil) and pass it through; add a `swift test` case in `bindings/swift/Tests/LdgrSwiftTests/LdgrSwiftTests.swift` that finds 1950.00 with `1.950,00` and a de_DE format (verified: swift test, 38 passed)
- [x] T025 [US3] In `apps/ios/ldgr/Sources/Services/LedgerModels.swift` (the register model's query builder) pass the environment's `NumberFormat` as `searchFormat`, supplied by `apps/ios/ldgr/Sources/Views/Accounts/AccountRegisterView.swift` (verified: `RegisterModel.searchFormat` set from the environment and part of `filterKey`)
- [x] T026 [US3] Add `testSearchFindsTheAmountAsShown` to `apps/ios/ldgrUITests/NumberFormatUITests.swift`: `1,950.00` in en_US and `1.950,00` in de_DE find Rent in Checking's register (SC-005) (verified: passed on iOS and macOS)

**Checkpoint**: search works in every region; existing register tests still pass.

---

## Phase 6: User Story 4 - VoiceOver reads amounts as numbers (Priority: P2)

**Goal**: Every spoken amount is the shown text and is spoken as one number.

**Independent Test**: The owner's VoiceOver pass in US English, German and French (quickstart §5).

- [x] T027 [US4] Check that spoken labels use the shown text with U+2212: `BalanceState.spoken` (`LedgerModels.swift`), the register row label (`AccountRegisterView.swift`), net worth point labels (`NetWorthReportView.swift`) and export lines (`ExportFlow.swift`); fix any that still speak exact stored text (research R7) (verified: review; BalanceState.spoken, the register row label, net worth points and export lines all read through DisplayPrecisions; no change needed)
- [ ] T028 [US4] Ask the owner to run the VoiceOver pass (quickstart §5) on iPhone and Mac and record the result in the plan's Verification table (FR-007, SC-006); until it's run, record it as "Blocked: owner's VoiceOver pass". If a region's grouping breaks speech, propose the research R7 fallback as a plan revision (Blocked: the owner's VoiceOver pass; recorded as Blocked for FR-007 and SC-006 in the plan's Verification table)

**Checkpoint**: all user stories are done.

---

## Phase 7: Polish & Cross-Cutting Concerns

- [x] T029 [P] Update `AGENTS.md` Conventions ("Commodities and prices"): display is `accounting::quantity::display_localized` (FFI `show_amount`), in the owner's number format, and never changes stored amounts (verified: AGENTS.md Conventions, "Commodities and prices")
- [x] T030 Run the gating checks: `cargo test -p ldgr-core --all-features && cargo test -p ldgr-ffi -p uniffi-bindgen`, both `cargo clippy` commands and `cargo fmt … --check` from AGENTS.md, `npx markdownlint-cli2`, `scripts/check-apple-artifacts.sh project`, and `cargo test -p ldgr-cli -p ldgr-server -p ldgr-wasm --all-features` (dormant crates still build) (verified: cargo test core 774 / ffi 142 passed, both clippy commands clean, fmt clean, markdownlint 0 issues, check-apple-artifacts project ok, dormant crates 22 result lines ok)
- [x] T031 Run the app suites that show amounts on the iOS Simulator and macOS: `ReportsUITests`, `AccountsUITests`, `TransactionsUITests`, `ExportUITests`, `ImportUITests`, `JournalImportUITests` and `NumberFormatUITests`, plus the hosted tests (quickstart §3, §4) (verified: iOS: hosted 56 and Transactions, Export, Import, JournalImport 16 passed; macOS: those plus NumberFormatUITests 21 passed)
- [x] T032 Take the screenshot set (quickstart §6) and check large figures still fit on iPhone and Mac (verified: ScreenshotsUITests on iPhone 17, iOS 26.5: reports, accounts and register shots in light, dark and large text show grouped amounts; at the largest text size long amounts wrap mid-number, which `−120.00` (no grouping) shows too, so it is an existing layout issue, proposed as a follow-up; `testTransactionScreens` fails twice in its large-text look because the keypad covers `tx.payee`, not on amount text, and wasn't run on main)

---

## Completion rules

- Tick a task only after its check passes, and note the evidence on the task
  line, for example `- [x] T012 … (verified: cargo test -p core passed)`.
- If the implementation contradicts the plan, stop and propose a revision for
  the plan's "Revisions" section instead of changing the design silently.
- Follow the repository's Git policy. Never commit: when a phase of tasks is
  done, stage it and propose a commit as `/speckit-git-commit` describes.

## Phase N+1: Verification and documentation

- [x] TV01 Fill the plan's Verification table with each command, result, and evidence (verified: plan.md Verification, 2026-12-31; FR-007 and SC-006 Blocked on the owner's VoiceOver pass)
- [x] TV02 Update directly related documentation and the changelog's Unreleased section (`Changed`: amounts are shown in the owner's number format, grouped, on every screen; the register finds amounts written as shown) (verified: CHANGELOG Unreleased › Changed entry; AGENTS.md Conventions)
- [x] TV03 Update the release contract or issue checklists only as far as the evidence supports (verified: docs/release-alpha.md is a contract without status, so it is unchanged; the #431 checklist is left to the maintainer)

---

## Dependencies & Execution Order

### Phase Dependencies

- **Setup (Phase 1)**: none
- **Foundational (Phase 2)**: after Setup; blocks every story. T002 → T003 → T004 (one file), then T005 → T006 → T007 → T008
- **US1 (Phase 3)**: after Phase 2. It also restores the app build
- **US2 (Phase 4)**: after US1's T012 (`DisplayPrecisions.exact`)
- **US3 (Phase 5)**: after Phase 2; T025 needs US1's T012/T013 (the format in the environment)
- **US4 (Phase 6)**: after US1 (labels read the shown text)
- **Polish and verification**: after the stories

### Within each story

- Tests first, and they fail before the implementation (T003 before T004, T021 before T022)
- Rust before FFI, FFI before the regenerated bindings, bindings before Swift

### Parallel Opportunities

- US1: T009, T010 and T011 (different files), then T014 and T015 after T012
- US2: T018 and T019
- US3's Rust work (T021–T023) can run while US1's UI tests run; T025 waits for US1
- Polish: T029 alongside T030

---

## Parallel Example: User Story 1

```text
Task: "Add LDGR_FIXTURE=grouping in apps/ios/ldgr/Sources/Services/UITestHooks.swift"
Task: "Create apps/ios/ldgrUITests/NumberFormatUITests.swift"
Task: "Update apps/ios/ldgrTests/AppTests.swift and DesignTextTests.swift"
```

---

## Implementation Strategy

### MVP First (User Story 1)

1. Phase 1 and Phase 2 (the rule, the FFI, `LdgrSwift`)
2. Phase 3 (US1): every screen in the owner's format
3. Stop and validate with quickstart §3; stage and propose a commit

### Incremental Delivery

1. US1 → grouped amounts everywhere (MVP)
2. US2 → the editor's read-only parts, entry unchanged
3. US3 → search by the amount as shown
4. US4 → the owner's VoiceOver pass
5. Polish, verification, changelog

---

## Notes

- [P] tasks touch different files and don't depend on unfinished tasks
- UDL changes in T005 and T023 each need the XCFramework regenerated before Swift builds
- Before Mac UI tests, check `ps` for other projects' `xcodebuild` UI runs; use an idle simulator
  for iOS
