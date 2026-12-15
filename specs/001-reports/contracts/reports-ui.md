# Contract: Reports UI (iPhone and Mac)

**Feature**: [../spec.md](../spec.md) · **API**: [ffi-reports.md](ffi-reports.md)

Layout A, "The Ledger Book", chosen by the maintainer on 2026-12-15 (sketches in
`.impeccable/mocks/reports/A-*.png`, surface brief in `.impeccable/surfaces/`). This contract
fixes navigation, behavior and the accessibility identifiers tests rely on.

## Navigation (D7 = A)

- iPhone tab bar and Mac sidebar: **Reports**, Transactions, Accounts. Reports is the default
  destination after unlock.
- Dashboard, Budget and Investments are removed from both; their views become dormant
  (excluded in `apps/ios/project.yml`, noted in `apps/ios/DORMANT.md`).
- Sidebar and tab identifiers: `sidebar.reports` (Mac), tab title "Reports" (iPhone).

## Reports screen

| Element | Identifier | Behavior |
| --- | --- | --- |
| Kind picker | `reports.kind` | Balance Sheet (default), Income Statement, Net Worth |
| Board | `reports.board` | The report's equation as figures (`reports.figure.<label>`); its strip states completeness in words (`reports.status` when complete, `reports.flag.partial` otherwise) and lists the prices used |
| Date (balance sheet) | `reports.date` | Default today |
| Period (income statement) | `reports.period` | This month (default), Last month, Year to date, Last year, Custom |
| Range (net worth) | `reports.range` | Last 12 months (default), Year to date, All time, Custom |
| Interval (net worth) | `reports.interval` | Monthly (default), Quarterly, Yearly |
| Custom range fields | `reports.begin`, `reports.end` | `begin > end` shows `reports.rangeError`, keeps the previous report |
| Value in | `reports.valueIn` | None (default) or a price currency; in memory only (D2) |
| Section | `reports.section.<kind>` | Lines in hierarchy; total row `reports.total.<kind>` |
| Account line | `reports.line.<account name>` | Native amounts; converted value when set; selecting a line that is an account without sub-accounts in the report opens its register for the report's dates (Story 6), so the register's postings are exactly the line's figure; a parent folds open with `reports.toggle.<name>` (folded on iPhone, open on Mac), and its own postings open from its context menu or the VoiceOver action "Show own postings" |
| Equity line (D8) | `reports.line.netIncomeNotClosed` | "Net income, not closed" |
| Not converted | `reports.notConverted` | Native amounts without a usable price |
| Flags | `reports.flag.partial`, `.incomplete`, `.inexact` | Symbol plus text, with an explanation; never color alone |
| Prices used | in the strip | "Price used: 1 EUR = 1.08 USD (Dec 1, 2026)" |
| Learn | `reports.learn.<topic>` | Opens a short explanation (`reports.learn.text`); fuller documentation can replace it later |
| Net worth chart | `reports.netWorth.chart` | One point per interval end; each point has a VoiceOver label with date and amounts |
| Net worth table | `reports.netWorth.table` | Same data as the chart |
| Empty state | `reports.empty` | "Nothing to report yet" / "No activity in this period" |

## Behavior

- Amounts are formatted with each commodity's display precision; converted values with the
  target's precision. Negative display amounts carry a minus sign (and VoiceOver "minus"), not
  only color (N-10).
- Reports load off the main actor and show progress after a short delay; a result for an
  outdated request is discarded.
- A write elsewhere (transaction, account, price) invalidates the shown report; it is
  recomputed when the screen is next shown or refreshed (FR-014).
- On lock the screen is torn down with the unlocked UI; nothing is persisted (FR-015, N-03).
- Implicit parents (a name prefix with no account) fold and unfold; they don't open a
  register.
- Signpost intervals `report.balanceSheet`, `report.incomeStatement`, `report.netWorth` span
  request to rendered data; static names, no data (R11).
