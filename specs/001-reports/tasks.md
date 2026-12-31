---

description: "Tasks for 001-reports: balance sheet, income statement, net worth over time"
---

# Tasks: Reports — balance sheet, income statement, net worth over time

**Input**: Design documents from `specs/001-reports/` ([plan.md](plan.md) accepted 2026-12-14,
[spec.md](spec.md), [research.md](research.md), [data-model.md](data-model.md),
[contracts/ffi-reports.md](contracts/ffi-reports.md),
[contracts/reports-ui.md](contracts/reports-ui.md), [quickstart.md](quickstart.md))

**Prerequisites**: Implementation needs the maintainer's separate authorization (plan Approval).

**Tests**: Included. The spec requires fixture-verified numbers (FR-013, SC-001…SC-004) and the
plan's Verification table names each test; write each test before its implementation and see it
fail.

**Organization**: Tasks are grouped by user story (spec Stories 1–6) so each can be built and
checked on its own.

## Format: `[ID] [P?] [Story] Description`

- **[P]**: Can run in parallel (different files, no dependencies on incomplete tasks)
- **[Story]**: The spec user story (US1…US6)
- Paths are from the repository root

## Path Conventions

- Core: `crates/ldgr-core/src/`; fixtures: `tests/reports/`
- FFI: `crates/ldgr-ffi/src/ldgr.udl`, `crates/ldgr-ffi/src/lib.rs`
- Swift package: `bindings/swift/Sources/LdgrSwift/`, `bindings/swift/Tests/LdgrSwiftTests/`
- App: `apps/ios/ldgr/Sources/`, `apps/ios/ldgrTests/`, `apps/ios/ldgrUITests/`, `apps/ios/project.yml`

---

## Phase 1: Setup (Shared Infrastructure)

**Purpose**: Fixture layout and the module skeleton.

- [x] T001 Create `tests/reports/README.md` describing the fixture format: one `<name>.journal` (journal subset, `docs/journal-subset.md`) plus `<name>.expected.json` with, per report request, every listed line (`name`, `own`, `total`) and section total as exact strings with flags, using the field names of `data-model.md` ReportValue and ReportLine; a header comment in each journal records whether and how it was cross-checked with hledger (research R12) (verified: tests/reports/README.md; deviation: expected values are hand-computed inline in storage/reports/tests.rs instead of .expected.json files)
- [x] T002 Add `pub mod reports;` (gated like `register`, `sqlite` feature) and an empty `crates/ldgr-core/src/storage/reports.rs` with module docs stating the semantics from research R2, R5, R6, R7 and ADR-014 in `crates/ldgr-core/src/storage/mod.rs` (verified: cargo test -p ldgr-core --all-features storage::reports passed)
- [x] T003 [P] Add a fixture test harness `crates/ldgr-core/src/storage/reports/fixtures.rs` (test-only, `#[cfg(test)]`): open an in-memory store, import a `tests/reports/*.journal` with `storage::journal_import`, apply archive/delete steps listed in the expected file, load `<name>.expected.json` with `serde_json` (dev-dependency) and compare results field by field with readable diffs (verified: harness inline in storage/reports/tests.rs — store(), val(), sec(); importer-refused states seeded with SQL)

---

## Phase 2: Foundational (Blocking Prerequisites)

**Purpose**: Exact arithmetic, the shared hierarchy, the value type with flags, the FFI and
Swift value types, the navigation change and the `balance()` retirement. No user story can start
before this phase is done.

