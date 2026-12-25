# Implementation Plan: Plaintext export — hledger journal and CSV

**Branch**: None (Spec Kit's Git extension isn't installed; the maintainer manages branches) |
**Date**: 2026-12-22 | **Spec**: [spec.md](spec.md)

**Input**: Feature specification from `specs/002-export/spec.md` (Accepted 2026-12-22: D1 A with
privacy documentation, D2 A, D3 C with starting balances and reconciliation, D4 layout A with the
formula guard)

**Status**: Accepted

## Summary

Add an export to `ldgr-core` that reads one snapshot of the store and builds an exact hledger
journal or CSV of the whole ledger or of a date range and accounts, with starting balances and a
reconciliation for the selected accounts. A file is produced only when every value can be
written so that ldgr's own parser reads it back identically; otherwise the export returns the
problems. Expose it through one FFI call plus a nonblocking cancel, wrap it in `LdgrSwift`, and
add a warned, three-step export sheet (Settings › Data on iPhone and Mac, File › Export… on the
Mac) that saves through Save to Files or the save panel, never the share sheet. The iPhone's one
staging file is protected, excluded from backups and deleted at every exit. Verify by round trip
through ldgr's import, by an hledger 1.52 cross-check, and by UI tests that check cleanup after
cancel, lock and a forced quit. Mockups: [mockups/](mockups/).

## Technical Context

**Language/Version**: Rust 1.100.1 (edition 2024, MSRV 1.95); Swift 6.0 (app), swift-tools 5.9
(`LdgrSwift`)

**Primary Dependencies**: `rust_decimal`, `rusqlite` (SQLCipher), UniFFI (`ldgr.udl`); SwiftUI,
UIKit (`UIDocumentPickerViewController`) and AppKit (`NSSavePanel`). No new dependencies.

