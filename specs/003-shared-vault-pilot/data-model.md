# Data Model: Shared vault pilot

What spec 003 stores and holds in memory. Byte layouts are the
[vault format](https://github.com/kafkade/kafkade-core/blob/main/docs/vault-format.md)'s; this file names them and
says where ldgr keeps them. Research items are [research.md](research.md) R1–R16.

## Library (vault directory)

The app's vault directory (`LDGR_DATA_DIR` in tests) holds one library (R2):

| File | Format | Written by | Removed by |
| --- | --- | --- | --- |
| `library.khdr` | `KHDR` v0, complete form | Creation (last step), changes (rename) | Reset only |
| `library.khdr.pending` | `KHDR` v0 | A change, before the rename | The rename, the next open, or reset |
| `library.db` (+ `-journal`, `-wal`, `-shm`) | SQLCipher 4, raw key | `kafkade_store::create`, then the app | Reset only |
| `library.db.kchk` | `KCHK` v0 | `kafkade_store::create`, `repair_key_check` | Reset only |
| `.create.lock`, `.create.pending` | empty / attempt id | Creation | Creation's cleanup, reset |
| `.open.lock` | empty | Open (shared lease), reset (exclusive) | Never (empty) |
| `vault.ldgr`, `vault.db*`, `vault.db.plaintext.bak*` | vault v1 (earlier builds) | Nothing | Reset only |

### Store state (no key)

`store_state()` classifies the directory without a key, as today, with these cases:

| State | When | App shows |
| --- | --- | --- |
| `Empty` | No library files and no v1 files (lock files may exist) | Setup |
| `Vault` | `library.khdr` and `library.db` exist | Unlock |
| `MissingStore` | `library.khdr` without `library.db` | Store problem, reset |
| `OrphanStore` | `library.db` without `library.khdr` and no `.create.pending` for it | Store problem, reset |
| `Unsupported` | Any v1 file, or a `library.khdr` with a newer `KHDR` version (`TooNew` reason) | Store problem: "made by an earlier build" + reset, or "needs a newer ldgr" |

`LegacyPlaintext` goes (no plaintext store can be opened or migrated, FR-003). A `library.db` left by an
interrupted creation with `.create.pending` reads as `Empty`, and the next creation removes it (R3).

## Key header (`library.khdr`)

Held as `kafkade_crypt::KeyHeader`. ldgr reads `library_id()`, `revision()` and `commit()` from it, and never
parses its bytes itself. Validation (K1 to K5, K10) is `kafkade-crypt`'s.

### Transitions

```text
none ──create──▶ r1 ──change password──▶ r2 ──new code──▶ r3 …
                  └── recovery + new password ──▶ r(n+1)
```

Every change: `parent` = previous `commit`, `revision` + 1, written as `library.khdr.pending`, then renamed over
`library.khdr` (R6).

## Remembered revision

| Copy | Where | Written |
| --- | --- | --- |
| Database | Table `key_header_state(id = 1, revision INTEGER, commit BLOB(16))` | Creation (revision 1); after a password or code unlock if the header is newer; after each change |
| Keychain | `header-seen.<library id>` (KafkadeKeychain, since Phase 10): `revision u32 BE ‖ commit[16]` | By Swift, from the value Rust returns after the same events |

Rules (R5): the effective value is the higher revision; equal revisions with different commits are rolled back
(K5); a lower copy is repaired from the higher one; neither copy is raised by a biometric unlock.

## Recovery code

Held as `kafkade_crypt::RecoveryCode` in Rust only. Shown as `RecoveryCode::display()` (30 characters, six groups
of five). Typed text crosses the FFI as a string and is read with `read_typed`. Never stored by ldgr, never put on
the clipboard or the share sheet.

## Pending attempts (memory only)

| Attempt | Holds | Ends |
| --- | --- | --- |
| `PendingCreation` | `NewVault` (vault key, library id, code, header), name, generation, attempt id | Confirm, cancel, lock, a new attempt |
| `PendingCodeChange` | New header, new code, generation, attempt id | Confirm, cancel, lock |

Both are discarded by `request_lock` (FR-015) and wipe their keys on drop.

## Session (open library)

| Field | Meaning |
| --- | --- |
| `vault_key` | `kafkade_crypt::VaultKey`, wiped on lock |
| `library_id` | From the header |
| `header_revision` | The header's revision and commit at open |
| `unlocked_by` | `Password`, `RecoveryCode` or `VaultKey` (biometric) |
| `must_set_password` | True after a recovery-code unlock until `set_password_after_recovery` succeeds |
| `connection` | The `kafkade_store::Library`'s connection |

While `must_set_password` is true, ledger calls return `VaultLocked` except reading the vault name, so the ledger
can't be used before the new password is set (FR-012).

## Keychain items (Swift)

| Account | Value | Access |
| --- | --- | --- |
| `vault.<library id>` | Vault key, 32 bytes | KafkadeKeychain `whileUnlocked`, `FaceID.userPresence` (since Phase 10; was `vault-key.<id>` with `[.biometryCurrentSet, .or, .devicePasscode]`) |
| `header-seen.<library id>` | Remembered revision, 20 bytes | KafkadeKeychain `afterFirstUnlock`, no Face ID (was `key-header.<id>`) |
| `vault-device-key-v1` | Earlier build's session key | Deleted by `LegacyCleanup` |

## Schema (D2)

Migration set `ldgr`, step 1: the schema at today's version 9, plus `key_header_state`, minus `schema_version`.
`PRAGMA user_version` = 1 and `application_id` = the set's mark after creation (R10).