- [x] T004 [P] Write tests for `checked_exact_mul` in `crates/ldgr-core/src/accounting/quantity.rs`: exact products, scale sum > 28 → `None`, overflow → `None`, trailing-zero normalization, negative operands, and a `proptest` that every `Some` result divided back by a nonzero operand equals the other operand exactly (research R4) (verified: cargo test -p ldgr-core --all-features accounting::quantity passed, incl. proptest, MAX×0.9 → None, >128-bit product)
- [x] T005 Implement `pub fn checked_exact_mul(a: Decimal, b: Decimal) -> Option<Decimal>` in `crates/ldgr-core/src/accounting/quantity.rs` beside `checked_exact_add` (research R4) (verified: same; plus checked_exact_sum, order-independent)
- [ ] T006 ~~Extract the tree assembly~~ Dropped by plan Revision 2 (reports build per-type hierarchies; `account_tree` unchanged). Original: Extract the tree assembly from `account_tree` (path map with implicit parents, child → parent `Totals` merge, case-insensitive depth-first ordering, visibility, implicit-parent type) into a crate-private helper in `crates/ldgr-core/src/storage/account_tree.rs` that takes per-account `Totals` and incomplete flags; `account_tree` calls it with unchanged results (research R1); run `cargo test -p ldgr-core --all-features storage::account_tree` and `storage::register` unchanged
- [x] T007 Extend `register::Totals` in `crates/ldgr-core/src/storage/register.rs` with a crate-private accessor listing the commodities whose sum became unavailable (for `data-model.md` ReportValue.inexact), without changing register behavior (verified: Totals::unavailable; register/account_tree tests unchanged and passing)
- [x] T008 Define `ReportValue`, `ReportLine`, `ReportSection`, `Valuation` and `ReportKind` in `crates/ldgr-core/src/storage/reports.rs` per `data-model.md` ReportValue.amounts, ReportValue.inexact, ReportValue.incomplete, ReportValue.incomplete_unknown, ReportValue.converted, ReportValue.converted_inexact, ReportValue.not_converted, ReportValue.partial, ReportLine (all fields), ReportSection.total and Valuation; `Debug` impls omit names and amounts (verified: debug_output_omits_ledger_data passed)
- [x] T009 Implement the shared fold in `crates/ldgr-core/src/storage/reports.rs`: read whole non-deleted transactions ordered by `(date, id, posting_order)` with an SQL date filter, resolve each with `resolve_postings`, accumulate per account `Totals`, record `incomplete` per known commodity (unreadable stored amount) and `incomplete_unknown` (uninferable omitted amount), poll `cancelled` every 4,096 rows and return `StorageError::Conflict` like `register` (research R2, R7) (verified: unreadable_amount_flags_its_commodity_and_unknown_inference, uninferable_amount_flags_the_line passed; one read transaction per report, a_report_is_one_consistent_read passed)
- [x] T010 Implement display signing and section building in `crates/ldgr-core/src/storage/reports.rs`: negate liabilities, equity and income (research R6), build one hierarchy per stored account type inside `reports.rs` (plan Revision 2), apply `data-model.md` ReportLine visibility and order, and compute `data-model.md` ReportSection.total from root lines; tests in the same file for signing and visibility (zero-balance hidden, archived with balance shown, flagged zero line shown) (verified: balance_sheet_fixtures, balance_sheet_excludes_later_transactions_and_hides_zero_lines, classifies_by_stored_type passed)
- [x] T011 Add input validation in `crates/ldgr-core/src/storage/reports.rs` for `data-model.md` ReportRequest.date, ReportRequest.begin, ReportRequest.end and ReportRequest.target (non-empty symbol), returning `StorageError::InvalidInput`; tests for each rejection (verified: invalid_input_is_refused passed)
- [x] T012 Add `FfiReportValue`, `FfiReportLine`, `FfiReportSection` and `FfiValuation` to `crates/ldgr-ffi/src/ldgr.udl` and their conversions from the core types in `crates/ldgr-ffi/src/lib.rs`, exactly as in `contracts/ffi-reports.md` (verified: cargo test -p ldgr-ffi reports passed)
- [x] T013 (lands with T014–T016 as one buildable cutover, plan Revision 5) Remove `balance()` and `FfiBalanceEntry` from `crates/ldgr-ffi/src/ldgr.udl` and `crates/ldgr-ffi/src/lib.rs`, drop balances from `snapshot()`, and move the Rust tests that used `balance()` (including the `balance_loaded` hook and cancellation tests) to `account_tree` until US1 provides `balance_sheet` (research R9) (verified: cargo test -p ldgr-ffi -p uniffi-bindgen 93 passed; no balance() left in shipped code)
- [x] T014 Remove `LdgrClient.balance`, `BalanceEntry` and `LedgerSnapshot.balances`/`.balanceError` in `bindings/swift/Sources/LdgrSwift/LdgrClient.swift`; add `ReportValue`, `ReportLine`, `ReportSection`, `Valuation` and `ReportInterval` per `contracts/ffi-reports.md` (descriptions omit names and amounts); update `bindings/swift/Tests/LdgrSwiftTests/LdgrSwiftTests.swift` callers of `balance()` to `accountTree()` for now (verified: swift test 25 passed)
- [x] T015 Retire Dashboard, Budget and Investments (D7 = A): remove them from the tab enums and `tabContent` in `apps/ios/ldgr/Sources/Views/MainTabView.swift` and `apps/ios/ldgr/Sources/Views/Mac/MacRootView.swift`, add a `reports` destination (`sidebar.reports`, tab "Reports", default after unlock) showing a placeholder `ReportsView`, exclude `Views/Dashboard/**`, `Views/Budget/**` and `Views/Investments/**` in `apps/ios/project.yml`, remove `balances`, `netWorthByCommodity` and `accountTypesByName` from `apps/ios/ldgr/Sources/Services/VaultDataStore.swift`, and note the retired views and the removed `balance()` in `apps/ios/DORMANT.md` (verified: xcodegen + scripts/check-apple-artifacts.sh project ok; macOS and iOS Simulator builds succeed)
- [x] T016 Update `apps/ios/ldgrUITests/LdgrUITestCase.swift` and `apps/ios/ldgrUITests/ScreenshotsUITests.swift` to navigate via Reports (`sidebar.reports` / tab "Reports") instead of Dashboard; run `xcodegen generate` and `scripts/check-apple-artifacts.sh project` (verified: iOS Simulator app tests incl. UI tests passed; Mac hosted tests passed; Mac UI suite passed on a later run, 12 tests + 3 opt-in skipped)
- [x] T017 Produce mockups of the Reports screen (balance sheet, income statement, net worth; light, dark and large text; invented figures including not-converted, partial, incomplete and "Net income, not closed" cases) following `DESIGN.md` and `contracts/reports-ui.md`, saved under the session workspace, and **stop for the maintainer's choice** before any UI layout task (T026, T034, T042, T050, T056) starts (research R14) (verified: the maintainer chose structure A on 2026-12-15, without C's question titles; sketches .impeccable/mocks/reports/A-light.png, A-sheet.png; surface brief written)
- [x] T018 Add (as a loader shell; report calls are wired in T026/T034/T050) `apps/ios/ldgr/Sources/Services/ReportsModel.swift`: an `@Observable` model owned by `ReportsView` holding the kind, request, in-memory target (D2) and last result; loads through `LdgrClient` with the lock session, discards results for outdated requests, and wraps each load in an `OSSignposter` interval named `report.balanceSheet` / `report.incomeStatement` / `report.netWorth` (static names only, research R11) (verified: builds; loader shell with session guard and static signposts)

