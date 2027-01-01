# Feature Specification: Departure Board Dashboard

**Feature Branch**: `008-departure-board-dashboard`

**Created**: 2027-01-01

**Status**: Accepted

**Input**: User description: "#427: the Dashboard on iPhone and Mac follows the chosen 'Departure
Board' direction, using only data in the alpha's scope: a hero card with net worth, its change and
the Checking balance through the current month; a navy 'Next due' board (empty in the alpha);
recent transactions; account tiles."

## User Scenarios & Testing *(mandatory)*

Since spec 001 (D7), the app opens on Reports after unlock. Reports answers questions the owner
asks on purpose (a balance sheet at a date, an income statement for a period). There is no screen
that answers the everyday question "where do I stand right now?" at a glance. The old Dashboard
was retired in spec 001 because its totals were wrong. The design round for #427 chose a
replacement, the "Departure Board" (sketch: [r4-forecast.html](../../.impeccable/mocks/decision/r4-forecast.html);
brief: [the Dashboard surface brief](../../.impeccable/surfaces/urces-views-dashboard-dashboardview-swift-5df28bbe.md)).
This spec brings it back, built only on data the alpha has. It draws recorded history only and
never an estimate.

### User Story 1 - See where I stand when I unlock (Priority: P1)

The owner unlocks the vault and lands on the Dashboard. A white hero card shows their net worth
today and how much it changed since the month began. Beside or under it, the Checking balance is
drawn through the current month as a solid navy line, from the first of the month to today, with
today marked by an ember point. The rest of the month is left empty, with no forecast.

**Why this priority**: it's the reason the Dashboard exists and the first thing seen after every
unlock. The other stories add context around it.

**Independent Test**: open the demo ledger with today set to 2026-12-05 and read the hero card's
figures and the line's points. Compare them with the balance sheet and the Checking register for
the same dates.

**Acceptance Scenarios**:

1. **Given** the demo ledger and today is 2026-12-05, **When** the owner unlocks, **Then** the
   Dashboard is shown first (the Dashboard tab on iPhone, the Dashboard sidebar item on the Mac),
   and net worth reads `53,898.30` USD in the US region.
2. **Given** the same, **Then** the change reads `+1,375.58` "this month". That is net worth
   today minus net worth at the end of 2026-11-30 (`52,522.72`).
3. **Given** the same, **Then** the card is titled with the account's leaf name and the month
   ("Checking through December"). The line starts at `3,358.15`, the balance the month opened
   with, steps to `4,820.15` on December 1 and stays there to December 5. December 5 is marked
   as today, and nothing is drawn after it.
4. **Given** net worth equals the balance sheet's net worth for today, **When** the owner opens
   Reports › Balance sheet for the same date, **Then** both show the same figure.
5. **Given** the owner adds, edits or deletes a transaction anywhere in the app, **When** they
   return to the Dashboard, **Then** its figures reflect the change.
6. **Given** the Mac and the iPhone, in light and dark appearance, **Then** the layout matches
   the sketch's structure (D1): on the Mac, the hero across the top, Next due beside Recent, and
   tiles below; on iPhone, the ldgr mark and the date ("December · day 5") in the header, then the
   hero, Next due, Recent and tiles in one column.

---

### User Story 2 - See recent activity and account balances (Priority: P2)

Under the hero, the owner sees their most recent transactions and a tile for each of their own
accounts with its balance. They can open a transaction or an account from there.

**Why this priority**: it turns the Dashboard into a starting point for the day's work. Without
it, the owner still has to go to Transactions or Accounts to see anything specific.

**Independent Test**: open the demo ledger and compare the Recent rows and tiles with the
Transactions list and the Accounts screen.

**Acceptance Scenarios**:

1. **Given** the demo ledger, **Then** Recent lists the most recent transactions, newest first
   by date, then by creation order. Each row follows the Transactions list's grammar: payee,
   date, the "To ← From" route and the amount signed by direction ("Trader Joe's", "Dec 5 ·
   Groceries ← Visa", `−86.42`; "Payroll Acme Co", `+3,412.00`).
2. **Given** a Recent row, **When** the owner taps (clicks) it, **Then** that transaction opens
   as it does from the Transactions list.
3. **Given** the "All transactions" link beside Recent, **When** the owner follows it, **Then**
   the Transactions destination opens.
4. **Given** the demo ledger, **Then** the tiles show Checking `4,820.15`, Savings `18,400.00`,
   Brokerage `31,962.48` and Visa `−1,284.33`, each with its leaf name. Negative balances use the
   true minus and stay in ink.
5. **Given** a tile, **When** the owner opens it, **Then** that account's register opens.

---

### User Story 3 - Honest empty states (Priority: P2)

When there is nothing to show, each part of the Dashboard says why and what to do, rather than
showing zeros or a blank card.

**Why this priority**: a new vault and the alpha's missing scheduled transactions make these
states common, not rare. Showing `0.00` or an empty chart would mislead.

**Independent Test**: open a new empty vault, then a ledger without a Checking account, and read
each section.

**Acceptance Scenarios**:

1. **Given** a new vault with no accounts, **When** the owner unlocks, **Then** the Dashboard
   explains that it fills in once there are accounts and transactions, and offers to add an
   account and to import a statement or journal. It shows no net worth figure, chart, board
   rows or tiles.
2. **Given** accounts but no active asset account whose last segment is "Checking", **Then** the
   hero shows net worth and its change, and where the line would be it says no Checking account
   was found. It explains that an asset account named `…:Checking` is followed here (D2).
3. **Given** any ledger in the alpha, **Then** the navy "Next due" board is shown with its
   heading and an empty state saying that scheduled payments come in a later version. It has no
   rows and no "Schedule" link.
4. **Given** a Checking account with no postings yet this month, **Then** the line is flat at the
   balance the month opened with, from the 1st to today.

---

### User Story 4 - Accessible without the picture (Priority: P3)

A VoiceOver user, or someone at a large Dynamic Type size, gets the same facts as a sighted user
at the default size.

**Why this priority**: it's required by N-10 for every shipped screen. It is listed separately
because the chart needs a non-visual equivalent of its own.

**Independent Test**: run VoiceOver over the Dashboard and run the iPhone accessibility audit.
Check the largest accessibility text size on both platforms.

**Acceptance Scenarios**:

1. **Given** VoiceOver, **When** focus reaches the chart, **Then** it reads a summary: the
   account, the period, the balance the month opened with, today's balance, and the lowest
   balance so far with its date. Each day's balance can also be reached one by one.
2. **Given** VoiceOver, **Then** the net worth, the change, each Recent row and each tile read as
   one element each, with the amount, its commodity and its direction in words.
3. **Given** the largest accessibility text size, **Then** nothing is clipped or overlaps, and
   amounts stay on one line or wrap whole.
4. **Given** any state, **Then** no meaning is carried by colour alone. Today's point is labelled,
   and direction comes from the sign and words, never red or green.

---

### Edge Cases

- **Several commodities in net worth** (D3): the hero shows one line per commodity, with no
  conversion, each with its own change this month. A commodity that appears or disappears this
  month counts from or to zero.
- **Checking holds several commodities**: the line follows the account's declared commodity;
  without one, the commodity with the most postings on the account this month, then the
  commodity of the balance the month opened with, then the first by symbol. A note says which
  commodity is drawn.
- **Several accounts end in "Checking"**: the first by full name, in the account tree's order,
  is followed.
- **Checking is archived**: archived accounts are not followed (D2). The next matching active
  account is followed, or the "no Checking" state is shown.
- **Unreadable or inexact amounts**: when the report engine marks net worth or a balance as
  incomplete or inexact, the Dashboard shows the same flag as Reports next to the figure. It
  never shows a guessed number. A day whose balance is incomplete is left out of the line and
  the gap is explained.
- **Transactions dated in the future** (after today): they're left out of today's net worth, the
  change and the line, and they're listed in Recent by date like any other. Recent is ordered by
  date, so they come first.
- **The first of the month**: the change compares with the end of the previous month. On the
  1st, the line has one day.
- **A very large ledger** (N-09, 50,000 transactions): the Dashboard appears within the reports
  budget.
- **Lock while loading**: locking discards any load in flight, and nothing from it is shown on
  the next unlock.

## Requirements *(mandatory)*

### Functional Requirements

#### Navigation

- **FR-001**: The Dashboard MUST be the first destination and the one shown after unlock, on
  iPhone (tab bar) and on the Mac (sidebar), followed by Transactions, Accounts and Reports (D1).
  Reports keeps all its current behaviour.
- **FR-017**: On the Mac, the Dashboard's toolbar MUST offer New Transaction (as ⌘N does) and
  Search, which opens Transactions with its search field focused (D5).

#### Hero card

- **FR-002**: The hero MUST show net worth as of today from the core's report engine (the
  balance sheet's net worth), per commodity with no conversion (D3). The figures are exact and
  shown through the app's shared amount display (display precision, the owner's number format,
  spec 006).
- **FR-003**: The hero MUST show the change this month per commodity: net worth today minus net
  worth at the end of the last day of the previous month, signed with `+` or the true minus and
  labelled "this month".
- **FR-004**: The hero MUST draw the followed account's balance (D2) for the current month: the
  balance the month opened with, then the end-of-day balance for each day from the 1st to today.
  It is a solid navy line, today is marked with a labelled ember point, and the x-axis spans the
  whole month. It MUST NOT draw or label anything after today, and never an estimate.
