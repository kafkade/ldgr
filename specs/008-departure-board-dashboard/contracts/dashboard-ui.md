# Contract: the Dashboard screen

This contract covers layout, behaviour and accessibility identifiers, which the UI tests rely
on. The design is [DESIGN.md](../../../DESIGN.md) and the chosen sketch is
[r4-forecast.html](../../../.impeccable/mocks/decision/r4-forecast.html), limited to the
alpha's data.

## Placement (FR-001, FR-017)

| | iPhone | Mac |
| --- | --- | --- |
| Destination | First tab "Dashboard" (SF Symbol `chart.bar`), the default | First sidebar item `sidebar.dashboard`, the default |
| Order | Dashboard, Transactions, Accounts, Reports | Same |
| Toolbar | Lock and Settings, as on other tabs | Search (`dashboard.search`), New Transaction (`dashboard.new`), then the window's Settings and Lock |

## Layout

**Ground.** `LedgerGround`, with white cards (the card radius and no shadows).

**iPhone** (one column, scrolls):

1. A header: the ldgr glyph and wordmark, and "December · day 5" (`dashboard.date`).
2. The hero card (`dashboard.hero`):
   - "Net worth" with one line per commodity (`dashboard.netWorth`).
   - The change, trailing: "+1,375.58 USD" over "this month" (`dashboard.change`).
   - The chart (`dashboard.chart`), titled "Checking through December" (`dashboard.chartTitle`).
3. The "Next due" heading and the navy board (`dashboard.nextDue`, `NextDueBoard`).
4. The "Recent" heading with "All transactions" (`dashboard.allTransactions`), and rows
   `dashboard.recent.<payee>`.
5. An "Accounts" heading, and tiles `dashboard.tile.<leaf>` in a two-column grid, or one
   column at accessibility sizes.

**Mac:**

- The hero card spans the width, with the chart beside net worth.
- Below it, two columns: Next due, and Recent ("All transactions").
- Tiles in a row below that, four across, wrapping.
- At the 1024×674 test window nothing is clipped, and the columns stack when narrower.

## Figures

- **Amounts.** Every amount is shown through `DisplayPrecisions`: the owner's format, display
  precision, tabular figures and the true minus, in ink.
- **Signs.** The change is signed `+` or `−`; a zero change is unsigned ("0.00 USD this
  month"). Tiles are in ledger signs.
- **Flags.** A report flag shows beside its figure, worded as on Reports.
- **Several commodities** (D3). One net worth line and one change line per commodity, in symbol
  order.

## Chart (FR-004, FR-005, R7)

- **Shape.** A solid navy step line from the 1st to today, starting at the balance the month
  opened with, at the start of the 1st. The x-axis spans the month, with the
  first day and the last labelled. There are y grid lines.
- **Points.** An Ember point on today, labelled "Today". The lowest day is labelled
  "Lowest 4,820.15 · Dec 1" (D4).
- **Nothing after today.** No forecast, no dashes, no bill markers.
- **Gaps.** Days without a balance leave a gap, with a note under the chart (`dashboard.chartNote`):
  "Some amounts can't be read, so part of the line is missing."
- **Other commodities.** The note names them when the account holds others: "Only USD is drawn;
  Checking also holds EUR."
- **Accessibility.** The label reads "Checking, December 1 to 5. Opened the month at 3,358.15
  USD; today 4,820.15 USD; lowest 4,820.15 USD on December 1." The custom chart descriptor
  lists each day with its exact amount.

## Next due (FR-007)

- **Board.** The navy board (`LedgerBoard`, paper type) with a column header row "Due · Payee ·
  From · Amount" on the Mac, and "Due · Payee · Amount" on iPhone.
- **Empty state.** One muted line in the board's secondary colour:
  "Scheduled payments come in a later version." (`dashboard.nextDue.empty`)
- **Nothing else.** No rows, no "Schedule" link, no ember dot. It's the only board on the
  screen.

## Actions

| Action | iPhone | Mac |
| --- | --- | --- |
| Recent row | Opens the transaction form for editing (as on Transactions) | Selects Transactions and opens the row in the inspector |
| "All transactions" | Selects the Transactions tab | Selects the Transactions section |
| Tile | Pushes that account's register | Pushes that account's register in the detail column |
| Search (Mac) | — | Selects Transactions and focuses its search field |
| New Transaction (Mac) | — | The existing New Transaction sheet (as ⌘N) |
| Pull to refresh (iPhone) | Reloads | — |

## Empty states (FR-010, FR-011)

**No accounts** (`dashboard.empty`). "Your dashboard fills in once you have accounts and
transactions." It offers two actions:

- "Add Account" (`dashboard.empty.addAccount`) opens the Accounts destination and its add form.
- "Import…" (`dashboard.empty.import`) opens the import menu's choices.

Nothing else shows.

**No followed account.** The chart's place shows (`dashboard.noChecking`): "No Checking
account. Name an asset account "…:Checking" to follow its balance here."

**Loading.** A `ProgressView` in the hero on the first load only. Later reloads keep the last
figures until the new ones arrive.

**Error.** An `EmberMessage` with the error (`dashboard.error`), keeping the last figures.

## Accessibility (FR-013)

- **Elements.**
  - Net worth, the change, each Recent row and each tile read as one element each.
  - The change reads as "up 1,375.58 US dollars this month" or "down …", in words as well as
    the sign.
  - The date header reads as a full date.
- **Dynamic Type.** The hero stacks its figures vertically at accessibility sizes. Tiles go
  to one column. Amounts never truncate; they wrap whole.
- **Colour.** Ember marks only "Today", and the point is labelled. Direction is never shown by
  colour.
