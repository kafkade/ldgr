---

description: "Tasks for 003-shared-vault-pilot: adopt kafkade-core's Protected key header and safe store"
---

# Tasks: Adopt kafkade-core's Protected key header and safe store (Phase 1 pilot)

**Input**: Design documents from `specs/003-shared-vault-pilot/` ([plan.md](plan.md), [spec.md](spec.md),
[research.md](research.md), [data-model.md](data-model.md), [contracts/ffi-vault.md](contracts/ffi-vault.md),
[contracts/vault-ui.md](contracts/vault-ui.md), [quickstart.md](quickstart.md), [mockups/](mockups/),
[ADR-016](../../docs/adr/016-adopt-shared-kafkade-vault-format.md))

**Prerequisites**: The plan and its refinements 1–6 need the maintainer's approval (plan Approval), and
implementation needs separate authorization. These tasks follow the plan as drafted.

**Tests**: Included. The spec requires them (FR-022, SC-002, SC-003, SC-005) and the plan's Verification table
names each one; write each test before its implementation and see it fail.

**Organization**: Grouped by user story in priority order: US1 (create and unlock, P1), US2 (recover with the
code, P1), US4 (never replaced, P1), US3 (change password or code, P2), US5 (measure and report, P2). US4 comes
after US2 because its refusal tests use the unlock paths both build.

**Rule for every task (FR-001, FR-004)**: use kafkade-core's types and functions for anything they cover; never
copy, reimplement or wrap their format logic in ldgr. If a task can't be done that way, stop and propose a plan
revision.

## Format: `[ID] [P?] [Story] Description`

- **[P]**: Can run in parallel (different files, no dependencies on incomplete tasks)
- **[Story]**: The spec user story (US1…US5)
- Paths are from the repository root

## Path Conventions

- Core: `crates/ldgr-core/src/`
- FFI: `crates/ldgr-ffi/src/ldgr.udl`, `crates/ldgr-ffi/src/lib.rs`, `crates/ldgr-ffi/src/vault.rs` (new)
- Swift package: `bindings/swift/Sources/LdgrSwift/`, `bindings/swift/Sources/LdgrFFI/`,
  `bindings/swift/Tests/LdgrSwiftTests/`
- App: `apps/ios/ldgr/Sources/`, `apps/ios/ldgrTests/`, `apps/ios/ldgrUITests/`

---

## Phase 1: Setup (Shared Infrastructure)

**Purpose**: The dependency, the new module and the test harness.

- [x] T001 Add `kafkade-crypt` and `kafkade-store` to the root `[workspace.dependencies]` in `Cargo.toml` from `{ git = "https://github.com/kafkade/kafkade-core", tag = "v0.2.0", version = "0.2.0" }`; add `kafkade-crypt` to `crates/ldgr-core/Cargo.toml` (feature `passphrase`), `kafkade-store` to `crates/ldgr-core/Cargo.toml` under the `sqlite` feature, and both to `crates/ldgr-ffi/Cargo.toml` with `kafkade-store`'s `sqlcipher` feature; update `Cargo.lock`; run quickstart §1 (one `rusqlite` 0.44, licences pass) (research R1) (verified: kafkade-core tag v0.2.0 (542b1b29) in Cargo.lock; one rusqlite 0.44; cargo deny check licenses ok; argon2/blake2 opt-level 3 in dev)
- [x] T002 Create `crates/ldgr-ffi/src/vault.rs` (`mod vault;` in `crates/ldgr-ffi/src/lib.rs`) with module docs stating the library files of `data-model.md` Library, the creation protocol (research R3), the three unlocks (R4), the remembered revision (R5) and the change protocol (R6), the app id `ldgr` as a `kafkade_crypt::AppId` constant, and the provider (`Provider::CommonCrypto` on `cfg(target_vendor = "apple")`, `Provider::OpenSsl` elsewhere) (verified: vault.rs with module docs, APP_ID, PROVIDER, HASHING = HashingSettings::DEFAULT)
- [x] T003 [P] Add the test harness in `crates/ldgr-ffi/src/vault/tests.rs` (`#[cfg(test)]`): a temporary vault directory, made-up passwords and the name "Test Vault", a helper that hashes every file in the directory (names and SHA-256) for before/after comparison, a `#[cfg(test)]` fault-injection point `fail_after(Step)` in `vault.rs` covering every write in creation and in a change (research R14), and a helper that searches a string for the test's password, recovery code and key bytes (verified: vault/tests.rs harness: file hashes, fail_after/crash_after, leaks(), library templates)

---

## Phase 2: Foundational (Blocking Prerequisites)

**Purpose**: Schema runner, password rule, file layout and store state, the session, errors, the FFI and Swift
surface, and the Keychain items. No user story can start before this phase is done.