- **FR-005**: The hero MUST label the lowest end-of-day balance so far this month with its date
  (D4).
- **FR-006**: "Today" MUST be the device's civil date. The test hook that pins today for Reports
  MUST pin it here too.

#### Next due

- **FR-007**: The Dashboard MUST show the navy "Next due" board with its heading and an empty
  state. In the alpha it has no rows, because scheduled transactions are out of scope (OD-4).
  It is the screen's only navy board (the One Board Rule).

#### Recent and tiles

- **FR-008**: Recent MUST list the five most recent transactions, ordered by `(date, id)`
  newest first, using the Transactions list's row grammar and signing. Opening a row MUST open
  that transaction as the Transactions list does. An "All transactions" link MUST open
  Transactions.
- **FR-009**: The Dashboard MUST show a tile for each active asset and liability account that has
  a balance, in the account tree's order. Each tile shows the leaf name and the balance per
  commodity, and opens the account's register.

#### Empty states

- **FR-010**: With no accounts, the Dashboard MUST show one empty state that points to adding an
  account and to importing, and nothing else.
- **FR-011**: With no followed account, the hero MUST keep net worth and its change and replace
  the line with an explanation of how an account is followed (D2).

#### Quality

- **FR-012**: Amounts MUST follow DESIGN.md: tabular figures, the true minus, ink (paper on the
  board) whatever the sign, and no red or green. Ember is used only for the today point and the
  board's next-departure dot.