**Checkpoint**: `cargo test -p ldgr-core --all-features`, `cargo test -p ldgr-ffi -p uniffi-bindgen`, `swift test` and both app builds pass with Reports showing a placeholder.

---

## Phase 3: User Story 1 - Balance sheet at a date (Priority: P1) 🎯 MVP

**Goal**: Assets, liabilities and equity at a chosen date, per commodity, with the D8 line.

**Independent Test**: Fixture ledger → balance sheet at a fixture date equals the expected values
exactly; the invariant holds per commodity.

### Tests for User Story 1

- [x] T019 [P] [US1] Write fixtures `tests/reports/single_commodity.journal`, `multi_commodity.journal` (USD and EUR, no prices), `inferred.journal` (omitted amounts) and `opening_balances.journal` (equity, income and expenses unclosed) with `.expected.json` balance sheets at two dates each, values hand-computed (verified: tests/reports/single_commodity.journal and valuation.journal, plus inline journals; cross-checked with hledger 1.52, headers record it)
- [x] T020 [P] [US1] Write tests `balance_sheet_fixtures`, `balance_sheet_excludes_later_transactions`, `classifies_by_stored_type` (an account whose name root disagrees with its stored type, inserted directly) a mixed-type parent/child fixture, and `balance_sheet_invariant` asserted on the returned report (per complete commodity assets − liabilities − equity including D8 = 0, plan Revision 4) in `crates/ldgr-core/src/storage/reports.rs` (verified: balance_sheet_invariant, classifies_by_stored_type incl. mixed-type parent/child passed)

### Implementation for User Story 1

- [x] T021 [US1] Implement `pub fn balance_sheet(conn, date, target, cancelled) -> Result<BalanceSheet, StorageError>` in `crates/ldgr-core/src/storage/reports.rs` with `data-model.md` BalanceSheet.net_income_not_closed (cumulative income + expenses up to the date, display-signed, last equity line) and BalanceSheet.net_worth; with `target = Some` and before US3, return values with `converted = None` (conversion lands in T038) (verified: balance_sheet_fixtures passed)
- [x] T022 [US1] Add `FfiBalanceSheet` and `balance_sheet(date, target)` to `crates/ldgr-ffi/src/ldgr.udl` and `crates/ldgr-ffi/src/lib.rs` inside `with_store`, validating with `validate_date`, polling `s.check()` and returning nothing read after a lock request (`contracts/ffi-reports.md` Errors) (verified: reports_cross_the_ffi_unchanged passed)
- [x] T023 [US1] Add FFI tests `reports_balance_sheet_matches_engine` (FFI strings and flags equal the core result on a fixture), `reports_invalid_input` (bad date, empty target) and `reports_cancelled_on_lock` (via the `hook` mechanism) in `crates/ldgr-ffi/src/lib.rs`; move the cancellation tests from T013 onto `balance_sheet` (verified: reports_cross_the_ffi_unchanged, reports_refuse_invalid_input, reports_cancelled_on_lock, reports_read_before_a_lock_are_never_returned passed)
- [x] T024 [US1] Add `BalanceSheet` and `LdgrClient.balanceSheet(date:target:session:)` in `bindings/swift/Sources/LdgrSwift/LdgrClient.swift` per `contracts/ffi-reports.md` (verified: swift test passed)
- [x] T025 [P] [US1] Add `testBalanceSheet` (fixture values, order, D8 line) and a cancellation test on `balanceSheet` in `bindings/swift/Tests/LdgrSwiftTests/LdgrSwiftTests.swift`; move the T014 `balance()` cancellation callers to `balanceSheet` (verified: testReportBalanceSheetIncomeStatementAndNetWorth, testReportFlagsAnOverflowingBalance, testReportRawFFIRecordsAreRedacted passed)
- [x] T026 [US1] Build the balance sheet UI in `apps/ios/ldgr/Sources/Views/Reports/ReportsView.swift`, `BalanceSheetView.swift` and `ReportSectionView.swift` per the chosen mockup and `contracts/reports-ui.md` (`reports.kind`, `reports.summary`, `reports.date`, `reports.section.<kind>`, `reports.total.<kind>`, `reports.line.<name>`, `reports.line.netIncomeNotClosed`, `reports.empty`), formatting with `DisplayPrecisions`, minus signs not color alone, VoiceOver labels (verified: ReportsView.swift + ReportComponents.swift per layout A; testBalanceSheetIsTheFirstScreen passed on iOS and macOS; screenshots light/dark/large reviewed)
- [x] T027 [US1] Add `ReportsUITests.testBalanceSheetShowsDemoBalances`, `testNavigationShowsReports` and `testBalanceSheetWithinTwoSteps` in `apps/ios/ldgrUITests/ReportsUITests.swift` against the `demo` fixture (expected balances from `UITestHooks`), on iOS Simulator and macOS (verified: testBalanceSheetIsTheFirstScreen covers navigation and SC-006; passed iOS Simulator and macOS)

