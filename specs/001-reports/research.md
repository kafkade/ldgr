# Research: Reports — balance sheet, income statement, net worth over time

**Feature**: [spec.md](spec.md) · **Plan**: [plan.md](plan.md) · **Date**: 2026-12-14

Each item resolves a technical unknown left by the accepted spec and its decisions (D1–D8). Code
references are to the tree on 2026-12-14.

## R1. Where the report engine lives

- **Decision**: A new module `ldgr_core::storage::reports` that reads stored rows through the
  same path as the account tree and register: `register::{StoredPosting, resolve_postings,
  Totals}` and the hierarchy builder in `storage::account_tree`. `accounting::reports` stays as
  it is for the dormant CLI (D4 = A).
- **Rationale**: `storage::account_tree` already does almost everything a balance sheet needs:
  it classifies by the stored `AccountType`, keeps implicit parents, infers omitted amounts with
  `resolve_lenient`, sums with `Totals` (exact, per commodity, never failing) and polls
  `cancelled`. Reports add a date filter, sections, the D8 equity line, conversion, and a series.
  Reusing that path makes "an account's balance in a report equals its balance in the account
  tree and register" true by construction, which is the strongest form of R-10's "numbers match".
  `accounting::reports` works on parsed journal text (names, no ids or types) and serves the CLI;
  changing it would change dormant behavior (spec D4).
- **Alternatives considered**: Patch `accounting::reports` (rejected by D4). Compute reports in
  Swift from `accountTree` (rejected: N-05, Rust owns accounting; and the tree has no date filter).
- **Refactor needed**: extract the tree assembly in `account_tree` (path map, implicit parents,
  child → parent merge, ordering, visibility) into a crate-private helper that takes a posting
  filter, so `account_tree` and the reports share it. Behavior of `account_tree` must not change;
  its existing tests guard that.

## R2. Folding postings by date with correct inference

- **Decision**: Read whole transactions (all postings) ordered by `(date, id, posting_order)`,
  resolve each transaction with `resolve_postings`, then keep the postings whose account belongs
  to the report's sections. Date filtering is per transaction (`t.date <= ?` for a balance sheet,
  `t.date BETWEEN ? AND ?` for an income statement), done in SQL on `idx_transactions_date`.
- **Rationale**: Inference needs every posting of a transaction; dates are per transaction, so
  filtering whole transactions never splits one. Same ordering as the register and tree, so
  inexact-sum behavior matches them exactly.
- **Alternatives considered**: Filtering postings by account in SQL (breaks inference).

## R3. Net worth series in one pass

- **Decision**: One ordered pass over all non-deleted transactions up to the range end. Keep
  running `Totals` for assets and liabilities; at each point date (interval ends, see R8) take a
  snapshot of the running totals before folding the first transaction dated after it. Conversion
  per point uses prices on or before that point's date (D1).
- **Rationale**: O(postings + points × commodities) instead of one balance sheet per point. With
  150,000 postings and 120 monthly points this is one scan.
- **Alternatives considered**: One balance sheet query per point (120 scans; too slow for N-09
  at 10 years).

## R4. Exact conversion (multiplication)

- **Decision**: Add `quantity::checked_exact_mul(a, b) -> Option<Decimal>` next to
  `checked_exact_add`: normalize both operands, return `None` if the sum of their scales exceeds
  28 or `checked_mul` overflows; otherwise the product is exact. A `None` flags the converted
  value inexact (D3) instead of rounding.
- **Rationale**: `rust_decimal` multiplication rounds when the result needs more than 28 decimal
  places; N-08 forbids silent rounding. With both scales summing to ≤ 28 and no overflow the
  96-bit product is exact. Covered by unit tests and a property test against a widened check
  (`proptest` is already a dev-dependency).
- **Alternatives considered**: Rounding to the target's display precision (rejected: changes
  totals, FR-010).

## R5. Choosing a price (D1 = A)

- **Decision**: For commodity `c`, target `t` and valuation date `d`, use the non-deleted price
  row with `commodity = c`, `currency = t`, `date <= d`, taking the greatest `date`, then the
  greatest `modified_at`, then the greatest `id`. Direct prices only; no inversion, no chains. A
  commodity equal to `t` is taken as is. Prices for `t` are loaded once per report into a map of
  date-sorted vectors and searched by binary search.
- **Rationale**: D1 = A, and the tie-break in the spec. `modified_at` is on every price row
  (`storage::prices`, L58) and `id` makes it total. Loading once keeps conversion off the hot
  path for the series.

## R6. Sign convention and the D8 equity line

- **Decision**: The core computes in ledger signs (debits positive) and returns *display*
  amounts: assets and expenses as stored; liabilities, equity and income negated so their normal
  balance is positive (spec Assumptions). Negation is exact. The balance sheet's equity section
  ends with a computed line "Net income, not closed": the cumulative income and expense totals
  up to the date, negated. Invariant tested in ledger signs: per commodity,
  assets + liabilities + equity + income + expenses = 0 up to the date, which is the D8 check
  (SC-004).
- **Rationale**: One place decides signs (N-05), and Swift never does arithmetic on amounts
  (N-08).

## R7. Flags: incomplete versus inexact, per commodity

- **Finding**: An amount that can't be inferred may have **no known commodity** (an omitted
  amount whose transaction is ambiguous across commodities, or two omitted amounts). A stored
  but unreadable amount still has its commodity column. So FR-005's "flagged incomplete for that
  commodity" can't always name a commodity.
- **Decision**: Each value carries `inexact` (commodities whose sum couldn't be represented
  exactly, as `Totals::has_unavailable` does today, now named per commodity) and `incomplete`
  (commodities known to miss an amount) plus `incomplete_unknown` (an amount of unknown commodity
  is missing). The UI shows a per-commodity flag when the commodity is known and a line-level
  flag otherwise. Other commodities are unaffected in both cases.
