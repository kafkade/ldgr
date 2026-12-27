# Quickstart: validating the shared vault pilot

Runnable checks for [plan.md](plan.md); details are in [contracts/](contracts/) and
[data-model.md](data-model.md). Test names are the ones the plan's Verification table uses. All data is made
up: no real ledger, password or code is used anywhere.

## Prerequisites

- Rust toolchain from `rust-toolchain.toml`; network access the first time, to fetch kafkade-core `v0.2.0` from
  GitHub (then `Cargo.lock` pins it).
- macOS with Xcode 26 for the app checks. Before UI tests, check `ps` for other projects' `xcodebuild` runs and use
  a simulator no other project is driving (see `apps/ios/README.md`).
- For §5: the slowest iPhone iOS 26 supports (A13: iPhone 11 or iPhone SE, 2nd generation), signed for
  development.

## 1. Dependency and licences

```sh
cargo tree -p ldgr-ffi -i kafkade-crypt   # from git+https://github.com/kafkade/kafkade-core?tag=v0.2.0
cargo tree -p ldgr-ffi -i kafkade-store
cargo tree -p ldgr-ffi -d | grep -E '^rusqlite|^libsqlite3-sys' || echo "one rusqlite"
cargo deny --manifest-path crates/ldgr-ffi/Cargo.toml --locked check licenses
```

Expected: both crates from the tag, one `rusqlite` 0.44, licences pass (FR-001, FR-002).

## 2. Core and FFI

```sh
cargo test -p ldgr-core storage::schema::        # the migration set: create, progress, Ahead, unmarked
cargo test -p ldgr-ffi vault_                     # lifecycle, recovery, changes, remembered revision
cargo test -p ldgr-ffi refusal_                   # one test per row in FR-022, files hashed before and after
cargo test -p ldgr-ffi interrupted_               # fault injection after every write (SC-003)
cargo test -p ldgr-ffi v1_vault_is_left_alone     # SC-007
cargo test -p ldgr-ffi errors_carry_no_secrets    # SC-005
```

Expected: every test passes; the refusal tests print nothing secret; no test leaves files outside its temporary
directory.

## 3. Swift wrapper

```sh
(cd bindings/swift && ./build-xcframework.sh && swift test --filter Vault)
```

Expected: creation, the three unlocks, recovery with a new password, both changes and every new error case map as
in [contracts/ffi-vault.md](contracts/ffi-vault.md); redaction hides codes and keys.

## 4. App (iPhone Simulator and Mac)

```sh
cd apps/ios && xcodegen generate
xcodebuild test -project ldgr.xcodeproj -scheme ldgr -destination 'id=SIMULATOR_UDID' \
  CODE_SIGNING_ALLOWED=NO -only-testing:ldgrTests/AppTests -only-testing:ldgrUITests/VaultUITests
xcodebuild test -project ldgr.xcodeproj -scheme ldgr -destination 'platform=macOS,arch=arm64' \
  CODE_SIGN_IDENTITY=- CODE_SIGN_STYLE=Manual DEVELOPMENT_TEAM= \
  LDGR_MACOS_ENTITLEMENTS=ldgr-macos/ldgr-macos-adhoc.entitlements \
  -only-testing:ldgrTests/AppTests -only-testing:ldgrUITests/VaultUITests
cd ../.. && scripts/check-apple-artifacts.sh project
```

Expected (`VaultUITests`):

- `testCreateVaultThenUnlockAfterRelaunch`: the code shows 30 characters in six groups; a typo is refused with the
  C1 message; after relaunch the password unlocks.
- `testRecoverWithCodeAndSetNewPassword`: "Use Recovery Code", the code opens, the new-password screen comes first;
  after relaunch the old password fails, the new one and the code work (SC-001).
- `testChangePassword`, `testNewRecoveryCode`: Settings › Security; old credential refused afterwards.
- `testStoreProblems`: with each `LDGR_FIXTURE` (`v1-vault`, `damaged-library`, `needs-repair`, `newer-header`), the
  message in [contracts/vault-ui.md](contracts/vault-ui.md); reset only after typing RESET.

`AppTests`: the Keychain items' names and access flags; `LegacyCleanup` removes `vault-device-key-v1`.

## 5. Password hashing on devices (User Story 5)

```sh
cargo test -p ldgr-ffi --release key_header_unlock_baseline -- --ignored --nocapture   # host, 1 and 4 lanes
(cd bindings/swift && ./build-xcframework.sh --release)
cd apps/ios && TEST_RUNNER_LDGR_PERF=1 xcodebuild test -project ldgr.xcodeproj -scheme ldgr \
  -destination 'id=DEVICE_UDID' -only-testing:ldgrUITests/VaultPerformanceUITests
```

Expected: lines `VAULT create|unlock lanes=1|4 median=… max=… peak_mb=…` for 10 runs each, on the A13 iPhone and
on the Mac. Copy them, with the device model and OS version, into the kafkade-core report (SC-006). Without an A13
iPhone, record SC-006 as blocked.

## 6. Manual checks

1. On a device that still has a vault from the previous build: install this build; the "earlier test build"
   screen appears; compare the vault folder before and after (unchanged); reset; create a new vault (SC-007).
2. Turn Face ID on, change the password, relock: Face ID still unlocks. Re-enroll Face ID: the item stops working
   and the password still does.
3. File the kafkade-core report: timings (§5) and the special cases S1–S3 from [research.md](research.md), plus
   any found while implementing; link it from #455 (FR-024).
