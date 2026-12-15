# Feature Specification: Reports — balance sheet, income statement, net worth over time

**Feature Branch**: None (Spec Kit's Git extension isn't installed; the maintainer manages branches)

**Created**: 2026-12-13

**Status**: Accepted

**Input**: User description: "Reports for issue #372 (R-10, N-09; J7; depends on #371, #365): balance sheet at a
date, income statement for a period, and net worth over time on iPhone and Mac. Read #372's comment
first: balance() returns account ids not names, counts omitted amounts as zero instead of using
resolve_lenient, fails on inexact totals, and has no price conversion; accounting::reports
classifies by name prefix and sums with non-exact Decimal addition. Amounts show per commodity and
are converted only when a direct price exists — a missing price is shown as missing, never zero;
inexact totals are flagged per commodity like storage::register::Totals, never failing the report.
Numbers must match the ldgr-core report engine on fixtures. Record as open decisions with
recommendations: price date for conversion, target currency, missing-price/inexact display,
whether to build new exact core report functions or patch reports.rs, period presets and
net-worth interval, the fate of the Dashboard/Budget/Investments tabs, and how the <1 s on
10 years (50,000 transactions, 150,000 postings) target is measured on the host and on device.
Out of scope: live market prices, lots/capital gains, budgets, PDF reports."

## User Scenarios & Testing *(mandatory)*

### User Story 1 - Balance sheet at a date (Priority: P1)

The owner opens Reports on the iPhone or the Mac and sees what they own and owe on a chosen date
(today by default): assets, liabilities and equity, grouped by the account hierarchy with
subtotals, each amount in its own commodity. They can pick another date to see the books as they
stood at the end of last year.

**Why this priority**: "What do I have right now?" is the first question a ledger answers, and
the Dashboard's net worth is wrong today (see Current behavior). It is the smallest slice that
proves the report engine: classification, inferred amounts, exact totals and per-commodity
display.

**Independent Test**: Load a fixture ledger with known balances, open the balance sheet at a
fixture date, and compare every account and total with the fixture's expected values.

**Acceptance Scenarios**:

1. **Given** a ledger with checking, savings and a credit card in one currency, **When** the
   owner opens the balance sheet for today, **Then** each account shows its balance, assets and
   liabilities show subtotals, and the figures equal the fixture's expected values exactly.
2. **Given** transactions dated after the chosen date, **When** the owner picks an earlier date,
   **Then** those transactions don't contribute and balances reflect only postings on or before
   that date.
3. **Given** a transaction whose second posting has no amount, **When** the balance sheet is
   shown, **Then** the omitted amount is inferred exactly as in the register, not counted as zero.
4. **Given** accounts holding USD and EUR, **When** no conversion is chosen, **Then** every total
   lists USD and EUR separately and never adds them together.
5. **Given** income and expenses that haven't been closed to equity, **When** the balance sheet
   is shown, **Then** equity presents them as described in D8 so that, per commodity, assets,
   liabilities and equity are visibly consistent.

---

### User Story 2 - Income statement for a period (Priority: P1)

The owner picks a period (this month, last month, year to date, last year, or a custom range) and
sees income, expenses and net income for it, grouped by the account hierarchy, per commodity.

**Why this priority**: Spending and earning over a period is the second core question of J7, and
it shares the engine built for Story 1.

**Independent Test**: With a fixture ledger, request the income statement for a fixture period
and compare income, expenses and net income with the expected values.

**Acceptance Scenarios**:

1. **Given** salary and grocery transactions in March, **When** the owner selects March,
   **Then** income, expenses and net income for March match the fixture, and transactions dated
   1 March and 31 March are both included.
2. **Given** a custom range whose start is after its end, **When** the owner applies it,
   **Then** the range is refused with an explanation and the previous report stays visible.
3. **Given** a period with no transactions, **When** it is selected, **Then** the report says
   there is no activity in the period rather than showing an empty table or zeros that look like
   data.

---

