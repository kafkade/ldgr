# Feature Specification: Amounts shown in the owner's number format

**Feature Branch**: `006-grouped-amounts`

**Created**: 2026-12-31

**Status**: Accepted

**Input**: User description: "#431: group thousands in displayed amounts, in the user's locale
(`1,950.00` in US English, `1.950,00` in German, `12,34,567.00` in Indian English), the same way on
every screen."

## User Scenarios & Testing *(mandatory)*

Today every screen shows money as bare digits: `31962.48`, `55182.63`, `1950.00`. Large figures
are harder to read than they need to be. The screens also disagree with each other. Reports,
Accounts, the register, the transactions list and export show `.` as the decimal separator in
every region. The transaction editor and the statement import preview use the region's decimal
separator, so an owner in Germany sees `1950,00` on one screen and `1950.00` on the next. The
design review of the transaction screens (#367) flagged the missing grouping and deferred it,
because grouping one screen alone would make the ledger read two ways.

### User Story 1 - Read large amounts at a glance, the same on every screen (Priority: P1)

The owner opens Reports, Accounts, an account's register or the transactions list and reads
every amount in their region's number format: digits grouped in thousands (or the region's group
sizes), the region's decimal separator, and the commodity's display precision. The same amount
reads the same way on every screen, on iPhone and on the Mac.

**Why this priority**: it's the whole point of #431. Reading `55,182.63` instead of `55182.63`
is the everyday benefit, and one format across screens is what makes the ledger trustworthy.

**Independent Test**: set the device region to US English, Germany, France and India in turn,
open each screen with the demo ledger, and compare the amounts shown with the expected text for
that region.

**Acceptance Scenarios**:

1. **Given** the region is United States, **When** the owner opens the balance sheet, **Then**
   Assets reads `55,182.63` and Liabilities `1,284.33`.
2. **Given** the region is Germany, **When** the owner opens the same balance sheet, **Then**
   Assets reads `55.182,63`.
3. **Given** the region is France, **Then** Assets reads `55 182,63`, grouped with the
   narrow no-break space France uses.
4. **Given** the region is India and an account holds 1234567.00, **Then** it reads
   `12,34,567.00`.
5. **Given** any region, **When** the owner opens Checking on the Accounts screen, in its
   register and in the transactions list, **Then** its amounts are written identically on all
   three.
6. **Given** a negative amount, **Then** it reads with the true minus before the first digit
   (`−1,284.33`), never a hyphen and never a separator before the digits.

---

### User Story 2 - Entry stays exact and familiar (Priority: P1)

When the owner edits a transaction, the amount field holds the stored amount with the region's
decimal separator and no grouping, as today, so it can be changed and saved back without
surprises. The read-only parts of the editor (its board, the balance strip and inferred amounts)
follow the new format.

**Why this priority**: grouping must never change what is stored. An editable field that
gained separators could be saved back differently or refused.

**Independent Test**: in each of the four regions, open an existing transaction, save it
without changes, and check its stored amounts are unchanged; type a grouped amount (`1.950,00`
in Germany) and check it saves as 1950.00.

**Acceptance Scenarios**:

1. **Given** a stored posting of 1950.00 USD and the region Germany, **When** the owner opens
   it for editing, **Then** the field holds `1950,00` and the editor's board shows `1.950,00`.
2. **Given** any region, **When** the owner saves a transaction without editing it, **Then**
   every stored amount is unchanged.
3. **Given** the editor computes an inferred amount, **Then** it shows in the new format, and
   its value is the exact stored value.

---

### User Story 3 - Find a transaction by the amount as it's shown (Priority: P2)

The register's search accepts an amount the way the owner reads it on screen: grouped or not,
with the region's decimal separator. Searching `1,950.00` (or `1.950,00` in Germany) finds the
same postings as `1950.00`.

**Why this priority**: once amounts are shown grouped, owners will search for what they see.
Today the search only understands `1950.00`, so a search for what the screen shows finds
nothing. Useful, but the ledger reads correctly without it.

**Independent Test**: in each of the four regions, search the Checking register for its rent
amount written as shown, and check the rent posting is found.

**Acceptance Scenarios**:

1. **Given** the region is United States, **When** the owner searches `1,950.00`, **Then** the
   rent postings are found, as they are for `1950.00` or `1950`.
2. **Given** the region is Germany, **When** the owner searches `1.950,00`, **Then** the same
   postings are found.
3. **Given** a search term that isn't an amount in the region's format, **Then** it's matched
   as text only, as today, never guessed as a number.

---

### User Story 4 - VoiceOver reads amounts as numbers (Priority: P2)

