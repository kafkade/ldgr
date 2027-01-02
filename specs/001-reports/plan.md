# Implementation Plan: Reports — balance sheet, income statement, net worth over time

**Branch**: None (Spec Kit's Git extension isn't installed; the maintainer manages branches) |
**Date**: 2026-12-14 | **Spec**: [spec.md](spec.md)

**Input**: Feature specification from `specs/001-reports/spec.md` (Accepted 2026-12-14,
D1 A, D2 A, D3 A, D4 A, D5 A, D6 C, D7 A, D8 A)

**Status**: Accepted

## Summary

Add a report engine to `ldgr-core` that computes a balance sheet at a date, an income
statement for a period, and a net worth series over stored rows, reusing the account tree's
hierarchy and the register's inference and exact per-commodity totals, with optional conversion
to one currency using the latest direct price on or before the valuation date. Expose it through
four new FFI calls and `LdgrClient`, retire the id-keyed `balance()` call, and replace the
Dashboard, Budget and Investments destinations with a Reports destination on iPhone and Mac.
Verify against independent fixtures (cross-checked once with hledger) and measure N-09 with a
host baseline plus a signed-device run.

## Technical Context

**Language/Version**: Rust 1.100.1 (edition 2024, MSRV 1.95); Swift 6.0 (app),
swift-tools 5.9 (`LdgrSwift`)

**Primary Dependencies**: `rust_decimal`, `rusqlite` (SQLCipher), UniFFI (`ldgr.udl`); SwiftUI
and Swift Charts (already used by the app). No new dependencies.

**Storage**: SQLCipher working store; read-only for this feature, no schema change
(`storage::schema::CURRENT_VERSION` stays 9)

**Testing**: `cargo test` (core and FFI, fixtures in `tests/reports/`, `proptest` for exact
multiplication), `swift test` (`LdgrSwift`), XCTest app-hosted and XCUITest on iOS Simulator and
macOS; hledger 1.52 for a one-time cross-check, not in CI

**Target Platform**: iOS 26 and macOS 26, one multiplatform SwiftUI target

**Project Type**: Mobile and desktop app over a shared Rust core (FFI)

**Performance Goals**: N-09: each report under 1 s with 50,000 transactions and 150,000
postings on the owner's devices; one store scan per report (research R3)

**Constraints**: exact decimals end to end (N-08); no plaintext side channels (N-03); offline
(N-04); no panics across the FFI and lock cancels reads (N-11); Rust owns accounting (N-05)

**Scale/Scope**: three reports, four FFI calls, one new core module, one Reports destination;
three destinations retired to dormant

No NEEDS CLARIFICATION items remain; research R1–R14 records each resolved unknown.

## Constitution Check

*GATE: Must pass before Phase 0 research. Re-check after Phase 1 design.*

| Principle / `AGENTS.md` section | How this plan complies | Result |
| --- | --- | --- |
| I. `AGENTS.md` governs | Plan follows the sections below; the preset's "no implementation details" rule yields to the required evidence (spec checklist note 1) | Pass |
| II. Product truth and scope | Traces to R-10, N-09 (J7, M1); live prices, lots, budgets, PDF stay out (release-alpha "not in the alpha") | Pass |
| III. Approval gates | Spec accepted 2026-12-14; this plan awaits approval; implementation needs separate authorization | Pass |
| IV. Evidence over claims | Verification table names a command per FR and SC; device-only checks are marked Blocked until run | Pass |
| V. Git and tracker boundaries | No Git writes; issues untouched | Pass |
| VI. Specs are not releases | Adds an `Unreleased` changelog entry only | Pass |
| Key Design Constraints 1 (no I/O in core) | Core reads through `rusqlite::Connection` like `storage::register`; no files or network | Pass |
| Key Design Constraints 2, 4 (Rust owns plaintext; no side channels) | All sums, inference, signs and conversion in Rust; Swift formats and computes calendar presets only; signposts carry static names | Pass |
| Key Design Constraints 5, 6 (atomic transactions; SQLite canonical) | Read-only; whole transactions folded | Pass |
| Conventions (Decimal, errors, UniFFI panic guard, amounts in text) | Exact strings over the FFI; new `checked_exact_mul`; new exports inside `with_store`; `thiserror` only | Pass |
| Apple build invariants | No change to SQLCipher linking, floors or vault lifecycle | Pass |
| Spec-Driven Workflow | FFI surface change and open trade-offs justify a Spec Kit feature; ADR-014 drafted as Proposed | Pass |
| CI / Infrastructure Dependency | No workflow change; the aggregate `CI` name unchanged | Pass |

