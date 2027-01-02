# Implementation Plan: Departure Board Dashboard

**Branch**: `008-departure-board-dashboard` | **Date**: 2027-01-01 | **Spec**: [spec.md](spec.md)

**Input**: Feature specification from `specs/008-departure-board-dashboard/spec.md` (accepted
2027-01-01; D1–D3 = A, D4 = A, D5 = B)

## Summary

The Dashboard returns as the first destination on iPhone and Mac, built to the chosen
"Departure Board" sketch with only the alpha's data. The hero card shows:

- net worth at today, per commodity;
- its exact change since the end of last month;
- the Checking account's end-of-day balances through the month as a solid step line, with
  today marked in ember and the lowest day labelled.

Below the hero come an empty navy "Next due" board, the five most recent transactions (the
Transactions list's row) and account tiles.

One new read-only core function, `storage::dashboard`, computes every figure from one
snapshot. It is exported as `dashboard(today)` and `LdgrClient.dashboard`, so accounting
stays in Rust (P1; [research.md](research.md) R1). The app adds a `DashboardModel`, a
rewritten `DashboardView` with a Swift Charts line, and navigation wiring. It also adds a Mac
toolbar Search that focuses the Transactions search field, UI tests and a fixture, and drops
the old dormant Dashboard. Nothing is stored.

## Technical Context

**Language/Version**: Rust 1.100.1 (edition 2024, MSRV 1.95); Swift 6 / SwiftUI, Xcode 26

**Primary Dependencies**: `rust_decimal`, `chrono` (civil dates), UniFFI. Swift Charts for the
line (already used by `NetWorthReportView`). No new dependency.

**Storage**: SQLCipher working store, read only. No schema or format change.

**Testing**: `cargo test` (ldgr-core unit tests, ldgr-ffi tests, an `#[ignore]` N-09
baseline), `swift test` (`LdgrSwiftTests`), XCTest UI tests (`ldgrUITests`) on the iOS
Simulator and macOS

**Target Platform**: iOS 26 and macOS 26 (one multiplatform app)

**Project Type**: mobile and desktop app over a shared Rust core

**Performance Goals**: the Dashboard is complete in under 1 s with 50,000 transactions (N-09
reports budget), measured in Rust and in the app

**Constraints**: exact amounts end to end (N-08); accounting in Rust (N-05); no plaintext side
channels (N-03); no meaning by colour alone (N-10); the One Board Rule (DESIGN.md)

**Scale/Scope**: 1 core module, 1 FFI export with 4 records, 1 client method, 1 new model and
view, 2 navigation shells, 1 UI test class, 1 fixture, about 4 adjusted UI test classes

## Constitution Check

*GATE: Must pass before Phase 0 research. Re-check after Phase 1 design.*

| Principle (`.specify/memory/constitution.md`, AGENTS.md) | How this plan meets it | Status |
| --- | --- | --- |
| I. AGENTS.md governs | A Spec Kit feature by the maintainer's choice. It now also adds an `ldgr.udl` export and `LdgrSwift` API, which needs one anyway | Pass |
| II. Product truth and scope | Serves R-10, R-06, R-11, N-03, N-08, N-09, N-10. Recurring transactions and forecasts stay out (OD-4) | Pass |
| III. Approval gates | Spec accepted 2027-01-01. Plan approved 2027-01-01 (P1 = A). Implementation needs its own authorization | Pass |
| IV. Evidence over claims | The Verification table names a command per FR and SC. VoiceOver and the screenshot verdict are the maintainer's and stay Pending until done | Pass |
| V. Git and tracker boundaries | Agents stage and propose commits only | Pass |
| VI. Specs are not releases | One `Added` entry under `Unreleased` at implementation. The Reports entry's "Reports replace the Dashboard…" is reworded | Pass |
| Key Design Constraint 1 | `storage::dashboard` does no I/O beyond the store, has no new dependency, and stays WASM-compatible | Pass |
| Key Design Constraint 2 / N-05 | Net worth, the change, daily balances, the low point and the commodity choice are computed in Rust. Swift only lays them out (R1, R7) | Pass |
| Key Design Constraint 4 / N-03 | Nothing persisted. No widgets, Spotlight or Handoff. The privacy cover is unchanged | Pass |
| Conventions: decimals | `Decimal`, exact sums. Swift uses `Double` only for chart geometry; text is always the exact string (R7) | Pass |
| Conventions: UniFFI / Swift | `dashboard` runs in `with_store` inside the panic guard, on the owner actor. The lock generation and session checks are as for reports | Pass |
| Conventions: commodities | Every amount goes through `DisplayPrecisions` (spec 006 FR-009) | Pass |
| CI / Infrastructure | A new `DashboardUITests.swift` named after its class. Its audit test is skipped in `test-app.sh` and listed in `ci.yml`'s *Accessibility audits* step. The aggregate `CI` job is unchanged, so there's no `required_status_checks` change | Pass (flagged) |

Re-checked after Phase 1 design: no change. P1 = A is what makes Key Design Constraint 2 pass.

## Project Structure

### Documentation (this feature)

```text
specs/008-departure-board-dashboard/
├── spec.md
├── plan.md              # this file
├── research.md          # R1–R10
├── data-model.md        # Dashboard, MonthLine, Tile, DashboardModel
├── quickstart.md        # how to validate
├── contracts/
│   ├── ffi-dashboard.md # ldgr.udl export, LdgrSwift API, demo oracle
│   └── dashboard-ui.md  # layout, actions, identifiers, empty states
├── checklists/
│   └── requirements.md
└── tasks.md             # /speckit-tasks
```

### Source Code (repository root)

```text
crates/ldgr-core/src/storage/
├── dashboard.rs          # NEW: Dashboard, MonthLine, Tile; dashboard(conn, today, cancelled) + tests
├── reports.rs            # expose the net worth reduction and tree order to dashboard (pub(super))
└── mod.rs                # pub mod dashboard
crates/ldgr-ffi/src/
├── ldgr.udl              # FfiDashboard* records; dashboard(today)
└── lib.rs                # export in with_store + hooks; FFI test; #[ignore] dashboard_performance_baseline
bindings/swift/
├── Sources/LdgrSwift/LdgrClient.swift   # Dashboard* types; dashboard(today:session:)
└── Tests/LdgrSwiftTests/                # mapping test
apps/ios/
├── project.yml                          # drop the Views/Dashboard/** exclude
├── DORMANT.md                           # the Dashboard row: no longer dormant
├── ldgr/Sources/Services/DashboardModel.swift       # NEW
├── ldgr/Sources/Services/UITestHooks.swift          # LDGR_FIXTURE=no-checking; dashboard.debug.shown (LDGR_PERF)
├── ldgr/Sources/Views/Dashboard/DashboardView.swift # REWRITTEN (old view and its TransactionRow removed)
├── ldgr/Sources/Views/Dashboard/DashboardChart.swift # NEW: Swift Charts line + AXChartDescriptor
├── ldgr/Sources/Views/Dashboard/NextDueBoard.swift  # NEW: the empty Next due board
├── ldgr/Sources/Views/Accounts/AccountListView.swift # add-account request (empty state)
├── ldgr/Sources/Views/MainTabView.swift             # .dashboard first/default; actions
├── ldgr/Sources/Views/Mac/MacRootView.swift         # .dashboard first/default; Search, New; inspector select
├── ldgr/Sources/Views/Transactions/TransactionListView.swift # search focus request (Mac)
└── ldgrUITests/
    ├── DashboardUITests.swift           # NEW
    ├── ReportsUITests.swift, NumberFormatUITests.swift, ScreenshotsUITests.swift,
    │   ReportsPerformanceUITests.swift  # open Reports explicitly; Dashboard screenshots; N09 dashboard
    └── LdgrUITestCase.swift             # only if a helper is needed
.github/scripts/test-app.sh              # skip testDashboardPassesAccessibilityAudit
.github/workflows/ci.yml                 # list it in Accessibility audits
DESIGN.md, .impeccable/design-full.md, .impeccable/design.json  # the Dashboard is built; Next due board
CHANGELOG.md                             # Unreleased › Added
```

**Structure Decision**: this follows the existing split (core → FFI → LdgrSwift → app), with
reports-style code placed next to `storage::reports`.

## Complexity Tracking

None. There are no constitution violations.

## Architecture decisions

- None needs an ADR. P1 applies the existing rule that accounting lives in Rust to one screen
  and sets no new lasting trade-off.

### P1: A core `dashboard` function and FFI export

- **Options**:
  - **A:** one read-only core function and FFI export that returns every figure from one
    snapshot.
  - **B:** compose the existing `balanceSheet` and `register` calls in Swift and subtract with
    `Decimal`.
  - **C:** add only an exact-subtraction FFI helper and keep the rest in Swift.
- **Recommendation**: A. B and C put accounting arithmetic in Swift (against N-05 and Key
  Design Constraint 2), read several snapshots that can disagree, and cost more round trips at
  N-09 scale. See [research.md](research.md) R1.
- **Status**: Decided 2027-01-01 by the maintainer: A. Spec Revisions 1 applied.

## Data, security, and recovery design *(mandatory)*

- **Migrations and compatibility**: Unchanged. The feature only reads, with no schema, key,
  vault or sync format touched. The `ldgr.udl` addition is additive: the app and the
  XCFramework ship together.
- **Failure and interruption handling**:
  - **Lock.** A lock during `dashboard` returns `Cancelled`/`VaultLocked` and nothing read
    (`s.check()` before returning). `DashboardModel` drops results from an older request or
    session and clears itself on those errors.
  - **Bad data.** Ledger data never fails the call; problems arrive as flags or line gaps.
  - **Other errors.** Shown as an `EmberMessage`, keeping the last figures until the next
    reload.
- **Security boundaries**: the figures cross the FFI as exact strings within the process, like
  every report. Nothing is logged: core `Debug` omits names and amounts, and signposts carry no
  data. The `dashboard.debug.shown` element is `#if DEBUG` and `LDGR_PERF` only, with no
  amounts.
- **Unchanged guarantees**:
  - The vault, the keys, the lease, the privacy cover.
  - Reports' behaviour and its figures.
  - The Transactions list, the inspector and the register, apart from the Mac search-focus
    request.
  - The exports.

## Verification *(mandatory)*

| Criterion | Command or procedure | Result | Evidence |
| --- | --- | --- | --- |
| FR-001 | `DashboardUITests` (iOS, macOS): after unlock `dashboard.hero` shows before any tap; tab or sidebar order Dashboard, Transactions, Accounts, Reports; `ReportsUITests` passes after opening Reports | Pass | `testDemoDashboardAfterUnlock` shows `dashboard.hero` with no tap on iOS and macOS; both full suites passed with Reports opened explicitly |
| FR-002 | `cargo test -p ldgr-core --all-features dashboard` (net worth equals `balance_sheet` at today, flags included); `DashboardUITests` reads `53,898.30 USD` | Pass | Core `net_worth_equals_the_balance_sheet` (equal `ReportValue`, flags included); FFI oracle `53898.30 USD`; iOS `dashboard.netWorth` "53,898.30 USD" |
| FR-003 | Core tests: the change per commodity, union of commodities, flags from either side, zero kept; `DashboardUITests` reads `+1,375.58 USD` | Pass | Core change tests (union, zero kept, flags, inexact); FFI `1375.58 USD`; iOS "up 1,375.58 USD this month", and "+1,375.58 USD" shown |
| FR-004 | Core tests: `days` invariants, opening, carry-forward, nothing after today, future postings ignored, first of month; `DashboardUITests` chart title and accessibility summary; screenshot review | Pass | Core month-line tests (invariants, carry-forward, first of month, future postings, incomplete gap); iOS chart summary "Opened the month at 3,358.15 USD; today 4,820.15 USD". Screenshot review pending (SC-004) |
| FR-005 | Core test: lowest is the minimum of days, earliest on a tie, opening excluded; `DashboardUITests` reads "Lowest 4,820.15 · Dec 1" | Pass | Core `the_lowest_day_is_the_earliest_minimum_and_ignores_the_opening`; iOS summary "lowest 4,820.15 USD on Dec 1" |
| FR-006 | `DashboardUITests` with `LDGR_TODAY=2026-12-05`: `dashboard.date` reads "December · day 5" | Pass | iOS `dashboard.date` reads "Dec 5, 2026" (spoken) with `LDGR_TODAY=2026-12-05`; shown as "December · day 5" |
| FR-007 | `DashboardUITests`: `dashboard.nextDue.empty` shown, no rows; review: one board per screen | Pass | iOS `testNextDueIsEmptyInTheAlpha`; `NextDueBoard` is the only `LedgerBoard` on the screen |
| FR-008 | Core test: Recent order and limit; `DashboardUITests`: four rows, Trader Joe's first; opening a row shows its form (iOS) or inspector (Mac); "All transactions" opens Transactions | Pass | Core `recent_lists_five_newest_and_skips_deleted`; `testRecentAndTiles` on iOS (form) and macOS (inspector), All transactions opens Transactions |
| FR-009 | Core test: tiles in tree order, ledger signs, archived and zero excluded; `DashboardUITests`: four tiles, Visa `−1,284.33 USD`, a tile opens its register | Pass | Core tile tests; `testRecentAndTiles` on iOS and macOS: Visa "−1,284.33 USD", Checking opens its register |
| FR-010 | `DashboardUITests`: a new vault shows `dashboard.empty` with its two actions and no figures | Pass | `testNewVaultShowsOnlyTheEmptyState` on iOS and macOS (Add Account opens `accountForm.name`) |
| FR-011 | Core test: no asset "…:Checking" or only an archived one gives `month = None`; `DashboardUITests` with `LDGR_FIXTURE=no-checking` shows `dashboard.noChecking` and net worth | Pass | Core followed-account tests; `testNoCheckingAccount` on iOS and macOS |
| FR-012 | Review against DESIGN.md (tabular figures, true minus, ink, no red or green, ember only for today); screenshots | Partly | `ScreenshotsUITests.testDashboardScreens` on iOS (light, dark, largest text, empty, no Checking): tabular figures, true minus, ink amounts, Ember only on today; after fixing clipped chart labels (Revisions 6). Mac screenshots and the maintainer's review pending |
| FR-013 | `DashboardUITests.testDashboardPassesAccessibilityAudit` (iOS); VoiceOver pass on the simulator and the Mac (maintainer); largest-text screenshots | Partly | iOS `testDashboardPassesAccessibilityAudit` passed; VoiceOver pass on the simulator and the Mac is the maintainer's |
| FR-014 | `DashboardUITests`: add a transaction, return, and the figures change; lock and unlock show no earlier figures; core lock test (`Cancelled`) in `ldgr-ffi` | Partly | iOS `testDashboardFollowsLedgerChanges` (net worth 53,873.30, chart today 4,795.15 after a 25 USD purchase); FFI `dashboard_cancelled_on_lock_and_never_returns_an_earlier_read`. The UI lock step was left out (Revisions 4) |
| FR-015 | `cargo test -p ldgr-ffi --release dashboard_performance_baseline -- --ignored --nocapture`; `ReportsPerformanceUITests` N09 dashboard line | Partly | Rust release baseline: 168 ms and 165 ms (owner's Mac, 50,000 transactions). App N-09 case (`ReportsPerformanceUITests`) not run |
| FR-016 | The `DashboardUITests` run on iOS and macOS, locally and in CI | Pass | `DashboardUITests`: 7 passed on iOS (with the audit), 7 on macOS (with Search and New) |
| FR-017 | `DashboardUITests` (macOS): `dashboard.search` selects Transactions with its search field focused (typing filters); `dashboard.new` opens the New Transaction sheet | Pass | `testMacSearchAndNewTransaction` on macOS: Search focuses the Transactions field (typing "Rent" filters), New opens the sheet |
| SC-001 | `DashboardUITests` asserts the oracle; `ReportsUITests` (Assets `55,182.63`, net worth) and `AccountsUITests` (Checking `4,820.15`, Visa `−1,284.33`) assert the same figures on their screens | Pass | The `DashboardUITests` oracle equals the figures `ReportsUITests` and `AccountsUITests` assert; all passed on iOS and macOS |
| SC-002 | FR-001 evidence | Pass | As FR-001 |
| SC-003 | FR-015 commands on the owner's Mac and the iPhone Simulator; real iPhone waits for #358 | Partly | Rust baseline 168 ms on the owner's Mac; app timings and the iPhone Simulator run not yet done; a real iPhone waits for #358 |
| SC-004 | `ScreenshotsUITests` Dashboard shots compared with `r4-forecast.html`; the maintainer records a verdict | Pending | iOS screenshots taken; regenerate them with `TEST_RUNNER_LDGR_SCREENSHOTS=1 xcodebuild test … -only-testing:ldgrUITests/ScreenshotsUITests` (`apps/ios/README.md`). The maintainer's comparison with `r4-forecast.html` and the Mac screenshots are open |
| SC-005 | `testDashboardPassesAccessibilityAudit` on iOS: no findings except known tab-bar-edge contrast false positives | Pass | `testDashboardPassesAccessibilityAudit` on iOS: no findings after the 44 pt link fix; text scrolled under the navigation bar is ignored as a bar effect (Revisions 4) |

## Revisions

1. **Spec revision** (approved 2027-01-01 with P1 = A; applied to spec.md). In spec
   Assumptions, replace "Net worth and balances come from the existing report and register
   functions. No new core function, stored data or preference is needed." with "Net worth and
   balances come from one new read-only core function, exported to the app, which computes them
   as the report engine does. No stored data or preference is needed." No requirement
   changes.
2. **Spec revision** (approved by the maintainer 2027-01-01, from `/speckit-analyze` finding
   F2; applied to spec.md). The edge case "Checking holds several commodities" now matches
   research R4: the declared commodity; without one, the most postings this month, then the
   opening balance's commodity, then the first by symbol. No requirement changes.
3. **Analysis remediations** (2027-01-01, `/speckit-analyze` findings E1–E3, U1–U4, F1, F3,
   C1; the maintainer asked to apply them all):
   - the chart starts at the opening balance (R7, the chart contract, T014);
   - a zero change is unsigned (data model, contract, T010, T015);
   - "All transactions" on both platforms (contract, T019);
   - the Next due board is its own file (`NextDueBoard.swift`, T023, placed by T024);
   - the empty state's Add Account opens the add form through a new optional request on
     `AccountListView` (T008, T024);
   - tree order comes from the exposed `hierarchy` (T003);
   - the task citations and test assertions are completed (T012, T016, T018), and SC-001's
     procedure names the cross-screen tests.

4. **Implementation notes** (2027-01-01, `/speckit-implement`):
   - The raw `FfiDashboard*` records are redacted in `bindings/swift/Sources/LdgrFFI/Redaction.swift`, like the report records (not in the plan; N-03).
   - `Dashboard` (Swift) isn't `Equatable`, because `Transaction` isn't (the contract allowed it).
   - The change is spoken with the commodity symbol ("up 1,375.58 USD this month"), not the currency's name.
   - `testDashboardFollowsLedgerChanges` leaves out the lock and unlock step: the toolbar's Lock button has no identifier to drive it. The FFI lock test and `DashboardModel`'s session checks cover FR-014's lock part.
   - The shared audit helper (`LdgrUITestCase.audit`) now also ignores contrast hits on text scrolled up under the status and navigation bars, as it already did for the bars' edge effects.
   - `ReportsPerformanceUITests` samples the Dashboard cold after unlock, and the balance sheet when Reports first opens; `ReportsUITests.testBalanceSheetIsTheFirstScreen` is now `testBalanceSheetOfTheDemoLedger`.

5. **Review fix** (2027-01-01, code review of the implementation): on the Mac, a Recent row opened before the Transactions list had read the store showed an empty inspector. `TransactionInspectorModel.select`/`open` take the `Transaction` the Dashboard already has (also kept for the unsaved-changes prompt and used by Revert), and `refresh` closes a selection it can't find only when `VaultDataStore.transactionsAreCurrent`. Verified by `testRecentAndTiles` and `TransactionsUITests` on macOS.

6. **Screenshot fixes** (2027-01-01): the first iOS screenshots showed the "Lowest …" label clipped at the chart's leading edge, the month's last day cut to "D", and, at the largest text size, "Today" over the chart's title. The annotations now fit inside the plot, the last day's label is anchored at the trailing edge, and at accessibility sizes the chart is taller with headroom above the plot.

7. **CI fix** (2027-01-01, PR #483, Apple (macOS)): `testRecentAndTiles` timed out waiting for the Visa tile on the hosted runner. After another section has been shown, a scroll sent to the window (`LdgrUITestCase.reveal` on the Mac) moves the Dashboard 0 pt, so its lazily built tiles, below the 1024×674 window, never appeared; reproduced locally. The Dashboard tests now scroll the Dashboard's own content on the Mac. While diagnosing, returning to the Dashboard also showed "Loading…" and lost its figures, because `DashboardModel` lived in the view; the shells (`MainTabView`, `MacRootView`) now own it, as the UI contract requires (later reloads keep the last figures), and `testRecentAndTiles` asserts it.

## Approval

| Date | Gate | Decision |
| --- | --- | --- |
| 2027-01-01 | Plan | Approved by the maintainer, with P1 = A (Revisions 1 applied to the spec). |
| 2027-01-01 | Implementation | Authorized by the maintainer (`/speckit-implement`). |
