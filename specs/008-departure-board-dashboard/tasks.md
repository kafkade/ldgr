---

description: "Tasks for spec 008: Departure Board Dashboard"
---

# Tasks: Departure Board Dashboard

**Input**: Design documents from `specs/008-departure-board-dashboard/`

**Prerequisites**: [plan.md](plan.md) (approved 2027-01-01, P1 = A), [spec.md](spec.md)
(accepted 2027-01-01), [research.md](research.md), [data-model.md](data-model.md),
[contracts/](contracts/), [quickstart.md](quickstart.md)

**Tests**: requested. FR-016 and the plan's Verification table name Rust, Swift and UI tests
for each requirement, so each story includes its tests.

**Organization**: tasks are grouped by user story. The core result type and the FFI records are
defined once in Phase 2; each story fills its own fields and the screen parts that show them.

## Format: `[ID] [P?] [Story] Description`

- **[P]**: can run in parallel (different files, no dependencies on incomplete tasks)
- **[Story]**: the user story (US1–US4 in spec.md)

## Path Conventions

Core `crates/ldgr-core/src/`, FFI `crates/ldgr-ffi/src/`, Swift package `bindings/swift/`, app
`apps/ios/ldgr/Sources/`, UI tests `apps/ios/ldgrUITests/` (plan › Project Structure).

---

## Phase 1: Setup

**Purpose**: put the Dashboard folder back in the app and add the fixture the tests need.

- [x] T001 Remove `Views/Dashboard/**` from the `excludes` in `apps/ios/project.yml`. Replace
  `apps/ios/ldgr/Sources/Views/Dashboard/DashboardView.swift` with a minimal
  `struct DashboardView: View` that takes `store: VaultDataStore` and `client: LdgrClient` and
  shows `Text("Dashboard")` with `.navigationTitle("Dashboard")`. Delete the old view,
  `StatCard` and `TransactionRow`, then grep that nothing else uses `TransactionRow`. Update
  the Dashboard row in `apps/ios/DORMANT.md`: the Dashboard is no longer dormant (spec 008);
  Budget, Investments and Home stay. Run
  `(cd apps/ios && xcodegen generate) && scripts/check-apple-artifacts.sh project`.
  - Verified: `xcodegen generate` and `scripts/check-apple-artifacts.sh project` ok; macOS and iOS Simulator builds succeed; no other `TransactionRow` users.
- [x] T002 [P] Add `LDGR_FIXTURE=no-checking` in `apps/ios/ldgr/Sources/Services/UITestHooks.swift`:
  `demoJournal` with `Assets:Bank:Checking` replaced by `Assets:Bank:Current`, with a
  `precondition` that the replacement happened, expecting 4 transactions. Document it in the
  fixture list at the top of the file.
  - Verified: `LDGR_FIXTURE=no-checking` used by `DashboardUITests.testNoCheckingAccount`, passed on iOS.

---

## Phase 2: Foundational (blocking prerequisites)

**Purpose**: the core function, the FFI export, the Swift API, the app model and the navigation
that every story builds on.

**⚠️ CRITICAL**: no user story work can begin until this phase is complete.

- [x] T003 Create `crates/ldgr-core/src/storage/dashboard.rs` and add `pub mod dashboard;` to
  `crates/ldgr-core/src/storage/mod.rs`. Start with module docs on the semantics (research
  R2–R6) in the style of `storage::reports`.
  - **Types.** `Dashboard`, `MonthLine`, `Day` and `Tile` with the fields in data-model.md
    (`Dashboard.*`, `MonthLine.*`, `Day.*`, `Tile.*`). `Debug` omits names and amounts.
  - **Entry point.** `pub fn dashboard(conn: &Connection, today: &str, cancelled: &dyn Fn() -> bool) -> Result<Dashboard, StorageError>`.
    - Validate `today` with `parse_civil`; a malformed date is `InvalidInput`.
    - Read one `read_snapshot`.
    - Fill `Dashboard.today`, `Dashboard.month_begin`, `Dashboard.month_end`,
      `Dashboard.has_accounts` (any account, archived included) and `Dashboard.net_worth`
      (data-model.md). Compute net worth with the balance sheet's own reduction: make `fold`,
      `reduce_sheet`, `net_worth_acc`, `value`, `all_accounts` and `hierarchy` (or an
      `accounts_in_tree_order` helper built from it, for the tiles' and the followed account's
      tree order, research R3 and R5) in `crates/ldgr-core/src/storage/reports.rs`
      `pub(super)` without changing their behaviour.
    - Leave `change` empty, `month` `None` and `tiles` and `recent` empty; the stories fill
      them.
  - Verified: `cargo test -p ldgr-core --all-features dashboard`: 20 passed; reports tests unchanged (47 passed).