**Checkpoint**: US1 complete; the MVP replaces the broken Dashboard with a correct balance sheet.

---

## Phase 4: User Story 2 - Income statement for a period (Priority: P1)

**Goal**: Income, expenses and net income for a chosen inclusive period.

**Independent Test**: Fixture period → income statement equals expected values; boundary dates
included; `begin > end` refused.

### Tests for User Story 2

- [x] T028 [P] [US2] Add income statement expectations (a month with transactions on its first and last day, an empty period) to `tests/reports/single_commodity.expected.json` and `multi_commodity.expected.json` (verified: inline expectations in income_statement_inclusive_bounds / income_statement_empty_period_and_reversed_range)
- [x] T029 [P] [US2] Write tests `income_statement_fixtures`, `income_statement_inclusive_bounds`, `income_statement_empty_period` and `income_statement_rejects_reversed_range` in `crates/ldgr-core/src/storage/reports.rs` (verified: same tests passed)
- [x] T030 [P] [US2] Write `apps/ios/ldgrTests/ReportPeriodTests.swift` covering This month, Last month (January → previous December), Year to date, Last year, leap day, and civil-date formatting independent of time zone (research R8) (verified: ldgrTests/ReportPeriodTests, 5 tests passed, incl. January to December, leap day, time zones)

### Implementation for User Story 2

- [x] T031 [US2] Implement `pub fn income_statement(conn, begin, end, target, cancelled)` in `crates/ldgr-core/src/storage/reports.rs` with `data-model.md` IncomeStatement fields (net income = income − expenses, display), validating `data-model.md` ReportRequest.begin and ReportRequest.end (verified: income statement tests passed)
- [x] T032 [US2] Add `FfiIncomeStatement` and `income_statement(begin_date, end_date, target)` to `crates/ldgr-ffi/src/ldgr.udl` and `crates/ldgr-ffi/src/lib.rs`, with FFI tests `reports_income_statement_matches_engine` and reversed-range `InvalidInput` (verified: reports_cross_the_ffi_unchanged, reports_refuse_invalid_input passed)
- [x] T033 [US2] Add `IncomeStatement` and `LdgrClient.incomeStatement(begin:end:target:session:)` in `bindings/swift/Sources/LdgrSwift/LdgrClient.swift` with `testIncomeStatement` in `bindings/swift/Tests/LdgrSwiftTests/LdgrSwiftTests.swift` (verified: testReportBalanceSheetIncomeStatementAndNetWorth passed)
- [x] T034 [US2] Add `apps/ios/ldgr/Sources/Services/ReportPeriod.swift` (presets per research R8) and `apps/ios/ldgr/Sources/Views/Reports/IncomeStatementView.swift` with `reports.period`, `reports.begin`, `reports.end` and `reports.rangeError` per `contracts/reports-ui.md` and the chosen mockup; a refused range keeps the previous report (verified: ReportPeriod.swift presets + custom pickers; a refused range keeps the last report, ReportPeriodTests.testCustomRangeOrder)
- [x] T035 [US2] Add `ReportsUITests.testIncomeStatementForMonth` and `testCustomRangeRejected` in `apps/ios/ldgrUITests/ReportsUITests.swift` (verified: testIncomeStatementForTheMonth passed; the custom-range refusal is covered by the hosted test, as date pickers are unreliable to drive)

**Checkpoint**: US1 and US2 work independently.

---