- [x] T004 Write `migration_set_creates_schema`, `ahead_is_too_new` and `unmarked_is_refused` in `crates/ldgr-core/src/storage/schema.rs` tests, then replace the `schema_version` loop with one `kafkade_store::MigrationSet` named `ldgr`, step 1 = today's schema at version 9 plus the `key_header_state` table and minus `schema_version` (`data-model.md` Schema, Remembered revision.Database); keep `storage::schema::initialize` as the entry point calling `migrate`, add `check_progress` for open; rewrite the existing schema tests against the runner (D2, research R10) (verified: schema.rs: migration_set_creates_schema, ahead_is_too_new, unmarked_is_refused, key_header_state_holds_one_revision_and_a_16_byte_commit, released_steps_never_change passed)
- [x] T005 [P] Write `new_password_checks_policy_then_format` in `crates/ldgr-core/src/crypto/passphrase.rs` tests (weak, 11-character, 1,025-byte and decomposed-Unicode passwords), then add `crypto::passphrase::new_password(text, vault_name) -> Result<kafkade_crypt::NewPassword, PassphraseError>` that runs ldgr's `zxcvbn` policy first and `NewPassword::new` second (research R9; FR-006) (verified: new_password_checks_policy_then_format passed)
- [x] T006 Write `store_state_classifies_files` in `crates/ldgr-ffi/src/vault/tests.rs` (every row of `data-model.md` Library.Store state, including v1 files and a newer `KHDR`), then implement the library paths and `store_state` / `unsupported_reason` in `crates/ldgr-ffi/src/vault.rs` without a key; a newer header is detected with `KeyHeader::read` returning `Unsupported` (research R2) (verified: store_state_classifies_files passed)
- [x] T007 Write `remembered_revision_refuses_older` and `remembered_copies_are_repaired` in `crates/ldgr-ffi/src/vault/tests.rs`, then implement the remembered-revision logic in `crates/ldgr-ffi/src/vault.rs`: read and write `key_header_state` (`data-model.md` Remembered revision.Database), take the higher of the database and Keychain copies (Remembered revision.Keychain), refuse equal revisions with different commits, and call `KeyHeader::check_not_older` with a `kafkade_crypt::Remembered` (research R5; FR-014) (verified: remembered_revision_refuses_older, remembered_copies_are_repaired, refusal_k5_rolled_back passed)
- [x] T008 Define the session in `crates/ldgr-ffi/src/lib.rs`: replace the old vault session with `data-model.md` Session.vault_key, Session.library_id, Session.header_revision, Session.unlocked_by, Session.must_set_password and Session.connection; keep the lock generation, `request_lock` / `finish_lock` and the panic guard; `request_lock` also discards `data-model.md` Pending attempts.PendingCodeChange; while Session.must_set_password is true every ledger call returns `VaultLocked` except `vault_name` (plan refinement 6) (verified: session holds the vault key; must_set_password gates ledger calls; request_lock discards a pending code change)
- [x] T009 Add the error variants and records of `contracts/ffi-vault.md` to `crates/ldgr-ffi/src/ldgr.udl` and `LdgrError` in `crates/ldgr-ffi/src/lib.rs` (`RecoveryCodeTypo`, `RecoveryCodeCheck`, `RecoveryCodeNewerApp`, `RecoveryCodeDoesntOpen`, `RolledBack`, `StoreDamaged`, `StoreMismatch`, `StoreNeedsRepair`, `StoreBusy`, `StoreUnsafe`; `FfiRemembered`, `FfiUnlocked`, `FfiPendingCode`, `FfiUnsupportedReason`; `FfiPendingVault.recovery_code`; `FfiStoreState` without `LegacyPlaintext`), and one mapping each from `kafkade_crypt::CryptError`, `kafkade_crypt::CodeError` and `kafkade_store::OpenError` / `StoreError` as research R7 tabulates; messages carry no secret (verified: UDL errors and records per contracts/ffi-vault.md; mappings from CryptError, CodeError, OpenError, StoreError)
- [x] T010 Remove `open`, `open_with_session_key`, `export_session_key`, `needs_migration`, `migrate`, `migrate_with_session_key` from `crates/ldgr-ffi/src/ldgr.udl` and `crates/ldgr-ffi/src/lib.rs`, delete `crates/ldgr-ffi/src/migrate.rs` and its tests, remove ldgr's own `open_encrypted_db` / `key_db` / `apply_key` guard (replaced by `kafkade-store`, FR-004), and move `kdf_params`, `export_pending_batch` and `ingest_batch` to proc-macro exports behind `server-sync` in `crates/ldgr-ffi/src/sync.rs`, keying the old sealing with the session's vault key bytes (research R13; plan refinement 5); `cargo test -p ldgr-server --all-features` still builds and passes (verified: migrate.rs and ldgr keying guard removed; kdf_params, export_pending_batch, ingest_batch behind server-sync; cargo test -p ldgr-ffi --features server-sync 134 passed; dormant cargo test -p ldgr-cli -p ldgr-server -p ldgr-wasm --all-features passed)
- [x] T011 [P] Update `bindings/swift/Sources/LdgrSwift/LdgrClient.swift` with the types of `contracts/ffi-vault.md` (`PendingVault.recoveryCode`, `PendingCode`, `RememberedRevision`, `Unlocked`, `UnsupportedReason`) and the new `LdgrClientError` cases mapped one to one; remove `unlock(sessionKey:)` and `exportSessionKey()`; redact `FfiPendingVault` and `FfiPendingCode` in `bindings/swift/Sources/LdgrFFI/Redaction.swift`, with a test in `bindings/swift/Tests/LdgrSwiftTests/LdgrSwiftTests.swift` (verified: LdgrClient types and ten error cases; Redaction; testVaultRecordsAreRedactedAndErrorsMapOneToOne, testRememberedRevisionKeychainValue; swift test 38 passed)
- [x] T012 [P] Write `testKeychainItemNamesAndAccess` and `testLegacyCleanupRemovesOldKeyItem` in `apps/ios/ldgrTests/AppTests.swift`, then implement in `apps/ios/ldgr/Sources/Services/KeychainManager.swift` the items of `data-model.md` Keychain items (`vault-key.<library id>` with its access control, `key-header.<library id>`, both device-only) with save, read and delete-all, and remove `vault-device-key-v1` in `apps/ios/ldgr/Sources/Services/LegacyCleanup.swift` (research R11; D5) (verified: testKeychainItemNamesAndAccess, testLegacyCleanupRemovesOldKeyItem passed on the ad-hoc-signed iOS Simulator (skip on unsigned hosts, which have no Keychain))