- [x] T004 Add unit tests in `crates/ldgr-core/src/storage/dashboard.rs`:
  - over the demo ledger (the `demoJournal` text, imported in-memory as other storage tests
    do), `net_worth` equals `reports::balance_sheet(conn, "2026-12-05", None, …).net_worth`,
    flags included;
  - a malformed `today` is `InvalidInput`;
  - an empty store has `has_accounts == false`;
  - `cancelled` returning `true` stops with `Conflict`.

  Verify with `cargo test -p ldgr-core --all-features dashboard`.
  - Verified: 4 foundational tests in `storage/dashboard/tests.rs` pass.
- [x] T005 Add the records and the export from
  [contracts/ffi-dashboard.md](contracts/ffi-dashboard.md) to `crates/ldgr-ffi/src/ldgr.udl`.
  Implement `dashboard(today)` in `crates/ldgr-ffi/src/lib.rs` the way `balance_sheet` is done
  (L2105–2130):
  - inside `with_store` (and so inside the panic guard);
  - hooks `dashboard_loaded` and `dashboard_mapped`;
  - values mapped with `ffi_value`, transactions with the existing `FfiTransaction` mapping;
  - `s.check()?` before returning.

  Add FFI tests modelled on `reports_cancelled_on_lock` and
  `reports_read_before_a_lock_are_never_returned` (L4973, L5006). Verify with
  `cargo test -p ldgr-ffi dashboard` and
  `cargo clippy -p ldgr-ffi -p uniffi-bindgen --all-targets -- -D warnings`.
  - Verified: `cargo test -p ldgr-ffi dashboard`: `dashboard_demo_oracle`, `dashboard_cancelled_on_lock_and_never_returns_an_earlier_read` passed; clippy clean.
- [x] T006 Add `Dashboard`, `DashboardMonth`, `DashboardDay`, `DashboardTile` and
  `LdgrClient.dashboard(today:session:)` to `bindings/swift/Sources/LdgrSwift/LdgrClient.swift`,
  as in the contract, next to `balanceSheet`. Add `Equatable` to `Transaction` if it's missing,
  or drop it from `Dashboard`. Add a mapping test in `bindings/swift/Tests/LdgrSwiftTests/`
  over the demo journal. Verify with
  `(cd bindings/swift && ./build-xcframework.sh && swift test)`.
  - Verified: `./build-xcframework.sh && swift test --filter 'testDashboard|testReport'`: 4 passed; the raw `FfiDashboard*` records are redacted too (Revisions 4).
- [x] T007 Create `apps/ios/ldgr/Sources/Services/DashboardModel.swift`, a
  `@MainActor @Observable` class holding `DashboardModel.result`, `isLoading`, `errorMessage`
  and the request counter (data-model.md › App state). Its
  `load(client:today:)` follows `ReportsModel.load`:
  - capture the session;
  - drop results from an older request or another session;
  - clear `result` on `.cancelled` and `.vaultLocked`;
  - use `CivilDay.reportsToday` for today.

  Under `#if DEBUG` and `LDGR_PERF=1`, publish `debugShown` as `"load|ms"` (no amounts), like
  `ReportsModel.debugShown`.
  - Verified: builds on macOS and iOS; its reload and lock behaviour is exercised by `DashboardUITests` on iOS.
