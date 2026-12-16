# Data model: Reports

**Feature**: [spec.md](spec.md) · **Research**: [research.md](research.md)

Reports persist nothing. Every entity below is computed in memory by `ldgr-core` from one
consistent read of the working store and returned through the FFI; none is written, cached or
synced. Stored entities they read are unchanged: accounts (id, name, type, archived),
transactions (date, deleted) and postings (account, quantity text, commodity), commodities
(display precision) and prices (commodity, currency, price, date, modified_at, deleted).

## Amount conventions

- Quantities are exact decimals, crossing the FFI as canonical strings (`quantity` grammar,
  N-08). Display rounding happens only in the app with `format_amount` / `DisplayPrecisions`.
- Amounts are **display-signed** (research R6): assets and expenses as stored; liabilities,
  equity and income negated, so each section's normal balance is positive.
- Zero amounts are omitted from lists.

## ReportRequest (input)

| Field | Type | Rules |
| --- | --- | --- |
| kind | balance sheet, income statement, net worth series | — |
| date | civil date | Balance sheet only; valid `YYYY-MM-DD` |
| begin, end | civil dates | Income statement and series; valid, `begin <= end` |
| interval | month, quarter, year | Series only; at most 1,200 points (R8) |
| target | commodity symbol, optional | When set, values are converted per D1 (R5) |

Invalid input is refused (`InvalidInput`) before reading the store.

## ReportValue

The amounts of one line, section total or point.

| Field | Meaning |
| --- | --- |
| amounts | Native per-commodity sums (display-signed, exact), excluding inexact commodities |
| inexact | Commodities whose sum couldn't be represented exactly (left out of `amounts`) |
| incomplete | Commodities known to miss at least one amount (unreadable stored amount) |
| incomplete_unknown | An amount of unknown commodity is missing (uninferable) |
| converted | With a target: the exact sum (order-independent) of every amount that converted. `0` for a genuine zero (no amounts, no flags); absent when there were amounts or flags and nothing converted |
| converted_inexact | A conversion or the converted sum couldn't be represented exactly |
| not_converted | Native amounts with no usable price (D3: shown, never zero) |
| partial | With a target: `converted` omits something (not converted, inexact, incomplete) |

Rules: a commodity never appears in both `amounts` and `inexact`. `partial` is true whenever
`not_converted`, `inexact`, `incomplete`, `incomplete_unknown` or `converted_inexact` is
non-empty or set. A commodity equal to the target converts to itself.

## Accounts in a report

Each section's hierarchy is built from accounts of that stored type only. A soft-deleted
account is included while live postings still reference it (so the books still balance),
with " (deleted)" appended to its last segment so it never merges with an active account of
the same name. A report reads accounts, prices and postings in one SQLite read transaction.

## Prices

Usable rows only: non-deleted, text columns, a positive exact price and a valid civil date;
anything else is skipped (never read as zero). Same-day rows are ordered by the
`modified_at` instant (RFC 3339; a malformed value sorts first), then by id.

## ReportLine

| Field | Meaning |
| --- | --- |
| name, segment, depth | Account path, last segment, 0 for a root (as `AccountNode`) |
| account_id | `None` for an implicit parent |
| account_type | Asset, liability, equity, income, expense (stored type) |
| archived | The account is archived; its history still counts (FR-012) |
| own | The account's own postings |
| total | Own plus every descendant |

Visibility: a line is listed when its `total` is non-zero, flagged, or it has a listed
descendant (zero-balance accounts hidden, FR-012). Order: depth first, siblings by name ignoring
case, as the account tree.

## ReportSection

`kind` (assets, liabilities, equity, income, expenses), its lines, and a `total` ReportValue
equal to the sum of its root lines' totals. On a balance sheet, the equity total also includes
"Net income, not closed" exactly once.

## Valuation

One price used: commodity, target, price (exact), price date. Listed once per report (balance
sheet, income statement) or per point (series), for FR-009.

## BalanceSheet

| Field | Meaning |
| --- | --- |
| date, target | The request |
| assets, liabilities, equity | Sections |
| net_income_not_closed | ReportValue: cumulative income + expenses up to `date`, display-signed (D8); shown as the last equity line and already included in `equity.total` |
| net_worth | assets total − liabilities total (display), i.e. assets + liabilities in ledger signs |
| valuations | Prices used |

Invariant (SC-004, tested on the returned report): per commodity that is neither inexact nor
incomplete, `assets.total − liabilities.total − equity.total = 0` as displayed.

## IncomeStatement

`begin`, `end`, `target`, sections `income` and `expenses`, `net_income` (income − expenses,
display), `valuations` at `end` (D1 = A).

## NetWorthSeries and NetWorthPoint

Series: `begin`, `end`, `interval`, `target`, and points. Point: `date` (interval end or the
range end, R8), `value` (ReportValue of assets + liabilities, display-signed), `valuations` at
that date. Invariant: each point's `value` equals `BalanceSheet(date).net_worth`, flags included, and each
of its `valuations` is the record the balance sheet used on that date (a point lists only the
prices its net worth used).

## State and lifecycle

Read-only and stateless in Rust. In the app, a reports model holds the current request, the
target selection and the last result; it is discarded on lock (the unlocked UI is torn down) and
recomputed when shown or refreshed after a write (FR-014, FR-015).