**Checkpoint**: `cargo test -p ldgr-core --all-features storage::schema:: crypto::passphrase::`, `cargo build -p ldgr-ffi`, and the Swift package builds; the app doesn't run yet.

---

## Phase 3: User Story 1 - Create a ledger and unlock it (Priority: P1) 🎯 MVP

**Goal**: Create a library in the shared format with a 30-character recovery code, and unlock it with the
password or Face ID / Touch ID.

**Independent Test**: Quickstart §2 (`vault_`) and §4 `testCreateVaultThenUnlockAfterRelaunch` on iPhone Simulator
and Mac.

### Tests for User Story 1

- [x] T013 [P] [US1] Write in `crates/ldgr-ffi/src/vault/tests.rs`: `vault_creation_checks_policy_first`, `vault_uses_default_hashing_settings`, `confirm_with_a_typo_saves_nothing` (C1), `a_lock_or_cancel_discards_a_vault_being_created` (rewritten), `vault_lifecycle_create_lock_unlock` (password), `biometric_unlock_opens_and_never_raises_remembered`, `working_store_is_encrypted_at_rest` (rewritten: no `SQLite format 3` header and no fixture text in any file, SC-004), `refusal_k2_wrong_password`, `refusal_k3_changed_slot`, `refusal_k4_slot_from_other_library` (identical error and message, every file unchanged) (verified: all ten tests passed (cargo test -p ldgr-ffi -p uniffi-bindgen: 127 passed, 4 ignored))
- [x] T014 [P] [US1] Write `interrupted_creation_*` in `crates/ldgr-ffi/src/vault/tests.rs`: for each `fail_after` step in creation, the directory is either `Empty` with no library files after the next creation's cleanup, or a complete library that opens with the password and the code (FR-008, SC-003) (verified: interrupted_creation_after_every_step (5 steps) passed)

### Implementation for User Story 1

