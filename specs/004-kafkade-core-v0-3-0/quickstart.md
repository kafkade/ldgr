# Quickstart: validating the move to kafkade-core v0.3.0

Runnable checks for [spec 004](spec.md). Expected results are in the
[plan's verification table](plan.md#verification-mandatory).

## Prerequisites

- macOS with Xcode 26+, the pinned Rust toolchain (`rust-toolchain.toml`), and network access to fetch
  kafkade-core's `v0.3.0` tag.
- Branch `004-kafkade-core-v0-3-0` with the implementation in place.

## 1. Versions

```sh
grep -n 'kafkade-core' Cargo.toml apps/ios/project.yml
cargo tree -p ldgr-ffi -e normal,dev | grep -E 'kafkade-(crypt|store|testkit)'
```

Every line names `v0.3.0` / `0.3.0`; none names `0.2`.

## 2. Rust checks (as CI)

```sh
cargo test -p ldgr-core --all-features && cargo test -p ldgr-ffi -p uniffi-bindgen
cargo clippy -p ldgr-core --all-features --all-targets -- -D warnings
cargo clippy -p ldgr-ffi -p uniffi-bindgen --all-targets -- -D warnings
cargo fmt -p ldgr-core -p ldgr-ffi -p uniffi-bindgen -- --check
cargo deny --manifest-path crates/ldgr-ffi/Cargo.toml --locked check licenses
cargo test -p ldgr-cli -p ldgr-server -p ldgr-wasm --all-features
cargo test -p ldgr-ffi --features server-sync   # the dormant second-device stand-in
```

The new and changed tests by name:

```sh
cargo test -p ldgr-ffi vault::tests::interrupted_creation_after_every_step
cargo test -p ldgr-ffi vault::tests::creation_leftovers_are_removed_by_exact_name
cargo test -p ldgr-ffi vault::tests::a_foreign_store_appearing
cargo test -p ldgr-ffi vault::tests::refusal_l27_wal_with_a_stray_journal
cargo test -p ldgr-ffi vault::tests::refusal_l28_an_open_library_keeps_its_locks
cargo test -p ldgr-ffi vault::shared_checks
```

## 3. The FFI didn't change

```sh
git diff --exit-code main -- crates/ldgr-ffi/src/ldgr.udl bindings/swift/Sources
```

## 4. Apple

```sh
(cd bindings/swift && ./build-xcframework.sh && swift test)
(cd apps/ios && xcodegen generate)
scripts/check-apple-artifacts.sh manifests && scripts/check-apple-artifacts.sh project
```

Then on iPhone Simulator and the Mac: create a ledger, lock, relaunch, unlock with the password, add an account, lock
and unlock again. `VaultUITests` covers the same journey:

```sh
(cd apps/ios && xcodebuild test -project ldgr.xcodeproj -scheme ldgr \
  -destination 'platform=macOS,arch=arm64' -only-testing:ldgrUITests/VaultUITests \
  CODE_SIGN_IDENTITY=- CODE_SIGN_STYLE=Manual DEVELOPMENT_TEAM= \
  LDGR_MACOS_ENTITLEMENTS=ldgr-macos/ldgr-macos-adhoc.entitlements)
```

## 5. Creation time (SC-002)

On the same Mac, on `main` (v0.2.2) and then on this branch:

```sh
cargo test -p ldgr-ffi --release vault_creation_write_baseline -- --ignored --nocapture
```

Compare the `VAULT write median=` lines; this branch's is within 10% of `main`'s. On `main` the test doesn't exist:
add it there temporarily (plan Revision 1).
