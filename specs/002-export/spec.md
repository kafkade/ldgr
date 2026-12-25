# Feature Specification: Plaintext export — hledger journal and CSV

**Feature Branch**: None (Spec Kit's Git extension isn't installed; the maintainer manages branches)

**Created**: 2026-12-21

**Status**: Accepted

**Input**: User description: "Export for issue #374 (R-13, N-03; J12; depends on #365, #363):
hledger journal and CSV export on iPhone and Mac through the share sheet or save panel, only after
a warning that names the risk. App-owned staging files are protected, excluded from backups, and
deleted after share, cancel, lock, or at next launch. Never automatic."

## User Scenarios & Testing *(mandatory)*

### User Story 1 - Export the ledger as an hledger journal (Priority: P1)

The owner wants a copy of their books outside ldgr: to run hledger reports on the Mac, to keep a
readable archive, or to leave ldgr. They choose **Export…**, read a warning that the file will
not be encrypted, confirm, pick **hledger journal**, and choose where to save it. The file holds
the whole ledger — accounts, commodities, prices and every transaction with its note and tags —
and hledger reads it with the same balances ldgr shows.

**Why this priority**: J12 and R-13 exist for this case, and an export that hledger reads
correctly is the user's guarantee that their data isn't locked in (PRODUCT.md, ADR-012 D-03). It
is also the riskiest slice: the journal must be exact and complete, and the plaintext file must
not linger in the app's container.

**Independent Test**: Export a fixture ledger as a journal, then (a) import it into a new empty
vault and compare accounts, commodities, prices, registers and the balance sheet with the
original, and (b) run `hledger balance` on it and compare with ldgr's balance sheet.

**Acceptance Scenarios**:

1. **Given** an unlocked vault, **When** the owner chooses Export…, **Then** a warning appears
   before anything is written, saying the file will be readable by anyone or any app that gets
   it, and that ldgr can't protect or delete it once it leaves the app.
2. **Given** the warning, **When** the owner cancels, **Then** nothing is written anywhere.
3. **Given** the warning is confirmed and the journal format chosen, **When** the owner picks a
   location and saves, **Then** the file at that location contains every account, commodity,
   price and transaction in the vault, it goes to no other place or app, and no copy remains
   inside the app.
4. **Given** an exported journal, **When** it is imported into a new empty ldgr vault, **Then**
   accounts (names and types), commodities (display precision), prices and transactions (date,
   status, description, note, tags, postings and exact amounts) match the original.
5. **Given** an exported journal, **When** hledger reads it, **Then** it reports no errors and
   its balances match ldgr's balance sheet for the same date, per commodity.
6. **Given** the save location chooser is open, **When** the owner cancels it, **Then** no export
   file remains anywhere the app wrote one.

---

### User Story 2 - Export transactions as CSV (Priority: P2)

The owner wants their transactions in a spreadsheet, or to hand them to someone who doesn't use
hledger. They export **CSV** through the same warning and save flow and open the file in
Numbers, Excel or LibreOffice: one row per posting, with the transaction's date, status,
description, note and tags, the account and the exact amount and commodity.

**Why this priority**: CSV is the most widely readable format, but it isn't a complete copy of
the ledger (no declarations or prices), so the journal comes first.

**Independent Test**: Export a fixture ledger as CSV, parse it with a standard CSV reader, and
compare every row with the fixture's postings; open it in a spreadsheet and check that no cell is
evaluated as a formula.

**Acceptance Scenarios**:

1. **Given** the warning is confirmed and CSV chosen, **When** the owner saves, **Then** the file
   has a header row and one row per posting, and the rows of one transaction can be grouped by
   its transaction id.
2. **Given** a posting whose amount was left blank and inferred, **When** it is exported to CSV,
   **Then** its row shows the inferred amount and marks it as inferred.
3. **Given** a description that starts with `=`, `+`, `-` or `@`, **When** the CSV is opened in a
   spreadsheet, **Then** the cell shows the text and nothing is evaluated (D4).