- [x] T015 [US1] Implement `begin_vault_creation` and `cancel_vault_creation` in `crates/ldgr-ffi/src/vault.rs` with `crypto::passphrase::new_password` and `kafkade_crypt::create_vault(app, password, HashingSettings::DEFAULT, now_ms)`, holding `data-model.md` Pending attempts.PendingCreation and returning `RecoveryCode::display()` (research R3, R8; plan refinement 1) (verified: vault_creation_checks_policy_first, vault_uses_default_hashing_settings passed)
- [x] T016 [US1] Implement `confirm_vault_creation` in `crates/ldgr-ffi/src/vault.rs`: `RecoveryCode::read_typed` and compare with the pending code; under `.create.lock`, write `.create.pending`, `kafkade_store::create` at `library.db`, `storage::schema::initialize`, vault name and `key_header_state` revision 1, close, write `library.khdr` through a temporary file and rename, remove `.create.pending`, then open as in T017; a leftover attempt is cleaned only when `.create.pending` proves it (research R3; `data-model.md` Library) (verified: confirm_with_a_typo_saves_nothing, interrupted_creation_after_every_step passed)
- [x] T017 [US1] Implement `unlock_with_password` in `crates/ldgr-ffi/src/vault.rs`: discard a leftover `library.khdr.pending`, `KeyHeader::read`, `Password::new`, `unlock_with_password`, `VaultKey::database_key`, take the shared `.open.lock` lease, `kafkade_store::open` with `Repair::Refuse` unless `allow_repair`, `repair_key_check` on `KeyCheckState::NeedsRepair`, check the schema progress, the remembered revision (T007) and raise it, and return `FfiUnlocked` (research R4, R7) (verified: vault_lifecycle_create_lock_unlock passed)
- [x] T018 [US1] Implement `unlock_with_vault_key`, `export_vault_key` and `library_id` in `crates/ldgr-ffi/src/vault.rs`: the biometric path reads the header for its library id, derives the database key, opens as in T017 and never raises the remembered revision; `ProbablyWrongKey` here returns the error that tells the app to turn biometric unlock off (research R4, R7; plan refinement 2) (verified: biometric_unlock_opens_and_never_raises_remembered passed)
- [x] T019 [US1] Wire `LdgrVault` in `crates/ldgr-ffi/src/lib.rs` and `crates/ldgr-ffi/src/ldgr.udl` to T015–T018 (`confirm_vault_creation` returns `FfiUnlocked`; `unlock_with_password`, `unlock_with_vault_key`, `export_vault_key`, `library_id`), each inside the panic guard and checking the lock generation; rewrite `smoke_test_vault_lifecycle` and the creation and lock tests for the new calls (verified: smoke_test_vault_lifecycle and lock tests in lib.rs rewritten, passed)
- [x] T020 [US1] Add `beginVaultCreation`, `confirmVaultCreation`, `unlock(password:remembered:allowRepair:generation:)`, `unlock(vaultKey:…)`, `exportVaultKey()` and `libraryID()` to `bindings/swift/Sources/LdgrSwift/LdgrClient.swift`, with tests in `bindings/swift/Tests/LdgrSwiftTests/LdgrSwiftTests.swift` (staged creation, wrong password, biometric key, stale generation) (verified: testVaultStagedCreationWithTheRecoveryCode, testVaultUnlocksWithPasswordAndVaultKey, testVaultLibraryIDReadsWhileLocked passed)
- [x] T021 [US1] Rename `apps/ios/ldgr/Sources/Views/RecoveryKeyView.swift` to `RecoveryCodeView.swift` and change it per `contracts/vault-ui.md` Creation: "Recovery Code", six groups of five, `recovery.code`, the C1/C2 messages, "of 30 characters"; update `apps/ios/ldgr/Sources/Views/VaultSetupView.swift` copy ("recovery code") (verified: RecoveryCodeView.swift replaces RecoveryKeyView.swift; copy and identifiers per contracts/vault-ui.md)
- [x] T022 [US1] Update `apps/ios/ldgr/Sources/AppState.swift` and `apps/ios/ldgr/Sources/Views/UnlockView.swift`: pass the Keychain's remembered revision into each unlock and save the returned one; store the vault key in `vault-key.<library id>` when device unlock is turned on (`apps/ios/ldgr/Sources/Views/SettingsView.swift`, `VaultSetupView.swift`); on the biometric path's stale-key error, delete the item, turn device unlock off and ask for the password; show `unlock.error` messages per `contracts/vault-ui.md` Unlock (verified: remembered revision passed into every unlock and saved; library id read from the header while locked; stale biometric key turns device unlock off)
- [x] T023 [US1] Update `apps/ios/ldgrUITests/VaultUITests.swift` `testCreateVaultThenUnlockAfterRelaunch` for the 30-character code read from `recovery.code` (six groups), a typo refused with the C1 message, and unlock after relaunch; update `apps/ios/ldgrUITests/LdgrUITestCase.swift` helpers that create a vault (verified: VaultUITests.testCreateVaultThenUnlockAfterRelaunch passed on iOS Simulator and Mac)

**Checkpoint**: Creation and both unlocks work on iPhone Simulator and Mac; T013, T014 and T023 pass.

---

## Phase 4: User Story 2 - Recover with the code on this device (Priority: P1)

**Goal**: The recovery code opens the library, and a new password must be set before the ledger shows.

**Independent Test**: Quickstart §4 `testRecoverWithCodeAndSetNewPassword`.

### Tests for User Story 2

- [x] T024 [P] [US2] Write in `crates/ldgr-ffi/src/vault/tests.rs`: `vault_recovery_code_unlocks_and_requires_new_password` (ledger calls return `VaultLocked` until `set_password_after_recovery`; afterwards the old password fails, the new one and the code work, the biometric key still works), `refusal_c1_typo`, `refusal_c2_check_the_code`, `refusal_c3_newer_app`, `refusal_c4_code_from_other_library`, `refusal_c8_old_code_after_new` (C8 completed in US3), each leaving every file unchanged (verified: vault_recovery_code_unlocks_and_requires_new_password, refusal_c1…c4 passed)

### Implementation for User Story 2