- **Spec impact**: This refines FR-005 for amounts of unknown commodity without changing its
  intent. Recorded for the maintainer under the plan's approval; the spec is not edited.

## R8. Periods and net worth points (D5 = A)

- **Decision**: Presets are computed in Swift from the device's current civil date and calendar
  (UI glue): This month, Last month, Year to date, Last year, Custom (income statement); Last 12
  months, Year to date, All time, Custom (net worth). The core receives civil `YYYY-MM-DD` dates
  only and validates them (`validate_date` in `ldgr-ffi`) and `begin <= end`.
  Net worth points: the last day of each interval (month, quarter, year) that falls within
  `[begin, end]`, plus `end` itself when it isn't an interval end (so "today" is the last point).
  A request yielding more than 1,200 points is refused as `InvalidInput`. "All time" starts at the
  first transaction's month; the core exposes the first transaction date for that.
- **Rationale**: Calendar presets depend on the user's locale and today; the arithmetic on
  amounts stays in Rust. 1,200 points covers 100 years monthly.

## R9. FFI surface and the old `balance()` (D4, D7)

- **Decision**: Add `balance_sheet`, `income_statement`, `net_worth_series` and
  `first_transaction_date` to `ldgr.udl`, each inside the panic guard (`with_store`), polling
  `s.check()` as `account_tree` does. Retire `balance()` and `FfiBalanceEntry` from the FFI and
  `LdgrClient`, and drop `balances`/`balanceError` from `LedgerSnapshot`: after D7 their only
  shipped callers (Dashboard, Budget, Investments, `netWorthByCommodity`) are gone, and they are
  the source of the id/name bug (FR-020). Swift and Rust tests that use `balance()` to exercise
  cancellation move to `balance_sheet`.
- **Rationale**: A smaller FFI surface (N-11) and no API left that returns ids where callers
  expect names. Dormant Swift files that call `client.balance` (`WidgetDataManager`,
  `WatchConnectivityManager`) are already excluded from the target; `apps/ios/DORMANT.md` notes
  the API they need if revived.
- **Alternatives considered**: Keep `balance()` and add names (keeps a second, unused report
  path alive).

## R10. Target currency list (D2 = A)

- **Decision**: The "Value in" menu lists the distinct currencies of non-deleted prices, from the
  existing `list_prices` call; no new FFI. The selection is in-memory in the reports model and
  disappears on lock (the view and model are torn down when the app shows the lock screen).

## R11. Measuring N-09 (D6 = C)

- **Decision**:
  - **Host baseline**: an ignored release-mode test `report_performance_baseline` in
    `crates/ldgr-ffi/src/lib.rs`, shaped like `register_performance_baseline` (50,000
    transactions, 150,000 postings over 10 years) but with three commodities and monthly prices,
    timing `balance_sheet`, a one-year `income_statement` and a 10-year monthly
    `net_worth_series` valued in USD. It prints timings and asserts nothing about time (not a CI
    gate).
  - **Device acceptance**: a Debug-only UI-test fixture `LDGR_FIXTURE=n09` (`UITestHooks`)
    that imports a generated journal with the same shape, and an opt-in UI test
    `ReportsPerformanceUITests` (`TEST_RUNNER_LDGR_PERF=1`, like the screenshot tests) that uses
    `XCTOSSignpostMetric` on signpost intervals the reports model emits from request to
    rendered data. Signpost names are static (`report.balanceSheet`, …) and carry no data (N-03).
    Run on the owner's signed iPhone and Mac; the XCFramework is built in release.
- **Rationale**: N-09 says "on the owner's devices", so only the device run accepts SC-005; the
  host test catches regressions cheaply. The journal generator exists twice (Rust test and Swift
  fixture); both are deterministic and documented as the same shape. Committing a 5 MB fixture
  was rejected.
- **Open risk**: importing 50,000 transactions on device is slow (minutes); acceptable for an
  opt-in test.

## R12. Reference fixtures and hledger cross-check (FR-013, SC-001)

- **Decision**: Journal fixtures in `tests/reports/` (single commodity; multi-commodity with and
  without prices; inferred amounts; ambiguous inference; overflow; archived accounts; period
  boundaries; empty). Each has a committed expected-values file with hand-checked figures. Core
  tests import the journal into an in-memory store (`journal_import`) and compare every line and
  total. Where the journal subset allows, the expected values were also cross-checked once with
  hledger 1.52 (`hledger bs -V --end`, `hledger is -b -e`, `hledger bs -V -M`); the commands are
  recorded in `quickstart.md`. hledger is **not** a CI dependency.
- **Rationale**: Independent expected values make "matches" meaningful; the FFI and app are then
  checked to pass the engine's results through unchanged.

## R13. Opening an account's register from a report (Story 6)

- **Decision**: `AccountRegisterView` gains an optional initial date range that sets the
  existing `limitDates`, `beginDate` and `endDate` of its model. No FFI change.

## R14. UI shape and visual review

- **Decision**: A Reports destination replaces Dashboard in `MainTabView` and `MacRootView`
  (tabs: Reports, Transactions, Accounts; D7 = A). It holds a kind picker (Balance Sheet,
  Income Statement, Net Worth), date or period controls, the Value-in menu, hierarchical lines,
  section totals, a "Not converted" group, flags (symbol + text), the prices used, and a Swift
  Charts line chart with an equivalent table for net worth. Follow `DESIGN.md`. Mockups of the
  three reports (light, dark, large text) are shown to the maintainer before the UI tasks start.
- **Rationale**: The maintainer decides visual choices from rendered mockups.
