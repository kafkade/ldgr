# Research: Departure Board Dashboard

**Feature**: [spec.md](spec.md) (accepted 2027-01-01; D1–D3 = A, D4 = A, D5 = B)

Each entry records a decision, why, and what else was considered. Sources are repository files
read on 2027-01-01.

## R1: Where the Dashboard's figures are computed

- **Decision**: in Rust. A new `ldgr_core::storage::dashboard` module computes every figure the
  Dashboard shows from **one snapshot** of the store: net worth today, net worth at the end of
  the previous month, the exact change per commodity, the followed account and its month line
  (opening, end-of-day balances, lowest point), the tiles and the five most recent
  transactions. It is exported as one FFI call, `dashboard(today)`, and one `LdgrClient` method.
  This is plan decision P1.
- **Rationale**:
  - **Arithmetic belongs in Rust.** The change and the daily balances are exact sums and
    differences of money. AGENTS.md (Key Design Constraint 2) and N-05 put accounting in Rust,
    and shipped Swift has no exact arithmetic: `LdgrAmount` only normalizes and shows amounts
    (`bindings/swift/Sources/LdgrSwift/LdgrClient.swift` L785–830).
  - **One snapshot.** The hero, tiles and line can't disagree even if a write lands between
    calls. `storage::reports` already reads through `read_snapshot` and `scan`
    (`crates/ldgr-core/src/storage/reports.rs` L1–60, L284–300).
  - **N-09.** One FFI round trip and one scan instead of two balance sheets, paged register
    calls and five transaction reads.
  - **Tests.** The figures are tested in `cargo test` against the demo ledger, without the UI.
- **Alternatives considered**:
  - **B: compose existing calls in Swift** (two `balanceSheet`s, `register` for the line and
    Recent) and subtract with `Decimal`. This moves accounting into Swift (against N-05), and it
    reads several snapshots.
  - **C: add only an exact subtract helper to the FFI** and keep the rest in Swift. The day
    bookkeeping and the commodity choice would still be accounting in Swift, with the same
    several snapshots.
- **Spec impact**: the spec's Assumption "No new core function, stored data or preference is
  needed" becomes "No stored data or preference is needed; one read-only core function and its
  FFI export are added". No requirement changes. This is a proposed spec revision (plan
  Revisions 1). It applies only if the maintainer approves the plan with P1 = A.

## R2: Net worth and its change

- **Decision**: net worth uses the same reduction as the balance sheet, with no target. It is
  computed at `today` and at the last day of the previous month. The change per commodity is
  `today − previous`, over the union of their commodities, so a commodity missing on one side
  counts as zero. A commodity flagged inexact or incomplete on either side gets no change
  amount and carries the flag. The change is a `ReportValue`, so the app shows flags the way
  Reports does (`ReportFormat.problems`, `Views/Reports/ReportComponents.swift` L32).
- **Rationale**: net worth then equals the balance sheet's net worth for the same date (spec
  US1 scenario 4), flags included, as `net_worth_series` already guarantees for its points.
- **Alternatives considered**: net income for the month. It differs from the change whenever
  equity moves, as opening balances do, so it's not "how much my net worth changed".

## R3: The followed account (D2)

- **Decision**: among active accounts of stored type asset, the first, in the account tree's
  order (by name, segment by segment), whose last `:` segment equals "checking" ignoring case.
  There is no setting, and nothing is stored.
- **Rationale**: D2 = A. The rule runs in Rust, next to the data, and is tested there.

## R4: The month line

- **Decision**:
  - **Commodity.** The account's declared commodity (`accounts.commodity`). Without one, the
    commodity with the most postings on the account this month. Ties, or no postings this
    month, fall back to the commodity of the opening balance, and then to the first by symbol.
    The other commodities the account holds are listed, so the app can say they aren't drawn.
  - **Opening.** The account's balance in that commodity at the end of the previous month.
  - **Days.** One end-of-day balance for each day from the 1st to `today` inclusive. A day
    without postings carries the previous balance forward.
  - **Lowest (D4).** The minimum of the days' balances. The earliest date wins a tie. The
    opening balance doesn't count.
  - **Incomplete.** From the first posting whose amount can't be read or inferred, that day and
    every later day have no balance. The line shows a gap and the app explains it. This is the
    register's rule (`storage/register.rs` module docs, "Amounts").
  - **Future postings.** Postings after `today` are not read.
- **Rationale**: end-of-day values are what the owner means by "Checking on Dec 3". A civil day
  has no time of day, so order within a day can't be shown meaningfully.
- **Alternatives considered**: one point per posting, as the register does. It draws the
  intra-day order, which is creation order rather than time, and it breaks the chart's
  one-value-per-day accessibility model.

## R5: Tiles

- **Decision**: one tile per active asset or liability account with a nonzero own balance or a
  flag at `today`, in tree order (assets first, then liabilities). Tiles show **ledger signs**,
  like the Accounts screen (Visa `−1,284.33`). The balance sheet's display signs would show
  Visa as `1,284.33`.
- **Rationale**: spec US2 scenario 4 requires the tiles to equal the Accounts screen
  (`AccountsUITests`: Visa `−1,284.33 USD`). Using `today` keeps the tiles consistent with the
  hero.
- **Note**: the Accounts screen's account tree sums every date, including postings after
  today, so with future-dated transactions a tile can differ from Accounts. The demo ledger has
  none. The quickstart records this as expected.

