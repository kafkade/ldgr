# Research: Plaintext export — hledger journal and CSV

Phase 0 for [plan.md](plan.md). Each item records a decision, why, and what else was considered.
Facts about the current code cite files; the spec's decisions D1–D4 are taken as given.

## R1: Where the export is computed

- **Decision**: A new `ldgr_core::storage::ledger_export` module reads the store (one snapshot,
  selection, reconciliation, problems) and builds an in-memory export model. A new
  `ldgr_core::export::ledger` module renders that model as a journal or a CSV, with no database
  access. The ordered scan, amount resolution and exact totals already used by reports
  (`storage::reports::scan`, `storage::register::{resolve_postings, Totals}`) move to a shared
  crate-private helper (`storage::scan`) with no behavior change, so the export infers amounts and
  totals exactly as the register and reports do.
- **Rationale**: The existing writers (`export::hledger::to_hledger`, `export::csv::to_csv`) take
  the journal parser's `Transaction`, which has no ids, no structured tags, no inferred flag and
  no account ids; the dormant CLI's conversion feeding them writes account ids as names and drops
  amounts it can't parse (`crates/ldgr-cli/src/convert.rs`). Rendering from stored rows keeps one
  source of truth for inference and exactness (ADR-014 made the same call for reports).
- **Alternatives considered**: Fixing the existing writers and the CLI conversion — they'd need a
  new input type anyway, and the CLI is dormant. The existing writers stay for the CLI; reviving
  it should move it to the new renderer.

## R2: What the journal can hold, and what stops an export

- **Decision**: Every transaction the journal writes is checked by rendering its header and
  postings and parsing them back with ldgr's own parser (`accounting::parser`); any field that
  doesn't come back identical is a **problem**, and an export with problems delivers no file.
  The problem kinds are:
  - `description`: contains `;`, a line break or another control character, has leading or
    trailing whitespace, or is empty; or would be read as a status or code (an unmarked
    transaction whose description starts with `*` or `!`; a transaction without a code whose
    description starts with `(` and contains `)`).
  - `code`: contains `)` or a line break (bank ids from statement
    import are stored as the code).
  - `amount`: a stored amount that isn't exact decimal text, or a transaction that doesn't balance
    or whose omitted amount can't be inferred (`balancing::check_balanced` on stored values); for
    a selection, any posting of a selected account whose amount can't be resolved.
  - `account-name`: two exported accounts whose names are equal ignoring case (possible only for
    a soft-deleted account still referenced by a live posting), or an account whose stored type
    doesn't match its name's root, since import derives the type from the root
    (`journal_import.rs`, account root rule).
  - `total`: a reconciliation figure that can't be totalled exactly (`Totals` drops it).
  - `price` (added in implementation, plan Revisions): a stored price that isn't exact decimal
    text, or two prices for one (commodity, currency) pair on one day, which ldgr's import
    refuses.
- **Rationale**: The journal grammar has no escaping: `;` always starts a comment
  (`parser::split_at_comment`), `)` always ends a code (`parser::take_code`), and the posting
  account ends at the first two spaces. Stored descriptions and codes aren't validated against
  these (`ldgr-ffi` `new_transaction_input` checks date, status and balance only; bank import
  stores the bank's id as the code). Account names (`accounts::validate_account_name`: no `  `,
  tab, `;` or control characters), commodity symbols (`commodities::validate_symbol`) and notes
  and tags (`accounting::tags`) are already safe. A render-and-reparse check catches every case,
  including ones not listed, and is cheap. The spec forbids silent repair (FR-008), and the owner
  can fix a description or code in the app.
- **Alternatives considered**: Replacing `;` or line breaks with similar characters — silent
  repair (rejected by FR-008). Quoting — neither ldgr's parser nor hledger supports quoting a
  description.

## R3: Stored balance assertions

- **Decision**: Stored assertions are written as `= AMOUNT` on their postings. While writing, the
  exporter recomputes each account's own running balance per commodity in file order (date, then
  id, as hledger and ldgr's import check them: `journal_import.rs` assertion check). An assertion
  that no longer holds — an earlier transaction was edited after the import that checked it — is
  written as a posting comment instead (`; ldgr: balance assertion no longer holds (= 95 USD)`)
  and listed as a **notice** on the review screen; it doesn't stop the export. In a selected
  export, assertions on postings of accounts outside the selection are written the same way,
  since those accounts' totals in the file are partial. **Needs approval** (refines FR-005 and
  FR-008, see plan "Refinements"): the assertion text is kept in the file, but ldgr's import
  doesn't read posting comments, so a re-import doesn't restore these assertions.
