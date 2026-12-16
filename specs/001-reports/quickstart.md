# Quickstart: validating reports

**Feature**: [spec.md](spec.md) · **Contracts**: [contracts/](contracts/) ·
**Data model**: [data-model.md](data-model.md)

How to prove the feature works. The plan's Verification table records each command's
result and the tests that ran.

## Prerequisites

- Rust toolchain from `rust-toolchain.toml`; macOS with Xcode 26+ and XcodeGen for the app.
- Optional, for the one-time cross-check only: hledger 1.52 (`brew install hledger`).
- For N-09 acceptance: the owner's signed iPhone and Mac (blocked until then; see #388 for the
  signed-device pattern).

## 1. Core engine against reference fixtures (SC-001, SC-002, SC-003, SC-004)

```sh
cargo test -p ldgr-core --all-features storage::reports
cargo test -p ldgr-core --all-features accounting::quantity   # checked_exact_mul
cargo test -p ldgr-core --all-features storage::account_tree  # refactor keeps behavior
```

Expected: every fixture in `tests/reports/` matches its expected-values file exactly; missing
prices appear only under `not_converted` with `partial` set; uninferable and overflow fixtures
render with flags; the balance-sheet invariant holds per commodity.

## 2. hledger cross-check (once, when fixtures change)

For fixtures inside the journal subset (`docs/journal-subset.md`), compare with hledger:

```sh
hledger -f tests/reports/single_commodity.journal bse --end 2026-02-01 --flat   # --end is exclusive
hledger -f tests/reports/single_commodity.journal is -b 2026-03-01 -e 2026-04-01 --flat
hledger -f tests/reports/valuation.journal bs -X USD --end 2026-02-16 --flat
hledger -f tests/reports/two_years.journal bs -X USD -M -b 2025-01-01 -e 2027-01-01 --flat
```

Each journal's header lists the commands it was checked with. The UI test fixtures in
`apps/ios/ldgr/Sources/Services/UITestHooks.swift` were checked the same way.

Expected: the same per-account figures as the expected-values files (hledger shows liabilities
and income with the same display signs). Record differences, if any, in the fixture's header
with the reason (for example D1's direct-price-only rule).

## 3. FFI and Swift wrapper

```sh
cargo test -p ldgr-ffi reports
(cd bindings/swift && ./build-xcframework.sh && swift test --filter Reports)
```

Expected: the FFI returns the engine's values unchanged (amount strings, flags, order); bad
dates, `begin > end`, an unknown interval and too many points are `InvalidInput`; a lock
requested during a report returns `Cancelled` and nothing read; no `balance()` remains.

## 4. App

```sh
cd apps/ios && xcodegen generate
xcodebuild test -scheme ldgr -destination 'id=SIMULATOR_UDID' CODE_SIGNING_ALLOWED=NO \
  -only-testing:ldgrUITests/ReportsUITests -only-testing:ldgrTests/ReportPeriodTests
xcodebuild test -scheme ldgr -destination 'platform=macOS,arch=arm64' \
  CODE_SIGN_IDENTITY=- CODE_SIGN_STYLE=Manual DEVELOPMENT_TEAM= \
  LDGR_MACOS_ENTITLEMENTS=ldgr-macos/ldgr-macos-adhoc.entitlements \
  -only-testing:ldgrUITests/ReportsUITests
```

Expected on the `demo` fixture: Reports is the first destination; the balance sheet shows the
demo ledger's expected balances; the income statement for a known month matches; valuing in a
currency shows a converted total, the price used, and a "Not converted" group for a commodity
without a price; a custom range with start after end shows `reports.rangeError`; selecting an
account opens its register limited to the report's dates. Check `ps` for other projects'
`xcodebuild` UI runs first (shared simulators and `testmanagerd`).

## 5. N-09 performance (SC-005, D6 = C)

Host baseline (regression reference, not a gate):

```sh
cargo test -p ldgr-ffi --release report_performance_baseline -- --ignored --nocapture
```

Expected: printed timings for the balance sheet, a one-year income statement and a 10-year
monthly net worth series valued in USD, each well under 1 s on a development Mac.

Device acceptance (owner's signed iPhone and Mac, release XCFramework):

```sh
TEST_RUNNER_LDGR_PERF=1 xcodebuild test -scheme ldgr -destination 'id=DEVICE_UDID' \
  -only-testing:ldgrUITests/ReportsPerformanceUITests -resultBundlePath /tmp/perf.xcresult
```

Expected: every sample's in-app time (request to report drawn, the `report.*` signpost
interval, plan Revision 12) is under 1 s; the test fails otherwise and prints each sample with
the UI test's observed time beside it. `apps/ios/README.md` (Report performance) has the
details. Until this runs on both devices, SC-005 stays "Blocked: needs signed device run".

## 6. Privacy and accessibility spot checks (FR-016, FR-018)

- `log stream --predicate 'subsystem BEGINSWITH "com.kafkade.ldgr"'` while opening each report:
  no amounts, account names or commodities appear.
- VoiceOver pass on each report on iPhone and Mac: every figure, flag and chart point is read
  meaningfully (SC-007). Screenshots in light, dark and large text via `ScreenshotsUITests`.