## R6: Recent

- **Decision**: the five most recent non-deleted transactions by `(date, id)`, newest first,
  including any dated after today (spec edge case). They're returned as full transactions
  (`FfiTransaction`), so the app reuses `TransactionListRow` unchanged
  (`Views/Transactions/TransactionListView.swift` L294–420).
- **Rationale**: `store.sortedTransactions` would load all 50,000 transactions on the N-09
  ledger just to show five.

## R7: The chart

- **Decision**: Swift Charts, as the net worth report already uses
  (`Views/Reports/NetWorthReportView.swift`).
  - A `LineMark` in navy (`LedgerInk`) with step interpolation. It starts at
    `month.opening`, drawn at the start of the month, then takes each day's end-of-day
    balance. On the demo ledger it opens at 3,358.15 and steps up to 4,820.15 on Dec 1. The
    x-domain is the whole month.
  - A `PointMark` in Ember for today, annotated "Today". A labelled point for the lowest
    balance ("Lowest 4,820.15 · Dec 1").
  - Y-axis grid lines with compact locale labels.
  - Positions use `Double` values parsed from the exact strings, for geometry only. Every
    amount shown as text uses the exact string through `DisplayPrecisions`. The y-axis tick
    labels are positions, not amounts.
  - A custom `AXChartDescriptor`: each data point's label is the exact shown amount and its
    date. The chart's summary (account, period, opening, today, lowest) is its accessibility
    label (FR-013, US4).
- **Alternatives considered**:
  - A hand-drawn `Path`, like the sketch. It's more code, and it has no audio graph or
    per-point VoiceOver support.
  - The default Charts descriptor. It reads `Double`s, so it can read an amount inexactly.

## R8: Navigation and cross-screen actions (D1, D5)

- **Decision**:
  - `MainTabView.Tab` and `MacRootView.Section` gain `.dashboard`, first and the default.
  - The Dashboard receives callbacks from its container: open Transactions, open a
    transaction, and on the Mac start search and create a transaction.
  - **iPhone:** "All transactions" selects the Transactions tab. A Recent row presents
    `TransactionFormView` for editing, as a Transactions row does (TransactionListView L219–231).
    A tile pushes `AccountRegisterView` with an `AccountTreeModel` the Dashboard owns and loads,
    as ReportsView does (`Views/Reports/ReportsView.swift` L12, L299).
  - **Mac:** "All transactions" and Search select the Transactions section. Search also raises
    a focus request that `TransactionListView` applies with `.searchFocused` (macOS 15+; the
    floor is 26). A Recent row selects Transactions and calls
    `TransactionInspectorModel.select`, so the inspector opens it. New Transaction presents the
    window's existing `showNewTransaction` sheet.
- **Rationale**: every action reuses an existing screen, so nothing is duplicated. D5 = B.

## R9: Loading, reloads and lock

- **Decision**: a `DashboardModel` (`@MainActor @Observable`), shaped like `ReportsModel`. A
  `.task(id:)` keyed by `store.revision`, the client session and today's date reloads it. A
  result from an older request or an ended session is dropped. `cancelled` and `vaultLocked`
  clear it. Nothing is persisted.
- **Rationale**: the same pattern as Reports and the account tree
  (`Services/ReportsModel.swift` L176–240, `Services/LedgerModels.swift` L154–180). It
  satisfies FR-014 and the spec's lock edge case.

## R10: Tests and CI

- **Decision**:
  - **Rust.** `storage::dashboard` unit tests over the demo ledger's figures, with flags,
    several commodities, no Checking, archived Checking, future postings and the first of the
    month. An FFI test for the export and the panic guard. An `#[ignore]`
    `dashboard_performance_baseline` over the N-09 shape, next to `register_performance_baseline`
    (`crates/ldgr-ffi/src/lib.rs`).
  - **Swift.** An `LdgrSwiftTests` mapping test.
  - **UI.** A new `DashboardUITests` class (file `DashboardUITests.swift`) covering the demo
    figures, Recent, tiles, the empty board, the new-vault state and the no-Checking state on
    iOS and macOS, plus `testDashboardPassesAccessibilityAudit` (iOS only). The audit test is
    skipped in `.github/scripts/test-app.sh` and listed in the *Accessibility audits* step of
    `ci.yml`, as AGENTS.md requires.
  - **Fixture.** `LDGR_FIXTURE=no-checking`: the demo ledger with Checking renamed to
    `Assets:Bank:Current`.
  - **Tests that land on Reports.** Tests that assume they land on Reports after unlock open it
    explicitly with `openSection("Reports")`: `ReportsUITests`, `ScreenshotsUITests`,
    `NumberFormatUITests`, and `ReportsPerformanceUITests` if it does.
    `waitForMainScreen` keeps keying off the Reports tab and `sidebar.reports`, which still
    exist.
  - **Screenshots.** `ScreenshotsUITests` gains the Dashboard in light, dark and large text for
    SC-004.
  - **App N-09 timing.** `ReportsPerformanceUITests` gains a Dashboard case reading a
    `dashboard.debug.shown` element under `LDGR_PERF=1`.
- **CI flag**: the workflow edit adds one test name to an existing step. The aggregate `CI`
  job and its name are unchanged, so no `required_status_checks` change is needed in
  kafkade/github-infra.
