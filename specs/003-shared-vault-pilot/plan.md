# Implementation Plan: Adopt kafkade-core's Protected key header and safe store (Phase 1 pilot)

**Branch**: `003-shared-vault-pilot` | **Date**: 2026-12-27 | **Spec**: [spec.md](spec.md)

**Input**: Feature specification from `specs/003-shared-vault-pilot/spec.md` (Accepted 2026-12-27: D1 to D5 A,
with FR-004: kafkade-core's implementation wins over ldgr's own)

**Status**: Draft

## Summary

Replace ldgr's vault v1 in the shipped app with kafkade-core `v0.2.0`: `kafkade-crypt` makes and unlocks the
Protected key header, the 30-character recovery code, the database key and the key check; `kafkade-store` creates
and opens the SQLCipher library safely and runs ldgr's schema as one migration step. ldgr keeps what kafkade-core
doesn't have yet: its passphrase policy on top of the format's, its two-step creation and `.create.lock` /
`.open.lock` coordination, the device-only biometric Keychain item (now holding the vault key) and a Keychain copy
of the remembered header revision. New in the app: unlock with the recovery code (then a new password), change the
master password, and make a new recovery code, each replacing one slot through an atomic header rename. Vault v1
files are recognised by name, never opened or changed, and removed only by reset. The old vault, recovery-key and
plaintext-migration exports leave the FFI; ldgr-core's old crypto stays for the dormant crates. A host baseline
and a device UI test measure Argon2id at kafkade-core's default settings, and the timings and three special
cases go back to kafkade-core. Mockups: [mockups/](mockups/).

## Technical Context

**Language/Version**: Rust 1.100.1 (edition 2024, MSRV 1.95); Swift 6.0 (app), swift-tools 5.9 (`LdgrSwift`)