- [x] T025 [US2] Implement `unlock_with_recovery_code` and `set_password_after_recovery` in `crates/ldgr-ffi/src/vault.rs` (`RecoveryCode::read_typed`, `unlock_with_code`, open as in T017 with `data-model.md` Session.unlocked_by = RecoveryCode and Session.must_set_password = true; `set_password_after_recovery` uses `with_new_password` and then clears Session.must_set_password); implement here the change protocol that T034 reuses: write `library.khdr.pending`, rename it over `library.khdr`, raise `key_header_state` and return `FfiRemembered` (`data-model.md` Key header.Transitions, Remembered revision.Database), wired in `crates/ldgr-ffi/src/lib.rs` and `crates/ldgr-ffi/src/ldgr.udl` (research R6) (verified: vault_recovery_code_unlocks_and_requires_new_password passed; change protocol shared with T034)
- [x] T026 [US2] Add `unlock(recoveryCode:…)` and `setPasswordAfterRecovery(_:)` to `bindings/swift/Sources/LdgrSwift/LdgrClient.swift` with tests in `bindings/swift/Tests/LdgrSwiftTests/LdgrSwiftTests.swift` (verified: testVaultRecoveryCodeUnlockSetsANewPassword passed)
- [x] T027 [P] [US2] Create `apps/ios/ldgr/Sources/Views/RecoveryUnlockView.swift` and `apps/ios/ldgr/Sources/Views/NewPasswordView.swift` per `contracts/vault-ui.md` Recovery and mockup screens 4–5; add "Use Recovery Code" (`unlock.useCode`) to `apps/ios/ldgr/Sources/Views/UnlockView.swift` (verified: RecoveryUnlockView.swift, NewPasswordView.swift; unlock.useCode)
- [x] T028 [US2] Route the recovered state in `apps/ios/ldgr/Sources/AppState.swift` and `apps/ios/ldgr/Sources/Views/ContentView.swift`: after `unlock(recoveryCode:)` show only `NewPasswordView` until it saves; locking returns to Unlock; save the returned remembered revision (verified: recovered state shows only NewPasswordView until it saves)
- [x] T029 [US2] Write `testRecoverWithCodeAndSetNewPassword` in `apps/ios/ldgrUITests/VaultUITests.swift` (create, note the code from `recovery.code`, relaunch, use the code, set a new password, relaunch: old password fails, new one opens) (verified: VaultUITests.testRecoverWithCodeAndSetNewPassword passed on iOS Simulator and Mac)

**Checkpoint**: Recovery works on both platforms; T024 and T029 pass.

---

## Phase 5: User Story 4 - A ledger that can't be opened is never replaced (Priority: P1)

**Goal**: Every safe-opening result reaches the person as its own message, and only reset changes files.

**Independent Test**: Quickstart §2 `refusal_` and `v1_vault_is_left_alone`, §4 `testStoreProblems`.

### Tests for User Story 4

- [x] T030 [P] [US4] Write one test per row in `crates/ldgr-ffi/src/vault/tests.rs`: `refusal_l1_unsafe_engine` … `refusal_l18_repairing_a_matching_key_check` (built from made-up data as the format describes, each hashing every file before and after; L10 and L13 the only changes), `refusal_k1_settings_out_of_limits` (timed: returns before any hashing), `refusal_k5_rolled_back`, `refusal_k10_newer_header`, `v1_vault_is_left_alone` (SC-007), `opening_never_creates_or_empties_a_store` and `only_confirmed_damage_routes_to_reset` (both rewritten), `reset_is_explicit_and_refused_while_the_vault_is_open` (rewritten), `reset_removes_library_and_v1_files` (FR-019 to FR-022) (verified: refusal_l1…l18 (L1, L2 by mapping only), refusal_k1, refusal_k10, v1_vault_is_left_alone, opening_never_creates_or_empties_a_store, only_confirmed_damage_routes_to_reset, reset_* passed)

### Implementation for User Story 4

- [x] T031 [US4] Complete the result mapping in `crates/ldgr-ffi/src/vault.rs` so every case of research R7's table returns its error, including `StoreMismatch` on the password and code paths, `StoreNeedsRepair` with `allow_repair = false` and `Repair::AllowIfKeyCheckMatches` on retry, `StoreBusy`, `StoreUnsafe` and `StoreTooNew`; implement `reset_vault` removing every file of `data-model.md` Library (v1 files included) under the exclusive `.open.lock` lease (plan refinement 3) (verified: refusal tests above passed)
- [x] T032 [US4] Update `apps/ios/ldgr/Sources/Views/StoreProblemView.swift` with the cases of `contracts/vault-ui.md` Store problem (`storeProblem.message`, `storeProblem.reset`; no reset for too new and unsafe engine), the repair alert (`unlock.repair`) in `apps/ios/ldgr/Sources/Views/UnlockView.swift`, reset deleting every ldgr Keychain item, and the `LDGR_FIXTURE` values `v1-vault`, `damaged-library`, `needs-repair`, `newer-header` in `apps/ios/ldgr/Sources/Services/UITestHooks.swift` (each use with `#if DEBUG` as its nearest directive); write `testStoreProblems` in `apps/ios/ldgrUITests/VaultUITests.swift` and `testResetDeletesKeychainItems` in `apps/ios/ldgrTests/AppTests.swift` (verified: StoreProblemView cases, repair alert, four LDGR_FIXTURE values; testStoreProblems (iOS, Mac) and testResetDeletesKeychainItems passed; check-apple-artifacts project ok)

**Checkpoint**: T030 and `testStoreProblems` pass; `scripts/check-apple-artifacts.sh project` passes.

---

## Phase 6: User Story 3 - Change the password or make a new recovery code (Priority: P2)

**Goal**: Each change replaces only its slot, atomically, after the current password.

**Independent Test**: Quickstart §2 `vault_` and `interrupted_`, §4 `testChangePassword`, `testNewRecoveryCode`.

### Tests for User Story 3