### User Story 3 - Values in one currency, with missing prices visible (Priority: P2)

The owner holds several commodities (for example USD, EUR and an index fund entered with manual
prices). They choose to see values in one currency. Each amount with a usable price is converted
and the price used is visible; anything without a price is listed as not converted, in its own
commodity, and totals say they are partial.

**Why this priority**: J7 requires multiple commodities with manually entered prices, and R-10
forbids treating a missing price as zero. It builds on Stories 1 and 2.

**Independent Test**: Fixture with USD, EUR and a fund, prices for EUR only: request the balance
sheet valued in USD and check the EUR conversion, the fund listed as not converted, and the total
marked partial.

**Acceptance Scenarios**:

1. **Given** a EUR → USD price dated before the report date, **When** the report is valued in
   USD, **Then** EUR amounts are converted with that price and the price and its date are shown.
2. **Given** no price for the fund, **When** the report is valued in USD, **Then** the fund's
   amount is shown in its own commodity under "not converted", the converted total is labelled
   partial, and nothing shows the fund as worth zero.
3. **Given** a converted result that can't be represented exactly, **When** the report is shown,
   **Then** that commodity is flagged as inexact (per D3) and the rest of the report still shows.

---

### User Story 4 - Net worth over time (Priority: P2)

The owner sees how net worth (assets plus liabilities) changed over a range, as a series of
points at the end of each interval (monthly by default), per commodity, with a chart and an
accessible table of the same numbers.

**Why this priority**: The third report named in J7. It reuses the balance sheet engine at many
dates, and it is the most demanding report for the N-09 budget.

**Independent Test**: Fixture spanning 24 months: request monthly net worth and compare each
point with the balance sheet's assets + liabilities at that month's end.

**Acceptance Scenarios**:

1. **Given** 24 months of data, **When** the owner views monthly net worth, **Then** there are
   24 points and each equals the balance sheet net worth at that month's last day.
2. **Given** a value-in currency and a month with no usable price for a held commodity, **When**
   that point is shown, **Then** it is marked partial and the missing commodity is listed for
   that point.
3. **Given** VoiceOver is on, **When** the owner moves through the chart, **Then** each point
   reads its date and amounts, and the same data is available as a table.

---

### User Story 5 - Reports stay trustworthy with imperfect data (Priority: P2)

A ledger imported from older data contains a posting whose amount can't be inferred or read, or
whose totals can't be summed exactly. Reports still open; only the affected commodity is flagged
as incomplete or inexact, with a short explanation, and every other number is shown.

