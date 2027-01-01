# Quickstart: validating the Departure Board Dashboard

How to prove spec 008 works. The expected figures are in
[contracts/ffi-dashboard.md](contracts/ffi-dashboard.md) (demo ledger, today 2026-12-05) and
the screen's identifiers in [contracts/dashboard-ui.md](contracts/dashboard-ui.md).

## Prerequisites

- A macOS host with Xcode 26+ and the pinned Rust toolchain (`rust-toolchain.toml`).
- No other project's `xcodebuild` UI run in progress: `ps aux | grep -c "[x]codebuild test"`
  should print 0. Keep hands off the keyboard and mouse while Mac UI tests run.

## 1. Core and FFI

```sh
cargo test -p ldgr-core --all-features dashboard
cargo test -p ldgr-ffi dashboard
cargo clippy -p ldgr-core --all-features --all-targets -- -D warnings
cargo clippy -p ldgr-ffi -p uniffi-bindgen --all-targets -- -D warnings
cargo fmt -p ldgr-core -p ldgr-ffi -p uniffi-bindgen -- --check
```

Expected: the demo-ledger oracle matches, and the month-line invariants, flags, commodity
choice, no-Checking, archived-Checking, future-posting and first-of-month cases pass.

N-09 baseline (release build, prints timings):

```sh
cargo test -p ldgr-ffi --release dashboard_performance_baseline -- --ignored --nocapture
```

Expected: under 1 s on the owner's Mac for 50,000 transactions.

## 2. Swift package

```sh
(cd bindings/swift && ./build-xcframework.sh && swift test)
```

Expected: the `Dashboard` mapping test passes.

## 3. App

```sh
(cd apps/ios && xcodegen generate) && scripts/check-apple-artifacts.sh project
cd apps/ios
xcodebuild test -project ldgr.xcodeproj -scheme ldgr \
  -destination 'platform=iOS Simulator,name=iPhone 17' \
  -only-testing:ldgrUITests/DashboardUITests
LDGR_MACOS_ENTITLEMENTS=ldgr-macos/ldgr-macos-adhoc.entitlements \
  xcodebuild test -project ldgr.xcodeproj -scheme ldgr -destination 'platform=macOS' \
  -only-testing:ldgrUITests/DashboardUITests
```

Expected, on both platforms:

- After unlock, the Dashboard shows net worth `53,898.30 USD` and the change `+1,375.58 USD`.
- The chart is titled "Checking through December", labelled "Lowest 4,820.15 · Dec 1", with
  today marked.
- The Next due board shows its empty state.
- Recent shows four rows, Trader Joe's first.
- The tiles show Checking, Savings, Brokerage and Visa (`−1,284.33 USD`).
- A new vault shows `dashboard.empty`. `LDGR_FIXTURE=no-checking` shows `dashboard.noChecking`.

Then rerun the classes whose landing screen changed: `ReportsUITests`, `NumberFormatUITests`,
`ScreenshotsUITests` (opt-in) and `VaultUITests`.

Accessibility audit (iOS only):

```sh
xcodebuild test -project ldgr.xcodeproj -scheme ldgr \
  -destination 'platform=iOS Simulator,name=iPhone 17' \
  -only-testing:ldgrUITests/DashboardUITests/testDashboardPassesAccessibilityAudit
```

## 4. Manual checks

- **Screenshots (SC-004).** Run `TEST_RUNNER_LDGR_SCREENSHOTS=1 xcodebuild test …
  -only-testing:ldgrUITests/ScreenshotsUITests`, export the attachments with `xcresulttool`, and
  compare the Dashboard (light, dark, large text, Mac and iPhone) with `r4-forecast.html`. The
  maintainer records the verdict.
- **VoiceOver.** On the simulator and the Mac: the chart's summary, then each day; the change
  in words; each tile and row as one element.
- **Lock.** Lock while the Dashboard loads, then unlock. No earlier figures flash.
- **App N-09 timing.** `TEST_RUNNER_LDGR_PERF=1 xcodebuild test …
  -only-testing:ldgrUITests/ReportsPerformanceUITests` with a release XCFramework. The
  `N09 dashboard` line must be under 1 s.
- **Future-dated transactions.** Add a transaction dated next month. It leads Recent but
  changes neither net worth, the change nor the line. The Accounts screen, which sums every
  date, may then differ from its tile (research R5).