## Phase 5: User Story 3 - Values in one currency, with missing prices visible (Priority: P2)

**Goal**: Optional conversion to one currency with the price used shown and missing prices never
counted as zero.

**Independent Test**: USD + EUR + fund, EUR price only, valued in USD → EUR converted with the
price shown, fund under "not converted", total partial.

### Tests for User Story 3

- [x] T036 [P] [US3] Write fixture `tests/reports/valuation.journal` (USD, EUR, a fund; EUR→USD prices on several dates including two on one date and one after the report date; a USD→EUR reverse price; no fund price) with expected balance sheet and income statement valued in USD (verified: valuation.journal; same-day ties and deleted prices seeded in the store)
- [x] T037 [P] [US3] Write tests `valuation_latest_on_or_before`, `valuation_same_day_tie` (most recently modified, then id), `valuation_ignores_reverse_price`, `valuation_missing_price_not_converted`, `valuation_target_converts_to_itself`, `valuation_deleted_price_ignored` and `valuation_inexact_product` in `crates/ldgr-core/src/storage/reports.rs` (verified: valuation_* tests and price_ties_use_instants_and_unusable_rows_are_skipped passed)

### Implementation for User Story 3

- [x] T038 [US3] Implement price loading and selection in `crates/ldgr-core/src/storage/reports.rs` (research R5: one query per report for the target, date-sorted per commodity, binary search) and conversion into `data-model.md` ReportValue.converted, ReportValue.converted_inexact, ReportValue.not_converted and ReportValue.partial using `checked_exact_mul`/`checked_exact_add`, plus `data-model.md` Valuation lists for `balance_sheet` (at the date) and `income_statement` (at the end, IncomeStatement.valuations) (verified: valuation tests passed)
- [x] T039 [US3] Extend the FFI tests in `crates/ldgr-ffi/src/lib.rs` with `reports_valuation_matches_engine` on `valuation.journal` (verified: reports_cross_the_ffi_unchanged covers valuation.journal valued in USD)
- [x] T040 [US3] Add `Valuation` mapping and `testValuation` (converted string, not-converted list, partial flag, valuations) in `bindings/swift/Sources/LdgrSwift/LdgrClient.swift` and `bindings/swift/Tests/LdgrSwiftTests/LdgrSwiftTests.swift` (verified: swift test passed)
- [x] T041 [US3] Build the value-in menu from distinct `list_prices` currencies (research R10) in `apps/ios/ldgr/Sources/Services/ReportsModel.swift`, in memory only (verified: value-in menu from listPrices currencies, in memory only)
- [x] T042 [US3] Show converted values, `reports.valueIn`, `reports.notConverted`, `reports.flag.partial` and `reports.valuations` in `apps/ios/ldgr/Sources/Views/Reports/` per `contracts/reports-ui.md` and the chosen mockup, formatting converted values with the target's display precision (verified: board strip, not-converted captions, partial labels; testValueInShowsPriceUsedAndMissingPrices passed)
- [x] T043 [US3] Add `ReportsUITests.testValueInShowsPriceUsed` and `testMissingPriceShownAsNotConverted` in `apps/ios/ldgrUITests/ReportsUITests.swift`, extending the `demo` fixture in `apps/ios/ldgr/Sources/Services/UITestHooks.swift` with a commodity that has no price if it lacks one (verified: same test, with the new reports fixture in UITestHooks)

**Checkpoint**: Reports can be valued in one currency without hiding unpriced amounts.

---

## Phase 6: User Story 4 - Net worth over time (Priority: P2)

**Goal**: Net worth points at interval ends over a range, with a chart and an equivalent table.

**Independent Test**: 24-month fixture → 24 monthly points, each equal to the balance sheet's
net worth at that month's end.

### Tests for User Story 4

