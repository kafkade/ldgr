# Contract: What changes at ldgr's boundaries

The FFI (`ldgr.udl`) and the `LdgrSwift` API don't change: store states, unlock results and errors keep their names.
What changes is inside `ldgr-ffi` and the app. Rules are in [data-model.md](../data-model.md).

## Rust (`crates/ldgr-ffi/src/vault.rs`)

- `OpenLease` and `CreationLock` are removed; `OPEN_LOCK` and `CREATE_LOCK` are removed. Sessions hold a
  `kafkade_store::Lease` where they held an `OpenLease`.
- `unlock`: shared lease (or exclusive when repair is allowed, research R2) → read header → for a vault key,
  `header.verify` → K5 checks → `open_store` → `standing` check (research R7) → raise remembered → `finish_open`.
- `commit_header_change`: inside `BEGIN IMMEDIATE` on the session connection (research R3).
- `classify`: `kafkade_store::present` for the library's files; `library_files` and `has_database_files` go.
- `named_leftovers`, `remove_creation_leftovers`, `reset`: `kafkade_store::folder`.
- `confirm_creation`, `confirm_new_code_in`: `code == pending.code`.
- `open_error`, `create_error`, `From<StorageError>` (`lib.rs`): the mapping in the data model.

## Rust (`crates/ldgr-core`)

- `crypto::passphrase::new_password`: scores `NewPassword::as_str()`; its own normalization goes.

## Swift (`apps/ios/ldgr`)

- `VaultKeychain`: `store.exists`, `store.list` and `store.delete`; the `exists` and `sweep` closures go.
- `KeychainManager`: `itemExists`, `accounts`, `deleteAll`, `deleteItem` go; dormant server-credential functions stay.
- `LegacyCleanup`: its Keychain sweep goes if PD2 is accepted; the App Group part stays.
- `LdgrApp`: `coverScenesWhenInactive` on the `WindowGroup` root (iOS); `PrivacyCover` goes (research R10).

## Docs

- `AGENTS.md` (Apple build invariants: vault directory files), `docs/security/shared-vault.md` (files, locks),
  `crates/ldgr-ffi/src/vault.rs` module docs, `specs/003-shared-vault-pilot/pilot-report.md` (findings S1–S19 with
  what replaced each, FR-011).