**Why this priority**: Today one inexact total makes the whole balance call fail (#372). Reports
must never fail or silently drop data (R-10, N-08).

**Independent Test**: Fixtures with an uninferable posting and with an overflowing total: all
three reports render, the affected commodity is flagged, and others match expected values.

**Acceptance Scenarios**:

1. **Given** an uninferable posting in an EUR transaction, **When** any report is shown,
   **Then** EUR totals that include it are flagged incomplete and USD totals are unaffected.
2. **Given** an account whose total overflows exact arithmetic, **When** the balance sheet is
   shown, **Then** that account and commodity are flagged inexact and the report still renders.

---

### User Story 6 - From a number to its transactions (Priority: P3)

From any account line in a report, the owner opens that account's register limited to the
report's date or period, to see which transactions make up the number.

**Why this priority**: Makes reports checkable using the existing register (R-06). Useful but
droppable without breaking Stories 1–5.

**Independent Test**: Tap an account in the March income statement and verify the register opens
for that account and March only.

**Acceptance Scenarios**:

1. **Given** an income statement for March, **When** the owner selects Expenses:Groceries,
   **Then** the register opens filtered to that account and 1–31 March.

### Edge Cases

- Empty vault, or a vault with accounts but no transactions: each report explains that there is
  nothing to report yet.
- Archived accounts with a non-zero balance at the report date still appear (history is kept);
  accounts with zero balance in every commodity are hidden by default.
- Deleted transactions and deleted prices never contribute.
- Several prices for the same commodity, currency and date: one is chosen deterministically (D1).
- A price exists only in the reverse direction (USD per EUR when converting EUR to USD): treated
  per D1 (direct only by default), so the amount is shown as not converted.
- A commodity that is itself the target currency is never converted and never marked missing.
- A report date before the first transaction, or a range entirely in the future: empty report
  with an explanation, not an error.
- The vault locks (auto-lock or leaving the foreground) while a report is being computed or
  shown: the work is cancelled or discarded and the report is cleared from the screen (R-02).
- Data changes on another screen (a transaction is added or edited): the report reflects it the
  next time it is shown or refreshed, computed from one consistent read of the ledger.
- Very large or very small amounts (many decimal places): displayed with the commodity's display
  precision, while totals and comparisons use the exact stored values.

## Requirements *(mandatory)*

### Functional Requirements

- **FR-001**: Users MUST be able to view a balance sheet at a chosen civil date (default today)
  listing asset, liability and equity accounts in their hierarchy with per-commodity subtotals
  and totals, including every posting dated on or before that date.
- **FR-002**: Users MUST be able to view an income statement for a chosen inclusive period,
  listing income and expense accounts in their hierarchy with per-commodity subtotals, totals and
  net income.
- **FR-003**: Users MUST be able to view net worth over time as one point per interval end date
  in a chosen range (interval per D5), where each point equals the balance sheet's assets plus
  liabilities at that date.
- **FR-004**: Reports MUST classify each account by the account type recorded for it, not by
  matching text in its name.
- **FR-005**: Reports MUST infer an omitted posting amount the same way the register does; a
  posting whose amount can't be inferred or read MUST be left out of the sums and every total it
  would have contributed to MUST be flagged incomplete for that commodity.
- **FR-006**: Every sum MUST be exact. A total that can't be represented exactly MUST be flagged
  inexact for that commodity and account, and MUST NOT stop the rest of the report from showing
  or be shown as a rounded figure presented as exact.
- **FR-007**: Reports MUST show amounts per commodity and MUST NOT add amounts of different
  commodities unless converting them under FR-008.
- **FR-008**: When the user chooses a currency to value the report in (D2), an amount MUST be
  converted only with a price that satisfies D1; otherwise it MUST be shown in its own commodity
  as not converted, and any total that omits it MUST be labelled partial. A missing price MUST
  never be treated as zero.
- **FR-009**: For each converted amount, users MUST be able to see the price and its date that
  were used.
- **FR-010**: Display rounding MUST follow each commodity's display precision and MUST NOT change
  any total, comparison or stored value.
- **FR-011**: Users MUST be able to choose the income statement period and the net worth range
  from presets plus a custom range (D5); a range whose start is after its end MUST be refused
  with an explanation.
- **FR-012**: Deleted transactions and deleted prices MUST NOT contribute; archived accounts MUST
  still contribute to totals; zero-balance accounts SHOULD be hidden by default.
- **FR-013**: The figures the app shows MUST equal the shared core report engine's results for
  the same data, and the engine MUST match independently computed expected values on reference
  fixtures (single commodity, multiple commodities with and without prices, inferred amounts,
  uninferable and inexact data, archived accounts, period boundaries).
- **FR-014**: Each report MUST be computed from one consistent read of the ledger and reflect all
  saved changes when it is next shown or refreshed.
- **FR-015**: On lock, any report being computed MUST be cancelled or discarded and report
  contents MUST be cleared from the screen (R-02).
- **FR-016**: Report contents MUST NOT reach logs, crash diagnostics, widgets, Spotlight,
  Handoff, state restoration or the clipboard by default (N-03).
- **FR-017**: Reports MUST work fully offline and without an Apple ID (N-04).
- **FR-018**: Reports MUST meet the accessibility baseline: VoiceOver labels for every figure and
  chart point, Dynamic Type, and no meaning carried by color alone for negative amounts, gains or
  losses, or incomplete, inexact and partial flags (N-10).
- **FR-019**: With 10 years of data (50,000 transactions, 150,000 postings), each report MUST
  appear in under 1 second on the owner's iPhone and Mac (N-09), measured per D6.
- **FR-020**: No screen in the shipped app may show totals derived from the current
  account-id/name mismatch; the Dashboard, Budget and Investments tabs are handled per D7.
- **FR-021**: Users SHOULD be able to open an account's register from a report line, filtered to
  the report's date or period (Story 6, P3).

### Key Entities *(include if feature involves data)*

- **Report request**: the report kind (balance sheet, income statement, net worth series), the
  date or period, the net worth interval, and an optional value-in currency.
- **Report line**: an account in the hierarchy with its native per-commodity amounts, an
  optional converted amount, and flags (incomplete, inexact, not converted).
- **Total**: a per-commodity subtotal or total for a section, with the same flags, and a partial
  flag for converted totals that omit unconverted amounts.
- **Valuation**: for one converted commodity, the price, its currency and its date.
- **Net worth point**: an interval end date with per-commodity net worth, optional converted
  value, and its flags.
- Existing entities read, not changed: accounts (type, hierarchy, archived state), transactions
  and postings, commodities (display precision), prices.

## Success Criteria *(mandatory)*

### Measurable Outcomes

- **SC-001**: On 100% of reference fixtures, every account line and total in all three reports
  equals the expected value exactly (zero tolerance).
- **SC-002**: On every fixture with a missing price, 0 amounts without a usable price are shown
  as zero or folded into a converted total; each appears as not converted and the total is
  labelled partial.
- **SC-003**: On fixtures with uninferable or inexact data, 0 reports fail to open, and only the
  affected commodities are flagged.
- **SC-004**: For every fixture, per commodity, assets + liabilities + equity (with unclosed
  income and expenses presented per D8) is zero on the balance sheet.
- **SC-005**: With 10 years of data (50,000 transactions, 150,000 postings), the balance sheet,
  a one-year income statement and a 10-year monthly net worth series each appear in under
  1 second on the owner's iPhone and on the Mac.
- **SC-006**: From app launch and unlock, the owner reaches today's balance sheet in at most two
  navigation steps on both devices.
- **SC-007**: A VoiceOver pass on each report reads every figure, flag and chart point
  meaningfully on iPhone and Mac.

## Assumptions

- #371 (commodities and manual prices) and #365 (versioned edits and register queries) are
  closed; this feature builds on them.
- Sign display follows the common accounting convention (as in hledger's `balancesheet` and
  `incomestatement`): income, liabilities and equity are shown with their normal balance as
  positive, and net income and net worth are computed from the signed values. The underlying
  signed numbers are unchanged.
- Account types are the five roots (assets, liabilities, equity, income, expenses), and validated
  names match their type; reports still classify by recorded type so legacy or synced data with
  a mismatched name is classified correctly.
- Postings carry no per-posting cost or price annotation in the working store, so conversion uses
  only the price list.
- Dates are civil dates with no time-zone shift; periods are inclusive of both ends.
- The value-in currency choice is not persisted across launches in this feature (see D2); keeping
  it would need a vault setting, which is a schema change.
- Unresolved sync conflicts don't exist until M2; this feature doesn't mark provisional totals
  (R-16 follows with sync).

## Traceability *(mandatory)*

- **Release requirements**: R-10 (reports), N-09 (responsiveness); also constrained by R-02
  (lock clears sensitive UI), R-06 (register drill-down), R-11 (display precision, prices),
  N-03 (side channels), N-04 (offline), N-05 (shared core), N-08 (exact amounts),
  N-10 (accessibility), N-11 (FFI safety). Journey J7; stage M1.
- **Issue**: #372 (depends on #371 and #365, both closed)
- **Related ADRs**: [ADR-012](../../docs/adr/012-iphone-mac-first-product-direction.md) D-10 (no
  live market prices) and D-08 (provisional view, M2);
  [ADR-005](../../docs/adr/005-platform-boundaries.md) (core owns accounting);
  [ADR-004](../../docs/adr/004-data-model.md) (data model)

## Current behavior and evidence *(mandatory)*

| Surface | Current behavior | Source |
| --- | --- | --- |
| FFI `balance()` | Returns entries keyed by account **id**: postings are converted with `account: p.account_id`. Filters by an account substring and an optional date range. | [lib.rs `balance`](../../crates/ldgr-ffi/src/lib.rs) (L2319–2355), `to_accounting_posting` (L3042–3055) |
| FFI `balance()` | An inexact total makes the whole call fail with `InvalidInput`; `snapshot()` catches it as `LedgerSnapshot.balanceError` so other data still loads. | lib.rs L2330–2336; [LdgrClient.swift](../../bindings/swift/Sources/LdgrSwift/LdgrClient.swift) L212–216; [VaultDataStore.swift](../../apps/ios/ldgr/Sources/Services/VaultDataStore.swift) L50 |
| Core `accounting::reports` | An omitted posting amount counts as zero (`parse_posting_amount`); no inference. | [reports.rs](../../crates/ldgr-core/src/accounting/reports.rs) L207–212 |
| Core `accounting::reports` | Balance sheet and income statement classify accounts by the first name segment (`assets`/`asset`, `income`/`revenue`, …), not by account type. | reports.rs L241–300 |
| Core `accounting::reports` | `compute_balance_sheet`, `compute_income_statement` and `compute_net_worth` sum with plain `Decimal +=` (only `try_compute_balance` is exact); net worth splits liquid/investments by name text (`invest`, `brokerage`, `retirement`). | reports.rs L32–60, L254–259, L419–456 |
| Core `accounting::reports` | No price conversion and no net worth series exist. | reports.rs (no conversion function; verified by search) |
| Core `accounting::reports` users | The dormant CLI uses these functions (`balance`, `balancesheet`, `incomestatement`, PDF). | [ldgr-cli commands](../../crates/ldgr-cli/src/commands/balancesheet.rs) L9, incomestatement.rs L9 |
| Register | Infers omitted amounts, flags uninferable or unreadable amounts and inexact totals per commodity (`balance_incomplete`) and never fails to load — the behavior reports should follow. | [register.rs](../../crates/ldgr-core/src/storage/register.rs) L15–27, `Totals` L411 |
| Prices | Price rows hold commodity, currency, price (exact text), date; versioned and soft-deleted; no uniqueness per commodity, currency and date. | [prices.rs](../../crates/ldgr-core/src/storage/prices.rs) L1–26; [schema.rs](../../crates/ldgr-core/src/storage/schema.rs) L171–181 |
| App tabs | Tabs (iPhone) and sidebar (Mac): Dashboard, Transactions, Accounts, Investments, Budget. | [MainTabView.swift](../../apps/ios/ldgr/Sources/Views/MainTabView.swift) L17–23 |
| Dashboard / Investments / Budget | Look balances up by account **name** (`accountTypesByName`), but `balance()` returns ids, so totals are empty or wrong. `netWorthByCommodity` reads an unparseable amount as 0 and negates liability balances (unverified by a test whether that double-counts). Budget calls `client.balance` per month. | VaultDataStore.swift L72–97; [DashboardView.swift](../../apps/ios/ldgr/Sources/Views/Dashboard/DashboardView.swift) L57, L135; [BudgetView.swift](../../apps/ios/ldgr/Sources/Views/Budget/BudgetView.swift) L15, L146; [InvestmentsView.swift](../../apps/ios/ldgr/Sources/Views/Investments/InvestmentsView.swift) L13 |
| Performance | The only N-09 measurement is an ignored release test for register pages on 50,000 transactions; none for reports. | lib.rs L4893–4897 (`register_performance_baseline`) |

## Data, security, and recovery *(mandatory)*

- **Persisted data and migrations**: Unchanged — reports read accounts, transactions, postings,
  commodities and prices and write nothing; no schema, vault, backup or sync format changes. If
  D2 chooses to remember the value-in currency, that needs a synced vault setting and becomes a
  schema change to plan separately.
- **Encryption, keys, and secrets**: Unchanged — reports are computed in memory from the
  unlocked SQLCipher store; nothing is cached on disk. With the vault locked, reports are
  unavailable.
- **Interruption and recovery**: Reports are read-only; termination or lock mid-computation
  discards the result and leaves the ledger untouched. On lock, report contents are cleared from
  the screen and the app-switcher cover applies (R-02).
- **Privacy**: No report contents in logs, crash diagnostics, widgets, Spotlight, Handoff, state
  restoration or the clipboard by default (N-03); no network requests (N-04). Sharing or
  exporting a report is out of scope.

## Out of scope

- Live or fetched market prices (ADR-012 D-10); prices are only those entered or imported.
- Investment lots, cost basis and capital gains.
- Budgets and goals (out of the alpha); see D7 for the existing Budget tab.
- PDF, CSV or any other export or sharing of reports; printing.
- Cash flow, trial balance and other report kinds beyond the three in J7.
- Charts beyond the net worth series (for example spending by category pie charts).
- Provisional values for unresolved sync conflicts (R-16, M2).
- Closing the books (writing closing entries to equity).
- Changes to the dormant CLI's report output, except as required to keep it building (D4).

## Decisions

### D1: Which price is used for a conversion

- **Options**:
  - A: the latest price on or before the valuation date — the report date for the balance
    sheet, the period end for the income statement, each point's date for net worth (hledger's
    `-V` behavior).
  - B: the price on or before each transaction's date (historical value per posting).
  - C: the latest price regardless of date.
  - Sub-choices: direct prices only (commodity → target), or also the inverse of a reverse price,
    or chains through a third commodity; same-day ties broken by most recently modified, then id.