- [x] T008 Add `.dashboard` as the first case and the default in
  `apps/ios/ldgr/Sources/Views/MainTabView.swift` (`Tab`, icon `chart.bar`, `selectedTab`
  initial value). Do the same in `apps/ios/ldgr/Sources/Views/Mac/MacRootView.swift`
  (`Section`, `selection` initial value, `sidebar.dashboard`). Both show `DashboardView`. Define
  a `DashboardActions` struct in `DashboardView.swift` with closures `showTransactions`,
  `openTransaction(String)`, `newTransaction`, `searchTransactions` and
  `openAccounts(addAccount: Bool)`. Each
  shell passes closures that set its selection (Mac: the transaction inspector and
  `showNewTransaction`). The iPhone's `openTransaction` is handled inside the Dashboard (T019).
  - Verified: iOS full suite passed with the Dashboard first (59 UI tests, 10 opt-in skipped); `sidebar.dashboard` built on macOS.
- [x] T009 After unlock, make the tests that assumed they land on Reports open it:
  `try openSection("Reports")` in `apps/ios/ldgrUITests/ReportsUITests.swift`,
  `NumberFormatUITests.swift`, `ScreenshotsUITests.swift` (`testReportScreens` and any other
  that reads `reports.*` first) and `ReportsPerformanceUITests.swift`. Check
  `VaultUITests.swift` and `ExportUITests.swift` for the same assumption. `waitForMainScreen`
  stays as it is. Check `ps aux | grep "[x]codebuild test"` first, then run those classes on
  the iOS Simulator and macOS.
  - Verified: iOS and macOS full suites passed (iOS 59 UI tests, macOS 57 UI tests, opt-in ones skipped).

**Checkpoint**: the app opens on a placeholder Dashboard, Reports tests pass from its own
destination, and `client.dashboard` returns net worth.

---

## Phase 3: User Story 1 — See where I stand when I unlock (Priority: P1) 🎯 MVP

**Goal**: the hero card. Net worth, its change this month, and the Checking line through the
month with today and the lowest day marked.

**Independent Test**: the demo ledger with `LDGR_TODAY=2026-12-05`. The hero reads
`53,898.30 USD` and `+1,375.58 USD`, the chart is titled "Checking through December" with
"Lowest 4,820.15 · Dec 1", and the figures equal the balance sheet and the Checking register.

### Tests for User Story 1

- [x] T010 [US1] In `crates/ldgr-core/src/storage/dashboard.rs`, test the change rules in
  data-model.md (`Dashboard.change`):
  - the demo change is `1375.58 USD`;
  - the commodities are the union, a missing side counting as zero;
  - inexact or incomplete on either side gives no amount and keeps the flag;
  - `incomplete_unknown` carries over;
  - a zero change is kept (the app shows it unsigned).
  - Verified: change tests pass.
- [x] T011 [US1] In `crates/ldgr-core/src/storage/dashboard.rs`, test the followed account
  and the month line (data-model.md `MonthLine.account_id`, `MonthLine.commodity`,
  `MonthLine.other_commodities`, `MonthLine.opening`, `MonthLine.days`, `MonthLine.lowest`,
  `MonthLine.incomplete`, and the invariants):
  - the demo oracle (opening `3358.15`, Dec 1–5 `4820.15`, lowest Dec 1);
  - the rule is case-insensitive on the last segment;
  - an archived or a non-asset "Checking" is skipped, and none gives `None`;
  - the first match in tree order wins;
  - the declared commodity wins, otherwise the most postings this month, then the opening's,
    then by symbol;
  - days without postings carry forward, and `today` on the 1st gives one day;
  - postings after `today` are ignored;
  - the lowest tie goes to the earliest date, and the opening is excluded;
  - an unreadable amount leaves no balance from its day on, with `incomplete`.
  - Verified: followed-account and month-line tests pass.

### Implementation for User Story 1