- **Rationale**: Writing a failing assertion would make hledger reject the file (FR-005) and
  ldgr's import refuse it. Stopping the export would leave the owner stuck: the app has no way to
  edit or remove an assertion.
- **Alternatives considered**: Stop the export (dead end for the owner); drop the assertion
  (silent data loss).

## R4: The shape of a selected (partial) journal

- **Decision**:
  - Header comment (FR-021), then `commodity` declarations for the commodities used, `account`
    declarations for the accounts used, prices, then transactions in (date, id) order.
  - **Opening transaction**, first in the file, dated the first day of the range, description
    `Opening balances (ldgr export)`, unmarked: one posting per selected account and commodity
    with a non-zero starting balance, explicit amounts, and one posting per commodity to the
    counterpart for the negated sum. Omitted when every starting balance is zero.
  - **Counterpart**: `Equity:Opening Balances` (the R-04 default,
    `opening_balances::DEFAULT_OPENING_EQUITY`), unless that account is in the selected scope —
    its own starting balance then can't be shown in the same posting — in which case
    `Equity:Opening Balances (export)`, then with 2, 3… appended after a space if that name is
    also in use.
  - **Included transactions**: dated within the range, with at least one posting to a selected
    account, written whole.
  - **Closing check**, last in the file, dated the last day, description
    `Closing balances (ldgr export)`: one posting per selected account and commodity with amount
    `0 SYMBOL` and assertion `= CLOSING SYMBOL`. A zero-amount transaction balances.
  - **Prices**: those dated within the range, plus the latest earlier price of each (commodity,
    currency) pair, so values at the range start convert as in ldgr.
- **Rationale**: hledger's `=` is a single-commodity, subaccount-exclusive assertion; ldgr's
  import checks assertions per exact account and commodity, excluding subaccounts, in date
  order then file order (`journal_import.rs`), and accepts a zero amount with an assertion
  (`parser.rs`). Both read the opening transaction before the range's transactions because it is
  first on the first day. Each subaccount selected through "include subaccounts" gets its own
  opening and closing lines, so the exclusive assertion is the right one. This mirrors hledger's
  `close --open` and `--close` conventions.
- **Alternatives considered**: Assertions on each selected account's last posting in the range —
  an account with no posting in the range couldn't be checked. Inclusive assertions (`=*`) —
  ldgr's parser rejects them (`parser.rs`), and they'd double-count selected subaccounts.

## R5: Reconciliation figures

