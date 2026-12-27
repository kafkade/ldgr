# Research: Adopt kafkade-core's Protected key header and safe store (Phase 1 pilot)

Phase 0 for [plan.md](plan.md). Each item records a decision, why, and what else was considered. Sources were read
on 2026-12-27: ldgr `main` at `505b7f7`, kafkade-core `v0.2.0` (`542b1b2`).

## R1: How ldgr takes kafkade-core

- **Decision**: Depend on `kafkade-crypt` and `kafkade-store` from the `v0.2.0` release tag, both from the same
  source, with `Cargo.lock` committed, as kafkade-core's
  [conventions](https://github.com/kafkade/kafkade-core/blob/main/docs/conventions.md) say:
  `{ git = "https://github.com/kafkade/kafkade-core", tag = "v0.2.0", version = "0.2.0" }` in the root
  `[workspace.dependencies]`. `kafkade-crypt` goes into `ldgr-core` (no file, network or platform access, and it
  builds for the web with its `wasm-js` feature). `kafkade-store` goes into `ldgr-core` behind the existing
  `sqlite` feature for the migration runner only, and into `ldgr-ffi` with its `sqlcipher` feature for creating
  and opening, because opening touches files and file access belongs in `ldgr-ffi` (Key Design Constraint 1).
- **Rationale**: One source and one version for every `kafkade-*` crate; the tag is immutable. Both crates use
  `rusqlite` 0.44, as ldgr does, so there is one SQLite in the app. kafkade-core's MSRV (1.91) is below ldgr's
  (1.95). Both crates are `AGPL-3.0-only`, which `deny.toml` already allows.
- **Alternatives considered**: Copying the code (forbidden: ADR-016, FR-001, FR-004). A path dependency on a local
  checkout (not reproducible in CI). Waiting for crates.io (not planned before Phase 4).
- **Note**: `cargo deny` can't report advisories for Git dependencies, so kafkade-core's own
  `security/affected.json` and release notes are where fixes are announced. A fix within this spec means moving
  the tag (FR-004).

## R2: Files in the vault directory

- **Decision**: New names, so nothing written by the earlier build can be mistaken for the new library:

  | File | What it is |
  | --- | --- |
  | `library.khdr` | Key header, complete form (`KHDR` version 0). Written last when creating |
  | `library.khdr.pending` | A changed header before it replaces `library.khdr`; discarded if found at open |
  | `library.db` | SQLCipher 4 database, raw key, created and opened only through `kafkade-store` |
  | `library.db.kchk` | Key check (`KCHK` version 0), named by the format after the database |
  | `library.db-journal`, `-wal`, `-shm` | SQLite's own journals |
  | `.create.lock`, `.create.pending`, `.open.lock` | ldgr's coordination files, unchanged in meaning |

  `vault.ldgr`, `vault.db` and `vault.db.plaintext.bak` (and their journals) are vault v1. `store_state` reports
  them as `Unsupported` and nothing opens, changes or removes them except reset (FR-003, SC-007).
- **Rationale**: Separate names make "earlier build" a file-name check with no parsing of the old format, and the
  key check's name follows the format's rule.
- **Alternatives considered**: Keeping `vault.db` and `vault.ldgr` (a v1 file would be read as a damaged new one).
  A subfolder per library id (no use until sync, when the format's zones name libraries).

## R3: Creating a library

- **Decision**: Keep ldgr's two-step creation and its `.create.lock` / `.create.pending` protocol, with the shared
  pieces inside it:
  1. `begin_vault_creation(password, name, generation)`: check ldgr's passphrase policy (R9), then
     `NewPassword::new`, then `kafkade_crypt::create_vault(app, password, HashingSettings::DEFAULT, now_ms)`. Hold
     the `NewVault` (vault key, library id, recovery code, header) in memory and return the code's display form.
     Nothing is written.
  2. `confirm_vault_creation(attempt, typed_code, generation)`: read the typed code with
     `RecoveryCode::read_typed`; it must equal the pending code (C1 to C3 messages for a typo). Then, under
     `.create.lock`: write `.create.pending`; `kafkade_store::create(library.db, database key, app,
     Provider::CommonCrypto)` (OpenSSL off Apple); run ldgr's migration set (R10); write ldgr's metadata (vault
     name) and the remembered revision 1; close; write `library.khdr` through a temporary file and rename;
     remove `.create.pending`; open the library normally.
- **Rationale**: `kafkade-store`'s `create` refuses if the database, a journal or the key check exists (L16) and
  is all or nothing for the database itself. The header written last means a library without `library.khdr` was
  never finished: `.create.pending` proves which attempt owns the leftover files, so a retry removes only those,
  as today (FR-008).
- **Alternatives considered**: Hard-linking a staged `vault.db.creating`, as today (the key check is named after
  the database file, so a staged name would leave a key check with the wrong name). Writing the header first (an
  interrupted creation would leave a header that opens nothing).

## R4: The three ways to unlock

- **Decision**:
  - **Password**: `KeyHeader::read`, then `unlock_with_password` (which checks limits before hashing, K1, then the
    slot and `mac`), then the remembered-revision check (R5), then open the database (R7).
  - **Recovery code**: `RecoveryCode::read_typed` (C1 to C3), `unlock_with_code` (C4, C8), then the same. The
    session is marked *recovered*: the app shows only the new-password screen, and the one FFI call that sets a
    password without the current one is allowed only in such a session (R6, FR-012).
  - **Face ID or Touch ID**: Swift reads the vault key from the biometric item (R11) and passes it in.
    `KeyHeader::read` gives the library id; `VaultKey::database_key` derives the database key; opening the
    database and its key check prove the key. The remembered-revision check runs against the header's revision
    and commit, but the remembered values are only raised after a password or code unlock.
- **Rationale**: Every key operation is `kafkade-crypt`'s. A wrong password, a changed slot and a bad `mac` reach
  the person as one message (K2 to K4).
- **Finding for kafkade-core (S1)**: `kafkade-crypt` keeps its header `mac` check private. An app that already
  holds the vault key (biometric unlock) can't authenticate the header with it through the public API, so the
  biometric path relies on the database open and the key check. ldgr doesn't add its own `mac` check (FR-004).
  Reported to kafkade-core's stop and check as a special case: a public "verify this header with this vault key"
  would let the biometric path refuse a swapped header too.
- **Alternatives considered**: Storing the password for biometric unlock (forbidden, FR-011). Running the password
  path's checks with a stored database key (the format keeps the vault key on the device, and the database key
  alone can't change slots).

## R5: The remembered revision

- **Decision**: Keep the highest revision and commit in the database (a one-row table, `key_header_state`, in the
  first migration step) and in a device-only Keychain item that Swift owns. Swift passes its copy into each unlock
  as `FfiRemembered?`; Rust takes the higher of the two (by revision; the same revision with another commit is
  rolled back, K5) and calls `KeyHeader::check_not_older`. After a password or code unlock, Rust raises the
  database copy if the header is newer and returns the value Swift must save. If the copies differ after a crash,
  the higher one counts and the other is repaired from it.
- **Rationale**: The format asks for both copies. The database copy can only be read after the database is open,
  so the check runs between opening and handing the session to the app; a refusal closes the database and keeps
  nothing open.
- **Alternatives considered**: Keychain only (lost with the Keychain, and not readable by Rust tests). Database
  only (an attacker who replaces both the header and the database with an older pair wins).

## R6: Changing the password or the code, and recovery

- **Decision**: Follow the format's rules for a library that has never synced
  ([changing them, Protected](https://github.com/kafkade/kafkade-core/blob/main/docs/vault-format.md#changing-them-protected)):
  - `change_password(current, new)`: unlock the current header with `current` (wrong password: K2 message), check
    ldgr's policy on `new`, `with_new_password(app, &vault_key, &new, DEFAULT, now_ms)`, write
    `library.khdr.pending`, rename it over `library.khdr` (the moment the change counts), raise the remembered
    revision in the database, return it for the Keychain.
  - `begin_new_recovery_code(current)` returns the new code's display form, holding the new header in memory;
    `confirm_new_recovery_code(attempt, typed)` checks the typing and writes it as above. Lock or cancel discards it.
  - `set_password_after_recovery(new)`: only in a *recovered* session; the same as `change_password` without the
    current password, using the vault key the code opened.
  - At open, a leftover `library.khdr.pending` is removed (it never counted) and the remembered revision is raised
    to match `library.khdr`.
- **Rationale**: Each change replaces one slot (`kafkade-crypt` keeps `made_at` of the other), and the rename is
  atomic on APFS, so an interruption leaves the old or the new header, never neither (FR-018, SC-003).
- **Alternatives considered**: Writing the header in place (not atomic). Keeping the old header as a backup file
  (it would still open with the old password, against FR-016).

## R7: Safe opening and its results

- **Decision**: Open with `kafkade_store::open(library.db, key, app, provider, repair)`. Map its results:

  | `kafkade-store` result | ldgr result | Screen |
  | --- | --- | --- |
  | `UnsafeEngine(..)` | `StoreUnsafe` | Store problem: "This build of ldgr can't open encrypted data safely." No reset offered |
  | `NotFound` | `FfiStoreState::MissingStore` | Store problem, reset |
  | `NotEncrypted` | `StoreUnreadable` (not an encrypted library) | Store problem, reset |
  | `ProbablyWrongKey` | Password and code paths: the header is already proven, so the database doesn't belong to it: `StoreMismatch`. Biometric path: the stored key is stale: biometric unlock is turned off and the password asked for | Store problem, reset / Unlock |
  | `ProbablyDamaged`, `WrongKeyOrDamaged` | `StoreDamaged` / `StoreUnreadable` | Store problem, reset |
  | `NeedsRepair` | `StoreNeedsRepair` | Ask "Repair and open?"; yes reopens with `Repair::AllowIfKeyCheckMatches` |
  | `Busy` | `StoreBusy` | Unlock shows "ldgr is open in another process" |
  | `KeyCheckNewer` | `StoreTooNew` | Store problem, no reset needed |
  | `File(_)`, `Database(_)`, `CantWrite` | `StoreUnreadable` with a reason code | Store problem, reset |

  After a successful open with `KeyCheckState::NeedsRepair`, call `repair_key_check` (L10). With
  `KeyCheckState::Unsupported`, leave it (L11). `library.khdr` with a newer `KHDR` version gives `StoreTooNew`
  (K10).
- **Rationale**: Every row of the format's local-library table reaches the person as its own message (FR-019),
  and the only file changes are the ones the format allows (FR-020).
- **ldgr's own guards**: `kafkade-store` refuses plain SQLite, old SQLCipher and the wrong provider before any file
  is touched (L1 to L3), which replaces ldgr's `open_encrypted_db` / `key_db` guard (FR-004). AGENTS.md's
  invariant ("refuse unless SQLCipher is active and keyed") is now met by `kafkade-store`; the AGENTS.md text is
  updated to say so.
- **Finding for kafkade-core (S2)**: `kafkade-store` has no file lock or lease. ldgr keeps its `.open.lock` lease
  (shared while open, exclusive for reset) and `.create.lock`, because Mac windows share one process and reset must
  not delete files under an open library. Reported as a special case: every app with reset needs the same.

## R8: Argon2id settings

- **Decision**: `HashingSettings::DEFAULT`: 128 MiB, 3 passes, **1 lane**. This is a refinement of D3's text,
  which said "4 lanes, as today": kafkade-core chose 1 lane for the lowest settings (its plan P3), and FR-004 says
  ldgr takes kafkade-core's choice. Needs the maintainer's approval (plan, "Refinements for approval").
- **Rationale**: These are the provisional lower limits the pilot exists to measure. One lane makes an unlock
  slower on a phone with several cores than four lanes at the same memory and passes; the measurement shows
  whether that is acceptable.
- **Finding for kafkade-core (S3)**: ldgr ran 4 lanes until now; the measurement (R12) records both 1 and 4 lanes
  so kafkade-core can choose with evidence.
- **Alternatives considered**: `HashingSettings::new(131_072, 3, 4)` (within limits, but ldgr's own choice over
  kafkade-core's default, against FR-004).

## R9: Password rules

- **Decision**: ldgr's `crypto::passphrase` policy (at least 12 characters counted after NFC, `zxcvbn` score at
  least 3 with the vault name as user input) runs first; then `NewPassword::new` applies the format's rules (NFC,
  at most 1,024 bytes, at least 12 scalar values). Unlock uses `Password::new` only.
- **Rationale**: The format allows an app to ask for more (FR-006). The password text crosses the FFI as a string,
  as today, and is wiped by `kafkade-crypt` after use.

## R10: Schema migrations (D2)

- **Decision**: `ldgr_core::storage::schema` declares one `kafkade_store::MigrationSet` named `ldgr`, with one
  step: today's schema at version 9 written as a single step (tables, indexes, triggers and the
  `key_header_state` table from R5), without the `schema_version` table. `migrate` runs on create; open checks
  `progress` and refuses `Ahead` as `StoreTooNew`, and `UnmarkedNotEmpty`, `UnmarkedNumbered` or `AnotherSet` as
  `StoreUnreadable`. Later schema changes are new steps.
- **Rationale**: kafkade-core settled the runner for every app; every library is new; the nine steps exist only
  for stores that no longer open. `storage::schema`'s existing tests are rewritten against the runner.
- **Alternatives considered**: Keeping `schema_version` beside the runner (two version sources).

## R11: Keychain items (D5)

- **Decision**: ldgr's `KeychainManager` keeps two items, both `ThisDeviceOnly`, never synced:
  - Biometric item, account `vault-key.<library id hex>`: the 32-byte vault key, with
    `[.biometryCurrentSet, .or, .devicePasscode]` and `WhenUnlockedThisDeviceOnly`, as today's item.
  - Remembered revision, account `key-header.<library id hex>`: `revision u32 ‖ commit[16]`, no access control,
    `AfterFirstUnlockThisDeviceOnly`.

  The earlier build's `vault-device-key-v1` item is deleted at launch by `LegacyCleanup`. Reset deletes every
  ldgr item. When `KafkadeKeychain` is released, it replaces this code (D5, FR-004).
- **Rationale**: The library id in the name keeps a reset-and-recreate from finding the previous library's items.

## R12: Measuring password hashing (User Story 5)

- **Decision**: Two measurements:
  - Host baseline: an `#[ignore]` test in `ldgr-ffi`, `key_header_unlock_baseline`, run with
    `cargo test -p ldgr-ffi --release -- --ignored --nocapture`, printing creation and unlock times at 1 and 4
    lanes.
  - Device: an opt-in UI test, `VaultPerformanceUITests`, run like the N-09 report timings
    (`TEST_RUNNER_LDGR_PERF=1`, release XCFramework), timing 10 creations and 10 password unlocks through a
    Debug-only hook that reports the core's elapsed time, and peak memory with `XCTMemoryMetric`. It runs on the
    slowest iPhone iOS 26 supports (A13) and on the maintainer's Mac.

  Results go into a kafkade-core issue with the procedure, linked from #455, together with S1 to S3 and any other
  special case found while implementing.
- **Rationale**: The timings must come from a release build on the device itself; the UI-test route is the one
  ldgr already uses for N-09.
- **Blocked until**: an A13 iPhone is available (SC-006).

## R13: Removing ldgr's own vault code from the shipped path (D4)

- **Decision**:
  - From `ldgr.udl` and `ldgr-ffi`: `open(password)` and `open_with_session_key` are replaced (contracts);
    `export_session_key` becomes `export_vault_key`; `needs_migration`, `migrate`, `migrate_with_session_key` and
    `src/migrate.rs` are deleted; `kdf_params` moves behind `server-sync`.
  - The sync batch calls `export_pending_batch` and `ingest_batch` move behind `server-sync` as proc-macro exports
    beside the server client. The shipped app never calls them (the CloudKit path is paused, Phase 3). Under
    `server-sync`, the dormant path keys ldgr's old sealing with the shared vault key's bytes, so the dormant
    server tests keep building and passing; Phase 3 replaces all of it.
  - `ldgr-core`'s `crypto::{vault, wrap, kdf, recovery, crockford, keys, envelope, account_kdf, secret_key,
    two_skd, emergency_kit}` stay for the dormant CLI, server, WASM and the sync module; nothing in the shipped
    FFI path uses them. `crypto::passphrase` stays in use.
- **Rationale**: One vault path in the shipped app; dormant crates keep building, as AGENTS.md asks.
- **Alternatives considered**: Deleting the modules (breaks the dormant crates; D4 B, rejected).

## R14: Tests

- **Decision**:
  - `ldgr-ffi`: rewrite the lifecycle and store-safety tests (`smoke_test_vault_lifecycle`,
    `interrupted_creation_is_recovered_on_retry`, `opening_never_creates_or_empties_a_store`,
    `reset_is_explicit_and_refused_while_the_vault_is_open`, `only_confirmed_damage_routes_to_reset`, and the lock
    and cancel tests) for the new files; delete the plaintext-migration tests; add one test per refusal row in
    FR-022 (each checks the result and hashes every file before and after), recovery, both changes, the
    remembered revision, a `v1_vault_is_left_alone` test, a fault-injection test that stops after every write in
    creation and each change (test-only hook, SC-003), and a redaction test over every error's `Display` and
    `Debug` (SC-005).
  - `LdgrSwift`: tests for the new calls and error mapping.
  - App: `VaultUITests` gains recovery, change password, new code and store-problem tests (fixtures from
    `UITestHooks`: a v1 vault, a damaged database, a needs-repair journal, a newer header); `AppTests` covers the
    Keychain items and `LegacyCleanup`.
  - To keep CI time, tests that don't measure hashing create headers through a Debug/test-only hook that uses the
    format's lowest settings; there is no faster setting, so creation-heavy tests are few.

## R15: Documents to update

- `docs/security/vault-format-spec.md`: replaced by a short page pointing to the shared format, ldgr's file names
  (R2) and what ldgr adds (passphrase policy, biometric item, `.open.lock`).
- `docs/ldgr-architecture.md` §4.1–4.4, `AGENTS.md` "Key Hierarchy (Crypto)" and "Apple build invariants" (vault
  creation, store safety), `docs/security/threat-model.md` and `metadata-and-privacy.md` (Keychain items, files),
  `apps/ios/README.md` (UI tests, recovery code), `CHANGELOG.md` (Unreleased: the new vault and that earlier
  vaults can't be opened).
- Spec 003's own scope (FR-001 to FR-024) is unchanged by these documents.

## R16: Screens

- **Decision**: "Recovery key" becomes "recovery code" everywhere. New screens: "Use Recovery Code" on the unlock
  screen, the code entry, the new-password screen after recovery, and in Settings › Security "Change Master
  Password…" and "New Recovery Code…". The recovery code screen shows six groups of five characters. The store
  problem screen gains its new messages. See [contracts/vault-ui.md](contracts/vault-ui.md) and the
  [mockups](mockups/).
