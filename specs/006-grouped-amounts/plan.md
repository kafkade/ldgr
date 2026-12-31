# Implementation Plan: Amounts shown in the owner's number format

**Branch**: `006-grouped-amounts` | **Date**: 2026-12-31 | **Spec**: [spec.md](spec.md)

**Input**: Feature specification from `specs/006-grouped-amounts/spec.md` (accepted 2026-12-31,
D1–D4: A)

## Summary

Every read-only amount in the app is written in the owner's number format: the region's
decimal separator and grouping (group sizes and minimum grouping included), exact, with the true
minus. One Rust function, `quantity::display_localized`, next to entry's `normalize_localized`,
does it. The FFI exports it as `show_amount`, `LdgrSwift` wraps it as `LdgrAmount.shown` with
a `NumberFormat` read once per locale from the platform's number formatter, and the app reaches
it only through `DisplayPrecisions`, which every screen already uses. Editable fields, stored
amounts and exports stay as they are. The register's search learns to read amounts in the same
format through an optional field on its query. See [research.md](research.md).

## Technical Context

**Language/Version**: Rust 1.100.1 (edition 2024, MSRV 1.95); Swift 6 / SwiftUI, Xcode 26

**Primary Dependencies**: `rust_decimal` (exact amounts), UniFFI (bindings), Foundation
`NumberFormatter` (reading the region's format only)

**Storage**: N/A (display only; no schema or format change)

**Testing**: `cargo test` (unit and proptest in `ldgr-core`, FFI tests), `swift test`
(`LdgrSwiftTests`), XCTest hosted (`ldgrTests`) and UI tests (`ldgrUITests`) on iOS Simulator
and macOS

**Target Platform**: iOS 26 and macOS 26 (one multiplatform app)

**Project Type**: mobile and desktop app over a shared Rust core

**Performance Goals**: no new cost per amount: one FFI call per shown amount, as today
(`format_amount`); the number format is read once per locale change instead of per call. N-09
list and report targets unchanged.

**Constraints**: exact decimal text only (N-08); no rounding beyond display precision (R-11);
`ldgr-core` stays free of platform I/O and WASM-compatible; every export inside the panic guard

**Scale/Scope**: 11 display surfaces (contract table), one FFI export added and one removed, two
FFI records extended, about 18 UI test expectations, one new UI test class

## Constitution Check

*GATE: Must pass before Phase 0 research. Re-check after Phase 1 design.*

| Principle (`.specify/memory/constitution.md`, AGENTS.md) | How this plan meets it | Status |
| --- | --- | --- |
| I. AGENTS.md governs | Spec Kit feature because it changes `ldgr.udl` and the `LdgrSwift` API (Spec-Driven Workflow) | Pass |
| II. Product truth and scope | Serves R-11, R-05, R-06, R-10, N-05, N-08, N-10; nothing from "Explicitly not in the alpha" | Pass |
| III. Approval gates | Spec accepted 2026-12-31; this plan awaits approval; implementation needs its own | Pass |
| IV. Evidence over claims | Verification table names a command per FR and SC; the VoiceOver pass is the owner's and stays Blocked until run | Pass |
| V. Git and tracker boundaries | Agents stage and propose commits only | Pass |
| VI. Specs are not releases | One `Changed` entry under `Unreleased` at implementation | Pass |
| Key Design Constraints 1, 2 | The rule is pure Rust in `ldgr-core` (no I/O, no new dependency); Swift only reads the platform's format | Pass |
| Conventions: decimals, amounts in text | `quantity` stays the one grammar; display and entry share separator rules | Pass |
| Conventions: UniFFI / Swift | `show_amount` runs in the panic guard; `LdgrAmount` stays static and nonisolated (no store access) | Pass |
| CI / Infrastructure | No workflow change; the aggregate `CI` job is untouched; the new UI test file is named after its class (`NumberFormatUITests.swift`) | Pass |

Re-checked after Phase 1 design: no change.

## Project Structure

### Documentation (this feature)

```text
specs/006-grouped-amounts/
├── spec.md
├── plan.md              # this file
├── research.md          # R1–R9
├── data-model.md        # NumberFormat, shown amount, register query
├── quickstart.md        # how to validate
├── contracts/
│   └── showing-amounts.md
├── checklists/
│   └── requirements.md
└── tasks.md             # /speckit-tasks
```

### Source Code (repository root)

```text
crates/ldgr-core/src/accounting/quantity.rs   # LocaleSeparators.minimum_grouping_digits, display_localized, tests
crates/ldgr-core/src/storage/register.rs      # RegisterQuery.search_separators, Search
crates/ldgr-ffi/src/ldgr.udl                  # show_amount (new), format_amount (removed), FfiNumberFormat, FfiRegisterQuery
crates/ldgr-ffi/src/lib.rs                    # exports, separators helper, tests
bindings/swift/Sources/LdgrSwift/LdgrClient.swift   # NumberFormat, LdgrAmount.shown, RegisterQuery.searchFormat
bindings/swift/Sources/LdgrFFI/ldgr.swift     # regenerated
bindings/swift/Tests/LdgrSwiftTests/LdgrSwiftTests.swift
apps/ios/ldgr/Sources/Services/LedgerModels.swift   # DisplayPrecisions.format, exact(_:), register query format
apps/ios/ldgr/Sources/Views/MainTabView.swift, Mac/MacRootView.swift   # inject the format for \.locale
apps/ios/ldgr/Sources/Views/Transactions/TransactionEditor.swift
apps/ios/ldgr/Sources/Views/Import/StatementImportView.swift
apps/ios/ldgr/Sources/Views/Commodities/CommoditiesView.swift
apps/ios/ldgrTests/AppTests.swift, DesignTextTests.swift, TransactionDraftTests.swift
apps/ios/ldgrUITests/ReportsUITests.swift, AccountsUITests.swift
apps/ios/ldgrUITests/NumberFormatUITests.swift      # new
CHANGELOG.md
```

**Structure Decision**: the existing layout. The rule goes in `ldgr-core`'s `quantity` module,
crosses the FFI as text, and the app changes only where amounts don't yet go through
`DisplayPrecisions`.

## Complexity Tracking

No violations.

## Architecture decisions

- None. Formatting in Rust follows AGENTS.md's existing "Amounts in text" convention and
  N-05 (research R1); no lasting trade-off beyond it.

## Data, security, and recovery design *(mandatory)*

- **Migrations and compatibility**: Unchanged: nothing persisted. `FfiNumberFormat` and
  `FfiRegisterQuery` gain fields with defaults, and the generated bindings and XCFramework are
  rebuilt together, as for every UDL change. `format_amount` and `LdgrAmount.display` are
  removed in the same change as their last callers.
- **Failure and interruption handling**: formatting holds no state. Unreadable amount text
  behaves as today (the caller shows the stored text); unusable separators fall back to the
  canonical format (research R3), so no amount disappears.
- **Security boundaries**: Unchanged: amounts cross the FFI as text in memory, as today. Nothing
  new is logged, stored, copied or sent (N-03). The register query's format carries separators
  only.
- **Unchanged guarantees**: stored amounts and the working-store schema; journal and CSV export
  (no number format reaches them); entry (`normalize_localized`, `localize`) and editable fields;
  balancing, reports and register totals (display only); the panic guard and `panic = "unwind"`.

## Verification *(mandatory)*

| Criterion | Command or procedure | Result | Evidence |
| --- | --- | --- | --- |
| FR-001 | `cargo test -p ldgr-core --all-features accounting::quantity`; `NumberFormatUITests` (de_DE, fr_FR, en_IN) | Pass | `shown_amounts_follow_the_number_format` (en_US, de_DE, fr_FR, en_IN, es_ES, pl_PL, de_CH, no grouping); `NumberFormatUITests` German, French and Indian tests passed on iOS Simulator and macOS (2026-12-31) |
| FR-002 | Review: every amount surface in the contract table calls `DisplayPrecisions`; `rg 'LdgrAmount\.(display\|localized)' apps/ios/ldgr/Sources` shows only editable fields | Pass | Every surface reads through `DisplayPrecisions` (contract table; `AmountText` and the list row fixed, Revisions 2); `rg` shows `LdgrAmount.localized` only in `TransactionDraft.swift` (editable fields); `format_amount` and `LdgrAmount.display` removed |
| FR-003 | Proptest round trip in `accounting::quantity` (shown → `normalize_localized` = rounded value); `ReportsUITests.testDisplayPrecisionOnlyRoundsWhatIsShown` | Pass | Proptest `shown_amounts_read_back_as_the_rounded_value`; `ReportsUITests.testDisplayPrecisionOnlyRoundsWhatIsShown` (Assets `55,183`, not `55,182`) on iOS and macOS |
| FR-004 | `accounting::quantity` negative and −0 cases; `ReportsUITests` liabilities | Pass | `quantity` cases `\u{2212}1,284.33`, −0.004 → `0.00`; hosted `testAmountsFollowTheOwnersNumberFormat`; `AccountsUITests` Visa `−1,284.33 USD` |
| FR-005 | Hosted `TransactionDraftTests` (field text per region, save unchanged) | Pass | Hosted `testUntouchedDraftsSaveUnchangedInEveryRegion` (four regions, fields never grouped, postings as stored); `NumberFormatUITests.testEditorFieldStaysUngrouped` (`1950,00`; Mac strip `−1.950,00 USD`) |
| FR-006 | `cargo test -p ldgr-core --all-features export` unchanged; review: no number format reaches export or storage | Pass | `cargo test -p ldgr-core --all-features` (774 passed, export tests unchanged); review: `show_amount` is display only, no number format reaches export, storage or sync |
| FR-007 | Owner VoiceOver pass (quickstart §5) | Blocked: owner's VoiceOver pass | Spoken labels read the shown text (T027 review); the VoiceOver pass on iPhone and Mac is the owner's (quickstart §5) |
| FR-008 | `cargo test -p ldgr-core --all-features storage::register`; `NumberFormatUITests` search | Pass | `search_reads_amounts_in_the_owners_number_format` (core), `register_search_reads_the_owners_number_format` (FFI), `testRegisterPagesWithRunningBalances` (swift test), `NumberFormatUITests.testSearchFindsTheAmountAsShown` on iOS and macOS |
| FR-009 | `NumberFormatUITests`; quickstart §6 screenshots | Pass | `NumberFormatUITests` (Reports, Accounts, register, transactions list, editor); `ReportsUITests`, `AccountsUITests`; import and export suites (T031) |
| SC-001 | `NumberFormatUITests` (four regions, with the US English suites) | Pass | `NumberFormatUITests` in de_DE, fr_FR, en_IN and the US English `ReportsUITests` / `AccountsUITests` on iOS and macOS |
| SC-002 | `NumberFormatUITests`: Checking's balance on Reports, Accounts, register, transactions | Pass | `testGermanAmountsReadTheSameOnEveryScreen`: Checking `4.820,15` on Reports, Accounts and the register; Rent `1.950,00` in the list (Revisions 4) |
| SC-003 | `cargo test -p ldgr-core --all-features export`; `ExportUITests` unchanged | Pass | `cargo test -p ldgr-core --all-features` export tests unchanged (774 passed); export takes no number format |
| SC-004 | Hosted `TransactionDraftTests` in four regions | Pass | Hosted `testUntouchedDraftsSaveUnchangedInEveryRegion` (en_US, de_DE, fr_FR, en_IN) |
| SC-005 | `NumberFormatUITests` register search | Pass | `NumberFormatUITests.testSearchFindsTheAmountAsShown` (`1,950.00` en_US, `1.950,00` de_DE) on iOS and macOS |
| SC-006 | Owner VoiceOver pass, US English, German, French | Blocked: owner's VoiceOver pass | Quickstart §5, US English, German and French, on iPhone and Mac |

## Revisions

### 2026-12-31 — during implementation

Found while implementing; none changes a maintainer decision.

1. **The editor's "board" is the editable amount field.** The big amount on the iPhone editor
   (`tx.amount`) and each posting's amount on the Mac (`tx.leg.N.amount`) are text fields, so
   FR-005 keeps them ungrouped (`1950,00`). The editor's read-only amounts are the inferred
   placeholder (`−1.950,00 inferred`) and the balance strip ("one amount inferred: −1.950,00
   USD"), and those follow the format. Spec User Story 2, scenario 1 ("the editor's board shows
   `1.950,00`") should read "the inferred amount and the balance strip show `1.950,00`";
   proposed for the maintainer to accept as a spec wording fix. `NumberFormatUITests` checks the
   field and, on the Mac, the strip.
2. **Two surfaces bypassed the environment.** `AmountText` defaulted to `DisplayPrecisions()`
   (the Commodities price rows) and the transactions list row read `store.displayPrecisions`;
   both now use the environment's precisions, so they follow the format.
3. **The true minus moved into the rule.** `display(precisions)` and spoken text now carry
   U+2212 too (to confirm in the VoiceOver pass that it reads as "minus"); `CommodityAmount.display` (no argument) stays the
   exact stored text, and `isNegative` recognises U+2212.
4. **SC-002 in the transactions list** compares Rent's amount (`1.950,00`), because the list
   shows each transaction's amount, not Checking's balance.
5. **`RegisterQuery`'s redacting `Debug` is unchanged**: it already omits the search, and
   separators aren't ledger data.

## Approval

| Date | Gate | Decision |
| --- | --- | --- |
| 2026-12-31 | Plan and tasks | Accepted by the maintainer as written |
| 2026-12-31 | Implementation | Authorized by the maintainer: all phases (Setup through Polish) |