- [x] T033 [P] [US3] Write in `crates/ldgr-ffi/src/vault/tests.rs`: `change_password_replaces_only_its_slot`, `new_code_replaces_only_its_slot` (completes `refusal_c8_old_code_after_new`), `changes_need_the_current_password`, `lock_discards_pending_code_change`, `pending_header_is_discarded_at_open`, and `interrupted_change_*` for every `fail_after` step in a change (old or new credentials work, never neither; SC-003) (verified: change_password_replaces_only_its_slot, new_code_replaces_only_its_slot, refusal_c8_old_code_after_new, changes_need_the_current_password, lock_discards_pending_code_change, pending_header_is_discarded_at_open, interrupted_change_after_every_step passed)

### Implementation for User Story 3

- [x] T034 [US3] Implement, with T025's change protocol, in `crates/ldgr-ffi/src/vault.rs`: `change_password` (unlock the current header with the current password, `crypto::passphrase::new_password`, `with_new_password`), `begin_new_recovery_code` / `confirm_new_recovery_code` / `cancel_new_recovery_code` (`with_new_code`, `data-model.md` Pending attempts.PendingCodeChange), wired in `crates/ldgr-ffi/src/lib.rs` and `crates/ldgr-ffi/src/ldgr.udl` (research R6) (verified: tests of T033 passed)
- [x] T035 [US3] Add `changePassword(current:new:)`, `beginNewRecoveryCode`, `confirmNewRecoveryCode`, `cancelNewRecoveryCode` to `bindings/swift/Sources/LdgrSwift/LdgrClient.swift` with tests in `bindings/swift/Tests/LdgrSwiftTests/LdgrSwiftTests.swift` (verified: testVaultChangePasswordAndNewRecoveryCode passed)
- [x] T036 [P] [US3] Add "Change Master Password…" and "New Recovery Code…" to Settings › Security in `apps/ios/ldgr/Sources/Views/SettingsView.swift`, the change-password sheet (reusing `NewPasswordView` with a current-password field) and `apps/ios/ldgr/Sources/Views/NewRecoveryCodeFlow.swift` (current password, the code via `RecoveryCodeView`, confirmation, the warning of `contracts/vault-ui.md`), saving the returned remembered revision in `apps/ios/ldgr/Sources/AppState.swift` (verified: Settings › Security rows; change-password sheet and NewRecoveryCodeFlow via .sheet(item:))
- [x] T037 [US3] Write `testChangePassword` and `testNewRecoveryCode` in `apps/ios/ldgrUITests/VaultUITests.swift` (old credential refused afterwards; the warning text shown) (verified: VaultUITests.testChangePassword, testNewRecoveryCode passed on iOS Simulator and Mac)

**Checkpoint**: T033, `testChangePassword` and `testNewRecoveryCode` pass on both platforms.

---

## Phase 7: User Story 5 - Measure password hashing and report back (Priority: P2)

**Goal**: Timings at kafkade-core's default settings on the slowest supported iPhone and a Mac, and a report with
the special cases.

**Independent Test**: Quickstart §5.

- [x] T038 [P] [US5] Add `key_header_unlock_baseline` (`#[ignore]`) to `crates/ldgr-ffi/src/vault/tests.rs`: 10 creations and 10 unlocks at `HashingSettings::DEFAULT` and at 4 lanes, printing `VAULT create|unlock lanes=… median=… max=…` (verified: key_header_unlock_baseline (release, host): create/unlock ~148 ms at 1 lane, ~151 ms at 4 lanes)
- [x] T039 [P] [US5] Add the opt-in `apps/ios/ldgrUITests/VaultPerformanceUITests.swift` (skipped unless `TEST_RUNNER_LDGR_PERF=1`), timing 10 creations and 10 password unlocks through a Debug-only timing readout in `apps/ios/ldgr/Sources/Services/UITestHooks.swift`, with `XCTMemoryMetric`, printing the same `VAULT` lines; document it in `apps/ios/README.md` beside the N-09 timings (verified: VaultPerformanceUITests compiles and skips unless TEST_RUNNER_LDGR_PERF=1; documented in apps/ios/README.md; not yet run on a device)
- [ ] T040 [US5] Run quickstart §5 on the host, the maintainer's Mac and an A13 iPhone (Blocked without one: SC-006), and write the report draft in `specs/003-shared-vault-pilot/pilot-report.md`: the timings with device, OS and procedure, and the special cases S1–S3 of research R4, R7 and R8 plus any found while implementing; the maintainer files it in kafkade-core and links it from #455 (FR-024) (partial: host and Mac app timings and S1–S16 in pilot-report.md; the A13 iPhone is still to do, and the maintainer files the report)

**Checkpoint**: The report draft is ready for the maintainer.

---

## Phase 8: Polish & Cross-Cutting Concerns