- [x] T012 [US1] Implement `Dashboard.change` and `Dashboard.month` in
  `crates/ldgr-core/src/storage/dashboard.rs`, filling data-model.md `MonthLine.account_id`,
  `MonthLine.account_name`, `MonthLine.commodity`, `MonthLine.other_commodities`,
  `MonthLine.opening`, `MonthLine.days`, `MonthLine.lowest`, `MonthLine.incomplete`,
  `Day.date` and `Day.balance` with its invariants, until T010 and T011 pass:
  - net worth at `month_begin − 1 day` with the same reduction as T003;
  - the followed account from `accounts` (research R3);
  - the month line from one ordered `scan` of the account's postings up to `today` (R4).

  Then `cargo clippy -p ldgr-core --all-features --all-targets -- -D warnings`.
  - Verified: `cargo test -p ldgr-core --all-features`: 794 passed; clippy clean.
- [x] T013 [US1] Extend the FFI test in `crates/ldgr-ffi/src/lib.rs` to assert the contract's
  demo oracle for `net_worth`, `change` and `month`, then run `cargo test -p ldgr-ffi dashboard`.
  - Verified: `dashboard_demo_oracle` passes.
- [x] T014 [P] [US1] Create `apps/ios/ldgr/Sources/Views/Dashboard/DashboardChart.swift`: the
  Swift Charts line for `DashboardMonth` per contracts/dashboard-ui.md › Chart and research R7.
  - **Marks.** A step `LineMark` in `LedgerInk`. The x-domain is `monthBegin...monthEnd`.
    The first point is `opening` at the start of `monthBegin`; each day's balance follows,
    drawn with step interpolation. If `opening` is `nil`, the line starts at the first day
    with a balance.
  - **Today.** An Ember `PointMark` annotated "Today".
  - **Lowest.** Annotated "Lowest 4,820.15 · Dec 1", with the amount from `DisplayPrecisions`
    and the day from `CivilDateText`.
  - **Gaps.** Days with a `nil` balance break the line.
  - **Accessibility.** A custom `AXChartDescriptorRepresentable` whose points read the exact
    shown amount and date. `.accessibilityLabel` is the summary sentence.
  - **Geometry.** `Double` is used for geometry only.

  Identifiers: `dashboard.chart`, `dashboard.chartTitle`.
  - Verified: builds; the chart's summary read by `testDemoDashboardAfterUnlock` on iOS.
- [x] T015 [US1] Build the hero in `apps/ios/ldgr/Sources/Views/Dashboard/DashboardView.swift`.
  - **Model.** An owned `DashboardModel`, loaded in `.task(id:)` keyed by `store.revision`,
    `client.session` and today, as `ReportsView` does (L39–43).
  - **Header.**
    - iPhone: the ldgr glyph and wordmark with `dashboard.date`, "December · day 5" from
      `CivilDay.reportsToday`.
    - Mac: the hero card spanning the width.
  - **Hero content.** `dashboard.netWorth` with one line per commodity;
    `dashboard.change`, signed `+` or true minus (a zero change unsigned), with "this
    month"; `DashboardChart` under
    `dashboard.chartTitle` "Checking through December" (the leaf name and the month).
  - **Flags.** As `ReportFormat.problems`.
  - **Style.** `LedgerGround`, white cards, tabular figures, `DisplayPrecisions` for every
    amount.
  - **Pull to refresh.** On iPhone, it calls `store.reload`.
  - Verified: `testDemoDashboardAfterUnlock` passed on iOS.
- [x] T016 [US1] Create `apps/ios/ldgrUITests/DashboardUITests.swift` (class
  `DashboardUITests: LdgrUITestCase`, demo fixture, `LDGR_TODAY=2026-12-05`) with:
  - `testDemoDashboardAfterUnlock`: the Dashboard is shown without a tap, and the net worth,
    change, date, chart title, lowest label and the chart's accessibility summary (opening
    `3,358.15 USD`, today `4,820.15 USD`) match the oracle, on iOS and macOS;
  - `testDashboardFollowsLedgerChanges`: add a transaction through Transactions (the existing
    helpers), return, and the net worth and change move; then lock, unlock, and the new figures
    show with nothing stale.

  Run it on the iOS Simulator and macOS (after the `ps` check).
  - Verified: both tests passed on iOS and macOS.

