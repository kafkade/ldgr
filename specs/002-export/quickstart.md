# Quickstart: validating plaintext export

Runnable checks for [plan.md](plan.md); details are in [contracts/](contracts/) and
[data-model.md](data-model.md). Test names are the ones the plan's Verification table uses.

## Prerequisites

- Rust toolchain from `rust-toolchain.toml`; macOS with Xcode 26 for the app checks.
- hledger 1.52 on `PATH` for the cross-check (`brew install hledger`); not needed in CI.
- Before UI tests, check `ps` for other projects' `xcodebuild` runs and use a simulator no other
  project is driving (see `apps/ios/README.md`).

## 1. Core: formats, round trip, selection, problems

```sh
cargo test -p ldgr-core export::ledger::           # renderer: journal and CSV rules, formula guard, quoting
cargo test -p ldgr-core storage::ledger_export::   # snapshot, selection, reconciliation, problems, round trip
```

Expected: the round-trip tests export each fixture in `tests/export/`, import it into a new vault
with the journal importer and find identical accounts, commodities, prices, transactions and
registers (SC-001, SC-009); selection tests match every reconciliation figure to
`storage::register` (SC-008); one test per problem kind returns no content.

## 2. hledger cross-check (one-time, not in CI)

```sh
cargo test -p ldgr-core --release hledger_cross_check -- --ignored --nocapture
```

Expected: for every fixture export, `hledger -f FILE check assertions` exits 0 and
`hledger -f FILE balance --flat --no-total` matches ldgr's balance sheet (whole ledger) or the
closing figures (selection); the test prints `hledger OK <fixture>` lines (SC-002, SC-009).

## 3. FFI and Swift wrapper

```sh
cargo test -p ldgr-ffi export_
(cd bindings/swift && ./build-xcframework.sh && swift test --filter Export)
```

Expected: export returns content or problems as in the contract; `cancel_export` during a large
export returns `Cancelled`; a lock during export returns `Cancelled`; no error message contains
ledger text.

## 4. N-09 export time (host)

```sh
cargo test -p ldgr-ffi --release export_performance_baseline -- --ignored --nocapture
```

Expected: prints the time to export the 50,000-transaction ledger as a journal and as CSV, and a
selection of one account over one year; each well under 10 s on the host (SC-006 is confirmed on
the owner's devices).

## 5. App: flow, cleanup, lock (iPhone Simulator and Mac)

```sh
cd apps/ios && xcodegen generate
xcodebuild test -project ldgr.xcodeproj -scheme ldgr -destination 'id=SIMULATOR_UDID' \
  CODE_SIGNING_ALLOWED=NO -only-testing:ldgrTests/ExportStagingTests -only-testing:ldgrUITests/ExportUITests
xcodebuild test -project ldgr.xcodeproj -scheme ldgr -destination 'platform=macOS,arch=arm64' \
  CODE_SIGN_IDENTITY=- CODE_SIGN_STYLE=Manual DEVELOPMENT_TEAM= \
  LDGR_MACOS_ENTITLEMENTS=ldgr-macos/ldgr-macos-adhoc.entitlements \
  -only-testing:ldgrTests/ExportStagingTests -only-testing:ldgrUITests/ExportUITests
```

Expected:

- `ExportStagingTests`: a staged file reads back `FileProtectionType.complete` (iPhone) and
  `isExcludedFromBackup`; `purge()` leaves the folder empty.
- `ExportUITests` (with `LDGR_EXPORT_DIR` and `LDGR_EXPORT_DEBUG`): the warning appears before
  anything else; cancel at warning, options and review leaves `export.debug.staging` at 0; a
  whole-ledger and a selected export save a file of the expected size; the reconciliation rows
  show the fixture's figures; lock during review closes the sheet with 0 staged files; with
  `LDGR_EXPORT_HOLD=1`, terminating and relaunching shows 0 staged files at the unlock screen
  (SC-004, SC-005).

## 6. Manual checks on the owner's devices

1. Export the real or dogfood ledger as a journal and CSV through the real Save to Files and save
   panel; open the CSV in Numbers and Excel (no cell evaluated as a formula, accented payees
   correct) and run `hledger -f FILE check assertions` (SC-002, SC-003).
2. Time the N-09 export in a release build on the iPhone and the Mac (SC-006).
3. Run `log stream --predicate 'subsystem == "com.kafkade.ldgr"' --level debug` during exports and
   check that no amount, account name, payee, note or tag appears (SC-007).
4. Read the updated privacy inventory and README paragraph (SC-010).
