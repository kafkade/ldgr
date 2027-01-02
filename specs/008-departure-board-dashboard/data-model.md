# Data Model: Departure Board Dashboard

Nothing here is stored. Every type is a read-only view computed from one snapshot of the
working store at a civil date `today`, and it's discarded on lock. There are no schema,
migration or format changes.

## Dashboard (core: `storage::dashboard::Dashboard`)

| Field | Type | Meaning |
| --- | --- | --- |
| `today` | civil date | The date the figures are "as of" (input) |
| `month_begin` | civil date | The 1st of `today`'s month |
| `month_end` | civil date | The last day of `today`'s month (the chart's x-domain) |
| `net_worth` | `ReportValue` | Net worth at `today`, no target. Equals `balance_sheet(today).net_worth` |
| `change` | `ReportValue` | Per commodity, `net_worth(today) − net_worth(month_begin − 1 day)`. See the rules below |
| `month` | `MonthLine?` | The followed account's month, or none when no account matches (D2) |
| `tiles` | `[Tile]` | Asset and liability balances at `today`, in tree order |
| `recent` | `[Transaction]` | At most 5, newest first by `(date, id)`, any date |
| `has_accounts` | bool | Whether any account exists, archived included. False drives the new-vault empty state (FR-010) |

### Change rules

- The commodities are the union of both net worth values' commodities. A commodity missing
  on one side counts as zero.
- A commodity that is inexact or incomplete on either side gets no amount and is listed in
  the same flag.
- `incomplete_unknown` carries over from either side.
- Zero changes are kept, so the app can show `0.00`, unsigned.

## MonthLine

| Field | Type | Meaning |
| --- | --- | --- |
| `account_id` | string | The followed account (R3) |
| `account_name` | string | Full name. The app shows the leaf ("Checking") |
| `commodity` | string | The drawn commodity (R4) |
| `other_commodities` | `[string]` | Other commodities the account holds at `today`, sorted |
| `opening` | exact amount? | The balance at the end of the previous month. None when it can't be known (incomplete) |
| `days` | `[Day]` | One per date from `month_begin` to `today` inclusive |
| `lowest` | `Day?` | The minimum balance among `days`, earliest on a tie (D4). None when no day has a balance |
| `incomplete` | bool | Some day has no balance because an amount can't be read |

**Day**: `date` (civil) and `balance` (exact amount, or none when incomplete).

**Invariants** (tested in Rust):

- `days.len()` equals the day of the month of `today`.
- Dates in `days` are consecutive.
- Once a day's balance is none, every later day's is none.
- With no postings this month, every day's balance equals `opening`.

## Tile

| Field | Type | Meaning |
| --- | --- | --- |
| `account_id` | string | Opens the register |
| `name` | string | Full name. The app shows the leaf |
| `account_type` | asset or liability | |
| `balance` | `ReportValue` | The account's own balance at `today`, **in ledger signs** (liabilities negative), with report flags |

A tile is included when the account is active and its balance has an amount or a flag.

## Swift mirror (`LdgrSwift`)

`Dashboard`, `DashboardMonth`, `DashboardDay` and `DashboardTile` mirror the above, with
`ReportValue`, `CommodityAmount` and `Transaction` reused from the existing client types.
Amounts stay exact strings (N-08).

## App state (`DashboardModel`, in memory only)

| Field | Meaning |
| --- | --- |
| `result: Dashboard?` | The last dashboard shown for this session |
| `isLoading`, `errorMessage` | As in `ReportsModel` |
| `request` | Increments per load. Older results are dropped |

State transitions:

- **Load.** `load(client, today)` runs when `store.revision`, the session or `today` changes.
- **Result.** It's kept only if the request is still the latest and the session is still the
  same.
- **Lock.** `cancelled` or `vaultLocked` clears the result, and the model is discarded with the
  unlocked UI.
