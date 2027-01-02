# Quickstart: validating spec 010

How to check each part once it is built. Commands run from the repository root unless a block says otherwise. Mac UI
tests: check `ps` for other `xcodebuild` runs first, and keep hands off the keyboard and mouse while they run.

## Part A: kafkade-core v0.4.2 (User Story 6)

```sh
grep -n 'v0.4.2' Cargo.toml                      # three kafkade-* crates
grep -n 'exactVersion: 0.4.2' apps/ios/project.yml
cargo test -p ldgr-ffi vault::                   # creation, interruption and unlock tests
```

Expected: every creation interruption point leaves nothing, or a library with its name and remembered revision that
the next creation clears ([contracts/vault-create.md](contracts/vault-create.md)); no test refers to
`create schema written`.

Upgrade check (manual, SC-007 and User Story 6 scenario 1): on the simulator, create a vault with the `main` build and
load the demo ledger; install this build; unlock with the password, then the recovery code, then Face ID. Same
transactions, balances and settings.

## Part B: versions on every local write

```sh
cargo test -p ldgr-core storage::revisions
cargo test -p ldgr-core storage::schema          # step 2 applies to a step-1 store; step 1 unchanged
cargo test -p ldgr-core sync::changes            # pinned content encodings per kind
```

Expected: every writer in the plan's map records one revision per change, with the right parents; an existing item's
first edit names its root ([data-model.md](data-model.md)).

## Part C: merging, conflicts, resolutions, rules

```sh
cargo test -p ldgr-core --test sync_devices      # User Stories 1–5, every delivery order, and interruption_* (SC-005)
```

Expected: each fixture ends with identical projections, `item_state` and flags on every simulated device, in every
order (SC-001 to SC-004). Fixture names map to scenarios, for example `us2_edit_edit_same_transaction`,
`us4_delete_vs_edit`, `us4_rename_collision`, `us3_opposing_resolutions`.

## Part D: reads, FFI and the app

```sh
cargo test -p ldgr-core storage::reports storage::register storage::dashboard storage::account_tree
cargo test -p ldgr-ffi
(cd bindings/swift && ./build-xcframework.sh && swift test)
(cd apps/ios && xcodegen generate)
scripts/check-apple-artifacts.sh project
```

Expected: figures that include a conflicted or flagged item say `unresolved`; others don't
([contracts/ffi.md](contracts/ffi.md)). The app builds without the old sync views.

Export warning (D5): with the Debug hook `LDGR_FIXTURE=conflicts`, open Settings › Export…; the warning names the
open conflicts.

Performance (SC-006):

```sh
(cd bindings/swift && ./build-xcframework.sh --release)
cd apps/ios && TEST_RUNNER_LDGR_PERF=1 TEST_RUNNER_LDGR_PERF_CONFLICTS=10 xcodebuild test -scheme ldgr \
  -destination 'id=SIMULATOR_UDID' -only-testing:ldgrUITests/ReportsPerformanceUITests
cargo test -p ldgr-core --release storage::revisions::tests::local_edit_timing -- --ignored --nocapture
```

Expected: the `N09 …` lines stay within N-09's budgets; the edit timing prints a median no more than 20% above the
same test on `main`.

## Part E: the old model removed (D2)

```sh
cargo build && cargo test
cargo test -p ldgr-cli -p ldgr-server -p ldgr-wasm --all-features     # the Dormant job
cargo clippy -p ldgr-core --all-features --all-targets -- -D warnings
cargo clippy -p ldgr-ffi -p uniffi-bindgen --all-targets -- -D warnings
grep -rn 'server-sync\|LDGR_SERVER_SYNC\|sync_events\|sync_conflicts' crates apps bindings --include=*.rs --include=*.swift --include=*.toml --include=*.yml
```

Expected: everything builds and passes; the last command finds only the step-2 migration that drops the old tables.

## Every part

```sh
cargo test -p ldgr-core --all-features && cargo test -p ldgr-ffi -p uniffi-bindgen
cargo fmt -p ldgr-core -p ldgr-ffi -p uniffi-bindgen -- --check
npx markdownlint-cli2
cargo deny --manifest-path crates/ldgr-ffi/Cargo.toml --locked check licenses
```