**Checkpoint**: US1 complete. The Dashboard answers "where do I stand" after every unlock.

---

## Phase 4: User Story 2 — See recent activity and account balances (Priority: P2)

**Goal**: Recent rows and account tiles that open transactions and registers, "All
transactions", and the Mac toolbar's Search and New Transaction (FR-017).

**Independent Test**: on the demo ledger, Recent shows four rows with Trader Joe's first, the
tiles show Checking, Savings, Brokerage and Visa `−1,284.33 USD`, and each opens the right
screen.

### Tests for User Story 2

- [x] T017 [US2] In `crates/ldgr-core/src/storage/dashboard.rs`, test `Dashboard.tiles`
  (data-model.md `Tile.account_id`, `Tile.name`, `Tile.account_type`, `Tile.balance`):
  - tree order, assets then liabilities;
  - ledger signs (Visa `-1284.33`);
  - archived accounts and zero balances are excluded, and flagged ones are included;
  - balances at `today` only.

  Also test `Dashboard.recent`: at most 5, newest first by `(date, id)`, future-dated
  included, deleted excluded.
  - Verified: tile and Recent tests pass.

### Implementation for User Story 2

- [x] T018 [US2] Implement data-model.md `Dashboard.tiles` (`Tile.account_id`, `Tile.name`,
  `Tile.account_type`, `Tile.balance` in ledger signs) and `Dashboard.recent` in
  `crates/ldgr-core/src/storage/dashboard.rs` until T017 passes. Extend the FFI oracle test in
  `crates/ldgr-ffi/src/lib.rs` to tiles and recent.
  - Verified: core tests and `dashboard_demo_oracle` pass.
- [x] T019 [US2] Add the Recent section in
  `apps/ios/ldgr/Sources/Views/Dashboard/DashboardView.swift`:
  - "Recent" with `dashboard.allTransactions` ("All transactions") calling
    `showTransactions`;
  - rows are `TransactionListRow` with identifier `dashboard.recent.<payee>`;
  - iPhone: a row presents `TransactionFormView(editingTransaction:)` with `.sheet(item:)`;
  - Mac: a row calls `openTransaction(id)`, which selects Transactions and
    `TransactionInspectorModel.select`s it (MacRootView).
  - Verified: `testRecentAndTiles` passed on iOS (row opens the form).
- [x] T020 [US2] Add the tiles in `apps/ios/ldgr/Sources/Views/Dashboard/DashboardView.swift`:
  - an "Accounts" heading and a grid of `dashboard.tile.<leaf>` (two columns on iPhone, four
    on Mac, wrapping) with the leaf name and the balance per commodity;
  - each tile is a `NavigationLink` to `AccountRegisterView(accountId:tree:store:client:)`
    with an `AccountTreeModel` the Dashboard owns and loads alongside the model, as
    `ReportsView` does.
  - Verified: `testRecentAndTiles` passed on iOS (tile opens the register).
- [x] T021 [US2] Mac toolbar (FR-017, D5 = B). In
  `apps/ios/ldgr/Sources/Views/Dashboard/DashboardView.swift`:
  - `dashboard.search` (magnifying glass, "Search Transactions") calls `searchTransactions`;
  - `dashboard.new` ("New Transaction", plus) calls `newTransaction`.

  In `apps/ios/ldgr/Sources/Views/Mac/MacRootView.swift`, `searchTransactions` selects
  `.transactions` and raises a focus request. `apps/ios/ldgr/Sources/Views/Transactions/TransactionListView.swift`
  applies it with `.searchFocused` through a new optional `searchFocus: Binding<Bool>?`
  parameter that defaults to `nil`, so other callers don't change.
  - Verified: `testMacSearchAndNewTransaction` passed on macOS.