**Primary Dependencies**: New: `kafkade-crypt` and `kafkade-store` 0.2.0 from the kafkade-core `v0.2.0` tag
([research R1](research.md#r1-how-ldgr-takes-kafkade-core)). Existing: `rusqlite` 0.44 (SQLCipher; CommonCrypto on
Apple), `zxcvbn` `=3.1.2`, UniFFI; SwiftUI, Security framework (Keychain), LocalAuthentication.

**Storage**: Vault directory with `library.khdr`, `library.db` (+ journals), `library.db.kchk` and ldgr's lock
files ([data-model](data-model.md#library-vault-directory)). New formats `KHDR` v0 and `KCHK` v0 (kafkade-core);
the working-store schema moves to kafkade-store's runner as set `ldgr` step 1. No data migrates.

**Testing**: `cargo test` (core, FFI: lifecycle, every refusal row, fault injection, redaction); `swift test`
(`LdgrSwift`); XCTest app-hosted and XCUITest on iOS Simulator and macOS; opt-in device performance test

**Target Platform**: iOS 26 and macOS 26, one multiplatform SwiftUI target

**Project Type**: Mobile and desktop app over a shared Rust core (FFI)

**Performance Goals**: Password unlock and creation at `HashingSettings::DEFAULT` (128 MiB, 3 passes, 1 lane):
measured, not targeted, on the slowest supported iPhone (SC-006); biometric unlock does no password hashing

**Constraints**: No copy of kafkade-core code (FR-001, FR-004); no file I/O in `ldgr-core` (Key Design
Constraint 1); Rust owns every key and format operation (Constraint 2); no secret in logs, errors or Debug
(N-12); one owner actor and lock generations (N-11); never create, reset or replace a library implicitly (R-03)

**Scale/Scope**: One library per device; 14 changed or new FFI calls; 3 new app flows (recovery, change password,
new code) and changed creation, unlock and store-problem screens

No NEEDS CLARIFICATION items remain; [research.md](research.md) R1–R16 records each resolved unknown.

## Constitution Check

*GATE: Must pass before Phase 0 research. Re-check after Phase 1 design.*

| Principle / `AGENTS.md` section | How this plan complies | Result |
| --- | --- | --- |
| I. `AGENTS.md` governs | Follows the sections below; AGENTS.md's Key Hierarchy and Apple build invariants are updated with the code (R15) | Pass |
| II. Product truth and scope | Traces to J1, R-01–R-03, the local part of R-17, N-02, N-11, N-12; sync, backup and new-device recovery stay out (spec Out of scope) | Pass |
| III. Approval gates | Spec accepted 2026-12-27; this plan and its refinements await approval; implementation needs separate authorization | Pass |
| IV. Evidence over claims | Verification names a check per FR and SC; device measurement is Blocked until an A13 iPhone is available | Pass |
| V. Git and tracker boundaries | Branch from `/speckit-specify`; work staged, commits proposed; the kafkade-core report is filed only when the maintainer asks | Pass |
| VI. Specs are not releases | `Unreleased` changelog entry only; release notes must say earlier vaults can't be opened | Pass |
| Key Design Constraint 1 (no I/O in core) | `kafkade-crypt` and the migration runner in `ldgr-core`; `kafkade-store`'s create/open (files) only in `ldgr-ffi` | Pass |
| Constraints 2, 3, 4 (Rust owns plaintext and keys; client-side encryption; no side channels) | All key work in Rust; Swift holds the vault key only in the biometric item; no code or key in logs, files, clipboard or share sheet; no test hook writes a secret | Pass |
| Constraint 6 (SQLCipher canonical) | Unchanged role; created and opened through safe opening | Pass |
| Key Hierarchy (Crypto) | Replaced by the shared format's keys (ADR-016); AGENTS.md section rewritten to point to it | Pass |
| Conventions (errors, panic guard, `LdgrClient`) | `thiserror`; every new export in the panic guard; new calls through the owner actor with lock generations | Pass |
| Apple build invariants (SQLCipher/CommonCrypto, floors, creation, store safety) | `kafkade-store` refuses plain SQLite, old SQLCipher and the wrong provider (replaces ldgr's guard, FR-004); floors unchanged; creation stays two steps with the header last; open never creates; reset explicit and exclusive | Pass |
| Spec-Driven Workflow | Vault format, keys, FFI and `LdgrSwift` surface: Spec Kit feature; ADR-016 governs; no ldgr-only format | Pass |
| CI / Infrastructure Dependency | No workflow change; CI fetches the public Git dependency; aggregate `CI` unchanged; the dormant server job still builds `server-sync` | Pass |
| Licensing | kafkade-core crates are `AGPL-3.0-only`, already in `deny.toml`'s allow-list; no `THIRD_PARTY.md` entry (kafkade's own code) | Pass |

Post-design re-check (after Phase 1): all Pass. Phase 1 found six points that refine the spec without changing a
decision; they are under "Refinements for approval".

## Project Structure

### Documentation (this feature)

```text
specs/003-shared-vault-pilot/
├── plan.md                  # This file
├── research.md              # Phase 0
├── data-model.md            # Phase 1
├── quickstart.md            # Phase 1
├── contracts/
│   ├── ffi-vault.md         # UDL and LdgrSwift API
│   └── vault-ui.md          # screens, copy, identifiers, test hooks
├── mockups/                 # vault-iphone.png, vault-mac.png (+ HTML sources)
├── checklists/requirements.md
└── tasks.md                 # /speckit-tasks (not created here)
```

### Source Code (repository root)

```text
Cargo.toml, Cargo.lock                      # + kafkade-crypt, kafkade-store (tag v0.2.0)
crates/ldgr-core/
├── Cargo.toml                              # + kafkade-crypt; kafkade-store under `sqlite`
└── src/storage/schema.rs                   # MigrationSet `ldgr`, step 1 = today's v9 + key_header_state; runner tests
crates/ldgr-ffi/
├── Cargo.toml                              # + kafkade-crypt, kafkade-store (feature sqlcipher)
├── src/ldgr.udl                            # vault calls and errors per contracts/ffi-vault.md
├── src/vault.rs                            # NEW: library files, create/publish, three unlocks, changes, remembered revision, store_state, reset
├── src/lib.rs                              # LdgrVault delegates to vault.rs; session holds VaultKey; old open/guards removed; tests rewritten
├── src/sync.rs                             # + kdf_params, export_pending_batch, ingest_batch behind server-sync
└── src/migrate.rs                          # DELETED
bindings/swift/
├── Sources/LdgrSwift/LdgrClient.swift      # new vault calls, types and errors
├── Sources/LdgrFFI/Redaction.swift         # redact FfiPendingVault, FfiPendingCode
└── Tests/LdgrSwiftTests/LdgrSwiftTests.swift   # vault tests rewritten
apps/ios/
├── ldgr/Sources/Services/KeychainManager.swift   # vault-key.<id>, key-header.<id> items
├── ldgr/Sources/Services/LegacyCleanup.swift     # remove vault-device-key-v1
├── ldgr/Sources/AppState.swift                   # recovered state, repair question, remembered revision
├── ldgr/Sources/Views/RecoveryCodeView.swift     # RENAMED from RecoveryKeyView; 30-char code
├── ldgr/Sources/Views/UnlockView.swift           # Use Recovery Code, errors, repair alert
├── ldgr/Sources/Views/RecoveryUnlockView.swift   # NEW: code entry
├── ldgr/Sources/Views/NewPasswordView.swift      # NEW: after recovery; reused by Change Master Password
├── ldgr/Sources/Views/NewRecoveryCodeFlow.swift  # NEW: Settings › New Recovery Code…
├── ldgr/Sources/Views/SettingsView.swift         # two Security rows
├── ldgr/Sources/Views/StoreProblemView.swift     # new cases and messages
├── ldgr/Sources/Services/UITestHooks.swift       # LDGR_FIXTURE v1-vault, damaged-library, needs-repair, newer-header
├── ldgrTests/AppTests.swift                      # Keychain items, cleanup
├── ldgrUITests/VaultUITests.swift                # recovery, changes, store problems
├── ldgrUITests/VaultPerformanceUITests.swift     # NEW, opt-in (TEST_RUNNER_LDGR_PERF)
└── README.md                                     # tests, hooks, recovery code
docs/security/vault-format-spec.md                # rewritten as a pointer to the shared format (R15)
docs/ldgr-architecture.md, docs/security/threat-model.md, docs/security/metadata-and-privacy.md
AGENTS.md                                         # Key Hierarchy, Apple build invariants
CHANGELOG.md                                      # Unreleased
```

**Structure Decision**: The existing core → FFI → `LdgrSwift` → app layering. The vault lifecycle moves out of
`ldgr-ffi/src/lib.rs` into `ldgr-ffi/src/vault.rs` because it touches files; `ldgr-core` gets only the pure parts
(the crypto crate and the migration set).

## Complexity Tracking

No constitution violations.

## Architecture decisions

- None new. [ADR-016](../../docs/adr/016-adopt-shared-kafkade-vault-format.md) decides the format and this
  adoption. The special cases S1 to S3 (research R4, R7, R8) are kafkade-core's to decide, at its Phase 1 stop
  and check (kafkade/kafkade-core#25).

## Refinements for approval

Found while designing; each stays within a decision but adds or changes detail.

1. **One Argon2id lane** (R8; D3). kafkade-core's `HashingSettings::DEFAULT` is 128 MiB, 3 passes and **1 lane**;
   D3's text said 4 lanes "as today". Under FR-004 ldgr uses the default. The measurement records 1 and 4 lanes
   for kafkade-core.
2. **Biometric unlock can't authenticate the header** (R4; FR-011, FR-014). `kafkade-crypt` keeps its `mac` check
   private, so the biometric path proves the vault key by opening the database and never raises the remembered
   revision. Reported to kafkade-core (S1) instead of adding ldgr's own check.
3. **ldgr keeps its lock files** (R3, R7; FR-004, FR-021). `kafkade-store` has no lease, so `.create.lock`,
   `.create.pending` and `.open.lock` stay. Reported (S2).
4. **New file names** (R2; FR-003). `library.khdr`, `library.db`, `library.db.kchk`; vault v1 is recognised by
   its old names and never parsed. `FfiStoreState::LegacyPlaintext` goes.
5. **Dormant sync calls move behind `server-sync`** (R13; D4). `export_pending_batch`, `ingest_batch` and
   `kdf_params` leave the shipped FFI; under `server-sync` they key ldgr's old sealing with the shared vault key's
   bytes so the dormant server tests still build and pass until Phase 3 replaces them.
6. **A recovered session is locked to the new-password screen in Rust** (data-model, Session). Until
   `set_password_after_recovery` succeeds, ledger calls return `VaultLocked`; journal repair asks the person,
   key-check repair doesn't (R7).

## Data, security, and recovery design *(mandatory)*

- **Migrations and compatibility**: New persisted formats `KHDR` v0 and `KCHK` v0 (kafkade-core, test data only
  until its Phase 4); the schema moves to set `ldgr` step 1 (`PRAGMA user_version` 1), replacing
  `storage::schema::CURRENT_VERSION` 9 and the `schema_version` table. Vault v1 (`FORMAT_VERSION` 1,
  `KDF_VERSION` 1, `WRAP_VERSION` 1) can't be opened by this build: detected by name, left unchanged, removed only by
  reset; no import or carry-over (ADR-016). The FFI and `LdgrSwift` change ship together with the app. Release
  notes must say earlier vaults can't be opened.
- **Failure and interruption handling**: Creation: nothing is written before the code is confirmed; under
  `.create.lock` the database and key check come first and `library.khdr` last (temporary file and rename); an
  interrupted attempt is identified by `.create.pending` and cleaned by the next creation only. Changes: the new
  header is written as `library.khdr.pending` and renamed over `library.khdr`; a leftover pending file is discarded
  at open; the remembered revision is raised after the rename (database) and returned for the Keychain, and a
  difference between the copies is repaired from the higher. Lock: discards pending creations and code changes,
  cancels queued unlocks by generation, closes the library and wipes keys. Every refusal leaves files unchanged
  except L10 (key-check repair) and L13 (journal repair after the person agrees).
- **Security boundaries**: Passwords and typed codes cross the FFI as strings into Rust and are wiped there by
  `kafkade-crypt`. The vault key crosses only for the biometric item (export after a password or code unlock,
  import for a biometric unlock). The database key never leaves Rust. The recovery code crosses once, for display,
  in `FfiPendingVault` / `FfiPendingCode`, which `Redaction.swift` hides from descriptions. The complete header
  stays in the vault directory; nothing goes to iCloud (sync is Phase 3). Keychain items are device-only.
- **Unchanged guarantees**: Ledger behaviour above the store (accounts, transactions, register, reports, import,
  export); the panic guard and `panic = "unwind"`; lock generations and the owner actor; SQLCipher with
  CommonCrypto on Apple; auto-lock and the privacy cover; the plaintext export's warning and staging.

## Verification *(mandatory)*

Commands are in [quickstart.md](quickstart.md). Results are filled in during implementation.

| Criterion | Command or procedure | Result | Evidence |
| --- | --- | --- | --- |
| FR-001 | `cargo tree -p ldgr-ffi -i kafkade-crypt`; review: no format code in ldgr (no `KHDR`/`KCHK` parsing, no Argon2 or XChaCha calls in the shipped path) | Pass | kafkade-crypt from the v0.2.0 tag (Cargo.lock); review: no Argon2, XChaCha, HKDF, KHDR or KCHK code in ldgr-ffi's shipped path |
| FR-002 | `cargo tree -p ldgr-ffi -i kafkade-store`; `refusal_l1_unsafe_engine` (plain SQLite build) | Pass | kafkade-store from the tag; refusal_l3 produced for real; L1, L2 by mapping (revision 6) |
| FR-003 | `v1_vault_is_left_alone`; review: `migrate.rs` and the migration exports removed | Pass | v1_vault_is_left_alone; migrate.rs and the migration exports removed |
| FR-004 | Review against R1–R13: every overlap uses kafkade-core; ldgr's own only for S2 locks, D5 Keychain, passphrase policy | Pass | Review: ldgr keeps only the lock files (S2), its Keychain code (D5) and the passphrase policy; S1, S4–S7 reported instead of worked around |
| FR-005 | `cargo test -p ldgr-core storage::schema::` — `migration_set_creates_schema`, `ahead_is_too_new`, `unmarked_is_refused` | Pass | migration_set_creates_schema, ahead_is_too_new, unmarked_is_refused, released_steps_never_change |
| FR-006 | `vault_creation_checks_policy_first` (weak, 11-char and 1,025-byte passwords; no key made) | Pass | vault_creation_checks_policy_first, new_password_checks_policy_then_format |
| FR-007 | `VaultUITests.testCreateVaultThenUnlockAfterRelaunch`; review: no copy or share control | Pass | testCreateVaultThenUnlockAfterRelaunch (iOS, Mac); review: no copy or share control on the code |
| FR-008 | `interrupted_creation_*` (fault injection after each write); `a_lock_or_cancel_discards_a_vault_being_created` | Pass | interrupted_creation_after_every_step, a_lock_or_cancel_discards_a_vault_being_created |
| FR-009 | `vault_uses_default_hashing_settings` (header's settings equal `HashingSettings::DEFAULT`) | Pass | vault_uses_default_hashing_settings |
| FR-010 | `refusal_k2_wrong_password`, `refusal_k3_changed_slot`, `refusal_k4_slot_from_other_library`: identical error and message | Pass | refusal_k2_wrong_password, refusal_k3_changed_slot, refusal_k4_slot_from_other_library |
| FR-011 | `AppTests.testBiometricItemAccessControl`; manual §6.2 | Pass; device Blocked | testKeychainItemNamesAndAccess (ad-hoc-signed simulator); manual §6.2 on a device not run |
| FR-012 | `vault_recovery_code_unlocks_and_requires_new_password`; `refusal_c1`…`c4`, `refusal_c8`; `VaultUITests.testRecoverWithCodeAndSetNewPassword` | Pass | vault_recovery_code_unlocks_and_requires_new_password, refusal_c1…c4, refusal_c8; testRecoverWithCodeAndSetNewPassword (iOS, Mac) |
| FR-013 | `refusal_k1_settings_out_of_limits` (returns before any hashing, timed) | Pass | refusal_k1_settings_out_of_limits |
| FR-014 | `remembered_revision_refuses_older`, `remembered_copies_are_repaired`, `biometric_unlock_never_raises_remembered` | Pass | remembered_revision_refuses_older, remembered_copies_are_repaired, biometric_unlock_opens_and_never_raises_remembered |
| FR-015 | `lock_discards_pending_code_change`, existing lock tests rewritten | Pass | lock_discards_pending_code_change and the rewritten lock tests |
| FR-016 | `change_password_replaces_only_its_slot`, `new_code_replaces_only_its_slot`, `changes_need_the_current_password`; `VaultUITests.testChangePassword` | Pass | change_password_replaces_only_its_slot, new_code_replaces_only_its_slot, changes_need_the_current_password; testChangePassword (iOS, Mac) |
| FR-017 | `VaultUITests.testNewRecoveryCode` (confirmation and the warning text) | Pass | testNewRecoveryCode (iOS, Mac) |
| FR-018 | `interrupted_change_*` (fault injection); `pending_header_is_discarded_at_open` | Pass | interrupted_change_after_every_step, pending_header_is_discarded_at_open |
| FR-019 | `refusal_l*` tests (L1–L18) map to the error in contracts/ffi-vault.md; `VaultUITests.testStoreProblems` | Pass | refusal_l1…l18; testStoreProblems (iOS, Mac) |
| FR-020 | Every `refusal_*` test hashes all files before and after; L10, L13 the only changes | Pass | Every refusal_* test compares file hashes before and after; only L10 and L13 change files |
| FR-021 | `reset_is_explicit_and_refused_while_the_vault_is_open` (rewritten); `reset_removes_library_and_v1_files`; `AppTests.testResetDeletesKeychainItems` | Pass | reset_is_explicit_and_refused_while_the_vault_is_open, reset_removes_library_and_v1_files, testResetDeletesKeychainItems |
| FR-022 | The `refusal_*` set covers K1, K2, K5, K10, C1–C4, C8, L1–L18 | Pass | cargo test -p ldgr-ffi refusal_ (K1, K2, K5, K10, C1–C4, C8, L1–L18) |
| FR-023 | `errors_carry_no_secrets` (every error's `Display`/`Debug` against the test's password, code and key bytes); Swift redaction tests | Pass | errors_carry_no_secrets; testVaultRecordsAreRedactedAndErrorsMapOneToOne |
| FR-024 | `key_header_unlock_baseline` (host); `VaultPerformanceUITests` on the A13 iPhone and the Mac; kafkade-core report linked from #455 | Partial | key_header_unlock_baseline (host): ~148 ms at 1 lane; VaultPerformanceUITests on the Mac and an A13 iPhone not run (Blocked); report draft pilot-report.md |
| SC-001 | `VaultUITests` full flow on iOS Simulator and Mac in CI | Pass (local) | VaultUITests 5/5 on iOS Simulator and Mac; CI run pending |
| SC-002 | `cargo test -p ldgr-ffi refusal_` | Pass | cargo test -p ldgr-ffi -p uniffi-bindgen: 127 passed |
| SC-003 | `cargo test -p ldgr-ffi interrupted_` | Pass | interrupted_creation_after_every_step, interrupted_change_after_every_step |
| SC-004 | `working_store_is_encrypted_at_rest` (rewritten: no `SQLite format 3` header, no fixture text in any file) | Pass | working_store_is_encrypted_at_rest |
| SC-005 | `errors_carry_no_secrets`; Swift redaction tests | Pass | errors_carry_no_secrets; Swift redaction tests |
| SC-006 | `VaultPerformanceUITests` on an A13 iPhone (quickstart §5) | Blocked | No A13 iPhone yet |
| SC-007 | `v1_vault_is_left_alone`; `VaultUITests.testStoreProblems` (`v1-vault`); manual §6.1 | Pass; device Blocked | v1_vault_is_left_alone; testStoreProblems (v1-vault fixture); manual §6.1 on a device with an old vault not run |

CI: the change touches `Cargo.toml`/`Cargo.lock`, `crates/`, `bindings/swift` and `apps/ios`, so every gating job
runs; `VaultUITests` is a key journey on pull requests. No workflow change.

## Revisions

<!-- Append approved changes to the plan here instead of rewriting it. -->

### 2026-12-27 — implementation (for the maintainer's review)

Found while implementing; none changes a spec decision.

1. **`vault_metadata` table** in migration step 1, for the vault's name (data-model.md didn't say where it lives).
2. **`kdf_params` (dormant, `server-sync`) always fails**: `kafkade-crypt` doesn't expose the header's salt or
   hashing settings, so the dormant two-secret sign-in has nothing to read. Special case S4.
3. **`ldgr-ffi` feature `sqlcipher-openssl`**, enabled only by `ldgr-server`'s dev-dependency: when the dormant
   crates build alongside, Cargo unifies a vendored-OpenSSL SQLCipher into the build, and `kafkade-store` then
   (correctly) refuses CommonCrypto as the provider. The shipped app never enables it. Special case S7.
4. **Dormant CLI migration** copies `application_id` and `user_version` after `sqlcipher_export`, which doesn't
   copy them, so its tests keep passing under the runner.
5. **Mapping choices**: a damaged (not newer) `library.khdr` classifies as `Vault` and unlocking it gives
   `StoreUnreadable`; typing another valid code during confirmation gives `RecoveryCodeDoesntOpen`; header changes
   are serialized under `.create.lock`; a biometric unlock may repair the database copy of the remembered revision
   from a higher Keychain copy (never raising it beyond what was seen); a failed key-check repair (L10) is ignored
   and the library still opens. `StoreUnreadable` carries no reason code.
6. **L1 and L2** can't occur in a SQLCipher build: tested by mapping `OpenError::UnsafeEngine` values;
   `kafkade-store`'s own tests cover those rows. L3 is produced for real.
7. **Removed `lib.rs` tests**: `lock_during_schema_setup_cancels_the_unlock` (opening no longer writes the
   schema), the plaintext-migration and ldgr keying tests, the staged hard-link tests; the second-device sync tests
   moved behind `server-sync`.
8. **Docs (research R15)**: `docs/security/vault-format-spec.md` stays as the vault v1 spec with a "replaced in the
   app" banner, because the v1 guide, test vectors, diagrams and sync blob format link to it; the new page
   [docs/security/shared-vault.md](../../docs/security/shared-vault.md) describes the app's vault, and `AGENTS.md`
   points to it. The threat model gets the app's rows; its full rewrite stays with #384.

New special cases for kafkade-core (with S1–S3 in research): **S4** the header's hashing settings and salt aren't
readable (FR-009 and K1 tests read them at byte offsets, in tests only); **S5** `RecoveryCode` has no equality, so
ldgr compares `display()` strings; **S6** `kafkade_store::create` uses its own temporary name, so only
`.create.pending` proves which leftover files an interrupted creation owns; **S7** naming the provider is fragile
when Cargo unifies an OpenSSL SQLCipher into the build. **S3 evidence**: 4 lanes take as long as 1, because
`kafkade-crypt` builds `argon2` without its `parallel` feature.

### 2026-12-27 — independent review (gpt-6.2-sol, three rounds; for the maintainer's review)

Fixes made (each with a test that fails without it):

1. **Face ID with nothing remembered** pinned the header's own, unproven revision. It now returns `Conflict`
   ("unlock with your master password once"), keeps the key, and pins nothing.
2. **The remembered revision only goes up**: `raise_remembered` reads, compares and writes in one immediate
   transaction; unlock raises it before repairing the key check, migrating or installing, then checks the header
   against what is stored; a header change checks the database copy under the creation lock before publishing.
   The Keychain copy is updated in place and never lowered.
3. **Password validity is kafkade-crypt's**: ldgr no longer enforces the length and byte limits (it measured
   bytes before NFC, so it could refuse a password the format accepts); it keeps only the `zxcvbn` score. Swift
   compares confirmations as strings, since the format hashes the NFC form.
4. **Rollback checks before changes**: the Keychain copy is checked before the database is opened, and the
   database copy before the key check is repaired or a migration runs.
5. **`library_id()`** returns the open library's id while unlocked; the header's while locked is only a hint.
   Swift saves the returned revision only when the two agree.
6. **A failed `create`** that left files in place removes them with its marker, so the next creation isn't
   blocked.
7. **Transient file errors** (`File`, `CantWrite`) are `IoError`, shown inline to retry, not a store problem.

Not changed, with reasons: the open library's diagnostic `storage_cipher_provider` stays (only tests use it, to
show N-02 on the shipped build; kafkade-store enforces the provider). Two concurrency cases the reviewer still
listed in round 3 were judged not blocking: a session installed just after a concurrent header change (equivalent
to unlocking a moment earlier; the vault key never changes in place, and later changes are checked with
`check_builds_on`), and two processes writing the Keychain copy at once (iPhone runs one process, the Mac app one
instance, and saves run on the main actor; the database copy is transactional).

New special cases for kafkade-core: **S8** the NFC-normalized password isn't exposed, so ldgr normalizes once more
only to score it; **S9** `kafkade_store::open` repairs a journal before the app can check its remembered revision;
**S10** `kafkade_store::create` syncs a read-only handle, which fails on Windows (`create.rs:71`); kafkade-core's
CI has no Windows leg.

### 2026-12-29 — kafkade-core v0.2.1: KafkadeKit and the shared checks (for the maintainer's review)

kafkade-core `v0.2.1` released `KafkadeKeychain`, `KafkadeProtection` and `kafkade-testkit`. Under FR-004 and D5
ldgr adopts them within this spec (Phase 10 in tasks.md):

1. **`KafkadeKeychain` replaces ldgr's vault-key and remembered-revision Keychain code.** Items become
   `vault.<library_id>` and `header-seen.<library_id>` in ldgr's access group (`<team prefix>com.kafkade.ldgr`),
   service `com.kafkade.ldgr`. The vault key uses `FaceID.userPresence` (Face ID, Touch ID or the passcode), the
   option that keeps R-02's passcode fallback; ldgr's `[.biometryCurrentSet, .or, .devicePasscode]` has no
   KafkadeKeychain equivalent (`currentBiometry` drops the passcode). The difference: enrolling a new face or finger
   no longer invalidates the item, which needs the passcode anyway. Reported (S11). The dormant server credentials
   stay in ldgr's code (not a vault key).
2. **Swift only moves bytes** (kafkade-core design): the "never lower" comparison added to Swift after the review
   goes; Rust returns a revision never lower than the Keychain copy it was given, and Swift saves what Rust returns.
3. **`KafkadeProtection`**: the vault folder gets `FileProtection.complete` through `FileProtector` (ADR-013 §8; read
   back in tests), and stays in device backups, as ADR-013 §8 allows. The privacy cover uses kafkade-core's
   `shouldCover(_:)` for when to cover, but keeps ldgr's window above every sheet: `coverWhenInactive` must be
   applied to each sheet, and a missed one would show content in the app switcher. Reported (S12).
4. **`kafkade-testkit`** (dev-dependency): the four shared checks C1–C4 run in `ldgr-ffi`'s tests on creating,
   unlocking, the migration and one save, with test-only points around each commit and ticks from SQLite's progress
   handler.
5. **Measurement**: the Mac app's timings for User Story 5; the A13 iPhone stays blocked.
6. **`v0.2.2`** (released the same day): `kafkade-store` keeps SQLite's temporary storage in memory and refuses
   database code that can't (`UnsafeEngine::TemporaryFiles`, rows L19 and L20), so ldgr's own temporary-storage test
   goes; ldgr maps the refusal to `StoreUnsafe` (test `refusal_l19_l20_temporary_files`) and sets no `temp_store`.
   All `kafkade-*` crates and KafkadeKit move to `v0.2.2`.

## Approval

| Date | Gate | Decision |
| --- | --- | --- |
