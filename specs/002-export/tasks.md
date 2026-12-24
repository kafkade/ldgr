---

description: "Tasks for 002-export: plaintext export, hledger journal and CSV"
---

# Tasks: Plaintext export — hledger journal and CSV

**Input**: Design documents from `specs/002-export/` ([plan.md](plan.md) accepted 2026-12-22,
[spec.md](spec.md), [research.md](research.md), [data-model.md](data-model.md),
[contracts/ffi-export.md](contracts/ffi-export.md),
[contracts/export-formats.md](contracts/export-formats.md),
[contracts/export-ui.md](contracts/export-ui.md), [quickstart.md](quickstart.md),
[mockups/](mockups/), [ADR-015](../../docs/adr/015-plaintext-export.md))

**Prerequisites**: Implementation needs the maintainer's separate authorization (plan Approval).

**Tests**: Included. The spec's success criteria need round-trip, hledger and cleanup evidence,
and the plan's Verification table names each test; write each test before its implementation and
see it fail.

**Organization**: Tasks are grouped by user story, in priority order: US1 (journal, P1), US3
(cleanup, P1), US2 (CSV, P2), US4 (selection and reconciliation, P2). US3 follows US1 because it
hardens the save path US1 builds.

## Format: `[ID] [P?] [Story] Description`

- **[P]**: Can run in parallel (different files, no dependencies on incomplete tasks)
- **[Story]**: The spec user story (US1…US4)
- Paths are from the repository root

## Path Conventions

- Core: `crates/ldgr-core/src/`; fixtures: `tests/export/`
- FFI: `crates/ldgr-ffi/src/ldgr.udl`, `crates/ldgr-ffi/src/lib.rs`
- Swift package: `bindings/swift/Sources/LdgrSwift/`, `bindings/swift/Sources/LdgrFFI/`,
  `bindings/swift/Tests/LdgrSwiftTests/`
- App: `apps/ios/ldgr/Sources/`, `apps/ios/ldgrTests/`, `apps/ios/ldgrUITests/`

---

## Phase 1: Setup (Shared Infrastructure)

**Purpose**: Fixtures, module skeletons and the test harness.