- [x] T022 [US2] In `apps/ios/ldgrUITests/DashboardUITests.swift`, add:
  - `testRecentAndTiles`: four Recent rows, Trader Joe's first; opening it shows its form on
    iOS or the inspector on macOS; "All transactions" opens Transactions; the four tiles with
    Visa `−1,284.33 USD`; a tile opens its register;
  - `testMacSearchAndNewTransaction` (macOS only): Search selects Transactions, and typing
    filters the list at once; New opens the New Transaction sheet.

  Use `dialogButton` for sheet buttons. Run it on both platforms.
  - Verified: `testRecentAndTiles` passed on iOS and macOS (on the Mac after the inspector fix, Revisions 5); `testMacSearchAndNewTransaction` passed.

**Checkpoint**: US1 and US2 work on their own.

---

## Phase 5: User Story 3 — Honest empty states (Priority: P2)

**Goal**: the new-vault, no-Checking, no-scheduled-payments, loading and error states.

**Independent Test**: a new vault shows only `dashboard.empty`. `LDGR_FIXTURE=no-checking`
shows net worth with `dashboard.noChecking`. The Next due board always shows its empty state.

- [x] T023 [P] [US3] Create the Next due board in
  `apps/ios/ldgr/Sources/Views/Dashboard/NextDueBoard.swift`: a "Next due" heading and a
  `LedgerBoard` card (paper type, `LedgerBoardSecondary` header row "Due · Payee · From ·
  Amount" on Mac, without "From" on iPhone). It has the single line
  `dashboard.nextDue.empty`, "Scheduled payments come in a later version.", with no rows and
  no link. Identifier `dashboard.nextDue`. T024 places it in `DashboardView.swift`.
  - Verified: `testNextDueIsEmptyInTheAlpha` passed on iOS.
- [x] T024 [US3] Add the empty states and place the board in
  `apps/ios/ldgr/Sources/Views/Dashboard/DashboardView.swift`:
  - **Next due:** place `NextDueBoard` (T023) per contracts/dashboard-ui.md: on iPhone after
    the hero, on Mac beside Recent.
  - **No accounts** (`Dashboard.hasAccounts == false`): only `dashboard.empty` with
    `dashboard.empty.addAccount`, which calls `openAccounts(addAccount: true)`, and
    `dashboard.empty.import`, a menu with Bank Statement… and hledger Journal… using
    `.statementImporter` and `.journalImporter`.
  - **No followed account** (`month == nil`): `dashboard.noChecking` in the chart's place,
    with the contract's text.
  - **Chart note:** `dashboard.chartNote` when `month.incomplete` or
    `!month.otherCommodities.isEmpty`.
  - **Loading:** a first-load `ProgressView`.
  - **Error:** `EmberMessage` as `dashboard.error`, keeping the last figures.
  - **Add request:** give `apps/ios/ldgr/Sources/Views/Accounts/AccountListView.swift` an
    optional `addRequest: Binding<Bool>?` (default `nil`) that opens its existing add-account
    sheet when it turns true and resets it. `MainTabView.swift` and `MacRootView.swift` own the
    flag and set it in `openAccounts(addAccount: true)`, as T021 does for search focus.
  - Verified: `testNewVaultShowsOnlyTheEmptyState` (Add Account opens the form) and `testNoCheckingAccount` passed on iOS.
- [x] T025 [US3] In `apps/ios/ldgrUITests/DashboardUITests.swift`, add:
  - `testNewVaultShowsOnlyTheEmptyState`: `createVault()` from an empty folder, then
    `dashboard.empty` and its two actions, with no `dashboard.netWorth` or tiles;
  - `testNoCheckingAccount`: `LDGR_FIXTURE=no-checking`, then net worth `53,898.30 USD` and
    `dashboard.noChecking`;
  - `testNextDueIsEmptyInTheAlpha`: `dashboard.nextDue.empty` on the demo ledger.

  Run it on both platforms.
  - Verified: all three passed on iOS and macOS.

**Checkpoint**: every state in the spec has a screen.

---

## Phase 6: User Story 4 — Accessible without the picture (Priority: P3)

**Goal**: VoiceOver, Dynamic Type and no meaning by colour alone, with an audit.

**Independent Test**: the iPhone accessibility audit passes, VoiceOver reads the chart summary
and each day, and the largest text size shows nothing clipped.

- [x] T026 [US4] Accessibility pass in
  `apps/ios/ldgr/Sources/Views/Dashboard/DashboardView.swift` and `DashboardChart.swift`:
  - net worth, the change, each Recent row and each tile read as one element each
    (`.accessibilityElement(children: .combine)` or an explicit label);
  - the change reads "up (or down) 1,375.58 US dollars this month";
  - the date header reads as a full date;
  - at accessibility sizes the hero stacks vertically and tiles go to one column;
  - amounts never truncate;
  - ember marks only "Today", with its label.
  - Verified: `testDashboardPassesAccessibilityAudit` passed on iOS; VoiceOver pass is the maintainer's.
- [x] T027 [US4] Add `testDashboardPassesAccessibilityAudit`, under `#if os(iOS)`, to
  `apps/ios/ldgrUITests/DashboardUITests.swift`, as `ReportsUITests.testReportsPassAccessibilityAudit`
  does, ignoring the known tab-bar-edge contrast false positives in the same way. Skip it in
  `.github/scripts/test-app.sh` (`-skip-testing:ldgrUITests/DashboardUITests/testDashboardPassesAccessibilityAudit`)
  and add it to the `--tests` list of the *Accessibility audits* step in
  `.github/workflows/ci.yml`. The aggregate `CI` job is unchanged. Update the audit list in
  `docs/ci-ui-tests.md`. Run the audit on the iOS Simulator.
  - Verified: audit passed on iOS after a 44 pt link target and an audit-helper rule for text scrolled under the navigation bar (Revisions 4); skipped in `test-app.sh`, listed in `ci.yml` and `docs/ci-ui-tests.md`.

**Checkpoint**: all four stories are done.

---

## Phase 7: Polish & cross-cutting concerns

- [x] T028 [P] N-09 measurements:
  - **Rust.** An `#[ignore]` `dashboard_performance_baseline` in `crates/ldgr-ffi/src/lib.rs`
    next to `report_performance_baseline` (L5045), over the same 50,000-transaction shape.
    Run it with
    `cargo test -p ldgr-ffi --release dashboard_performance_baseline -- --ignored --nocapture`.
  - **App.** A Dashboard case in `apps/ios/ldgrUITests/ReportsPerformanceUITests.swift` that
    reads `dashboard.debug.shown` (T007) and prints `N09 dashboard …`. Expose that element in
    `DashboardView.swift` under `#if DEBUG` as Reports does.
  - Verified: `cargo test -p ldgr-ffi --release dashboard_performance_baseline -- --ignored --nocapture`: 168 ms and 165 ms on the owner's Mac; the app case is in `ReportsPerformanceUITests` (opt-in, not run).
- [x] T029 [P] Add `testDashboardScreens` to `apps/ios/ldgrUITests/ScreenshotsUITests.swift`:
  the Dashboard in light, dark and the largest accessibility text, on iPhone and Mac, for
  SC-004.
  - Verified: `ScreenshotsUITests.testDashboardScreens` passed on iOS (light, dark, large; empty and no-Checking states); Mac screenshots and the SC-004 verdict are the maintainer's.
- [x] T030 [P] Document the Dashboard:
  - `DESIGN.md` and `.impeccable/design-full.md`: the Dashboard is built, with the Next due
    board's empty state, the hero card and the chart's rules (solid recorded line, ember today
    point, labelled lowest, no forecast in the alpha);
  - `.impeccable/design.json`: replace "The Dashboard … is not built yet (#427)".
  - Verified: `.impeccable/design-full.md` (The Dashboard section) and `design.json` updated; `DESIGN.md` is the generated map and has no Dashboard text.
- [x] T031 Run the gating checks:
  - `cargo test -p ldgr-core --all-features && cargo test -p ldgr-ffi -p uniffi-bindgen`;
  - both clippy commands from AGENTS.md;
  - `cargo fmt -p ldgr-core -p ldgr-ffi -p uniffi-bindgen -- --check`;
  - `npx markdownlint-cli2`;
  - `scripts/check-apple-artifacts.sh project`;
  - after the `ps` check, the whole `ldgrUITests` suite and `ldgrTests` on the iOS Simulator
    and macOS.
  - Verified: Rust: core 794 passed, ffi 149 passed, both clippy and fmt clean; `npx markdownlint-cli2` 0 issues; project check ok; full iOS suite and full macOS suite (hosted + UI) passed.

---

## Completion rules

- Tick a task only after its check passes, and note the evidence on the task
  line, for example `- [x] T012 … (verified: cargo test -p core passed)`.
- If the implementation contradicts the plan, stop and propose a revision for
  the plan's "Revisions" section instead of changing the design silently.
- Follow the repository's Git policy. Never commit: when a phase of tasks is
  done, stage it and propose a commit as `/speckit-git-commit` describes.

## Phase 8: Verification and documentation

- [x] TV01 Fill the plan's Verification table with each command, result, and evidence
  - Verified: every FR and SC row filled; open rows are the maintainer's (VoiceOver, SC-004) or opt-in timing runs.
- [x] TV02 Update directly related documentation and the changelog's Unreleased section: an
  `Added` entry for the Dashboard in `CHANGELOG.md`, and reword the Reports entry's "Reports
  replace the Dashboard, Budget and Investments screens…" to say that Budget and Investments
  stay out of the alpha
  - Verified: CHANGELOG Unreleased › Added entry; the Reports entry reworded; `apps/ios/README.md` N-09 text updated.
- [x] TV03 Update the release contract or issue checklists only as far as the evidence
  supports (#427's acceptance criteria; the VoiceOver pass and the SC-004 verdict are the
  maintainer's) (verified: #427's data, empty-state and UI-test items ticked with a comment; the layout item waits for the SC-004 verdict)

---

## Dependencies & Execution Order

### Phase dependencies

- **Setup (Phase 1)**: none.
- **Foundational (Phase 2)**: after Setup. It blocks every story. T003 → T004 → T005 → T006 →
  T007 → T008. T009 needs only T008.
- **US1 (Phase 3)**: after Phase 2.
- **US2 (Phase 4)**: after Phase 2. It shares `DashboardView.swift` with US1, so it runs after
  US1 when one person is working.
- **US3 (Phase 5)**: after Phase 2. T024's no-Checking state needs the hero from T015.
- **US4 (Phase 6)**: after the views it checks (US1–US3).
- **Polish and verification**: last.

### Within each story

The Rust tests are written first and fail (T010, T011, T017), then the core, then the FFI
oracle, then the views, then the UI tests.

### Parallel opportunities

- T002 with T001.
- T014 (the chart, a new file) with T012 and T013.
- T017 (Rust) with US1's app work (T014–T016).
- T023 (its own file, `NextDueBoard.swift`) with T019–T021.
- T028, T029 and T030.

## Parallel Example: User Story 1

```bash
Task: "T010 + T011 change and month line tests in crates/ldgr-core/src/storage/dashboard.rs"
Task: "T014 DashboardChart.swift (Swift Charts + AXChartDescriptor)"
```

## Implementation Strategy

### MVP first (User Story 1)

1. Phase 1 and Phase 2: the core, FFI, Swift API, model and navigation.
2. Phase 3: the hero card. **Stop and validate** with the demo ledger (quickstart §1–3).

### Incremental delivery

- US2 adds Recent, tiles and the Mac toolbar.
- US3 adds the empty states and the Next due board.
- US4 adds the accessibility pass and audit.
- Polish adds N-09, screenshots and docs.

Each phase ends with staging and a proposed commit. One PR for the whole feature is expected
(#427).