- [x] T041 Write `errors_carry_no_secrets` in `crates/ldgr-ffi/src/vault/tests.rs` (every `LdgrError` from every test path: `Display` and `Debug` contain no byte of the test's password, code or keys) and confirm the Swift redaction tests (FR-023, SC-005) (verified: errors_carry_no_secrets passed)
- [x] T042 [P] Rewrite `docs/security/vault-format-spec.md` as a short page pointing to the shared vault format, with ldgr's files (`data-model.md` Library), the passphrase policy, the Keychain items and the lock files (research R15) (verified: revised: vault-format-spec.md kept as the vault v1 spec with a banner; new docs/security/shared-vault.md (plan Revisions))
- [x] T043 [P] Update `docs/ldgr-architecture.md` §4.1–4.4, `docs/security/threat-model.md` and `docs/security/metadata-and-privacy.md` (files on disk, Keychain items, S1's limit on the biometric path) (verified: docs/ldgr-architecture.md §4.1–4.4 rewritten; threat-model.md and metadata-and-privacy.md amended for the app; full rewrite left to #384)
- [x] T044 [P] Update `AGENTS.md` "Key Hierarchy (Crypto)" (the shared format's keys, ldgr's current code note removed where it no longer applies) and "Apple build invariants" (vault creation and store safety with `kafkade-store`, `library.*` files, no plaintext backups); update `apps/ios/README.md` (UI tests, fixtures, recovery code) (verified: AGENTS.md Key Hierarchy, Apple build invariants, security docs and persisted formats updated; apps/ios/README.md updated; markdownlint 0 issues)
- [x] T045 [P] Add the `Unreleased` entry to `CHANGELOG.md`: the new vault in the shared format with the 30-character recovery code, recovery on this device, changing the password and the code; vaults from earlier builds can't be opened and must be reset (verified: CHANGELOG.md Unreleased: one Added and one Changed entry; markdownlint 0 issues)
- [x] T046 Run the gating checks of `AGENTS.md` (`cargo fmt`, both `cargo clippy` commands, `cargo test -p ldgr-core --all-features`, `cargo test -p ldgr-ffi -p uniffi-bindgen`, `cargo deny … check licenses`, `npx markdownlint-cli2`), the dormant `cargo test -p ldgr-cli -p ldgr-server -p ldgr-wasm --all-features`, `(cd bindings/swift && ./build-xcframework.sh && swift test)`, `xcodegen generate`, `scripts/check-apple-artifacts.sh project`, and the `ldgr` scheme on iOS Simulator and Mac (verified: 2026-12-27: fmt, both clippy, ldgr-core 789 passed, ldgr-ffi+bindgen 127 passed, dormant 145 passed, deny licenses ok, markdownlint 0 issues, swift test 38 passed, xcodegen + check-apple-artifacts project ok; ldgr scheme: hosted 38 passed/2 skipped (iOS), AppTests+VaultUITests passed on iOS and Mac; full iOS UI suite 39 tests, 7 failures in a run that ran out of disk, all 7 passed on rerun)

## Completion rules

- Tick a task only after its check passes, and note the evidence on the task
  line, for example `- [x] T012 … (verified: cargo test -p core passed)`.
- If the implementation contradicts the plan, stop and propose a revision for
  the plan's "Revisions" section instead of changing the design silently.
- Follow the repository's Git policy. Never commit: when a phase of tasks is
  done, stage it and propose a commit as `/speckit-git-commit` describes.

## Phase 9: Verification and documentation

- [x] TV01 Fill the plan's Verification table with each command, result, and evidence (verified: plan.md Verification filled; FR-024 Partial, SC-006 Blocked)
- [x] TV02 Update directly related documentation and the changelog's Unreleased section (verified: T042–T045; markdownlint 0 issues)
- [ ] TV03 Update the release contract or issue checklists only as far as the evidence supports (not done: issues are changed only when the maintainer asks; #455 stays open until the device measurement and the kafkade-core report)

---

## Phase 10: kafkade-core v0.2.1 — KafkadeKit and the shared checks (plan Revisions, 2026-12-29)

**Purpose**: Adopt what `v0.2.1` released, under FR-004 and D5.

- [x] T047 [P] Add `kafkade-testkit` as a dev-dependency of `crates/ldgr-ffi/Cargo.toml` from the `v0.2.1` tag; add test-only `kafkade_testkit::interrupt::point` calls at every `fail_after` step in `crates/ldgr-ffi/src/vault.rs` and `interrupt::tick()` from SQLite's progress handler on the connections ldgr holds (test builds only) (verified: kafkade-testkit v0.2.1 dev-dependency; test-only points at every fail_after step, around unlock and the save commit; ticks from the progress handler (rusqlite hooks feature in tests))
- [x] T048 Write the shared checks C1–C4 in `crates/ldgr-ffi/src/vault/shared_checks.rs` (`#[cfg(test)]`): C1/C2 scan the vault folder after creating, unlocking, adding made-up ledger content with a marker, changing the password and locking, with the made-up password, code, vault key and database key as secrets, plus `secrecy::check` on every error's text; C3/C4 run creating, unlocking (with the migration) and one save as `Interruption`s with a witness, expected points and ticks, markers and secrets (verified: vault/shared_checks.rs: c1_c2_nothing_readable_and_no_secret_at_rest, c2_no_secret_in_error_text, c3_c4_an_interrupted_creation (9 points, 4,730 ticks), c3_c4_an_interrupted_unlock, c3_c4_an_interrupted_save; refusal_l19_l20_temporary_files after v0.2.2 (kafkade-store now owns temporary storage); shared checks ~22 s; scans found nothing)
- [x] T049 [P] Add KafkadeKit (now `v0.2.2`; `KafkadeKeychain`, `KafkadeProtection`; `KafkadeTestSupport` in `ldgrTests`) from the `v0.2.1` tag to `apps/ios/project.yml`; check its licence by hand (AGPL-3.0-only, kafkade's own) (verified: KafkadeKit exactVersion 0.2.1 in project.yml; KafkadeKeychain and KafkadeProtection in the app, KafkadeTestSupport in ldgrTests; licence AGPL-3.0-only (kafkade's own))
- [x] T050 Replace ldgr's vault-key and remembered-revision items in `apps/ios/ldgr/Sources/Services/KeychainManager.swift` with `KafkadeKeychain` (`KeychainItem.vaultKey` with `FaceID.userPresence`, `KeychainItem.headerSeen`), map `ReadResult` cases in `AppState.swift` / `UnlockView.swift` (`noLongerUsable` or a stale key → device unlock off; `cancelled`, `notAvailableNow` → no change), drop the Swift-side revision comparison, delete the earlier builds' `vault-key.*` and `key-header.*` items in `LegacyCleanup.swift`, and test with `KafkadeTestSupport`'s `KeychainDouble` in `apps/ios/ldgrTests/AppTests.swift` (verified: Services/VaultKeychain.swift on SystemKeychain (`vault.<hex>` userPresence, `header-seen.<hex>`); access group from Info.plist LdgrKeychainAccessGroup; ReadResult mapping; Swift comparison removed; LegacyCleanup removes `vault-key.*` and `key-header.*`; AppTests with KeychainDouble; iOS 26.5 ldgrTests 47 (ad-hoc signed, 0 skipped) and VaultUITests 5/5; Mac ldgrTests 46 + VaultUITests 5/5)
- [x] T051 Apply `FileProtector().protect(vaultFolder, with: .complete)` on iOS after the vault folder exists, test it with `inspect` in `apps/ios/ldgrTests/AppTests.swift`, and use `shouldCover(_:)` for the privacy cover's decision in `apps/ios/ldgr/Sources/LdgrApp.swift`, keeping ldgr's window (verified: AppState.protectVaultFolder() with FileProtector .complete, no backup exclusion; shouldCover(_:) drives ldgr's cover window; testVaultFolderIsProtectedAndBackedUp)
- [x] T052 Run `VaultPerformanceUITests` on the Mac (release XCFramework) and record the timings in `specs/003-shared-vault-pilot/pilot-report.md`, with S11 and S12 (verified: Mac app (M4 Pro, macOS 27.3): create median 203 ms / max 225 ms, unlock 166 / 178 ms, peak 239 MB; recorded with S11–S16 in pilot-report.md. The test's XCTMemoryMetric measure block ran twice (warm-up) and was removed)

## Dependencies & Execution Order

### Phase Dependencies

- **Setup (Phase 1)**: none; T001 first (everything needs the crates).
- **Foundational (Phase 2)**: after Setup; blocks every story. T004–T010 are Rust and mostly sequential in
  `vault.rs` / `lib.rs` (T005 in core runs alongside); T011 (Swift) and T012 (Keychain) run alongside once T009
  fixes the UDL.
- **US1 (Phase 3)**: after Phase 2. MVP.
- **US2 (Phase 4)**: after US1 (reuses T017's open and the app's unlock screen). T025 writes the change protocol
  that US3 reuses.
- **US4 (Phase 5)**: after US1 and US2 (its refusal tests drive all three unlocks).
- **US3 (Phase 6)**: after US2 (T025's change protocol); independent of US4.
- **US5 (Phase 7)**: after US1; T040 needs the device.
- **Polish (Phase 8) and Verification (Phase 9)**: after the stories in scope.

### Within Each User Story

- Tests first, failing; then Rust (`vault.rs`), FFI wiring, `LdgrSwift`, app views, UI tests.

### Parallel Opportunities

- T003 with T002; T005 with T004; T011 and T012 after T009.
- Within US1: T013 and T014 together; T021 alongside T015–T019.
- US3's views (T036) alongside its Rust (T034); US5's T038 and T039 together; T042–T045 together.

---

## Parallel Example: User Story 1

```bash
Task: "Write the creation and unlock tests in crates/ldgr-ffi/src/vault/tests.rs (T013)"
Task: "Write the interrupted-creation tests in crates/ldgr-ffi/src/vault/tests.rs (T014)"
Task: "Rename RecoveryKeyView to RecoveryCodeView in apps/ios/ldgr/Sources/Views (T021)"
```

---

## Implementation Strategy

### MVP First (User Story 1)

1. Phase 1 and Phase 2.
2. US1: create and unlock in the shared format; validate with quickstart §2 and §4.
3. Stop and show the maintainer.

### Incremental Delivery

1. US1 → US2 (recovery: closes today's "forgotten password loses the ledger") → US4 (store safety) → US3
   (changes) → US5 (measurement, needs the device) → Polish.
2. Stage each finished phase and propose its commit; the maintainer commits.

## Notes

- [P] tasks touch different files and have no dependency on an incomplete task.
- Every key, header, code and key-check operation is kafkade-core's; ldgr adds only policy, files, lock files,
  the Keychain and screens.
- No hook or test writes a password, code or key to a file or log.