- [x] T001 Create `tests/export/README.md` and the fixture journals `tests/export/whole.journal` (notes and tags, bank codes, cleared and pending, an omitted amount, holding balance assertions, USD/EUR/FUND with prices, an archived account declared, an unused declared account) and `tests/export/selection.journal` (two years, a parent with subaccounts, a credit card, several commodities, postings on the range's first and last days); the README states that states the importer refuses (unbalanced, unreadable, `;` in a description, `)` in a code, case-colliding deleted accounts, a stale assertion) are seeded with SQL by the harness, and that hledger 1.52 is the cross-check version (research R12) (verified: tests/export/{README.md,whole.journal,selection.journal}; both import cleanly in every test)
- [x] T002 Add `pub mod ledger_export;` (gated like `reports`) to `crates/ldgr-core/src/storage/mod.rs` with an empty `crates/ldgr-core/src/storage/ledger_export.rs` whose module docs state the semantics of research R2–R5 and ADR-015, and `pub mod ledger;` to `crates/ldgr-core/src/export/mod.rs` with an empty `crates/ldgr-core/src/export/ledger.rs` documenting research R6–R7 and `contracts/export-formats.md` (verified: storage::ledger_export and export::ledger modules with docs; cargo build -p ldgr-core --all-features)
- [x] T003 [P] Add the test harness in `crates/ldgr-core/src/storage/ledger_export/tests.rs` (`#[cfg(test)]`): open an in-memory store, import a `tests/export/*.journal` with `storage::journal_import`, SQL seeding helpers for the refused states listed in T001, re-import an export's bytes into a fresh store, and comparison helpers for accounts (name, type), commodities (precision), prices, transactions (date, status, code, description, note, tags, postings with exact amounts, omitted amounts, assertions) and register rows, with readable diffs (verified: harness in storage/ledger_export/tests.rs (store, seed, reimport, describe, register_balance, csv_rows))

---

## Phase 2: Foundational (Blocking Prerequisites)

**Purpose**: The shared scan, the core types and request validation, the FFI and Swift surface,
and the export sheet's shell with its warning and entry points. No user story can start before
this phase is done.

- [x] T004 Move `read_snapshot`, `DateFilter`, `scan` and `check` from `crates/ldgr-core/src/storage/reports.rs` to a crate-private `crates/ldgr-core/src/storage/scan.rs` (`mod scan;` in `storage/mod.rs`) with no behavior change, and add a scan variant that also returns each transaction's status, code, description, comment, tags and each posting's stored amount text and assertion, in `(date, id, posting_order)` order, polling `cancelled` every 4,096 rows (research R1); `cargo test -p ldgr-core --all-features storage::reports` and `storage::register` pass unchanged (verified: storage/scan.rs holds read_snapshot, scan, scan_full, check, parse_civil; cargo test -p ldgr-core --all-features storage:: passed unchanged (216))
- [x] T005 Define the core types in `crates/ldgr-core/src/storage/ledger_export.rs`: `ExportRequest` (`data-model.md` ExportRequest.format, ExportRequest.begin_date, ExportRequest.end_date, ExportRequest.accounts, ExportRequest.export_date), `ExportAccount` (ExportAccount.account_id, ExportAccount.include_subaccounts), `ExportResult` (ExportResult.content, ExportResult.problems, ExportResult.notices, ExportResult.reconciliation, ExportResult.transactions, ExportResult.postings, ExportResult.first_date, ExportResult.last_date, ExportResult.counterpart), `ReconciliationLine` (all fields), `ExportProblem` (ExportProblem.kind and the optional fields) and `ExportNotice` (ExportNotice.kind, ExportNotice.count); `Debug` impls omit ledger data, with a test `debug_output_omits_ledger_data` (verified: types in storage/ledger_export.rs; debug_output_omits_ledger_data passed)
- [x] T006 Write `invalid_request_is_refused` in `crates/ldgr-core/src/storage/ledger_export/tests.rs`, then implement request validation in `crates/ldgr-core/src/storage/ledger_export.rs` for `data-model.md` ExportRequest.format, ExportRequest.begin_date, ExportRequest.end_date (real civil days, begin ≤ end), ExportRequest.accounts and ExportAccount.account_id (exists, not soft-deleted), returning `StorageError::InvalidInput` with no ledger text in the message (verified: invalid_request_is_refused passed)
- [x] T007 Write `export_reads_one_snapshot` in `crates/ldgr-core/src/storage/ledger_export/tests.rs` (a write between reads is never half-seen), then implement the snapshot read in `crates/ldgr-core/src/storage/ledger_export.rs`: one read transaction for accounts (soft-deleted included), commodities with display precision, non-deleted prices and the T004 scan, with a `cancelled` closure returning `StorageError::Conflict` (research R10) (verified: export_reads_one_snapshot, cancelled_export_returns_nothing passed)
- [x] T008 [P] Add `FfiExportAccount`, `FfiExportRequest`, `FfiReconciliationLine`, `FfiExportProblem`, `FfiExportNotice`, `FfiExport`, `export_ledger` and `cancel_export` to `crates/ldgr-ffi/src/ldgr.udl` exactly as in `contracts/ffi-export.md` (verified: ldgr.udl export dictionaries, export_ledger, cancel_export; cargo build -p ldgr-ffi)
- [x] T009 Implement in `crates/ldgr-ffi/src/lib.rs`: an `AtomicU64` export epoch on the vault; `cancel_export` (bump the epoch, interrupt running SQL like `request_lock`, inside `catch_ldgr_panic`); `export_ledger` inside `with_store` with `cancelled = || s.check().is_err() || epoch changed`, a final `s.check()` before returning, mapping of every `data-model.md` ExportResult field; tests `export_refuses_invalid_input`, `export_cancelled_on_lock`, `cancel_export_stops_a_running_export` (using the existing test hook pattern) and `export_errors_carry_no_ledger_text` (verified: `cargo test -p ldgr-ffi export_` — `export_refuses_invalid_input`, `export_cancelled_on_lock`, `cancel_export_stops_a_running_export`, `export_after_a_lock_request_returns_nothing`, `export_errors_carry_no_ledger_text` passed; deviation: no SQL interrupt (plan Revision))
- [x] T010 [P] Add `bindings/swift/Sources/LdgrSwift/Export.swift` with `ExportFormat`, `ExportAccount`, `ExportRequest`, `ReconciliationLine`, `ExportProblem` (including `.other` for unknown kinds), `ExportNotice` (unknown kinds dropped), `LedgerExport`, `exportLedger(_:session:)` through `submit(session:)` and `nonisolated cancelExport()` as in `contracts/ffi-export.md`; redact the generated export records in `bindings/swift/Sources/LdgrFFI/Redaction.swift`; tests `testExportLedgerRefusesInvalidInput` and `testCancelExportIsNonblocking` in `bindings/swift/Tests/LdgrSwiftTests/LdgrSwiftTests.swift` (verified: swift test --filter Export — 5 tests passed (journal, selection, problems and invalid input, cancel, redaction))
- [x] T011 Add `apps/ios/ldgr/Sources/Services/ExportModel.swift`: an `@Observable` model with the states of `data-model.md` "Export flow state", bound to the session it started in; Cancel in any state calls `client.cancelExport()` and drops held bytes; results from a cancelled request or an ended session are ignored (implemented in `Services/ExportModel.swift`; ExportModelTests passed (iOS, Mac); cancel and ended sessions dropped (testCancelWhilePreparing, testLockDuringExportCancelsIt passed))
- [x] T012 Add `apps/ios/ldgr/Sources/Views/Export/ExportSheet.swift` with the warning step exactly as `contracts/export-ui.md` Step 1 (title, body, Continue and Cancel, identifiers, shown every time) and placeholders for options and review, styled per `mockups/`; add the **Data** section with **Export…** (`settings.export`) to `apps/ios/ldgr/Sources/Views/SettingsView.swift`, **File › Export…** ⇧⌘E to `apps/ios/ldgr/Sources/Views/Mac/MacCommands.swift` and `LdgrWindowActions`, and present the sheet from `apps/ios/ldgr/Sources/Views/MainTabView.swift` and `apps/ios/ldgr/Sources/Views/Mac/MacRootView.swift` (disabled while locked) (implemented in `Views/Export/ExportFlow.swift` (plan Revisions 6 and 9: one file; presented from the window after Settings closes); testExportFromSettings, testExportFromFileMenu (Mac), testWarningComesFirstEveryTime passed on iOS and Mac)
- [x] T013 Add the Debug-only hooks `LDGR_EXPORT_DIR`, `LDGR_EXPORT_HOLD`, `LDGR_EXPORT_DEBUG` and the `export.debug.staging` element to `apps/ios/ldgr/Sources/Services/UITestHooks.swift` as in `contracts/export-ui.md`, plus an `export-problem` fixture (demo ledger plus one transaction whose description contains `;`, added through `addTransaction`); keep every hook use under `#if DEBUG` as its nearest directive and run `scripts/check-apple-artifacts.sh project` (hooks plus `LDGR_EXPORT_FAIL` and `LDGR_EXPORT_SLOW` (plan Revision 7); `scripts/check-apple-artifacts.sh project` ok)

**Checkpoint**: `export_ledger` validates requests and can be cancelled; the sheet opens from
both entry points and shows the warning.

---

## Phase 3: User Story 1 - Export the ledger as an hledger journal (Priority: P1) 🎯 MVP

**Goal**: A warned export of the whole ledger as an exact hledger journal, saved through Save to
Files or the save panel, that ldgr re-imports identically and hledger reads with the same
balances.

**Independent Test**: Export `tests/export/whole.journal`'s vault as a journal, import it into a
new vault and compare; run `hledger check assertions` and `hledger balance` on it.

### Tests for User Story 1

- [x] T014 [P] [US1] Write renderer tests in `crates/ldgr-core/src/export/ledger.rs` for `contracts/export-formats.md` journal rules 1–6: `journal_header_lists_what_is_not_preserved`, `journal_declarations` (commodity precision including 0 and undefined, no directive for the empty commodity, archived comment, price order), `journal_transaction_line` (status, code, `compose_comment` of note and tags), `journal_postings` (postfix symbols, omitted amounts, assertions) (verified: cargo test -p ldgr-core --all-features export::ledger:: — 10 passed)
- [x] T015 [P] [US1] Write `whole_ledger_contains_everything` and `round_trip_fixtures` (whole ledger, SC-001) in `crates/ldgr-core/src/storage/ledger_export/tests.rs` (verified: whole_ledger_contains_everything, round_trip_fixtures passed)
- [x] T016 [P] [US1] Write one test per `data-model.md` ExportProblem.kind in `crates/ldgr-core/src/storage/ledger_export/tests.rs` (description: `;`, line break, surrounding spaces, empty, unmarked starting with `*` or `!`, no code and starting with `(…)`; code: `)` and control characters; amount: unreadable, unbalanced, uninferable; account-name: case collision with a deleted account, type/root mismatch), each asserting no content; and the proptest `random_text_round_trips_or_is_a_problem` (research R2) (verified: the five `*_that_cannot_be_written_are_problems` tests (descriptions, codes, amounts, account names, prices) and the proptest random_text_round_trips_or_is_a_problem passed; addition: kind price (plan Revision))
- [x] T017 [P] [US1] Write `stale_assertion_becomes_comment` in `crates/ldgr-core/src/storage/ledger_export/tests.rs`: an assertion broken by a later edit is written as the comment of export-formats rule 6 and counted in `data-model.md` ExportNotice.count with ExportNotice.kind `stale-assertion` (research R3) (verified: stale_assertion_becomes_comment passed)
- [x] T018 [P] [US1] Write the `#[ignore]` test `hledger_cross_check` in `crates/ldgr-core/src/storage/ledger_export/tests.rs`: for each fixture export, run `hledger -f FILE check assertions` and `hledger -f FILE balance --flat --no-total`, and compare with `storage::reports::balance_sheet` per account and commodity; skip with a message when `hledger` isn't on `PATH` (SC-002) (verified: cargo test -p ldgr-core --all-features --release hledger_cross_check -- --ignored: hledger 1.52 OK for whole, selection-whole, bank-2026, all-2026, card, equity-2026)

### Implementation for User Story 1

- [x] T019 [US1] Implement journal rendering in `crates/ldgr-core/src/export/ledger.rs` per research R7 and export-formats rules 1–6, from the export model of T007; tests T014 pass (verified: export::ledger render_journal; T014 tests pass)
- [x] T020 [US1] Implement the representability check in `crates/ldgr-core/src/export/ledger.rs`: render each transaction header and posting and parse it back with `accounting::parser`, producing `data-model.md` ExportProblem entries (kind `description` or `code`, with ExportProblem.transaction_id, ExportProblem.date, ExportProblem.description) for any difference (research R2) (verified: check_round_trip (whole-file parse, per-entry fallback); round_trip_blames_the_right_field passed)
- [x] T021 [US1] Implement in `crates/ldgr-core/src/storage/ledger_export.rs` the amount and account checks (`balancing::check_balanced` on stored values; case-insensitive name collisions; stored type vs name root) as ExportProblem kinds `amount` and `account-name` with ExportProblem.account_id and ExportProblem.account_name, ordered per `data-model.md` (verified: account and amount problem tests passed)
- [x] T022 [US1] Implement assertion recomputation in `crates/ldgr-core/src/storage/ledger_export.rs`: each account's own running balance per commodity in file order; failing stored assertions are rendered as comments and counted as `stale-assertion` notices (research R3); test T017 passes (verified: stale_assertion_becomes_comment passed)
- [x] T023 [US1] Assemble the whole-ledger export in `crates/ldgr-core/src/storage/ledger_export.rs`: declarations for every non-deleted account and every deleted account a posting references, all commodities, all prices; set `data-model.md` ExportResult.transactions, ExportResult.postings, ExportResult.first_date, ExportResult.last_date; ExportResult.content only when ExportResult.problems is empty; tests T015 and T016 pass; run T018 locally and record the output (verified: whole-ledger tests and hledger_cross_check passed)
- [x] T024 [US1] Add `export_whole_journal_crosses_the_ffi` and `export_problems_have_no_content` to `crates/ldgr-ffi/src/lib.rs` and `testExportLedgerJournal` to `bindings/swift/Tests/LdgrSwiftTests/LdgrSwiftTests.swift` (verified: export_whole_journal_crosses_the_ffi, export_problems_have_no_content; swift testExportLedgerJournal passed)
- [x] T025 [P] [US1] Add `apps/ios/ldgr/Sources/Services/ExportStaging.swift` per `data-model.md` Staging folder (Location, Contents, Protection): create the folder, write one file with `FileProtectionType.complete` and `isExcludedFromBackup = true`, delete it, and `purge()`; iPhone only, a no-op on the Mac (verified: ExportStagingTests passed on iOS; `stage` is compiled for iPhone only, as specified, and the Mac checks only `purge`)
- [x] T026 [US1] Build the options step (format with its footnote; "Everything" only for now), the preparing state (spinner, "Preparing…" and Cancel calling `cancelExport()`, `export.preparing`; FR-015) and the review step (summary line, notices, problems list with reasons in words, Save, Back) in `apps/ios/ldgr/Sources/Views/Export/ExportSheet.swift` per `contracts/export-ui.md` Steps 2–3 and `mockups/`, driving `ExportModel` with `exportDate` from the app's today; suggested file name `<vault name> <date>.journal` with disallowed characters replaced by `-` (verified: testFormatChoiceAndSuggestedName, testCancelWhilePreparing, testProblemsBlockSaving passed on iOS and Mac)
- [x] T027 [US1] Add the save bridges in `apps/ios/ldgr/Sources/Views/Export/ExportSaving.swift`: iPhone stages with `ExportStaging`, presents `UIDocumentPickerViewController(forExporting:asCopy: true)` and deletes the staging file on every outcome; Mac presents `NSSavePanel` as a window sheet, writes the bytes non-atomically and removes a partial file on failure; under `LDGR_EXPORT_DIR` both skip the system UI as `contracts/export-ui.md` describes (research R8) (iPhone picker bridge and Mac `NSSavePanel` + `MacExportWriter` in `Views/Export/ExportFlow.swift`; testExportFromSettings, testFailedWriteLeavesNothing passed on iOS and Mac)
- [x] T028 [US1] Add `apps/ios/ldgrUITests/ExportUITests.swift` with `testExportFromSettings`, `testExportFromFileMenu` (Mac), `testWarningComesFirstEveryTime`, `testFormatChoiceAndSuggestedName` and `testProblemsBlockSaving` (`export-problem` fixture), using `LDGR_EXPORT_DIR` and `LDGR_EXPORT_DEBUG`; run on the iOS Simulator and Mac after checking `ps` for other `xcodebuild` runs (verified: all five passed on the iOS Simulator and Mac (testExportFromFileMenu Mac only); `ps` checked)

**Checkpoint**: The whole ledger exports as a journal on iPhone and Mac; round trip and hledger
checks pass.

---

## Phase 4: User Story 3 - Leftover plaintext is cleaned up (Priority: P1)

**Goal**: No export file survives cancel, lock, a failed save or a forced quit, and a staged file
is protected and excluded from backups while it exists.

**Independent Test**: Interrupt an export at each step by cancelling, locking and force-quitting;
the staging folder is empty afterwards and after the next launch.

### Tests for User Story 3

- [x] T029 [P] [US3] Add `apps/ios/ldgrTests/ExportStagingTests.swift` with `testStagedFileIsProtectedAndExcludedFromBackup` (reads back the resource values of `data-model.md` Staging folder Protection, and asserts the file is under Staging folder Location, `Library/Caches/ExportStaging/`, not under `Documents`) and `testPurge` (Staging folder Emptied) (verified: both passed on iOS; on the Mac, which stages nothing, `testPurgeRemovesALeftoverFolder`; the protection class is checked on a device only (the simulator records none))
- [x] T030 [P] [US3] Add `testCancelAtEachStepLeavesNothing`, `testCancelWhilePreparing`, `testLockDuringExportCancelsIt` `testForcedQuitIsCleanedAtLaunch` (`LDGR_EXPORT_HOLD`, terminate, relaunch, `export.debug.staging` is 0 at the unlock screen) and `testFailedWriteLeavesNothing` (`LDGR_EXPORT_DIR` pointing at a folder the app can't write: an error is shown, `export.debug.staging` is 0, and no partial file remains) to `apps/ios/ldgrUITests/ExportUITests.swift` (verified: all passed on iOS and Mac (testForcedQuitIsCleanedAtLaunch iOS only))

### Implementation for User Story 3

- [x] T031 [US3] Call `ExportStaging.purge()` at launch beside `ImportStaging.purge()` in `apps/ios/ldgr/Sources/LdgrApp.swift` (before the client is created) and on lock in `apps/ios/ldgr/Sources/AppState.swift` `lock(client:)` (implemented; testForcedQuitIsCleanedAtLaunch and testLockDuringExportCancelsIt passed)
- [x] T032 [US3] Handle lock and cancel in `apps/ios/ldgr/Sources/Services/ExportModel.swift` and `apps/ios/ldgr/Sources/Views/Export/ExportSaving.swift`: observe `appState.lockEpoch` and the session, dismiss the document picker or save panel, call `cancelExport()` while preparing, drop the bytes and delete the staging file (FR-011); honor `LDGR_EXPORT_HOLD`; tests T029 and T030 pass on the iOS Simulator and Mac (the lock replaces the views, so the item-based sheet closes and `release()` cancels, closes the panel and purges (plan Revisions 9 and 10) instead of observing `lockEpoch`; testLockAtReviewClosesTheSheet, testLockDuringExportCancelsIt passed on iOS and Mac)

**Checkpoint**: Cleanup holds at every exit; US1 still passes.

---

## Phase 5: User Story 2 - Export transactions as CSV (Priority: P2)

**Goal**: A CSV with one row per posting, exact amounts, the extra columns and the formula guard.

**Independent Test**: Export `tests/export/whole.journal`'s vault as CSV, parse it with a CSV
reader and compare every row with the postings; no cell starts with an unguarded formula
character.

### Tests for User Story 2

- [x] T033 [P] [US2] Write `csv_columns_rows_and_quoting` (byte-order mark, header, CRLF, RFC 4180 quoting, column order of research R6 including `code`), `csv_inferred_amounts` and `csv_formula_guard` (rule 4 of the CSV section of `contracts/export-formats.md`, amounts untouched) in `crates/ldgr-core/src/export/ledger.rs` (verified: csv_columns_rows_and_quoting, csv_inferred_amounts, csv_formula_guard passed)
- [x] T034 [P] [US2] Write `csv_matches_postings` in `crates/ldgr-core/src/storage/ledger_export/tests.rs`: every posting of the fixture appears once with its exact stored or inferred amount (SC-003) (verified: csv_matches_postings passed)

### Implementation for User Story 2

- [x] T035 [US2] Implement CSV rendering in `crates/ldgr-core/src/export/ledger.rs` per research R6, selected by `data-model.md` ExportRequest.format `csv`; problems as for the journal (amounts that can't be resolved); tests T033 and T034 pass (verified: render_csv; CSV tests pass)
- [x] T036 [US2] Add `export_csv_crosses_the_ffi` to `crates/ldgr-ffi/src/lib.rs`, enable **CSV** in the options step of `apps/ios/ldgr/Sources/Views/Export/ExportSheet.swift` (`.csv` file name), and add `testCsvExport` to `apps/ios/ldgrUITests/ExportUITests.swift` (verified: export_csv_crosses_the_ffi passed; CSV saving is covered by testFormatChoiceAndSuggestedName (saves `Demo 2026-12-31.csv`) instead of a separate testCsvExport)

**Checkpoint**: CSV export works on both platforms; US1 and US3 still pass.

---

## Phase 6: User Story 4 - Export a period for selected accounts, with starting balances and reconciliation (Priority: P2)

**Goal**: Date range and account selection, starting balances and closing checks in both formats,
and the reconciliation shown before saving.

**Independent Test**: On `tests/export/selection.journal`, export a range for chosen accounts;
every reconciliation figure equals the register's running balances; hledger passes every
assertion; a re-import gives the selected accounts their closing balances.

### Tests for User Story 4

- [x] T037 [P] [US4] Write `selection_by_range_accounts_and_subaccounts` (range only, accounts only, both; subaccount expansion per `data-model.md` ExportAccount.include_subaccounts; open-ended ranges per ExportRequest.begin_date and ExportRequest.end_date) and `reconciliation_matches_register` (every `data-model.md` ReconciliationLine.opening and ReconciliationLine.closing against `storage::register`, and the invariant opening + increases − decreases = closing; SC-008) in `crates/ldgr-core/src/storage/ledger_export/tests.rs` (verified: selection_by_range_accounts_and_subaccounts, reconciliation_matches_register passed)
- [x] T038 [P] [US4] Write `selected_journal_shape` (export-formats rules 7–12), `counterpart_when_selected` (`data-model.md` ExportResult.counterpart, research R4), `assertion_outside_selection_notice` (rule 13), `range_before_first_transaction` (no opening transaction), `inexact_total_is_a_problem` (kind `total`) and selection cases in `round_trip_fixtures` (SC-009) in `crates/ldgr-core/src/storage/ledger_export/tests.rs`; extend `hledger_cross_check` with the selection exports (verified: selected_journal_shape, counterpart_when_selected, assertion_outside_selection_notice, range_before_first_transaction, inexact_total_is_a_problem, round_trip_selection_gives_the_closing_balances; hledger_cross_check selection cases passed)
- [x] T039 [P] [US4] Write `journal_header_states_selection` and `csv_opening_and_closing_rows` in `crates/ldgr-core/src/export/ledger.rs` (verified: journal_header_states_selection, csv_opening_and_closing_rows passed)

### Implementation for User Story 4

- [x] T040 [US4] Implement selection in `crates/ldgr-core/src/storage/ledger_export.rs`: the selected scope from `data-model.md` ExportRequest.accounts with ExportAccount.include_subaccounts (accounts named `<name>:…`), the included transactions, and the reconciliation of research R5 in ledger signs with exact totals, filling `data-model.md` ReconciliationLine.account_id, ReconciliationLine.account_name, ReconciliationLine.commodity (none for an account with no balance and no activity), ReconciliationLine.opening, ReconciliationLine.increases, ReconciliationLine.decreases and ReconciliationLine.closing, ordered as data-model.md states; an unavailable total becomes an ExportProblem of kind `total` with ExportProblem.commodity (verified: reconciliation tests passed)
- [x] T041 [US4] Implement the selected journal in `crates/ldgr-core/src/storage/ledger_export.rs` and `crates/ldgr-core/src/export/ledger.rs`: declarations and prices subset, opening transaction and counterpart (ExportResult.counterpart), included transactions, closing check, header with the selection, and assertions outside the selection as comments counted in ExportNotice.kind `assertion-outside-selection` (research R4, export-formats rules 7–13); tests T037, T038 and T039 pass (verified: selected journal tests passed)
- [x] T042 [US4] Add opening and closing rows to the CSV renderer in `crates/ldgr-core/src/export/ledger.rs` (rule 3 of the CSV section); add `export_selection_crosses_the_ffi` to `crates/ldgr-ffi/src/lib.rs` and `testExportLedgerSelection` to `bindings/swift/Tests/LdgrSwiftTests/LdgrSwiftTests.swift` (verified: csv_opening_and_closing_rows, export_selection_crosses_the_ffi, swift testExportLedgerSelection passed)
- [x] T043 [US4] Build the selection controls in `apps/ios/ldgr/Sources/Views/Export/ExportSheet.swift` per `contracts/export-ui.md` Step 2 and `mockups/export-iphone.png`: "Choose dates and accounts", From/To (each optional) with the invalid-range message, and the account tree from `AccountTreeModel` with a checkmark per account and an **Include subaccounts** toggle per checked parent (implemented; testSelectedExport passed on iOS and Mac)
- [x] T044 [US4] Build the reconciliation in the review step of `apps/ios/ldgr/Sources/Views/Export/ExportSheet.swift` per `contracts/export-ui.md` Step 3 and `mockups/`: stacked rows on iPhone, a table on the Mac, display precision formatting, one VoiceOver element per row, stacking at the largest text sizes (stacked rows on iPhone and at accessibility sizes, a wide row with figure columns on the Mac; names break at `:` (plan Revision 11); testReconciliationShown passed on iOS and Mac)
- [x] T045 [US4] Add `testSelectedExport` and `testReconciliationShown` (fixture figures on screen) to `apps/ios/ldgrUITests/ExportUITests.swift`; run on the iOS Simulator and Mac (verified: both passed on iOS and Mac)

**Checkpoint**: All four stories work on both platforms.

---

## Phase 7: Polish & Cross-Cutting Concerns

- [x] T046 [P] Add the `#[ignore]` test `export_performance_baseline` to `crates/ldgr-ffi/src/lib.rs` on the N-09 ledger (journal, CSV, one account over one year) and record the host times (SC-006 host part) (verified: cargo test -p ldgr-ffi --release export_performance_baseline -- --ignored --nocapture: journal 493 ms (9.0 MB), CSV 394 ms (18.3 MB), one account one year 324 ms (host, 50,000 transactions))
- [x] T047 [P] Add `testExportPassesAccessibilityAudit` to `apps/ios/ldgrUITests/ExportUITests.swift` (each step; known false positives as in `ReportsUITests`) and the export sheet's steps to `apps/ios/ldgrUITests/ScreenshotsUITests.swift`; review the light, dark and large-text screenshots against `mockups/` (verified: testExportPassesAccessibilityAudit passed on iOS (advisory on Mac as in ReportsUITests; passed on Mac 2026-12-23); `testExportScreens` light, dark and large reviewed against `mockups/`; fixes in plan Revision 11)
- [x] T048 [P] Update `docs/security/metadata-and-privacy.md` ("Local storage boundaries" bullet) and the privacy paragraph of `README.md` with the export protections of FR-023 (done: metadata-and-privacy.md §6 and README privacy paragraph)
- [x] T049 [P] Rewrite "Exporting to hledger" in `docs/journal-subset.md` with the file's contents, the selection shape, the not-preserved list (FR-007) and the stale-assertion comments; document the export test hooks in `apps/ios/README.md` (done: journal-subset.md "Exporting to hledger" and the hooks table in apps/ios/README.md)
- [x] T050 Review the change for FR-013, FR-014, FR-016 and SC-005: no logging of export data, no network or share APIs, every file write behind the warning and the save interface, formatting and totals only in `ldgr-core`; record the findings in the Verification table of `specs/002-export/plan.md` (reviewed; findings in the plan Verification rows FR-013, FR-014, FR-016, SC-005)
- [x] T051 Run the gating checks: `cargo test -p ldgr-core --all-features`, `cargo test -p ldgr-ffi -p uniffi-bindgen`, both `cargo clippy` commands and `cargo fmt --check` from `AGENTS.md`, `(cd bindings/swift && ./build-xcframework.sh && swift test)`, `xcodegen generate`, `scripts/check-apple-artifacts.sh project`, `npx markdownlint-cli2`, and the full `ldgr` scheme on the iOS Simulator and Mac; record the results in `specs/002-export/plan.md` (done 2026-12-23: all pass; the Mac UI runs had two test-runner exits, no app crashes, and the affected tests passed on rerun; see the plan's gating table)

---

## Dependencies & Execution Order

### Phase Dependencies

- **Setup (Phase 1)**: No dependencies.
- **Foundational (Phase 2)**: Depends on Setup; blocks every story.
- **US1 (Phase 3)**: Depends on Foundational.
- **US3 (Phase 4)**: Depends on US1's save path (T025, T027).
- **US2 (Phase 5)**: Depends on Foundational and US1's renderer and problem checks (T019–T023).
- **US4 (Phase 6)**: Depends on US1 (journal) and US2 (CSV rows, T035).
- **Polish (Phase 7)**: After the stories it covers.

### User Story Dependencies

- **US1 (P1)**: None beyond Foundational.
- **US3 (P1)**: Hardens US1's save path; testable on its own with any format.
- **US2 (P2)**: Shares US1's model and checks; testable on its own (CSV parse).
- **US4 (P2)**: Extends both renderers; testable on its own on the selection fixture.

### Within Each User Story

- Tests first, and see them fail.
- Core before FFI, FFI before Swift, Swift before app UI.
- Run the story's UI tests on both platforms before moving on.

### Parallel Opportunities

- T003 beside T002; T008 and T010 beside T009 once T005 settles the types.
- Within US1: T014–T018 together; T025 beside T019–T023.
- Within US3: T029 and T030 together.
- Within US2: T033 and T034 together.
- Within US4: T037–T039 together.
- Polish: T046–T049 together.

---

## Parallel Example: User Story 1

```text
Task: "Renderer tests for journal rules 1–6 in crates/ldgr-core/src/export/ledger.rs" (T014)
Task: "whole_ledger_contains_everything and round_trip_fixtures in storage/ledger_export/tests.rs" (T015)
Task: "One test per problem kind and the proptest in storage/ledger_export/tests.rs" (T016)
Task: "hledger_cross_check (#[ignore]) in storage/ledger_export/tests.rs" (T018)
Task: "ExportStaging.swift in apps/ios/ldgr/Sources/Services/" (T025)
```

---

## Implementation Strategy

### MVP First (User Story 1, then 3)

1. Setup and Foundational.
2. US1: the whole ledger as a journal, saved on both platforms; validate the round trip and
   hledger.
3. US3 immediately after: R-13 isn't met until cleanup is proven, so the MVP is US1 + US3.

### Incremental Delivery

1. Setup + Foundational → the sheet opens with its warning.
2. US1 → journal export (round trip, hledger).
3. US3 → cleanup and lock proven; R-13's core promise met.
4. US2 → CSV.
5. US4 → selection and reconciliation.
6. Polish → performance, accessibility, documentation, gating checks.

---

## Notes

- [P] tasks = different files, no dependencies on incomplete tasks
- [Story] label maps a task to its spec user story
- Each story is checked on its own before the next
- Verify tests fail before implementing
- Follow the Git policy in `AGENTS.md`: no commits

## Completion rules

- Tick a task only after its check passes, and note the evidence on the task
  line, for example `- [x] T012 … (verified: cargo test -p core passed)`.
- If the implementation contradicts the plan, stop and propose a revision for
  the plan's "Revisions" section instead of changing the design silently.
- Follow the repository's Git policy; don't commit unless `AGENTS.md` allows
  it.

## Phase N+1: Verification and documentation

- [x] TV01 Fill the plan's Verification table with each command, result, and evidence; mark device-only checks (SC-003 Excel/Numbers, SC-006 device timing, SC-007 `log stream`) Blocked until run on the owner's devices (done: every row filled; FR-009 protection, SC-003, SC-006 device and SC-007 Blocked on the owner's devices)
- [x] TV02 Update directly related documentation and the changelog's Unreleased section (`CHANGELOG.md`: export entry under Added)
- [x] TV03 Update the release contract or issue checklists (#374, #375 for the containment tests) only as far as the evidence supports (#374 and #375 have no checklists, and the release contract has no status column, so nothing to tick. R-13 still says "through the share sheet or save panel"; D1 chose the save interface only, so that wording is left for the maintainer to change)