Post-design re-check (after Phase 1): unchanged, all Pass. The one refinement found (research
R7, flags for amounts of unknown commodity) is within FR-005's intent and listed for approval.

## Project Structure

### Documentation (this feature)

```text
specs/001-reports/
├── plan.md              # This file
├── research.md          # Phase 0
├── data-model.md        # Phase 1
├── quickstart.md        # Phase 1
├── contracts/
│   ├── ffi-reports.md   # UDL and LdgrSwift API
│   └── reports-ui.md    # navigation, behavior, accessibility identifiers
├── checklists/requirements.md
└── tasks.md             # /speckit-tasks (not created here)
```

### Source Code (repository root)

```text
crates/ldgr-core/src/
├── accounting/quantity.rs          # + checked_exact_mul
├── storage/account_tree.rs         # extract shared hierarchy helper (no behavior change)
├── storage/reports.rs              # NEW: balance_sheet, income_statement, net_worth_series, valuation
└── storage/mod.rs                  # + pub mod reports
tests/reports/                      # NEW: fixture journals + expected values
crates/ldgr-ffi/src/
├── ldgr.udl                        # + report dictionaries and 4 calls; − balance, FfiBalanceEntry
└── lib.rs                          # exports in with_store; snapshot without balances; perf baseline
bindings/swift/
├── Sources/LdgrSwift/LdgrClient.swift   # report types and calls; − balance, BalanceEntry, snapshot.balances
└── Tests/LdgrSwiftTests/LdgrSwiftTests.swift
apps/ios/
├── project.yml                     # exclude Dashboard, Budget, Investments views
├── DORMANT.md                      # note the retired destinations and API
├── ldgr/Sources/Views/Reports/     # NEW: ReportsView, sections, net worth chart, controls
├── ldgr/Sources/Services/ReportsModel.swift, ReportPeriod.swift   # NEW
├── ldgr/Sources/Services/VaultDataStore.swift   # − balances, netWorthByCommodity, accountTypesByName
├── ldgr/Sources/Services/UITestHooks.swift      # + n09 fixture
├── ldgr/Sources/Views/MainTabView.swift, Mac/MacRootView.swift   # Reports, Transactions, Accounts
├── ldgr/Sources/Views/Accounts/AccountRegisterView.swift          # optional initial date range
├── ldgrTests/ReportPeriodTests.swift            # NEW
└── ldgrUITests/ReportsUITests.swift, ReportsPerformanceUITests.swift (NEW), LdgrUITestCase.swift, ScreenshotsUITests.swift
docs/adr/014-report-engine-and-valuation.md      # NEW, Proposed
CHANGELOG.md                                     # Unreleased entry
```

**Structure Decision**: The existing core → FFI → `LdgrSwift` → app layering; one new core
module beside the account tree and register, one new app destination.

## Complexity Tracking

No constitution violations.

## Architecture decisions

- [ADR-014: Report engine on stored rows and price valuation](../../docs/adr/014-report-engine-and-valuation.md)
  (Accepted 2026-12-15): app reports use a new engine over stored rows sharing the tree and register paths;
  `accounting::reports` stays for the dormant CLI; valuation uses the latest direct price on or
  before the valuation date; display signs and the "Net income, not closed" line are computed in
  Rust.

## Data, security, and recovery design *(mandatory)*

- **Migrations and compatibility**: Unchanged — no schema, vault, wrap, envelope, sync payload
  or backup change; `CURRENT_VERSION` stays 9. The FFI and `LdgrSwift` API change
  (`balance()` removed, report calls added) ships with the app in one build, so no
  compatibility shim is needed.
- **Failure and interruption handling**: Reports are read-only. Ledger problems become flags,
  never errors (research R7). A lock during a report makes the core stop at the next poll and the
  FFI return `Cancelled` with nothing read; the app tears down the unlocked UI, discarding the
  report and the in-memory target choice. Termination loses nothing.
- **Security boundaries**: Computation happens in Rust on the unlocked store; results cross the
  FFI as exact strings into the single-owner `LdgrClient` actor and the view model. `Debug`
  output of report types omits names and amounts. Signposts use static names. No disk caches,
  App Group, Spotlight, Handoff, state restoration or clipboard (N-03). No network (N-04).