- **Recommendation**: A, direct prices only, ties by most recently modified then id. A gives one
  consistent "value as of" date per report and matches hledger, so fixtures can be cross-checked.
  Inverting a price (1 ÷ p) usually isn't exact, and chains hide where a value came from; both
  can follow later.
- **Status**: Decided 2026-12-14 — option A (maintainer)

### D2: The value-in (target) currency

- **Options**:
  - A: native per-commodity amounts always; an optional "Value in" picker listing commodities
    that appear as a price currency, held in memory for the session (cleared on lock).
  - B: as A, but remembered across launches as a synced vault setting (schema change).
  - C: a single converted view only, in a fixed currency.
- **Recommendation**: A. It keeps native amounts as the source of truth (R-10), adds no persisted
  data, and leaves B as a small follow-up if the owner wants the choice remembered. C hides
  unconverted amounts and needs a persisted setting anyway.
- **Status**: Decided 2026-12-14 — option A (maintainer)

### D3: How missing prices, incomplete and inexact totals are shown

- **Options**:
  - A: show the converted subtotal labelled "partial", plus a "Not converted" group listing the
    native amounts without a usable price; flag incomplete or inexact commodities on the affected
    lines and totals with a symbol plus text (not color alone) and a short explanation, as the
    register does; never fail the report.
  - B: when anything can't be converted, show no converted total at all, only native amounts.
  - C: show the converted total with a footnote only.