4. **Given** amounts like `-0.10` or `1234567.891`, **When** exported, **Then** they appear
   exactly as stored: no rounding to display precision, no grouping separators, no currency
   signs, `.` as the decimal separator.

---

### User Story 3 - Leftover plaintext is cleaned up (Priority: P1)

Whatever happens during an export — the owner cancels, the app locks, the save fails, or
the app is force-quit — no plaintext export file stays in the app's container, and while one
exists it's protected and excluded from backups.

**Why this priority**: N-03 and R-13 make this a release requirement, and it's the part a user
can't check for themselves.

**Independent Test**: Start an export and interrupt it at each step (warning, format choice,
location chooser, writing) by cancelling, locking and force-quitting; after each, and after the
next launch, check that the app's container has no export file.

**Acceptance Scenarios**:

1. **Given** an export in progress, **When** the vault locks (manually, by the auto-lock timer or
   by leaving the app), **Then** the export is cancelled, its staging file is deleted, and no
   file is delivered.
2. **Given** the app is force-quit with a staging file on disk, **When** the app next launches,
   **Then** the staging file is deleted before the unlock screen appears.
3. **Given** a staging file exists, **Then** it is readable only while the device is unlocked,
   it is excluded from iCloud Backup and Time Machine, and the system doesn't generate a Quick
   Look preview or thumbnail of it.

---

### User Story 4 - Export a period for selected accounts, with starting balances and reconciliation (Priority: P2)

The owner's accountant asks for the checking account and the credit card for last year. The
owner chooses a date range and the accounts (each with or without its subaccounts). Before
choosing where to save, they see for each selected account and commodity the starting balance,
the increases and decreases during the range, and the closing balance: the figures they'd
reconcile against the bank's statements. The file carries the same figures: it starts from those
balances and checks that it ends at them.

**Why this priority**: It lets the owner hand over part of the books (D3) without exposing the
rest. The starting balances make a partial journal correct in hledger, and the closing checks
prove the file matches the ledger.

**Independent Test**: On a fixture, export a range for chosen accounts; compare the on-screen
figures with the register's running balances on the day before the range and on its last day;
run hledger on the journal (every balance assertion passes, and the selected accounts' balances
equal the closing figures); import it into a new vault and compare the selected accounts'
registers over the range.

**Acceptance Scenarios**:

1. **Given** a date range and selected accounts, **When** the owner reviews the export, **Then**
   for each selected account and commodity they see the starting balance (end of the day before
   the range), the total of increases and of decreases within the range, and the closing balance
   (end of the range's last day), and starting balance + increases − decreases = closing balance
   exactly.
2. **Given** the selection, **When** it is exported as a journal, **Then** the journal holds one
   opening transaction dated the range's first day that sets each selected account's starting
   balance per commodity against `Equity:Opening Balances`, then every transaction in the range
   with a posting in a selected account (with all of its postings, so it balances), then a
   closing check dated the range's last day that asserts each selected account's closing
   balance per commodity and changes no balance.
3. **Given** that journal, **When** hledger reads it, **Then** every balance assertion passes and
   its balances for the selected accounts equal the closing balances shown.
4. **Given** the selection, **When** it is exported as CSV, **Then** the file holds an opening row
   per selected account and commodity, the posting rows of the included transactions, and a
   closing row per selected account and commodity, told apart by a row-type column.
5. **Given** an account selected with its subaccounts, **Then** each subaccount is a selected
   account with its own starting and closing figures.
6. **Given** a selected account with no postings in the range, **Then** it still appears, with
   equal starting and closing balances.

---

### Edge Cases

- **Locked vault**: Export… is unavailable while the vault is locked (on the Mac, the menu item
  is disabled).
- **Empty ledger**: export still works and produces a valid file (a journal with only the
  declarations the vault has; a CSV with only the header row).
- **Large ledger**: the N-09 ledger (50,000 transactions, 150,000 postings) exports without
  freezing the interface; the owner sees progress and can cancel.
- **Changes during export**: the file reflects one consistent state of the ledger, from when the
  owner confirmed the format; a write made meanwhile on another window isn't half included.
- **Values the journal grammar can't hold as is**: descriptions or notes containing `;` or line
  breaks, account names with two consecutive spaces, commodity symbols with digits, spaces or
  signs. Each is either written in a form that hledger and ldgr's import read back identically,
  or the export stops and says which transactions can't be written. A file that would re-import
  differently is never produced.
- **Unreadable legacy rows**: a stored amount that isn't valid exact decimal text, or a
  transaction that doesn't balance, is never silently dropped or "fixed": the export stops and
  names the affected transactions by date and description, on screen only.
- **Archived accounts**: exported with their history. The archived flag itself has no journal
  form (see the "not preserved" list in FR-007).
- **Write failure** (disk full, location removed, permission denied): an error is shown, nothing
  partial is left in the app, and whether a partial file is left at the destination is up to
  the system's save mechanism (documented).
- **Repeated exports**: each export writes a new file; ldgr keeps no record of past exports and
  their paths.
- **Invalid range**: a start date after the end date can't be exported, and the screen says why.
- **Range before the first transaction**: starting balances are zero; zero balances get no
  opening posting, and with none at all there's no opening transaction.
- **Counterpart accounts outside the selection**: they appear in the journal and CSV only through
  the postings of included transactions, so their totals there aren't their ledger balances; the
  journal's header comment says so.
- **`Equity:Opening Balances` is itself selected, or already holds postings**: the opening
  transaction still balances and the account's closing check still passes; the plan defines the
  exact postings and a fixture covers both cases.
- **Multiple commodities in one account**: starting, closing and reconciliation figures are per
  commodity, never converted.
- **A range alone, or accounts alone**: a range alone covers every account (each gets starting
  balances); accounts alone cover all dates (starting balances are zero).

## Requirements *(mandatory)*

### Functional Requirements

- **FR-001**: Users MUST be able to start an export from a visible command on iPhone and Mac
  while the vault is unlocked (on the Mac also from the File menu). Nothing is ever exported
  without this action: no scheduled, background or automatic export.
- **FR-002**: Every export MUST show the plaintext warning before any file is written. The
  warning names the risk in plain words (the file isn't encrypted; anyone or any app with the
  file can read every amount, account and payee; ldgr can't delete or protect it afterwards) and
  needs an explicit confirmation. There is no "don't show again".
- **FR-003**: The owner MUST be able to choose the format, hledger journal or CSV, and MUST then
  choose the destination with the system's save interface: Save to Files on iPhone, the save
  panel on the Mac. There is no share sheet (D1). The suggested file name
  carries the vault name and the date, and the right extension (`.journal`, `.csv`).
- **FR-004**: With no selection (FR-017), the hledger journal MUST contain the whole ledger (D2):
  commodity declarations with their display precision, account declarations for every account (archived included),
  price directives, and every transaction that isn't deleted, oldest first in the vault's stable
  order (date, then id), with status, description, note and tags, postings in their stored
  order, exact amounts as stored, inferred amounts left blank as stored, and balance assertions.
- **FR-005**: The journal MUST stay within the [journal subset](../../docs/journal-subset.md) and
  re-import into an empty ldgr vault with no errors, reproducing accounts, commodities, prices and
  transactions as listed in FR-004, except balance assertions written as comments (FR-008). It
  MUST also be read by hledger without errors, with balances equal to ldgr's balance sheet per
  commodity.
- **FR-006**: The CSV MUST have a header row and one row per posting, with: row type (`posting`,
  or `opening` / `closing` for a selection, FR-020), transaction id (to group rows), date,
  status, code (the bank's transaction id), description, note, tags, account (full name), amount, commodity and whether the amount
  was inferred, with the inferred amount filled in (D4). Fields are quoted per RFC 4180. Amounts
  are exact decimal text with `.` as the separator, never rounded, grouped or signed with a
  currency symbol.
- **FR-007**: The export MUST document what isn't preserved, in the journal's header comment and
  in the user documentation: the archived flag, commodity display names, payee rules, CSV import
  profiles, sync state, internal ids (journal only), version history, and balance assertions
  written as comments (FR-008).
- **FR-008**: The export MUST never drop, round or repair data silently. Any value it can't write
  exactly is reported before the file is delivered, and the file isn't delivered. One exception
  is written, not dropped: a stored balance assertion that no longer holds, and in a selection an
  assertion on an account outside it, is written as a comment in the journal and reported as a
  notice before saving (hledger and ldgr's import would otherwise reject the file); a re-import
  doesn't restore it.
- **FR-009**: Any export file the app writes inside its own container MUST live only in an
  app-owned staging folder that is protected so it can be read only while the device is
  unlocked, excluded from iCloud Backup and Time Machine, and outside any folder the Files app
  shows, so it isn't offered to Quick Look or thumbnail generation. A file written to the
  destination the owner chose is outside this rule.
- **FR-010**: The staging file MUST be deleted when the save completes, fails or is
  cancelled, when the vault locks, and at the next launch (for a forced quit), and the app MUST
  delete every leftover staging file at launch before showing the unlock screen.
- **FR-011**: A lock during an export MUST cancel it: the warning, format chooser and destination
  chooser close, the staging file is deleted, and nothing is delivered afterwards.
- **FR-012**: The export MUST read one consistent snapshot of the ledger, taken after the owner
  confirms the format.
- **FR-013**: Export contents MUST NOT appear in logs, crash diagnostics, the clipboard, Spotlight,
  Handoff, state restoration or any App Group (N-03). Errors shown on screen may name the owner's
  own transactions; logged errors carry no amounts, names or text from the ledger.
- **FR-014**: The export MUST make no network request (N-04).
- **FR-015**: Exporting the N-09 ledger MUST keep the interface responsive, show progress, and be
  cancellable; cancelling leaves no file behind.
- **FR-016**: Formatting, exactness and completeness of both formats MUST be computed in Rust
  (N-05); Swift handles the warning, the save interface and the staging folder.
- **FR-017**: The owner MUST be able to limit an export to a date range (first and last day,
  inclusive civil dates) and to a set of accounts, each with or without its subaccounts (D3).
  Either can be left open: a range alone covers every account, accounts alone cover all dates.
  With neither, the export is the whole ledger (FR-004).
- **FR-018**: For a selection, the export MUST compute exactly, per selected account and
  commodity: the starting balance (every posting before the first day), the totals of increases
  and decreases within the range, and the closing balance (every posting through the last day),
  with the register's balance rules (inferred amounts count). It MUST show them before the
  destination is chosen. A figure that can't be computed exactly stops the export (FR-008).
- **FR-019**: A selected journal MUST contain the declarations of the accounts and commodities its
  postings use, the prices dated within the range and the latest earlier price of each
  commodity pair, one opening transaction dated the first day (FR-018's starting balances
  against `Equity:Opening Balances`, omitted when every starting balance is zero), the
  transactions dated within the range that have a posting in a selected account (with all their
  postings), and a closing check dated the last day that asserts each selected account's closing
  balance per commodity without changing any balance. hledger and ldgr's import MUST read it with
  every assertion passing.
- **FR-020**: A selected CSV MUST add an `opening` row and a `closing` row per selected account and
  commodity, around the `posting` rows of the included transactions.
- **FR-021**: A selected export MUST state its selection (range, accounts, subaccounts included or
  not) in the journal's header comment, and the journal's header MUST say that accounts outside
  the selection show only the postings of included transactions.
- **FR-022**: In the CSV's text columns (code, description, note, tags, account), a value that starts
  with `=`, `+`, `-`, `@`, tab or carriage return MUST be written with a leading apostrophe so a
  spreadsheet shows it as text (D4). Amounts and dates are never altered.
- **FR-023**: The privacy inventory ([metadata-and-privacy.md](../../docs/security/metadata-and-privacy.md),
  "Local storage boundaries") and the README's privacy statement MUST describe export as one of
  ldgr's privacy measures (D1): the file goes only to a location the owner picks with the
  system's save interface, never through the share sheet or to another app from ldgr; it is
  written only after the warning; staging copies are protected, excluded from backups and
  deleted; and once saved it is outside ldgr's protection.

### Key Entities

- **Export request**: the chosen format, the optional selection (date range, accounts,
  subaccounts) and the moment of confirmation; bound to the vault session it started in, so a
  lock invalidates it.
- **Reconciliation summary**: per selected account and commodity, the starting balance, the
  totals of increases and decreases, and the closing balance; shown before saving and carried
  in the file.
- **Export file**: the plaintext journal or CSV; exists inside the app only as a staging file,
  and outside it only where the owner saved or sent it.
- **Staging folder**: the app-owned location for export files, protected, excluded from backups,
  and emptied at every launch, lock and export end.

## Success Criteria *(mandatory)*

### Measurable Outcomes

- **SC-001**: On the round-trip fixtures (including notes, tags, inferred amounts, balance
  assertions, several commodities, prices and archived accounts), an exported journal imported
  into a new vault matches the original in 100% of accounts, commodities, prices, transactions,
  postings and amounts, apart from the items FR-007 lists.
- **SC-002**: hledger (1.52 or the version recorded in the fixtures) reads every exported fixture
  journal without errors, and its balances equal ldgr's balance sheet for every account and
  commodity.
- **SC-003**: On every fixture, the CSV has exactly one row per posting, and every amount in it
  equals the stored amount character for character; opening it in a spreadsheet evaluates no
  cell as a formula.
- **SC-004**: In tests on iPhone and Mac covering cancel at each step, lock at each step, a failed
  write and a forced quit followed by relaunch, the app's container holds no export file
  afterwards in 100% of runs.
- **SC-005**: 100% of export paths show the plaintext warning first; no test or code path writes
  an export file without the owner's confirmation and choice of destination.
- **SC-006**: The N-09 ledger exports in under 10 seconds on the owner's iPhone and Mac in a
  release build, with the interface responding to cancel throughout.
- **SC-007**: A device log captured during exports contains no amounts, account names, payees,
  notes or tags.
- **SC-008**: On the selection fixtures (ranges that start before the first transaction, mid-way
  and on a day with postings; accounts with and without subaccounts; several commodities), every
  starting and closing figure equals the register's running balance on the day before the range
  and on its last day, and starting + increases − decreases = closing exactly, in 100% of cases.
- **SC-009**: hledger reads every selected fixture journal with all balance assertions passing,
  and importing it into a new vault gives every selected account the closing balances shown.
- **SC-010**: The privacy inventory and the README describe the export protections listed in
  FR-023 when the feature ships.

## Assumptions

- Selection is by date range and accounts only; free-text queries, payees, tags and statuses
  aren't selection criteria in the alpha.
- `Equity:Opening Balances` is the opening counterpart, as in hledger's `close --open` and ldgr's
  opening balances (R-04).
- The existing `ldgr-core` journal and CSV writers are a starting point only: they work on the
  journal parser's types, write no declarations or prices, and the dormant CLI's conversion
  feeding them loses data (see Current behavior). The plan decides whether to fix or replace them.
- The save interface (Files on iPhone, the save panel on the Mac) is available without a network
  or Apple ID; saving to iCloud Drive is the owner's choice and outside ldgr's protection.
- hledger 1.52 is the cross-check version, as in spec 001.
- The JSON and PDF exports of the dormant CLI stay out of the app.

## Traceability *(mandatory)*

- **Release requirements**: R-13 (plaintext export, J12); N-03 (no plaintext side channels:
  staging cleanup, backup exclusion, Quick Look, logs); N-04 (no network); N-05 (export in Rust);
  N-09 (responsiveness on the 10-year ledger); R-06 (starting and closing figures follow the
  register's balances).
- **Issue**: #374
- **Related ADRs**: [ADR-012](../../docs/adr/012-iphone-mac-first-product-direction.md) (D-03:
  plaintext only at explicit boundaries; OD-5: export behind a warning),
  [ADR-001](../../docs/adr/001-source-of-truth.md) (one-way export; the vault stays the
  authority), [ADR-002](../../docs/adr/002-hledger-integration.md) (journal subset).

## Current behavior and evidence *(mandatory)*

| Surface | Current behavior | Source |
| --- | --- | --- |
| iPhone and Mac app | No export of any kind. | No export command in `apps/ios/ldgr/Sources`; no export function in `crates/ldgr-ffi/src/ldgr.udl` (only `export_session_key` and the dormant `export_pending_batch`) |
| `ldgr-core` journal writer | `export::hledger::to_hledger` writes transactions only (no `account`, `commodity` or `P` lines), from the journal parser's `Transaction` type; it writes `code` and the comment, keeps elided amounts and assertions. A round-trip test covers one transaction, an elided posting with an assertion, and a note with tags. | `crates/ldgr-core/src/export/hledger.rs`, `crates/ldgr-core/src/storage/journal_import.rs` (`a_composed_comment_renders_and_reimports_to_the_same_note_and_tags`) |
| `ldgr-core` CSV writer | `export::csv::to_csv` writes `date,status,code,description,account,amount,commodity`, one row per posting; quotes fields with `,`, `"` or `\n` (not `\r`); no transaction id, note, tags or inferred marker; no protection against spreadsheet formulas. | `crates/ldgr-core/src/export/csv.rs` |
| Dormant CLI `ldgr export` | Converts stored rows with `convert::to_accounting_txns`, which puts the **account id** where the account name belongs, drops an amount it can't parse (`.ok()`) without saying so, and drops tags. Not shipped; listed to show the current writers can't be wired to the app as they are. | `crates/ldgr-cli/src/convert.rs`, `crates/ldgr-cli/src/commands/export.rs` |
| Import staging (pattern to follow) | Picked statement files are read into memory; copies the system makes in `Documents/Inbox` and `tmp/*-Inbox` are purged at launch, on lock and when an import ends. | `apps/ios/ldgr/Sources/Services/ImportStaging.swift` |
| Journal subset | Account, commodity and price directives, notes and tags in transaction comments are supported on import; export is documented as one-way for the CLI. | [docs/journal-subset.md](../../docs/journal-subset.md) |

## Data, security, and recovery *(mandatory)*

- **Persisted data and migrations**: Unchanged inside the vault — export reads and writes
  nothing to the working store; no schema, vault, backup or sync format changes. The exported
  file formats are interchange, not persisted ldgr formats, and carry no version promise beyond
  "readable by hledger and ldgr's import"; the journal header names the ldgr version.
- **Encryption, keys, and secrets**: The export is plaintext by design and leaves the vault's
  protection; that is what the warning says. While inside the app it exists only as a staging
  file with complete file protection (readable only while the device is unlocked), excluded from
  backups. No keys, recovery key or session material are ever part of an export.
- **Interruption and recovery**: Export is read-only for the ledger. Cancel, lock, failure or a
  forced quit at any step leaves the ledger untouched and the staging folder empty (at once, or
  at the next launch for a forced quit). The owner retries from the start.
- **Privacy**: The file contains every amount, account, payee, note and tag. Nothing from it
  goes to logs, crash diagnostics, the clipboard, Spotlight, Handoff, state restoration, App
  Groups or the network. ldgr hands the file only to the system's save interface, never to the
  share sheet or another app (D1). Once saved, copies made at the destination (for example
  iCloud Drive) are outside ldgr's control, as release-alpha.md states for exports. The privacy
  inventory and README document this (FR-023).

## Out of scope

- Exporting through the share sheet (AirDrop, Mail, Messages, other apps) — D1.
- Selection by query, payee, tag or status (D3 covers date range and accounts).
- JSON, PDF, Ledger or Beancount formats; report exports (a balance sheet as a file).
- Importing a CSV in the export's own layout (round trip is through the journal only).
- Encrypted exports — that's the backup (R-12, #373).
- Scheduled or automatic exports, export to a server or CloudKit.
- The macOS plain-text companion (ADR-012 D-04).

## Decisions

### D1: How the file leaves the app

- **Options**:
  - A: the system save interface on both platforms (Save to Files on iPhone, the save panel on
    the Mac). The owner picks a folder; the file goes nowhere else.
  - B: the share sheet on iPhone (AirDrop, Mail, Messages, other apps, Save to Files) and the
    save panel on the Mac — the issue's wording.
  - C: both on iPhone (save and share), the save panel on the Mac.
- **Recommendation**: A for the alpha. Saving to a folder is the least exposed path and covers the
  journeys (hledger on the Mac, an archive in Files); the share sheet hands plaintext to
  third-party extensions that may keep their own copies, and needs a staging file the whole time
  the sheet is open. Sharing can follow once the save path and cleanup tests are in place. R-13
  allows either ("share sheet or save panel").
- **Status**: Decided 2026-12-22 — option A (maintainer), and the documentation lists this as
  one of ldgr's privacy measures (FR-023)

### D2: How complete the journal is

- **Options**:
  - A: the whole ledger — commodity and account declarations, prices, every transaction with
    note and tags (FR-004).
  - B: transactions only, as the current writer does.
- **Recommendation**: A. With B, a re-import loses unused accounts, commodity precision and every
  price, so reports valued in another currency differ, and an hledger user gets fewer accounts
  than ldgr shows. A makes the round trip (SC-001) a real guarantee that the owner can leave ldgr.
- **Status**: Decided 2026-12-22 — option A (maintainer)

### D3: Whole ledger or a selection

- **Options**:
  - A: whole ledger only.
  - B: whole ledger, or a date range.
  - C: date range and accounts.
- **Recommendation**: A for the alpha. A date-limited journal needs opening balances to make sense
  in hledger (or its balance assertions fail), which is a design question of its own; the CSV
  can be filtered in the spreadsheet. B can follow as its own issue.
- **Status**: Decided 2026-12-22 — option C (maintainer), with starting balances and
  reconciliation for the selected accounts, in the files and on screen (User Story 4,
  FR-017…FR-021)

### D4: CSV layout and spreadsheet formula safety

- **Options**:
  - Layout A: one row per posting with transaction id, date, status, description, note, tags,
    account, amount, commodity, inferred (FR-006). Layout B: keep the CLI's seven columns.
  - Formulas A: in text columns only (description, note, tags, account), prefix a cell that
    starts with `=`, `+`, `-`, `@`, tab or carriage return with an apostrophe, as OWASP advises;
    amounts are never altered. Formulas B: write text as stored and document the risk.
- **Recommendation**: Layout A, Formulas A. The id is what lets a spreadsheet regroup postings
  into transactions, and note, tags and inferred are data the owner entered or relies on. A
  payee like `=HYPERLINK(...)` from a bank statement would otherwise run when the file is
  opened; the apostrophe is the established defence and changes only text that would have been
  evaluated. The CSV isn't re-imported, so the prefix doesn't affect a round trip.
- **Status**: Decided 2026-12-22 — layout A (one row per posting with the extra columns) and
  formulas A, the apostrophe guard (maintainer); a row-type column is added for D3's opening and
  closing rows

### Amendments

- **2026-12-22**: Wording aligned with the plan's refinements, which the maintainer accepted with
  the plan: FR-005, FR-007 and FR-008 (assertions written as comments, Refinement 1), FR-006 and
  FR-022 (the CSV `code` column, Refinement 3), and FR-009 (scope of the staging rule; the
  Mac writes straight to the chosen file, research R8). No decision changed.

## Approval

| Date | Gate | Decision |
| --- | --- | --- |
| 2026-12-22 | Specify | Accepted by the maintainer: D1 A (plus privacy documentation), D2 A, D3 C (plus starting balances and reconciliation for the selected accounts), D4 layout A with the formula guard |