A VoiceOver user hears each amount as one number in their language ("one thousand nine hundred
fifty point zero zero US dollars", or its equivalent), never digit by digit or broken at a
separator.

**Why this priority**: N-10 is an alpha requirement; separators, especially space-like ones,
can change how a number is spoken.

**Independent Test**: with VoiceOver on, in US English, German and French, move through a
report, a register and the transactions list and listen to the amounts.

**Acceptance Scenarios**:

1. **Given** VoiceOver and the region France, **When** focus reaches `55 182,63 USD`, **Then**
   it's spoken as one number with its commodity.

### Edge Cases

- **Small numbers**: amounts below the first group (`950.00`) show no separator. Where the
  region doesn't group four-digit numbers (Spain writes `1234,00` but `12.345,00`), the region's
  rule is followed (D4).
- **No display precision**: an amount in a commodity without a definition shows exactly as
  stored, with every decimal it has; only the whole-number part is grouped, never the decimals.
- **Very large amounts**: the largest exact amounts (28 digits) are grouped too, and the text
  still shrinks to fit where it does today; nothing is cut off or rounded beyond the display
  precision.
- **Zero and amounts that round to zero**: shown as today (`0`, or `0.00` at two places in the
  region's format); never `−0`.
- **Regions without grouping**: a number format with no grouping separator shows ungrouped
  amounts with its decimal separator.
- **Regions with other digits** (for example Arabic-Indic): amounts keep Western digits, which
  is what entry accepts (R-05); separators follow the region.
- **Region changed while the app is open**: amounts follow the new format the next time a screen
  is drawn; nothing stored changes.
- **Placeholders and flags**: "—", "unavailable", "Not converted: FUND" and other flags read as
  today.
- **Prices**: a price (`1 EUR = 1.08 USD`, the Commodities list) follows the same format.

## Requirements *(mandatory)*

### Functional Requirements

- **FR-001**: Every read-only amount in the shipped app MUST be written in the owner's number
  format: the region's decimal separator, and the whole-number part grouped by the region's
  grouping separator and group sizes (primary and secondary, so `12,34,567` in India).
- **FR-002**: There MUST be exactly one rule that turns an exact amount into its shown text,
  used by every screen, so the same amount, commodity and region always give the same text.
- **FR-003**: Shown text MUST be exact: no rounding beyond the commodity's display precision
  (rounding half away from zero, as today), no floating point, and no change to any total or
  comparison (R-11, N-08).
- **FR-004**: Negative amounts MUST show the true minus (U+2212) before the first digit.
- **FR-005**: Editable amount fields MUST keep today's behaviour: the stored amount with the
  region's decimal separator and no grouping, which saves back unchanged. Entry MUST keep
  accepting grouped and ungrouped input strictly in the region's format (R-05).
- **FR-006**: Stored amounts, amounts crossing between the app's layers, journal and CSV
  export, and any future sync payloads MUST stay exact, ungrouped canonical text (R-13, N-08).
- **FR-007**: VoiceOver MUST speak each shown amount as one number with its commodity (N-10).
- **FR-008**: The register's search MUST find postings by an amount written as shown in the
  owner's region (grouped or not), and MUST treat a term that isn't a valid amount in that
  format as text only (D3).
- **FR-009**: The surfaces in scope are those the shipped app shows today: Reports (board
  figures, lines, totals, valuations, the net worth table and each point's spoken label),
  Accounts (tree and balances), the register (balance header, rows, running balances), the
  transactions list, the transaction editor's board, balance strip and inferred amounts, the
  Commodities screen (prices and the precision example), statement and journal import previews,
  and the export preview. Screens added later, starting with the Dashboard (#427), MUST use
  the same rule.

### Key Entities

- **Number format**: how the owner's region writes numbers: decimal separator, grouping
  separator (or none), primary and secondary group sizes, and the minimum number of digits
  before grouping starts. Read from the device; never stored.
- **Shown amount**: the text for an exact amount in a commodity: rounded to its display
  precision when it has one, written in the number format, with the true minus. Display only.

## Success Criteria *(mandatory)*

### Measurable Outcomes

- **SC-001**: In each of US English, German, French and Indian English, every surface listed in
  FR-009 shows the demo ledger's amounts of 1,000 or more grouped and with the region's decimal
  separator: zero ungrouped or wrongly separated amounts.
- **SC-002**: One amount (Checking's balance) reads identically on Reports, Accounts, the
  register and the transactions list, in all four regions.
- **SC-003**: A journal and a CSV export of the demo ledger are byte-identical before and after
  this feature.
- **SC-004**: Opening and saving every demo transaction without edits, in all four regions,
  changes zero stored amounts.
- **SC-005**: A register search for an amount written as shown finds it in all four regions.
- **SC-006**: In a VoiceOver pass in US English, German and French, every amount checked is
  spoken as one number.

## Assumptions

- The number format is the device's region setting, including the owner's own separator choices
  where the platform allows them (macOS); there is no setting inside ldgr (D2).
- The decimal separator follows the region on read-only screens too. Grouping can't be
  unambiguous otherwise (Germany groups with `.`), and it ends today's mix of `.` and `,`
  across screens (D1).
- Western digits are kept in every region, as entry accepts only them (R-05).
- UI tests run in US English unless a test sets another region; their expected amounts change
  to the grouped text.
- Entry fields that still accept only `.` (opening balances and price entry) are a separate
  entry issue, not part of this feature.

## Traceability *(mandatory)*

- **Release requirements**: R-11 (display rounding never changes stored amounts), R-05
  (locale-aware exact entry stays as is), R-06 (search by amount), R-10 (report amounts), N-08
  (exact amounts), N-05 (the rule lives in the shared core), N-10 (VoiceOver)
- **Issue**: #431
- **Related ADRs**: None

## Current behavior and evidence *(mandatory)*

| Surface | Current behavior | Source |
| --- | --- | --- |
| Display rule | Rounds to the display precision, half away from zero; always `.` as the decimal separator, never grouped | `crates/ldgr-core/src/accounting/quantity.rs` `display`; `LdgrAmount.display`; `DisplayPrecisions.number` in `apps/ios/ldgr/Sources/Services/LedgerModels.swift` |
| Reports, Accounts, register, transactions list, export preview | Use the display rule: `55182.63` in every region | `ReportComponents.swift` (`ReportFormat`), `AccountListView.swift`, `AccountRegisterView.swift`, `TransactionListView.swift`, `ExportFlow.swift` |
| Transaction editor (board, strip) and statement import preview | Region's decimal separator, no grouping: `1950,00` in Germany | `TransactionEditor.swift`, `StatementImportView.swift` (`LdgrAmount.localized`) |
| Amount entry | Strict, region-aware; grouping optional, in the region's group sizes; rejects anything ambiguous | `quantity::normalize_localized`; `LdgrAmount.normalize(_:locale:)`; `LdgrSwiftTests.testLocalizedAmountsAndPostingsCheck` |
| Number format | Read from the platform's number formatter: decimal and grouping separators, primary and secondary group sizes | `LdgrAmount.numberFormat` in `bindings/swift/Sources/LdgrSwift/LdgrClient.swift` |
| Register search | Matches canonical amount text only (`1950.00`, `1950`); `1,950.00` finds nothing | `Search` in `crates/ldgr-core/src/storage/register.rs` |
| Opening balances and price entry | Accept canonical text only ("Use digits and “.” only") | `OpeningBalancesView.swift`, `CommoditiesView.swift` |
| Net worth chart axis | Drawn by the system chart, already in the region's format | `NetWorthReportView.swift` |
| Dashboard | Not in the shipped app (excluded in `apps/ios/project.yml`); #427 builds it | `apps/ios/project.yml` |
| UI tests | Expect ungrouped amounts (`55182.63`, `4820.15 USD`) and run in the simulator's default region | `apps/ios/ldgrUITests/ReportsUITests.swift`, `AccountsUITests.swift` |

## Data, security, and recovery *(mandatory)*

- **Persisted data and migrations**: Unchanged: display only. Stored amounts, the working-store
  schema, export files and future sync payloads keep exact canonical text.
- **Encryption, keys, and secrets**: Unchanged: no keys or secrets involved.
- **Interruption and recovery**: Unchanged: formatting holds no state; a region change applies
  the next time a screen is drawn.
- **Privacy**: Unchanged: amounts are formatted in memory for display only; nothing new is
  logged, stored, copied or sent (N-03).

## Out of scope

- Region-aware entry in opening balances and price entry (they keep accepting `.` only).
- Currency symbols or placement (`$1,950.00`): amounts keep their commodity after the number.
- A setting inside ldgr to choose a number format.
- Grouping in exported files or the hledger journal (export stays one-way and canonical).
- The Dashboard (#427) and other screens not yet shipped, beyond FR-009's rule that they use the
  same format.

## Decisions

### D1: The decimal separator on read-only screens

- **Options**: A: read-only amounts use the region's decimal separator as well as its grouping
  (`55.182,63` in Germany). B: group only where the region's decimal separator is `.`, and leave
  other regions ungrouped with `.`.
- **Recommendation**: A. B leaves Germany, France and most of Europe without grouping, and keeps
  today's mix of `.` and `,` between screens.
- **Status**: Decided 2026-12-31: A (maintainer accepted the recommendation)

### D2: Where the number format comes from

- **Options**: A: the device's region, including the owner's own separator choices on macOS.
  B: a number format chosen inside ldgr.
- **Recommendation**: A. It's what every other app on the device does and what entry already
  uses; B adds a setting and can disagree with entry.
- **Status**: Decided 2026-12-31: A (maintainer accepted the recommendation)

### D3: Register search by amount as shown

- **Options**: A: in this feature (FR-008, User Story 3). B: a separate issue.
- **Recommendation**: A. Once amounts show grouped, searching for what the screen shows is the
  natural thing to try; it uses the same strict entry rule, so nothing is guessed.
- **Status**: Decided 2026-12-31: A (maintainer accepted the recommendation)

### D4: Four-digit amounts in regions that don't group them

- **Options**: A: follow the region (Spain writes `1234,50` but `1.234.567,50`; Poland
  `1234,50` but `1 234 567,50`). B: always group from four digits (`1.234,50`).
- **Recommendation**: A. It's how those regions write numbers and how the system chart axis
  already shows them.
- **Status**: Decided 2026-12-31: A (maintainer accepted the recommendation)

## Approval

| Date | Gate | Decision |
| --- | --- | --- |
| 2026-12-31 | Spec | Accepted by the maintainer with the recommendations (D1–D4: A). Planning authorized; implementation not yet authorized. |
