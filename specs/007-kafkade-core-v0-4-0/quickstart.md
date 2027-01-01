# Quickstart: validating the move to kafkade-core v0.4.0

## 1. Rust

```sh
cargo test -p ldgr-core --all-features && cargo test -p ldgr-ffi -p uniffi-bindgen
cargo clippy -p ldgr-core --all-features --all-targets -- -D warnings
cargo clippy -p ldgr-ffi -p uniffi-bindgen --all-targets -- -D warnings
cargo fmt -p ldgr-core -p ldgr-ffi -p uniffi-bindgen -- --check
cargo test -p ldgr-cli -p ldgr-server -p ldgr-wasm --all-features
cargo deny --manifest-path crates/ldgr-ffi/Cargo.toml --locked check licenses
```

Expected: every vault test passes, including the new ones: a second process (`kafkade_testkit::child`) holding the
vault open makes a reset fail as busy, and one creating at a path makes a second creation there fail as busy, files
byte-identical afterwards; creating over an existing vault keeps today's conflict (SC-002); a vault-key unlock
refusing an altered header and raising the remembered revision for a newer one (SC-003); a hot journal over a library
that is newer once rolled back, refused with only the rollback applied (SC-004).

## 2. Swift package and app

```sh
(cd bindings/swift && ./build-xcframework.sh && swift test)
(cd apps/ios && xcodegen generate)
scripts/check-apple-artifacts.sh project
# iOS Simulator and macOS (apps/ios/README.md): hosted tests, then
#   -only-testing:ldgrUITests/VaultUITests -only-testing:ldgrUITests/PrivacyUITests
#   -only-testing:ldgrUITests/ReportsUITests -only-testing:ldgrUITests/AccountsUITests
```

Expected: all pass on both platforms (SC-001).

## 3. Nothing of ldgr's own is left (SC-005)

```sh
rg -n 'OPEN_LOCK|CREATE_LOCK|OpenLease|CreationLock|\.open\.lock|\.create\.lock' crates apps bindings docs AGENTS.md
rg -n 'SecItemCopyMatching|SecItemDelete|kSecMatchLimitAll' apps/ios/ldgr/Sources   # only dormant server credentials
rg -n 'PrivacyCover' apps/ios
rg -n 'current_exe' crates/ldgr-ffi/src
```

Expected: no matches, apart from the dormant server-credential functions and historical specs.

## 4. Privacy cover (manual, iOS Simulator)

1. Open a transaction sheet, then the app switcher: the cover hides the sheet.
2. With auto-lock at its shortest, leave the app past the limit, record the screen, and come back: the unlock screen
   appears with no frame of ledger content (research R10).

## 5. Pilot report

`specs/003-shared-vault-pilot/pilot-report.md` lists S1–S19 with what replaced each, what was answered in
kafkade-core's docs, and what stays open (SC-006).