- **Decision**: For each selected account (own postings, not subaccounts) and commodity:
  `opening` = sum of resolved amounts dated before the first day; `increases` = sum of positive
  resolved amounts within the range; `decreases` = absolute sum of negative ones; `closing` =
  `opening + increases − decreases`, also checked against the sum through the last day. Amounts
  are in ledger signs (a credit card's balance is negative, as in the register), exact decimal
  text. An account with no balance and no activity is listed once with no commodity lines ("no
  balance"). With a range but no accounts, every account that has a balance or activity is
  listed; with accounts but no range, `opening` is zero.
- **Rationale**: These are the register's own numbers (R-06: running balance on the day before
  and on the last day), which is what SC-008 compares; ledger signs avoid a second sign
  convention in the file, where the journal's amounts are in ledger signs too.
- **Alternatives considered**: Display signs as in reports (liabilities positive) — the file's
  opening and closing amounts must be ledger-signed, and showing different signs on screen than
  in the file would confuse reconciliation.

## R6: CSV layout

- **Decision**: UTF-8 with a byte-order mark, CRLF line ends, RFC 4180 quoting (a field is
  quoted when it contains `,`, `"`, CR or LF, or begins or ends with a space). Columns, in order:
  `type, transaction_id, date, status, code, description, note, tags, account, amount,
  commodity, inferred`. `type` is `posting`, `opening` or `closing`; `status` is `cleared`,
  `pending` or `unmarked`; `tags` are `key:value` pairs joined by a comma and a space, as in the journal;
  `inferred` is `true` or empty; `amount` is exact decimal text. Opening and closing rows fill
  `type`, `date`, `account`, `amount` and `commodity` only. Formula guard (FR-022): in
  `description`, `note`, `tags`, `account` and `code`, a value starting with `=`, `+`, `-`, `@`,
  tab or CR gets a leading `'`. **Needs approval**: the `code` column (the bank's transaction id)
  isn't in FR-006's list; it is what the owner matches against a bank statement.
- **Rationale**: The byte-order mark makes Excel read accented payees correctly; Numbers and
  LibreOffice accept it. CRLF is RFC 4180's line end and Excel's default.
- **Alternatives considered**: No byte-order mark (Excel on the Mac then mis-decodes non-ASCII
  text); one row per transaction (loses split postings).

## R7: Journal formatting

- **Decision**:
  - Header comment: `; Exported from ldgr <core version> on <export date>`, the selection (or
    "whole ledger"), the not-preserved list (FR-007), and for a selection the note that accounts
    outside it show only the postings of included transactions. The export date comes from the
    app (core stays clock-free and deterministic).
  - `commodity 1.00 USD` with as many decimals as the stored display precision (`commodity 1. JPY`
    for 0: hledger needs the decimal point, and ldgr reads it as 0 places); `commodity SYMBOL` when no precision is defined; no directive for the empty
    commodity.
  - `account NAME`, sorted by name; an archived account gets the inline comment
    `; archived in ldgr` after two spaces (no colon, so it can't read as a tag).
  - `P DATE COMMODITY PRICE CURRENCY`, in (date, commodity, currency) order.
  - Transactions: `DATE [*|!] [(CODE)] DESCRIPTION[  ; COMMENT]`, where COMMENT is
    `accounting::tags::compose_comment(note, tags)`; postings indented four spaces, account,
    at least two spaces, `QUANTITY SYMBOL` (symbol after the amount, always), then a space and
    `= QUANTITY SYMBOL` for an assertion; an omitted amount stays omitted.
- **Rationale**: Postfix symbols are accepted by both parsers for every symbol the vault allows
  (`commodities::validate_symbol` forbids the characters that would need quoting); one form keeps
  the reparse check simple. The rest follows [journal-subset.md](../../docs/journal-subset.md).
- **Alternatives considered**: Prefix `$` style — ldgr's parser reads it, but only for its fixed
  `PREFIX_SYMBOLS`; a single postfix form is simpler and lossless.

## R8: How the file leaves the app (D1: save only)

- **Decision**:
  - **iPhone**: write the bytes to a staging file in `Library/Caches/ExportStaging/` with
    `FileProtectionType.complete` and `isExcludedFromBackup = true`, then present
    `UIDocumentPickerViewController(forExporting: [url], asCopy: true)`. When it finishes (saved,
    cancelled or failed) the staging file is deleted.
  - **Mac**: present `NSSavePanel` and write the bytes straight to the chosen URL (not atomically),
    so no copy is made in the app's container; on a failed write, remove the partial file.
  - `ExportStaging.purge()` empties the staging folder at launch (beside `ImportStaging.purge()`,
    before the client is created), on lock (`AppState.lock`) and when an export ends.
- **Rationale**: The iPhone document picker needs a file URL, so one staging file is
  unavoidable; owning it lets the app set protection and backup exclusion and prove cleanup.
  `Library/Caches` isn't shown in Files and isn't backed up, and the file is never in
  `Documents`, so Files doesn't index or thumbnail it. The Mac sandbox already grants write
  access to a file the user picks (`com.apple.security.files.user-selected.read-write` in both
  Mac entitlement files).
- **Alternatives considered**: SwiftUI `fileExporter` with a `FileDocument` — the system writes
  the document to temporary locations the app doesn't control, so FR-009/FR-010 couldn't be
  verified; `fileMover` — picks a folder, not a file name, on the Mac.

## R9: Cancel, progress and lock

- **Decision**: A new nonblocking FFI call `cancel_export()` bumps an atomic export epoch
  (no SQL interrupt: the client actor is serial, so a late cancel could interrupt the next,
  unrelated call); the export checks it alongside the session
  (`Session::check`) every 4,096 rows, as the report scan does. `LdgrClient.cancelExport()` is
  `nonisolated` so it doesn't queue behind the export. Progress is indeterminate (a spinner and
  "Preparing…"). The Swift model ignores any result from a cancelled request or an ended session.
  Lock cancels through the existing path; `AppState.lock` also purges the staging folder, and the
  export sheet closes because the unlocked views are replaced.
- **Rationale**: FR-015 requires cancel to work throughout; without a cancel call the serial
  client actor would stay busy until the export finishes. There is no callback interface in the
  UDL for progress, and the work is expected to take about a second on the N-09 ledger.
- **Alternatives considered**: Discarding the result only (the actor stays busy); a progress
  callback interface (new UniFFI callback machinery for little gain).

## R10: One call, consistent snapshot

- **Decision**: One FFI call, `export_ledger(request)`, reads one snapshot (as reports do,
  `reports::read_snapshot`) and returns the file bytes, the reconciliation, counts, notices and
  problems together. The app keeps the bytes in memory while the owner reviews the summary and
  writes them only when they choose Save.
- **Rationale**: FR-012 (one consistent state) and FR-018 (summary before the destination) mean
  the summary and the file must come from the same read; two calls could straddle a write from
  another window.
- **Alternatives considered**: A preview call then an export call (could disagree); streaming the
  file (not needed at N-09 sizes: about 8 MB of journal, 20 MB of CSV).

## R11: Where Export lives

- **Decision**: iPhone and Mac: a **Data** section in Settings with **Export…** (identifier
  `settings.export`). Mac: also **File › Export…** (⇧⌘E; free, see `MacCommands.swift`), enabled
  only while the vault is unlocked. The export flow is one sheet with three steps: warning,
  options (format, range, accounts), and review (reconciliation, notices or problems, Save…).
  Rendered mockups are in [mockups/](mockups/) for review with this plan.
- **Rationale**: Export is an occasional, deliberate action; Settings is where it is expected and
  keeps it away from everyday screens, and the Mac menu gives it a keyboard path (N-10).
- **Alternatives considered**: An "Export…" item in the Transactions toolbar's Import menu
  (frequent screen; easy to trigger by accident beside Import).

## R12: Test strategy

- **Decision**:
  - Rust fixtures in `tests/export/`: notes and tags, codes, inferred amounts, assertions
    (holding and stale), several commodities and prices, archived and soft-deleted accounts, and
    one fixture per problem kind. Round trip: export, import into a new vault with
    `journal_import`, compare accounts, commodities, prices, transactions and registers
    (SC-001, SC-009). Selection fixtures compare reconciliation with `storage::register`
    (SC-008). A property test feeds random descriptions and codes and checks that each either
    round-trips or is reported as a problem.
  - hledger cross-check: an `#[ignore]` test that runs `hledger -f FILE check assertions` and
    `hledger -f FILE balance` on every fixture export when `hledger` is installed (1.52 here),
    as spec 001 did, and compares balances (SC-002, SC-009).
  - FFI: export, cancel and lock tests in `crates/ldgr-ffi`; an `#[ignore]` N-09 baseline
    (SC-006, host).
  - App: app-hosted tests for `ExportStaging` (protection class and backup exclusion read back,
    purge); XCUITests on iPhone and Mac with a Debug-only hook `LDGR_EXPORT_DIR` that replaces
    the picker or panel with a write to a test folder, and a Debug-only element showing the
    staging folder's file count to check cleanup after cancel, lock and a relaunch (SC-004,
    SC-005). Logs are checked on a device with `log stream` (SC-007).
- **Rationale**: The import tests bypass the system picker the same way (`LDGR_IMPORT_FIXTURE`
  in `UITestHooks.swift`); system file UI can't be driven reliably from XCUITest.

## R13: Documentation

- **Decision**: Add an export bullet to "Local storage boundaries" in
  [metadata-and-privacy.md](../../docs/security/metadata-and-privacy.md) and a sentence to the
  README's privacy paragraph (FR-023); rewrite "Exporting to hledger" in
  [journal-subset.md](../../docs/journal-subset.md) with the file's contents, the partial-export
  shape and the not-preserved list (FR-007); document the UI test hooks in `apps/ios/README.md`;
  add an `Unreleased` changelog entry.

## R14: Privacy manifest and required-reason APIs

- **Decision**: No new required-reason API: the export doesn't read file timestamps, disk space
  or system boot time; staging cleanup deletes the folder's contents without inspecting dates.
  The privacy manifest work stays with N-13 (#385).