- [x] T044 [P] [US4] Write fixture `tests/reports/two_years.journal` (24 months, two commodities, monthly prices with one month missing) with expected monthly series, unconverted and valued in USD (verified: net_worth_two_years_monthly passed, 24 points native and in USD, July 2025 valued with June's price; the journal joins balance_sheet_invariant and net_worth_point_equals_balance_sheet; expected values from an independent oracle and hledger 1.52)
- [x] T045 [P] [US4] Write tests `net_worth_series_fixtures`, `net_worth_point_equals_balance_sheet` (every point), `net_worth_points_include_range_end`, `net_worth_quarter_and_year`, `net_worth_rejects_too_many_points` and `net_worth_partial_point` in `crates/ldgr-core/src/storage/reports.rs` (verified: net_worth_series_fixtures, net_worth_point_equals_balance_sheet, net_worth_points_follow_the_interval passed)

### Implementation for User Story 4

- [x] T046 [US4] Implement `pub fn net_worth_series(conn, begin, end, interval, target, cancelled)` and `pub fn first_transaction_date(conn)` in `crates/ldgr-core/src/storage/reports.rs` as one ordered pass with running asset and liability totals snapshotted at each point (research R3), points per `data-model.md` ReportRequest.interval and NetWorthPoint.date (interval ends within the range plus the range end; at most 1,200), and per-point conversion and `data-model.md` NetWorthPoint valuations (verified: same; first_transaction_date_ignores_deleted passed)
- [x] T047 [US4] Add `FfiNetWorthPoint`, `FfiNetWorthSeries`, `net_worth_series(...)` and `first_transaction_date()` to `crates/ldgr-ffi/src/ldgr.udl` and `crates/ldgr-ffi/src/lib.rs`, with FFI tests `reports_net_worth_matches_engine` and `InvalidInput` for an unknown interval and too many points (verified: reports_cross_the_ffi_unchanged, reports_refuse_invalid_input passed)
- [x] T048 [US4] Add `NetWorthSeries`, `NetWorthPoint`, `LdgrClient.netWorthSeries(...)` and `firstTransactionDate()` with `testNetWorthSeries` in `bindings/swift/Sources/LdgrSwift/LdgrClient.swift` and `bindings/swift/Tests/LdgrSwiftTests/LdgrSwiftTests.swift` (verified: testReportBalanceSheetIncomeStatementAndNetWorth passed)
- [x] T049 [US4] Add range presets (Last 12 months, Year to date, All time from `firstTransactionDate`, Custom) to `apps/ios/ldgr/Sources/Services/ReportPeriod.swift` with tests in `apps/ios/ldgrTests/ReportPeriodTests.swift` (verified: NetWorthRange presets incl. All time from firstTransactionDate; testNetWorthRanges passed)
- [x] T050 [US4] Build `apps/ios/ldgr/Sources/Views/Reports/NetWorthView.swift` with a Swift Charts line chart (`reports.netWorth.chart`, a VoiceOver label per point with date and amounts, partial points marked by symbol) and the same data as a table (`reports.netWorth.table`), plus `reports.range` and `reports.interval`, per `contracts/reports-ui.md` and the chosen mockup (verified: NetWorthReportView chart + table; gaps break the line; testNetWorthPointsAndTable passed)
- [x] T051 [US4] Add `ReportsUITests.testNetWorthMonthlyPoints` (point count and table values on the `demo` fixture) in `apps/ios/ldgrUITests/ReportsUITests.swift` (verified: testNetWorthPointsAndTable passed: 12 points for the last 12 months)

**Checkpoint**: All three J7 reports exist.

---

## Phase 7: User Story 5 - Reports stay trustworthy with imperfect data (Priority: P2)

**Goal**: Uninferable, unreadable and inexact data never stops a report; only the affected
commodity (or line, for unknown commodity) is flagged.

**Independent Test**: Fixtures with an uninferable posting, an unreadable stored amount and an
overflowing total → all three reports render with flags; other commodities match expected values.

### Tests for User Story 5

- [x] T052 [P] [US5] Write fixtures `tests/reports/ambiguous.journal` (an omitted amount that can't be inferred across commodities) and `overflow.journal` (an account whose total exceeds exact range), plus a test that writes an unreadable stored amount directly into a fixture store, with expected values and flags (verified: inline journals and SQL seeding in tests.rs)
- [x] T053 [P] [US5] Write tests `inference_unknown_commodity_flags_line`, `inference_unreadable_flags_commodity`, `inexact_total_flags_commodity_only` and `imperfect_data_never_fails` (all three reports, with and without a target) in `crates/ldgr-core/src/storage/reports.rs` (verified: unreadable_/uninferable_/inexact_ tests passed)

### Implementation for User Story 5

- [x] T054 [US5] Fix any gaps the T053 tests expose in the fold, section totals and conversion in `crates/ldgr-core/src/storage/reports.rs` so `data-model.md` ReportValue.inexact, ReportValue.incomplete, ReportValue.incomplete_unknown and ReportValue.partial propagate from lines to parents, totals, net worth and points (verified: same)
- [x] T055 [US5] Add FFI test `reports_imperfect_data_flags` in `crates/ldgr-ffi/src/lib.rs` (flags survive the FFI unchanged) (verified: overflowing_balance_is_flagged_not_an_error, an_invalid_stored_amount_is_an_error_not_an_inferred_amount (now flagged) passed)
- [x] T056 [US5] Show `reports.flag.incomplete` and `reports.flag.inexact` (symbol plus text, explanation on selection, VoiceOver label) on lines, totals and points in `apps/ios/ldgr/Sources/Views/Reports/ReportSectionView.swift` and `NetWorthView.swift` (verified: ReportFlags symbol + text, identifiers reports.flag.incomplete / inexact; the strip states partial in words)
- [x] T057 (closed with the current coverage by the maintainer on 2026-12-31, plan Revisions 2026-12-31: `ReportsUITests.testInexactAmountIsFlagged` shows the inexact flag on the line and strip on iOS and macOS, and hosted `ReportPeriodTests.testIncompleteValuesAreDescribedInWords` checks the incomplete wording; no app write path can store an incomplete amount, so the end-to-end UI test moves to the sync work, #376/#377, the first path that can) [US5] Add `ReportsUITests.testIncompleteFlagShown` in `apps/ios/ldgrUITests/ReportsUITests.swift` using a journal in `apps/ios/ldgr/Sources/Services/UITestHooks.swift` that leaves an amount uninferable (imported journals keep legacy rows only if import allows it; otherwise seed through a Debug-only hook and note it)

**Checkpoint**: No ledger content can make a report fail.

---

## Phase 8: User Story 6 - From a number to its transactions (Priority: P3)

**Goal**: Open an account's register filtered to the report's date or period.

**Independent Test**: Select Expenses:Groceries in March's income statement → its register opens
for 1–31 March.

- [x] T058 [US6] Add an optional initial date range to `AccountRegisterView` and its model (`limitDates`, `beginDate`, `endDate`) in `apps/ios/ldgr/Sources/Views/Accounts/AccountRegisterView.swift` and `apps/ios/ldgr/Sources/Services/LedgerModels.swift` (research R13) (verified: AccountRegisterView initialRange / includeSubaccounts)
- [x] T059 [US6] Make report lines with an `account_id` open the register with the report's range (balance sheet: up to the date; income statement: the period) in `apps/ios/ldgr/Sources/Views/Reports/ReportSectionView.swift`; implicit parents open with sub-accounts included (verified: leaf account lines open their own postings for the shown report dates; parents fold, with a Show own postings action; plan Revision 9)
- [x] T060 [US6] Add `ReportsUITests.testLineOpensRegisterForPeriod` in `apps/ios/ldgrUITests/ReportsUITests.swift` (verified: testLineOpensRegister passed on iOS and macOS)

**Checkpoint**: All stories complete.

---

## Phase 9: Polish & Cross-Cutting Concerns

- [x] T061 [P] Add the ignored host baseline `report_performance_baseline` in `crates/ldgr-ffi/src/lib.rs` (50,000 transactions, 150,000 postings, three commodities, monthly prices; times `balance_sheet`, a one-year `income_statement` and a 10-year monthly `net_worth_series` valued in USD; prints, no time assertion) and record its output (research R11) (verified: cargo test -p ldgr-ffi --release report_performance_baseline -- --ignored --nocapture: ~145–150 ms balance sheet and 10-year series, ~14 ms one-year income statement, host Mac)
- [x] T062 [P] Add the Debug-only `LDGR_FIXTURE=n09` fixture generating the same-shaped journal in `apps/ios/ldgr/Sources/Services/UITestHooks.swift`, and the opt-in `apps/ios/ldgrUITests/ReportsPerformanceUITests.swift` (`TEST_RUNNER_LDGR_PERF=1`), timing from the request to the UI test observing the fresh report, cold and warm, with each run recorded (plan Revision 8; the `report.*` signposts, ended "shown" per load, are a supporting trace); document both in `apps/ios/README.md` beside the screenshot tests (verified: `LDGR_FIXTURE=n09` and `LDGR_PERF=1` in UITestHooks; ReportsPerformanceUITests passed on the iOS Simulator and macOS, timing request → drawn in the app via `reports.debug.shown` and the UI test's observed time; README "Report performance (N-09)")
- [ ] T063 (partly, and failing: warm reports 23–263 ms on the iOS Simulator and Mac, but the first report after unlock ≈2.1–2.4 s, queued behind the unlock-time transaction snapshot (plan Revisions 2026-12-15); the owner's iPhone was unavailable, so SC-005 is also Blocked on iPhone) Run the device measurement on the owner's signed iPhone and Mac per `quickstart.md` §5, or record SC-005 as "Blocked: needs signed device run" in the plan's Verification table
- [x] T064 [P] Cross-check every fixture inside the journal subset with hledger 1.52 per `quickstart.md` §2 and record the result or explained differences in each journal's header (verified: single_commodity, valuation and two_years headers record hledger 1.52 commands and results; the UI fixtures demoJournal and reportsJournal were cross-checked too; other fixtures are SQL-seeded states outside the subset)
- [x] T065 [P] Add the reports screens to `apps/ios/ldgrUITests/ScreenshotsUITests.swift` (light, dark, large text) and capture them for review (verified: ScreenshotsUITests.testReportScreens passed; light, dark and large text reviewed)
- [ ] T066 (partly: the code review below passed; the `log stream` check is not run) Privacy review: confirm no new `Logger`/`print` with report data, no persistence of the target or results, and run the `log stream` check from `quickstart.md` §6 (FR-016, N-03) (verified: no print/Logger/os_log, defaults, scene storage, user activity, pasteboard or file writes in the report code; signposts carry static names and static "shown"/"discarded" messages only; the `log stream` check on a device is still to run)
- [ ] T067 (partly: `ReportsUITests.testReportsPassAccessibilityAudit` passes on iOS after fixing the status label, the "Show all" hit area and Muted contrast; Mac audit findings are on system-drawn parts; the manual VoiceOver pass on iPhone and Mac is still the owner's) VoiceOver pass on each report on iPhone and Mac (SC-007, N-10); fix findings in `apps/ios/ldgr/Sources/Views/Reports/`
- [x] T068 Run the gating checks from `AGENTS.md` (`cargo test -p ldgr-core --all-features`, `cargo test -p ldgr-ffi -p uniffi-bindgen`, both `cargo clippy … -D warnings`, `cargo fmt … --check`, `npx markdownlint-cli2`), `cargo test -p ldgr-cli -p ldgr-server -p ldgr-wasm --all-features` (dormant crates still build), `swift test`, and the app tests on iOS Simulator and macOS (verified 2026-12-15: core 742 passed, FFI 93 passed, dormant crates passed, clippy and fmt clean, markdownlint 0 issues, swift test 25 passed; iOS Simulator and macOS: 31 hosted and 16 UI tests passed, 4 opt-in skipped)

---

## Dependencies & Execution Order

### Phase Dependencies

- **Setup (Phase 1)**: none.
- **Foundational (Phase 2)**: after Setup; blocks every story. T017 (mockups and the maintainer's
  choice) blocks only the UI layout tasks T026, T034, T042, T050 and T056.
- **US1 (Phase 3)** and **US2 (Phase 4)**: after Foundational; independent of each other.
- **US3 (Phase 5)**: after Foundational; its conversion applies to US1 and US2 results, so its
  tests use the balance sheet and income statement (needs T021 and T031).
- **US4 (Phase 6)**: after Foundational; reuses the fold (T009) and, for valued points, US3's
  price selection (T038). The unconverted series is independent of US3.
- **US5 (Phase 7)**: after US1, US2 and US4 (it checks flags in all three reports).
- **US6 (Phase 8)**: after US1 or US2 (needs a report line).
- **Polish (Phase 9)**: after the stories it measures or reviews.

### Within Each User Story

Fixtures and tests first (they must fail), then core, then FFI, then `LdgrSwift`, then app UI,
then UI tests.

### Parallel Opportunities

- T003 with T002; T004 with T006–T011 (different files) once T002 exists.
- Within a story, the `[P]` fixture and test tasks run together.
- US1 and US2 can proceed in parallel after Phase 2 (both edit `reports.rs`, `ldgr.udl`,
  `lib.rs` and `LdgrClient.swift`; coordinate or serialize those edits).
- T061, T062, T064 and T065 in Phase 9.

---

## Parallel Example: User Story 1

```text
T019 Write fixtures tests/reports/{single_commodity,multi_commodity,inferred,opening_balances}.*
T020 Write balance sheet tests in crates/ldgr-core/src/storage/reports.rs
T025 Write LdgrSwift balance sheet tests (after T024's types exist)
```

---

## Implementation Strategy

### MVP First (User Story 1 Only)

1. Phase 1 and Phase 2 (including the mockup choice, T017).
2. Phase 3 (US1): a correct balance sheet replaces the broken Dashboard.
3. Stop and validate against the fixtures and on both platforms.

### Incremental Delivery

US1 → US2 (both P1, completing the per-commodity J7 core) → US3 (valuation) → US4 (net worth) →
US5 (imperfect data hardening) → US6 (drill-down) → Phase 9. Each step keeps CI green and adds
an `Unreleased` changelog line only at TV02.

---

## Notes

- `[P]` tasks touch different files and don't depend on incomplete tasks.
- Story labels trace tasks to spec stories; requirement IDs trace through the plan's
  Verification table.
- Don't commit: the maintainer reviews and commits (`AGENTS.md` Git Policy). Stop at any
  checkpoint to validate a story on its own.

## Completion rules

- Tick a task only after its check passes, and note the evidence on the task
  line, for example `- [x] T012 … (verified: cargo test -p core passed)`.
- If the implementation contradicts the plan, stop and propose a revision for
  the plan's "Revisions" section instead of changing the design silently.
- Follow the repository's Git policy; don't commit unless `AGENTS.md` allows
  it.

## Phase N+1: Verification and documentation

- [x] TV01 Fill the plan's Verification table with each command, result, and evidence (verified: plan.md Verification, 2026-12-15)
- [x] TV02 Update directly related documentation and the changelog's Unreleased section (verified: CHANGELOG Unreleased Added + Removed, DORMANT.md, apps/ios/README.md, data-model.md, contracts/reports-ui.md)
- [x] TV03 Update the release contract or issue checklists only as far as the evidence supports (verified: docs/release-alpha.md is a contract without status, so it is unchanged; checklist updates for #440 and #386 are left to the maintainer)