- **Unchanged guarantees**: Account tree and register results (guarded by their tests after the
  hierarchy refactor); transaction writes and balancing; price storage; sync outbox (reports emit
  no events); panic guard and `panic = "unwind"`; SQLCipher keyed-open checks.

## Verification *(mandatory)*

Results recorded 2026-12-15; the commands are in [quickstart.md](quickstart.md).

| Criterion | Command or procedure | Result | Evidence |
| --- | --- | --- | --- |
| FR-001 | `cargo test -p ldgr-core --all-features storage::reports` | Pass | `balance_sheet_fixtures`, `balance_sheet_excludes_later_transactions_and_hides_zero_lines`, `inferred_amounts_count_like_the_register` (30 report tests passed, 2026-12-15) |
| FR-002 | `cargo test -p ldgr-core --all-features storage::reports` | Pass | `income_statement_inclusive_bounds`, `income_statement_empty_period_and_reversed_range` |
| FR-003 | `cargo test -p ldgr-core --all-features storage::reports` | Pass | `net_worth_series_fixtures`, `net_worth_two_years_monthly` (24 points, July carries June's price), `net_worth_point_equals_balance_sheet` (every point, three journals) |
| FR-004 | `cargo test -p ldgr-core --all-features storage::reports` | Pass | `classifies_by_stored_type` (name/type mismatch and mixed-type parent/child) |
| FR-005 | `cargo test -p ldgr-core --all-features storage::reports` | Pass | `unreadable_amount_flags_its_commodity_and_unknown_inference`, `uninferable_amount_flags_the_line`; hosted `ReportPeriodTests.testIncompleteValuesAreDescribedInWords` |
| FR-006 | `cargo test -p ldgr-core --all-features storage::reports`; `cargo test -p ldgr-core --all-features accounting::quantity` | Pass | `inexact_total_flags_only_that_commodity`, `valuation_inexact_product_is_flagged`; `exact_mul_detects_overflow_and_rounding`, proptest `exact_mul_agrees_with_integer_arithmetic`; UI `ReportsUITests.testInexactAmountIsFlagged` (iOS, Mac) |
| FR-007 | `cargo test -p ldgr-core --all-features storage::reports` | Pass | `valuation_latest_on_or_before_and_missing_prices` (native multi-commodity totals), `net_worth_two_years_monthly` (unconverted series) |
| FR-008 | `cargo test -p ldgr-core --all-features storage::reports` | Pass | `valuation_latest_on_or_before_and_missing_prices`, `valuation_before_the_first_price_is_not_converted`, `valuation_same_day_tie_and_deleted_prices`, `price_ties_use_instants_and_unusable_rows_are_skipped`, `valuation_income_statement_uses_period_end` |
| FR-009 | Same; `ReportsUITests.testValueInShowsPriceUsedAndMissingPrices` | Pass | Valuations asserted in core; UI shows "1 EUR = 1.08 USD" and "Not converted: FUND" (iOS, Mac) |
| FR-010 | Hosted `AppTests.testDisplayPrecisionOnlyChangesWhatIsShown`; `ReportsUITests.testDisplayPrecisionOnlyRoundsWhatIsShown`; reports format through the same `DisplayPrecisions` | Pass | With USD at 0 places (`precision` fixture), Assets shows 55183 (exact 55182.63 rounded once, not the rounded lines' 55182), net worth 53898 and Checking 4820 (iOS, Mac, 2026-12-31); core values are exact strings (`reports_cross_the_ffi_unchanged`) |
| FR-011 | Hosted `ReportPeriodTests` (5 + 1 tests); `cargo test -p ldgr-ffi reports` | Partial | Presets, leap day, time zones and `testCustomRangeOrder` pass; FFI `reports_refuse_invalid_input` (begin > end, bad interval, > 1,200 points). No UI test drives the custom date pickers (unreliable to automate); `reports.rangeError` untested in UI |
| FR-012 | `cargo test -p ldgr-core --all-features storage::reports` | Pass | `archived_accounts_count_and_deleted_transactions_do_not`, `deleted_account_with_live_postings_still_counts`, `historical_accounts_with_one_name_stay_distinct` |
| FR-013 | `cargo test -p ldgr-core --all-features storage::reports`; `cargo test -p ldgr-ffi reports`; `swift test`; hledger 1.52 | Pass | Core fixtures; `reports_cross_the_ffi_unchanged`; `testReportBalanceSheetIncomeStatementAndNetWorth`; hledger cross-check recorded in `single_commodity`, `valuation`, `two_years` headers and in `UITestHooks` (demo, reports) |
| FR-014 | `ReportsUITests.testReportRefreshesAfterEdit` | Pass | Adding 25.00 USD Checking → Groceries updates Assets to 55157.63 and net worth to 53873.30 (iOS, Mac) |
| FR-015 | `cargo test -p ldgr-ffi reports`; `swift test` | Pass | `reports_cancelled_on_lock`, `reports_read_before_a_lock_are_never_returned`, core `cancelled_reports_return_nothing`; Swift `testConcurrentCallsRacingALockNeverCrash` (balance sheets racing a lock end `cancelled`/`vaultLocked`, never unexpected) |
| FR-016 | Code review; `log stream` per quickstart §6 | Partial | Review (T066): no logging or persistence of report data; signposts and the Debug-only `reports.debug.shown` marker carry no amounts or names. `log stream` on a device not run |
| FR-017 | Review; UI tests | Pass | Report code calls no network API; all report UI tests run against a local fixture vault |
| FR-018 | `ReportsUITests.testReportsPassAccessibilityAudit`; manual VoiceOver | Partial | iOS: a filtered audit gate passes on each report after fixes (status strip label, 44 pt "Show all", Muted contrast on Ledger Ground); clipped/inaccessible-text hits (chart axis text, a fully drawn name) and contrast under the tab bar or the scroll edge effect above it are attached, not failing. Mac: no audit (#451): every finding was advisory, all on system-drawn parts (sidebar, pop-up menus, date stepper, chart axis bins), and it exhausted hosted runners' memory. Manual VoiceOver pass open (T067) |
| FR-019 | See SC-005 | Fail (first report after unlock); Blocked (iPhone) | See SC-005 |
| FR-020 | `xcodegen generate`; `scripts/check-apple-artifacts.sh project`; search | Pass | Project check ok; no `balance(` / `netWorthByCommodity` in compiled sources; `testBalanceSheetIsTheFirstScreen` |
| FR-021 | `ReportsUITests.testLineOpensRegister`, `testParentShowsOwnPostings` | Pass | Leaf opens its register for the report dates; a parent's context menu opens its own postings in the period (Rent, not November's Movers or the sub-account's bill) (iOS, Mac) |
| SC-001 | `cargo test -p ldgr-core --all-features storage::reports` | Pass | All fixtures exact (30 tests) |
| SC-002 | `cargo test -p ldgr-core --all-features storage::reports` | Pass | `valuation_latest_on_or_before_and_missing_prices`, `valuation_before_the_first_price_is_not_converted`: missing prices only under `not_converted`, `partial` set |
| SC-003 | `cargo test -p ldgr-core --all-features storage::reports`; `ReportsUITests.testInexactAmountIsFlagged` | Pass (engine); UI accepted as is | Engine: `unreadable_…` and `uninferable_…` (balance sheet, income statement valued in USD), `inexact_total_flags_only_that_commodity` return flagged results, never errors. UI: only an inexact balance sheet is shown; the maintainer accepted this for T057 on 2026-12-31 (Revisions 2026-12-31) |
| SC-004 | `cargo test -p ldgr-core --all-features storage::reports` | Pass | `balance_sheet_invariant` over three journals and dates, native and USD |
| SC-005 | Host: `cargo test -p ldgr-ffi --release report_performance_baseline -- --ignored --nocapture`. App: `TEST_RUNNER_LDGR_PERF=1 … ReportsPerformanceUITests` (release XCFramework) | **Fail** (first report after unlock, Simulator and Mac); Blocked (iPhone) | Host 2026-12-15: balance sheet 137 ms, one-year income statement 13 ms, 10-year net worth 137–139 ms. App, first unanswered request → update committed (diagnostic, not frame-presented): iOS Simulator cold and process-cold balance sheet 2368/2376 ms, warm 161–167 ms, income 23–31 ms, net worth 198–263 ms; Mac (ad-hoc signed Debug Swift, release Rust) cold 408 ms, process-cold 2143 ms, warm 168–189 ms, income 28–44 ms, net worth 185–255 ms. The first report waits behind the unlock-time `VaultDataStore.reload` (`snapshot()` of all 50,000 transactions on the client's serial actor), whose revision bump reloads the report; see Revisions 2026-12-15. Owner's iPhone unavailable |
| SC-006 | `ReportsUITests.testBalanceSheetIsTheFirstScreen` | Pass | Balance sheet is the first screen after unlock (iOS, Mac) |
| SC-007 | Manual VoiceOver; `ScreenshotsUITests` (light, dark, large text) | Partial | Screenshots reviewed (T065); accessibility audit passes; manual VoiceOver pass open (T067) |

CI: the change touches `crates/`, `bindings/swift` and `apps/ios`, so every gating job runs; no
workflow change.

## Revisions

### 2026-12-14 — after independent review (GPT-6.2 Sol, round 1)

Verified against the code before adopting; none changes a maintainer decision.

1. **R4 exact multiplication**: `Decimal::checked_mul` can round even when the scale sum is
   ≤ 28 (oversized coefficient). `checked_exact_mul` multiplies the coefficients in 256 bits,
   sheds only exact trailing zeros and checks the 96-bit and scale limits; tested against an
   independent integer oracle. (Done in T004–T005.)
2. **R1 hierarchy**: `account_tree` merges by name before assigning types, and remote account
   apply doesn't enforce the name/type match. Reports build one hierarchy **per stored type**
   inside `storage::reports`; `account_tree` is left unchanged (T006 dropped). A mixed-type
   parent/child fixture is added to T020.
3. **R3 series**: running section totals can mark a commodity inexact when the per-account
   balance sheet wouldn't. The series keeps one posting scan but snapshots **per-account**
   totals at each point and reduces them with the same function the balance sheet uses, so
   each point equals the balance sheet's net worth including flags.
4. **D8 once**: the equity section's total includes "Net income, not closed" exactly once
   (with its flags and conversion). The invariant is asserted on the returned report:
   per complete, exact commodity, assets − liabilities − equity (incl. D8) = 0 in display signs.
5. **One buildable cutover**: removing `balance()` also touches `HomeView` (compiled, unused),
   `LedgerSnapshot` in `LdgrClient.snapshot()`, `VaultDataStore`, and Swift snapshot tests;
   T013–T016 land together, with the XCFramework regenerated. T018 starts as a loader shell.
6. **Fixtures**: the journal importer rejects ambiguous transactions and duplicate same-day
   prices, so the test harness (T003) seeds those states directly in the store with fixed ids
   and timestamps. Price selection excludes deleted rows first and orders same-day rows by
   `modified_at`, then id.
7. **Lock and redaction**: every new export checks the lock generation after mapping its
   result (as `account_tree` does); price loading and point snapshots poll for cancellation;
   all report types redact `Debug` (Rust) and description/reflection (Swift).
8. **Coverage**: FR-014 is tied to `VaultDataStore.revision` (reports and the value-in menu
   reload on any write); test names and filters in the Verification table are aligned with the
   tasks (Swift tests are named `testReport…`); targets are validated with
   `commodities::validate_symbol`. Drill-down supports an upper bound only (balance sheet) and
   passes descendant ids for implicit parents. N-09 device timing measures request to rendered
   content, cold and warm, with individual timings recorded.

### 2026-12-15 — implementation review (GPT-6.2 Sol, rounds 2–5)

Findings verified against the code and fixed; tests added for each. Behavior the maintainer
should know about:

1. **Converted totals**: summed exactly in any order (`checked_exact_sum`); a value whose
   amounts are all missing or inexact has no converted figure (never `0`).
2. **One read per report**: accounts, prices and postings are read in one SQLite read
   transaction (or the caller's), so a concurrent write is never half-seen.
3. **Historical accounts**: a soft-deleted account still referenced by live postings is
   shown with " (deleted)" after its name and counted, so the books still balance; each is keyed by its
   id and never merges with another account.
4. **Prices**: unusable rows (unreadable, zero or negative, bad date) are skipped; same-day
   ties compare the modification instant, then the id.
5. **Lock**: every report export checks the lock after mapping its result (tested with a
   hook there); price loading and each net worth point poll for cancellation.
6. **Redaction**: generated `LdgrFFI` report records are redacted in a hand-written
   `Redaction.swift`.

### 2026-12-15 — Reports UI and its review (GPT-6.2 Sol, rounds 6–10)

The screen follows layout A, chosen by the maintainer. Changes the review prompted:

- Revision 9: **Drill-down**: a line opens the register only when the register shows exactly its
   figure: an account with no sub-accounts in the report, with the shown report's dates.
   A parent folds open, and offers "Show own postings" (context menu, VoiceOver action).
   Historical (deleted) accounts don't open a register.
- Revision 10: **The board's equation** (− and =) is drawn only when every figure is complete and on one
  basis; the strip reports omissions anywhere in the report, not only in the headline.
- Revision 11: **Net worth**: unknown points break the line instead of being bridged; native zeros are
  plotted; commodities differ by dash pattern; in value-in mode the table shows native
  amounts and each row's prices.
- Revision 12: **N-09 measurement**: signposts end "shown" per load once drawn, "discarded" otherwise;
  device acceptance is timed from the UI test observing the report (T062).

### 2026-12-15 — verification (#440, #386; GPT-6.2 Sol review)

- **T057 deviation**: no app write path stores an uninferable or unreadable amount (every
  FFI write runs `check_balanced`, journal import refuses ambiguity; sync apply would keep
  such rows, but the alpha app has no transport). The UI test covers the *inexact* flag
  (`testInexactAmountIsFlagged`, an overflowing total) through the same flag view; the
  *incomplete* wording is covered by a hosted test. Showing an incomplete flag in a UI test
  needs either a prepared vault in the Debug hook or a public `ReportValue` initializer (an
  `LdgrSwift` API change); left for the maintainer.
- **N-09 timing** is read in the app through a Debug-only, opt-in marker (`LDGR_PERF=1`,
  `reports.debug.shown`, no amounts): from the first request not yet answered (a replaced
  load doesn't restart it) to the main-queue turn after the update that shows the report —
  diagnostic, not a frame-presented signal. XCUITest's observed times (≈2–8 s, mostly its own
  waits) are reported but bound nothing.
- **N-09 finding (open)**: warm reports take 23–263 ms, but the first report after unlock
  takes ≈2.1–2.4 s on the N-09 ledger. At unlock `MainTabView` / `MacRootView` call
  `VaultDataStore.reload`, a `snapshot()` of every transaction across the FFI on the
  client's serial actor; the report queues behind it and is reloaded by its `revision` bump.
  The report engine isn't the cost (host 137 ms). Fixing it changes the app's data loading
  (paging the transaction list or not snapshotting at unlock), outside this spec; it also
  bears on N-09's 100 ms list target. Proposed as a follow-up for #386.
- **Accessibility fixes**: the status strip reads "Report status: …"; "Show all" has a 44 pt
  hit area; `LedgerMuted` light is #676E7C (was #6B7280, 4.47:1 on Ledger Ground, now 4.7:1).

### 2026-12-31 — closing #440

- **T057**: the maintainer accepted the current coverage (the inexact flag in the UI on iOS
  and macOS, the incomplete wording in a hosted test) instead of a Debug-only export that writes
  an unbalanced transaction or public report initializers in `LdgrSwift`; both would have
  needed a spec of their own. An incomplete amount can't be stored through the alpha app; the
  first path that can is sync apply, so the end-to-end UI test belongs to that work
  (#376/#377).
- **FR-010**: `ReportsUITests.testDisplayPrecisionOnlyRoundsWhatIsShown` runs the reports on
  the demo ledger with USD at 0 places (`LDGR_FIXTURE=precision`) and shows that each figure
  is its exact total rounded once (Assets 55183, where the rounded lines add up to 55182).

### 2027-01-02 — the audit on iPhone only (#451)

- **FR-018**: `testReportsPassAccessibilityAudit` runs on iPhone only, as the export audit does
  (spec 002, plan Revision 13). On the Mac every finding was advisory, so it checked nothing, and
  a Mac audit grows testmanagerd from about 1 GB to 4 GB for minutes: on 7 GB hosted runners the
  tests after it ran under memory pressure that killed Automation Mode.

## Approval

| Date | Gate | Decision |
| --- | --- | --- |
| 2026-12-14 | Plan | Accepted by the maintainer as written (including research R7 line-level flag for amounts of unknown commodity and R9 removal of `balance()`); report mockups are produced at the implementation step before UI work. ADR-014 not accepted with the plan; stays Proposed. Implementation not yet authorized. |
| 2026-12-14 | Implementation | Authorized by the maintainer; mockups via /frontend-design and /impeccable; independent review via /rubberduck |
| 2026-12-15 | ADR-014 | Accepted by the maintainer |
| 2026-12-31 | T057 | Maintainer accepted the current coverage (option A); the end-to-end incomplete-flag UI test moves to the sync work |