**Storage**: SQLCipher working store, read-only for this feature; no schema change
(`storage::schema::CURRENT_VERSION` unchanged). One transient staging file on iPhone
([data-model.md](data-model.md#staging-folder-iphone)).

**Testing**: `cargo test` (core, FFI; fixtures in `tests/export/`; a property test for
representability), `swift test` (`LdgrSwift`), XCTest app-hosted and XCUITest on iOS Simulator
and macOS; hledger 1.52 cross-check as an `#[ignore]` test, not in CI

**Target Platform**: iOS 26 and macOS 26, one multiplatform SwiftUI target

**Project Type**: Mobile and desktop app over a shared Rust core (FFI)

**Performance Goals**: SC-006: the N-09 ledger (50,000 transactions, 150,000 postings) exports in
under 10 s on the owner's devices; one store scan per export; about 8 MB of journal or 20 MB of
CSV held in memory

**Constraints**: exact decimals end to end (N-08); no plaintext side channels (N-03); offline
(N-04); Rust owns formatting and exactness (N-05); panic guard and lock cancellation on every
export (N-11); no silent repair (FR-008)

**Scale/Scope**: two output formats, one FFI call and one cancel call, two new core modules, one
sheet with three steps, two entry points

No NEEDS CLARIFICATION items remain; [research.md](research.md) R1–R14 records each resolved
unknown.

## Constitution Check

*GATE: Must pass before Phase 0 research. Re-check after Phase 1 design.*

| Principle / `AGENTS.md` section | How this plan complies | Result |
| --- | --- | --- |
| I. `AGENTS.md` governs | Plan follows the sections below; the spec checklist notes the deliberate implementation detail the constitution requires | Pass |
| II. Product truth and scope | Traces to R-13 (J12, M1), N-03, N-04, N-05, N-09; share sheet, query filters, JSON/PDF stay out (spec Out of scope) | Pass |
| III. Approval gates | Spec accepted 2026-12-22; this plan and the refinements below await approval; implementation needs separate authorization | Pass |
| IV. Evidence over claims | Verification table names a command per FR and SC; device-only checks are marked Blocked until run | Pass |
| V. Git and tracker boundaries | No Git writes; issues untouched | Pass |
| VI. Specs are not releases | Adds an `Unreleased` changelog entry only | Pass |
| Key Design Constraints 1 (no I/O in core) | Core returns bytes; files are written by Swift; the export date comes from the app | Pass |
| Key Design Constraints 2, 4 (Rust owns plaintext; no side channels) | Formatting, representability, totals in Rust; plaintext exists in the app only in memory and, on iPhone, one protected staging file deleted at every exit; no logs, clipboard, share sheet or App Group | Pass |
| Key Design Constraints 5, 6 (atomic transactions; SQLite canonical) | Read-only; whole transactions written; one read snapshot | Pass |
| Conventions (Decimal, errors, panic guard, amounts in text) | Stored exact text written unchanged; `thiserror`; exports in `with_store` and the panic guard; error messages carry no ledger text | Pass |
| Conventions (hledger compatibility) | Output stays within [journal-subset.md](../../docs/journal-subset.md); export remains one-way (ADR-001); the subset doc gains the export's contents | Pass |
| Apple build invariants | No change to SQLCipher linking, floors or vault lifecycle; Mac entitlement for user-selected files already present | Pass |
| Spec-Driven Workflow | FFI and `LdgrSwift` surface and hledger semantics justify a Spec Kit feature; ADR-015 drafted as Proposed | Pass |
| CI / Infrastructure Dependency | No workflow change; the aggregate `CI` name unchanged | Pass |

Post-design re-check (after Phase 1): unchanged, all Pass. Phase 1 found seven points that refine
the spec without changing a decision; they are listed under "Refinements for approval".

## Project Structure

### Documentation (this feature)

```text
specs/002-export/
├── plan.md                  # This file
├── research.md              # Phase 0
├── data-model.md            # Phase 1
├── quickstart.md            # Phase 1
├── contracts/
│   ├── ffi-export.md        # UDL and LdgrSwift API
│   ├── export-formats.md    # journal and CSV output
│   └── export-ui.md         # entry points, steps, identifiers, test hooks
├── mockups/                 # export-iphone.png, export-mac.png (+ HTML sources)
├── checklists/requirements.md
└── tasks.md                 # /speckit-tasks (not created here)
```

### Source Code (repository root)

```text
crates/ldgr-core/src/
├── storage/scan.rs                 # NEW: read_snapshot and the ordered scan, moved from reports.rs (no behavior change)
├── storage/reports.rs              # uses storage::scan
├── storage/ledger_export.rs        # NEW: request, snapshot read, selection, reconciliation, problems, notices
├── storage/ledger_export/tests.rs  # NEW: fixtures, round trip, selection, problems, hledger cross-check (#[ignore])
├── storage/mod.rs                  # + pub mod ledger_export; mod scan
├── export/ledger.rs                # NEW: journal and CSV rendering of the export model; render-and-reparse check
└── export/mod.rs                   # + pub mod ledger
tests/export/                       # NEW: fixture journals and expected values
crates/ldgr-ffi/src/
├── ldgr.udl                        # + export dictionaries, export_ledger, cancel_export
└── lib.rs                          # export epoch, exports in with_store, tests, export_performance_baseline
bindings/swift/
├── Sources/LdgrSwift/Export.swift  # NEW: request, result types, exportLedger, cancelExport
├── Sources/LdgrFFI/Redaction.swift # redact the generated export records
└── Tests/LdgrSwiftTests/LdgrSwiftTests.swift   # + testExport… cases
apps/ios/
├── ldgr/Sources/Services/ExportStaging.swift   # NEW: protected staging folder, purge
├── ldgr/Sources/Services/ExportModel.swift     # NEW: flow state, session binding, cancel
├── ldgr/Sources/Views/Export/                  # NEW: ExportSheet (warning, options, review), document picker / save panel bridges
├── ldgr/Sources/Views/SettingsView.swift       # + Data section with Export…
├── ldgr/Sources/Views/Mac/MacCommands.swift, Mac/MacRootView.swift, MainTabView.swift   # File › Export… ⇧⌘E; present the sheet
├── ldgr/Sources/LdgrApp.swift, AppState.swift  # purge staging at launch and on lock
├── ldgr/Sources/Services/UITestHooks.swift     # LDGR_EXPORT_DIR, LDGR_EXPORT_HOLD, LDGR_EXPORT_DEBUG
├── ldgrTests/ExportStagingTests.swift          # NEW
├── ldgrUITests/ExportUITests.swift             # NEW
└── README.md                                   # test hooks
docs/adr/015-plaintext-export.md                # NEW, Proposed
docs/security/metadata-and-privacy.md, README.md, docs/journal-subset.md   # FR-023, FR-007
CHANGELOG.md                                    # Unreleased entry
```

**Structure Decision**: The existing core → FFI → `LdgrSwift` → app layering. The store-side
module sits beside `storage::reports` and shares its scan; the pure renderer sits in the existing
`export` module beside the dormant CLI's writers.

## Complexity Tracking

No constitution violations.

## Architecture decisions

- [ADR-015: Plaintext export — exact, re-importable, save-only](../../docs/adr/015-plaintext-export.md)
  (Accepted 2026-12-22): exports computed in Rust from one snapshot; a file is exact or isn't delivered;
  stale assertions become comments; partial journals open with starting balances and close with
  assertions; files leave only through the save interface, with one protected staging file on
  iPhone; cooperative cancel.

## Refinements for approval

Found while designing; each stays within a decision but changes or adds detail to the spec.

1. **Stale assertions become comments** (research R3; FR-005, FR-008). A stored assertion that no
   longer holds, and in a partial export an assertion on an account outside the selection, is
   written as a comment with a notice instead of stopping the export. The text is in the file,
   but ldgr's import doesn't read posting comments.
2. **Problem kinds** (research R2; FR-008). Besides descriptions and amounts, an export also stops
   for a bank code containing `)` or a control character, two accounts whose names differ only by
   case, and an account whose stored type disagrees with its name's root.
3. **CSV `code` column** (research R6; FR-006). The bank's transaction id, which the owner
   matches against a statement; FR-006's list doesn't include it.
4. **CSV byte-order mark and CRLF** (research R6). So Excel reads accented payees correctly.
5. **Reconciliation in ledger signs** (research R5; FR-018). A credit card's balance shows as
   negative, as in the register and the file.
6. **Counterpart when `Equity:Opening Balances` is selected** (research R4): `Equity:Opening
   Balances (export)` instead.
7. **Placement and cancel** (research R9, R11): Settings › Data on both platforms plus File ›
   Export… ⇧⌘E on the Mac; a nonblocking `cancel_export` FFI call so Cancel doesn't wait for the
   export to finish.

## Data, security, and recovery design *(mandatory)*

- **Migrations and compatibility**: Unchanged — no schema, vault, wrap, envelope, sync payload
  or backup change. The FFI and `LdgrSwift` additions ship with the app in one build. The
  exported formats are interchange with no ldgr version promise beyond the tested guarantees in
  [export-formats.md](contracts/export-formats.md).
- **Failure and interruption handling**: The export is read-only. Ledger values that can't be
  written exactly become problems and no file (never an error, never a partial file). Lock or
  Cancel makes the core stop at the next poll and return `Cancelled` with nothing; the app drops
  the bytes and empties the staging folder. A failed write on the Mac removes the partial file; on
  iPhone the picker copies from staging and the staging file is deleted whatever the outcome. A
  forced quit leaves at most one staging file, deleted at the next launch before the unlock
  screen.
- **Security boundaries**: Plaintext is built in Rust from the unlocked store and crosses the FFI
  as bytes into the single-owner `LdgrClient` actor and the export model; it isn't logged,
  cached, put on the clipboard, shared with other apps, written to an App Group or sent over the
  network. On iPhone it touches disk only as the staging file (`Library/Caches/ExportStaging/`,
  complete protection, excluded from backup, not visible in Files). Generated export records are
  redacted in `Redaction.swift`; Rust `Debug` output of export types omits ledger data. No keys or
  session material are part of an export.
- **Unchanged guarantees**: Register, account tree and report results (guarded by their tests
  after the scan move); transaction writes and balancing; journal import; the panic guard and
  `panic = "unwind"`; SQLCipher keyed-open checks; `ImportStaging` cleanup.

## Verification *(mandatory)*

Commands are in [quickstart.md](quickstart.md). Results are filled in during implementation.

| Criterion | Command or procedure | Result | Evidence |
| --- | --- | --- | --- |
| FR-001 | `ExportUITests.testExportFromSettings`, `testExportFromFileMenu` (Mac); review: no export without the command | Pass | iOS Simulator and Mac UI runs 2026-12-22; review: the only entry points are Settings › Data › Export… and File › Export… ⇧⌘E |
| FR-002 | `ExportUITests.testWarningComesFirstEveryTime` | Pass | iOS and Mac UI runs; every entry point opens the system alert first |
| FR-003 | `ExportUITests.testFormatChoiceAndSuggestedName`; review: no share sheet API used | Pass | iOS and Mac UI runs; review: no `ShareLink`, `UIActivityViewController` or `NSSharingService` in the export code |
| FR-004 | `cargo test -p ldgr-core storage::ledger_export::` — `whole_ledger_contains_everything` | Pass | `cargo test -p ldgr-core --all-features`: 774 passed |
| FR-005 | `storage::ledger_export::` — `round_trip_fixtures`; `hledger_cross_check` (`--ignored`) | Pass | round_trip_fixtures passed; hledger_cross_check (`--release --ignored`, hledger 1.52): all six exports OK |
| FR-006 | `cargo test -p ldgr-core export::ledger::` — `csv_columns_rows_and_quoting`, `csv_inferred_amounts` | Pass | both passed |
| FR-007 | `export::ledger::` — `journal_header_lists_what_is_not_preserved`; review of journal-subset.md | Pass | passed; journal-subset.md "Exporting to hledger" lists what is not preserved |
| FR-008 | `storage::ledger_export::` — one test per problem kind; proptest `random_text_round_trips_or_is_a_problem` | Pass | descriptions/codes/amounts/account names/prices `…_are_problems`, inexact_total_is_a_problem and the proptest (64 cases) passed |
| FR-009 | `ExportStagingTests.testStagedFileIsProtectedAndExcludedFromBackup` (protection, backup exclusion, location under `Library/Caches`) | Partial | Backup exclusion and location pass on the iOS Simulator; the Mac stages nothing (`stage` is iPhone-only; `testPurgeRemovesALeftoverFolder` on the Mac); the simulator records no protection class, so `.complete` is checked on the owner's iPhone (Blocked) |
| FR-010 | `ExportStagingTests.testPurge`; `ExportUITests.testCancelAtEachStepLeavesNothing`, `testForcedQuitIsCleanedAtLaunch`, `testFailedWriteLeavesNothing` | Pass | iOS and Mac UI runs (testForcedQuitIsCleanedAtLaunch iOS only) |
| FR-011 | `ExportUITests.testLockDuringExportCancelsIt`; `cargo test -p ldgr-ffi export_` — `export_cancelled_on_lock` | Pass | export_cancelled_on_lock, export_after_a_lock_request_returns_nothing; testLockDuringExportCancelsIt and testLockAtReviewClosesTheSheet on iOS and Mac |
| FR-012 | `storage::ledger_export::` — `export_reads_one_snapshot` | Pass | passed |
| FR-013 | Review (no logging of export data; redaction); `log stream` per quickstart §6 | Pass (review); device Blocked | Review: no `print`, `Logger`, `os_log`, `NSLog`, `log::`/`tracing` or pasteboard, Spotlight, `NSUserActivity` or defaults use in the export code; FFI records are redacted (`export_errors_carry_no_ledger_text`, `debug_output_omits_ledger_data`, Swift redaction tests). `log stream` on a device is Blocked |
| FR-014 | Review: no network API in export code; UI tests run offline against a local vault | Pass | Review: no `URLSession`, `reqwest` or other network API in the export path; all tests run against a local vault |
| FR-015 | `export_performance_baseline` (`--ignored`); `cargo test -p ldgr-ffi export_` — `cancelled_export_returns_nothing`, `export_cancelled_on_lock`; `ExportUITests.testCancelWhilePreparing` | Pass (host) | export_performance_baseline (release): journal 493 ms, CSV 394 ms on N-09; cancelled_export_returns_nothing, export_cancelled_on_lock; testCancelWhilePreparing on iOS and Mac |
| FR-016 | Review: formatting and totals only in `ldgr-core` | Pass | Review: the journal, CSV, problems, reconciliation and totals come from `ldgr-core` (`storage::ledger_export`, `export::ledger`); Swift shows the result, stages bytes and saves them |
| FR-017 | `storage::ledger_export::` — `selection_by_range_accounts_and_subaccounts`; `ExportUITests.testSelectedExport` | Pass | core test passed; testSelectedExport on iOS and Mac |
| FR-018 | `storage::ledger_export::` — `reconciliation_matches_register`; `ExportUITests.testReconciliationShown` | Pass | core test passed; testReconciliationShown on iOS and Mac |
| FR-019 | `storage::ledger_export::` — `selected_journal_shape`, `counterpart_when_selected`; `hledger_cross_check` | Pass | both passed; hledger_cross_check |
| FR-020 | `export::ledger::` — `csv_opening_and_closing_rows` | Pass | passed |
| FR-021 | `export::ledger::` — `journal_header_states_selection` | Pass | passed |
| FR-022 | `export::ledger::` — `csv_formula_guard` | Pass | passed |
| FR-023 | Review of `docs/security/metadata-and-privacy.md` and `README.md` | Pass | metadata-and-privacy.md §6 and the README privacy paragraph updated |
| SC-001 | `storage::ledger_export::` — `round_trip_fixtures` | Pass | passed |
| SC-002 | `hledger_cross_check` (`--ignored`, hledger 1.52) | Pass | all six fixture exports pass `hledger check` and match balances (hledger 1.52) |
| SC-003 | `export::ledger::` CSV tests; manual Numbers and Excel check (quickstart §6.1) | Partial | CSV tests pass; opening in Numbers and Excel is Blocked (owner) |
| SC-004 | `ExportUITests` cleanup tests (iOS, Mac) | Pass | iOS and Mac UI runs |
| SC-005 | `ExportUITests.testWarningComesFirstEveryTime`; review of every path that writes a file | Pass | UI runs; review: three write sites, all after Save on the review step (after the warning): the Mac save panel's URL, the iPhone staging file handed to the document picker, and the Debug-only `LDGR_EXPORT_DIR` hook |
| SC-006 | Host: `export_performance_baseline`; device: release build on the owner's iPhone and Mac | Host Pass; device Blocked | Host release build: N-09 journal 0.49 s, CSV 0.39 s; the owner's iPhone and Mac are Blocked |
| SC-007 | `log stream` on a device (quickstart §6.3) | Blocked | Needs a device `log stream` (quickstart §6.3) |
| SC-008 | `storage::ledger_export::` — `reconciliation_matches_register` over the selection fixtures | Pass | passed |
| SC-009 | `round_trip_fixtures` (selection cases); `hledger_cross_check` | Pass | round_trip_fixtures and round_trip_selection_gives_the_closing_balances passed; hledger_cross_check |
| SC-010 | Review of the updated docs | Pass | journal-subset.md, metadata-and-privacy.md, README.md, apps/ios/README.md and CHANGELOG reviewed; markdownlint 0 issues |

CI: the change touches `crates/`, `bindings/swift` and `apps/ios`, so every gating job runs; no
workflow change.

Gating checks (T051), 2026-12-22, on the maintainer's Mac:

| Check | Result |
| --- | --- |
| `cargo fmt -p ldgr-core -p ldgr-ffi -p uniffi-bindgen -- --check` | Pass |
| `cargo clippy -p ldgr-core --all-features --all-targets -- -D warnings` | Pass |
| `cargo clippy -p ldgr-ffi -p uniffi-bindgen --all-targets -- -D warnings` | Pass |
| `cargo test -p ldgr-core --all-features` | Pass: 774 passed, 1 ignored (`hledger_cross_check`, run separately: Pass) |
| `cargo test -p ldgr-ffi -p uniffi-bindgen` | Pass: 102 passed, 3 ignored (baselines) |
| `(cd bindings/swift && ./build-xcframework.sh && swift test)` | Pass: 30 tests |
| `xcodegen generate`; `scripts/check-apple-artifacts.sh project` | Pass |
| `npx markdownlint-cli2` | Pass: 0 issues |
| `ldgr` scheme, iOS Simulator (iPhone 17 Pro Max) | Pass: 38 hosted; 34 UI, 5 opt-in skipped |
| `ldgr` scheme, Mac | Pass (2026-12-23): 38 hosted; full UI run 23 executed (5 opt-in skipped), 0 failures, but the test runner exited once (`ExportUITests.testProblemsBlockSaving` got no result), so `xcodebuild` reported it failing; it passed in the reruns. A rerun of `ExportUITests` passed all 13 apart from one more runner exit, in `testLockDuringExportCancelsIt`. Both lock tests passed 4/4 repeated (`-test-iterations 4`). The app didn't crash in any of these: no crash report, and it was still running when the runner lost it. Yesterday's `TransactionsUITests` delete timeout didn't recur |

## Revisions

<!-- Append approved changes to the plan here instead of rewriting it. -->

### 2026-12-22 — after `/speckit-analyze` (maintainer approved the remediation)

- The spec's FR-005, FR-006, FR-007, FR-008, FR-009 and FR-022 now state Refinements 1 and 3 and
  the scope of the staging rule (spec "Amendments"); no decision changed.
- Tasks: T040 cites every `ReconciliationLine` field; T026 builds the preparing state (FR-015);
  T029 also checks the staging location (FR-009); T030 adds `testFailedWriteLeavesNothing`
  (SC-004, the spec's write-failure edge case). The Verification rows for FR-009 and FR-010 name
  the added checks.

### 2026-12-22 — implementation (for the maintainer's review)

Found while implementing; each keeps the spec's intent. Contracts, research and data model are
updated to match.

1. **`commodity 1.` for no decimals.** hledger 1.52 refuses `commodity 1 JPY` ("Please include a
   decimal point"); ldgr's parser reads `commodity 1. JPY` as 0 places.
2. **Problem kind `price`.** An unreadable stored price, or two prices for one pair on one day,
   stops the export: ldgr's import refuses the duplicate, and writing only one would drop the
   other silently (FR-008).
3. **Single-line closing check.** ldgr's import refuses a transaction with one posting, so a
   closing check for one account repeats that account with a zero amount.
4. **`cancel_export` doesn't interrupt SQL** (research R9). The export polls a cancel epoch every
   4,096 rows, between phases and before returning; host N-09 exports take 0.3–0.5 s.
5. **A tab in a bank code isn't a problem**: both parsers read it back unchanged; `)` and line
   breaks are. A note that can't be written is reported as a `description` problem.
6. **App files.** The sheet, the iPhone picker bridge and the Mac save panel live in
   `Views/Export/ExportFlow.swift` (tasks named `ExportSheet.swift` and `ExportSaving.swift`).
   The warning is a system alert before the sheet (mockup step 1). The Settings toolbar buttons
   gain the accessibility label "Settings" and the identifier `toolbar.settings`.
7. **Test hooks.** Besides `LDGR_EXPORT_DIR`, `LDGR_EXPORT_HOLD` and `LDGR_EXPORT_DEBUG`:
   `LDGR_EXPORT_FAIL` (a real failed write) and `LDGR_EXPORT_SLOW` (to cancel while preparing).
8. **Amounts on the review screen** show without grouping separators, as elsewhere in the app
   (grouping is #431); the mockups showed `5,000.00`.
9. **Export is presented from the window, not inside Settings.** **Export…** closes Settings and
   the window shows the warning and the sheet (`contracts/export-ui.md`). The sheet is presented
   with `.sheet(item:)` on the model: presented with `.sheet(isPresented:)` and an `if let`
   body, a lock after any step change (Prepare, then Back is enough) re-rendered the sheet empty
   during teardown and crashed UIKit (`UINavigationBar layoutSubviews`: "the top item belongs to
   a different navigation bar"). Nesting, the title, the toolbar and the review's content were
   ruled out. `ExportUITests.testLockAtReviewClosesTheSheet` and `testLockDuringExportCancelsIt`
   cover it on iPhone and Mac.
10. **Closing the sheet changes no view state.** On disappear the sheet only cancels a running
    export, closes the save panel and empties the staging folder; the model and its bytes are
    released with the sheet.
11. **Accessibility audit findings.** The export's section headers and footers, and the
    reconciliation's commodity captions, use `LedgerMuted` instead of the system secondary
    color, which failed contrast on `LedgerGround`. Account names in the reconciliation break at
    `:` (as in the account picker) instead of hyphenating mid-word at the largest text sizes.
    The audit (`testExportPassesAccessibilityAudit`) leaves for the VoiceOver pass (#386) text
    clipping, element detection and Dynamic Type findings (every export text uses a text style;
    the large-text screenshots check the layout), and ignores contrast hits in one bar height
    under the navigation bar or without an element: the iOS 26 scroll edge effect, as under the
    tab bar in `ReportsUITests`.
12. **Problem rows have identifiers** `export.problem.<n>`; each reads as one element on both
    platforms, so the test checks the row's label rather than its individual texts (Mac).
13. **The export audit runs on iPhone only.** On the Mac every audit finding was advisory, so
    the audit checked nothing there, and it grew testmanagerd from about 1 GB to 4.4 GB for
    minutes (measured locally; 21–24 MB without it). On 7 GB hosted runners the next tests then
    ran under memory pressure that killed Automation Mode and lost the app (three CI runs, each
    at `testReconciliationShown`).

## Approval

| Date | Gate | Decision |
| --- | --- | --- |
| 2026-12-22 | Plan | Accepted by the maintainer as written, including refinements 1–7 and the mockups in `mockups/`. Implementation not yet authorized. |
| 2026-12-22 | ADR-015 | Accepted by the maintainer |
| 2026-12-22 | Implementation | Authorized by the maintainer (invoked `/speckit-implement`) |