- **FR-013**: Every control MUST have a VoiceOver label, and the chart MUST have a text
  equivalent (a summary plus each day's value). Text MUST scale with Dynamic Type, and nothing
  may carry meaning by colour alone (N-10). New elements MUST get `dashboard.*` accessibility
  identifiers.
- **FR-014**: The Dashboard MUST reload after any change to the ledger, and MUST show nothing
  from before a lock after the next unlock.
- **FR-015**: The Dashboard MUST finish loading within the reports budget on the N-09 ledger
  (N-09: under 1 s on the owner's devices).
- **FR-016**: UI tests MUST cover the Dashboard over the demo fixture, on iPhone and the Mac:
  net worth, change, the line's opening and today values, Recent, tiles, the empty Next due
  board, and the new-vault and no-Checking states.

### Key Entities

- **Followed account**: the account whose month is drawn in the hero. It is chosen by name (D2)
  and never stored.
- **Month line**: the followed account's opening balance for the month, plus one end-of-day
  balance per day up to today, in one commodity, with the lowest point so far.
- **Net worth change**: per commodity, net worth today minus net worth at the end of the
  previous month.

## Success Criteria *(mandatory)*

### Measurable Outcomes

- **SC-001**: On the demo ledger with today pinned to 2026-12-05, every figure on the Dashboard
  equals the balance sheet, the Checking register and the Accounts screen for the same date, on
  iPhone and the Mac. This is checked by UI tests.
- **SC-002**: After unlock, the owner sees net worth without any tap, on both platforms.
- **SC-003**: With 50,000 transactions, the Dashboard is complete in under 1 second on the
  owner's Mac and in the iPhone Simulator. The iPhone measurement waits for #358.
- **SC-004**: The maintainer compares screenshots of the Dashboard (light, dark, large text, Mac
  and iPhone) with the chosen sketch and records a verdict.
- **SC-005**: The iPhone accessibility audit finds no issues on the Dashboard, apart from the
  known tab-bar-edge contrast false positives.

## Assumptions

- The demo fixture's figures above assume the US region. Other regions read the same values in
  their own format (spec 006).
- "Today" is a civil date, like transaction dates. No time of day is shown.
- Net worth and balances come from one new read-only core function, exported to the app, which
  computes them as the report engine does (plan P1, Revisions 1). No stored data or preference
  is needed.
- The Dashboard's Mac toolbar keeps the existing Settings and Lock buttons and adds New
  Transaction and Search (D5).
- The old dormant `DashboardView` is replaced, not revived. Budget and Investments stay dormant.

## Traceability *(mandatory)*

- **Release requirements**: R-10 (net worth from the report engine), R-06 (registers opened from
  tiles), R-11 (display precision), N-08 (exact amounts), N-09 (responsiveness), N-10
  (accessibility), N-03 (no side channels). The Dashboard is not a journey of its own. It
  summarises J4 and J7 on one screen.
- **Issue**: #427
- **Related ADRs**: [ADR-012](../../docs/adr/012-iphone-mac-first-product-direction.md)
  (iPhone + Mac alpha, OD-4 features). This reverses [spec 001's D7](../001-reports/spec.md)
  only in adding a Dashboard: Reports stays.

## Current behavior and evidence *(mandatory)*

| Surface | Current behavior | Source |
| --- | --- | --- |
| After unlock | Reports is the default tab and sidebar item; destinations are Reports, Transactions, Accounts. | [MainTabView.swift](../../apps/ios/ldgr/Sources/Views/MainTabView.swift), [MacRootView.swift](../../apps/ios/ldgr/Sources/Views/Mac/MacRootView.swift) |
| Dashboard | A pre-design `DashboardView` (system list, red/green amounts, stat cards) is excluded from the app's sources since spec 001 D7. | [DashboardView.swift](../../apps/ios/ldgr/Sources/Views/Dashboard/DashboardView.swift), [project.yml](../../apps/ios/project.yml) `excludes`, [DORMANT.md](../../apps/ios/DORMANT.md) |
| Net worth | Available from the report engine as the balance sheet's net worth, per commodity, optionally converted; Reports uses no conversion by default. | `balance_sheet` in [ldgr.udl](../../crates/ldgr-ffi/src/ldgr.udl), [ReportsModel.swift](../../apps/ios/ldgr/Sources/Services/ReportsModel.swift) |
| Account balances over time | The register returns each posting with historical running balances per commodity, whatever the date filter. | [register.rs](../../crates/ldgr-core/src/storage/register.rs) module docs |
| Recurring transactions | Not in the alpha; no scheduled data exists. | [release-alpha.md](../../docs/release-alpha.md) OD-4 |
| Design | DESIGN.md lists the Dashboard and its "Next due" board as not built yet. | [DESIGN.md](../../DESIGN.md), [.impeccable/design-full.md](../../.impeccable/design-full.md) |
| Demo fixture | `LDGR_FIXTURE=demo`: Checking, Savings, Brokerage, Visa, opening balances on 2026-11-01, three December transactions. | [UITestHooks.swift](../../apps/ios/ldgr/Sources/Services/UITestHooks.swift) `demoJournal` |

## Data, security, and recovery *(mandatory)*

- **Persisted data and migrations**: Unchanged. The Dashboard only reads. The followed account is
  found by name each time, not stored (D2).
- **Encryption, keys, and secrets**: Unchanged. All figures come from the open, encrypted store
  through the existing client.
- **Interruption and recovery**: a lock discards the Dashboard's figures and any load in flight.
  Nothing is cached outside the store, so the next unlock reloads.
- **Privacy**: no figures go to widgets, Spotlight, Handoff, state restoration, logs or the
  clipboard (N-03). The privacy cover hides the Dashboard like every other screen.

## Out of scope

- Scheduled and recurring transactions, the "Schedule" link, rows on the Next due board, the
  dashed forecast, bill markers and the forecast's low point (after the alpha, OD-4).
- Converting net worth to one currency on the Dashboard (D3). Reports does that.
- Choosing the followed account in Settings (D2).
- Budget, Investments and their destinations in the sketch's sidebar and tab bar.
- Widgets, iPad-specific layouts.

## Decisions

### D1: Navigation

- **Options**: A: the Dashboard first and the default after unlock, then Transactions, Accounts,
  Reports; B: keep Reports as the default and add the Dashboard as another destination.
- **Recommendation**: A, as in the sketch.
- **Status**: Decided 2027-01-01 by the maintainer: A.

### D2: Which account the line follows

- **Options**: A: the first active asset account whose last segment is "Checking"
  (case-insensitive), else the "no Checking" state; B: the owner picks the account in Settings.
- **Recommendation**: A. It needs no stored preference, and the empty state explains the rule.
- **Status**: Decided 2027-01-01 by the maintainer: A.

### D3: Net worth in several commodities

- **Options**: A: no conversion, one line per commodity, each with its change; B: convert to a
  target commodity like Reports.
- **Recommendation**: A. It never shows a valuation as a fact, and Reports does the conversion.
- **Status**: Decided 2027-01-01 by the maintainer: A.

### D4: Label the lowest recorded balance

- **Options**: A: label the lowest end-of-day balance so far this month with its date, as the
  sketch labels the forecast's low point; B: no low-point label until forecasts exist.
- **Recommendation**: A. It's recorded fact, it keeps the sketch's shape, and it answers the
  everyday question "how low did Checking get?".
- **Status**: Decided 2027-01-01 by the maintainer: A.

### D5: The Mac toolbar's search and add

- **Options**: A: add New Transaction (as ⌘N does) and leave search out, because Transactions has
  its own search; B: both, with search switching to Transactions and focusing its field; C:
  neither.
- **Recommendation**: A. Search on the Dashboard would only redirect, and two search fields for
  one list are confusing.
- **Status**: Decided 2027-01-01 by the maintainer: B.

### Process

- Spec Kit feature rather than an issue-level change: decided 2027-01-01 by the maintainer.

## Approval

| Date | Gate | Decision |
| --- | --- | --- |
| 2027-01-01 | Spec | Accepted by the maintainer, with D4 = A and D5 = B. |