- **Recommendation**: A. It never presents a partial number as complete, keeps every amount
  visible, and matches the register's per-commodity flags. B discards useful information; C makes
  the omission easy to miss.
- **Status**: Decided 2026-12-14 — option A (maintainer)

### D4: Build new exact report functions in the core, or patch `accounting::reports`

- **Options**:
  - A: new report functions in `ldgr-core` that read stored rows, classify by account type,
    infer with `resolve_lenient`, sum exactly with per-commodity flags like
    `storage::register::Totals`, and convert per D1; expose them through new FFI calls returning
    account ids **and** names; keep `accounting::reports` for the dormant CLI; fix or retire the
    FFI `balance()` (its only shipped callers are the tabs in D7).
  - B: patch `accounting::reports` in place (exact sums, inference, type-based classification),
    which also changes the dormant CLI's output and its tests.
- **Recommendation**: A. The existing functions work on parsed journal text without account
  types or ids, and they also serve the CLI; patching them in place mixes two models and
  changes dormant behavior. The checks are then: the app shows exactly what the new engine
  returns, and the engine matches independently computed expected values on fixtures (hand
  computed, and cross-checked with hledger where the journal subset allows). The plan decides
  whether the new code shares helpers with the register.
- **Status**: Decided 2026-12-14 — option A (maintainer)

### D5: Period presets and the net worth interval

- **Options**:
  - A: income statement presets This month, Last month, Year to date, Last year, plus a custom
    inclusive range; net worth range presets Last 12 months, Year to date, All time, plus custom,
    with monthly points at month end by default and quarterly or yearly as options.
  - B: custom range only, monthly points only.
  - C: A plus weekly points and a user-defined fiscal year start.
- **Recommendation**: A. It covers the common questions with one tap, keeps the point count
  bounded (120 monthly points for 10 years), and leaves fiscal years to a later change.
- **Status**: Decided 2026-12-14 — option A (maintainer)

### D6: How the < 1 s target on 10 years of data is measured

- **Options**:
  - A: host only — an ignored release-mode test in the FFI, like `register_performance_baseline`,
    on a generated 50,000-transaction / 150,000-posting fixture with several commodities and
    prices, timing each FFI report call (balance sheet, one-year income statement, 10-year
    monthly net worth).
  - B: device only — a signed build on the owner's iPhone and Mac with the same generated data,
    timed from request to first complete render (signposts or a UI test measuring the time).
  - C: both — A in development as a regression baseline (recorded, not a CI gate), B as the
    acceptance evidence for N-09.
- **Recommendation**: C. N-09 says "on the owner's devices", so only B can prove it; A catches
  regressions cheaply on every machine. Until the device run happens, the plan's Verification row
  for SC-005 stays "Blocked: needs signed device run" (like #388).
- **Status**: Decided 2026-12-14 — option C (maintainer)

### D7: The Dashboard, Budget and Investments tabs

- **Options**:
  - A: replace the Dashboard with a Reports destination (balance sheet, income statement, net
    worth over time, with a net worth summary at the top), and hide Budget and Investments from
    the alpha app (budgets, lots and market prices are out of the alpha); their code stays
    dormant.
  - B: keep all five tabs, add a Reports tab, and rewire Dashboard, Budget and Investments onto
    the new engine.
  - C: keep the tabs as they are and add Reports.
- **Recommendation**: A. It removes every screen that currently shows wrong totals (FR-020),
  keeps the tab bar within the alpha's scope, and avoids rewiring features the alpha excludes.
  C leaves known-wrong numbers on screen. B spends effort on out-of-scope features.
- **Status**: Decided 2026-12-14 — option A (maintainer)

### D8: Unclosed income and expenses on the balance sheet

- **Options**:
  - A: show a computed equity line "Net income, not closed" (cumulative income and expenses up
    to the report date) so that, per commodity, assets, liabilities and equity are consistent
    (like hledger's `balancesheetequity`).
  - B: show only assets and liabilities, with net worth as their sum (like hledger's
    `balancesheet`), and no equity section.
  - C: show recorded equity accounts only, and accept that the sheet doesn't balance.
- **Recommendation**: A. It lets the owner see that the books balance (SC-004), keeps opening
  balance equity visible, and doesn't write closing entries.
- **Status**: Decided 2026-12-14 — option A (maintainer)

## Approval

| Date | Gate | Decision |
| --- | --- | --- |
| 2026-12-14 | Spec | Accepted by the maintainer, with D1 A, D2 A, D3 A, D4 A, D5 A, D6 C, D7 A, D8 A |
