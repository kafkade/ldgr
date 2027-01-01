# Data model: Adopt kafkade-core v0.4.0

Nothing persisted changes format. This records the vault folder's files and who holds what, after the move.

## Vault folder

| Name | Owner | What it is | Changed by this spec |
| --- | --- | --- | --- |
| `library.db` (+ `-journal`, `-wal`, `-shm`), `library.db.kchk` | kafkade-store | The library and its key check | No |
| `library.db.creating-…`, `library.db.kchk.tmp-…` | kafkade-store | Its leftovers, sorted by `kafkade_store::folder` | No |
| `library.db.lease` | kafkade-store | **New**: the lease's empty file; never removed, backed up or exported | Added |
| `library.khdr`, `library.khdr.pending`, `library.khdr.tmp-<32 hex>` | ldgr | The key header and its pending and temporary forms (`Other` to the store) | No |
| `.create.pending` | ldgr | Proof of ldgr's own interrupted creation (research R4) | No |
| `.create.lock`, `.open.lock` | ldgr | Lock files | **Removed**: no longer written; old copies are ignored (D2) |
| `vault.ldgr`, `vault.db*`, … | earlier builds | Vault v1, by name only, removed by reset | No |

## Lease per operation

| Operation | Lease | Wait | Busy means |
| --- | --- | --- | --- |
| Store state (`classify`) | none (advisory) | — | — |
| Create (confirm the code) | exclusive | 5 s | `StoreBusy` |
| Unlock, no repair | shared, held for the session | 5 s | `StoreBusy` |
| Unlock with repair allowed | exclusive for the open and repair, then shared for the session | 5 s | `StoreBusy` |
| Change password or code | the session's shared lease; serialized by an immediate write transaction | `busy_timeout` 5 s | `StoreBusy` |
| Reset | exclusive | 0 | Conflict "the vault is open elsewhere; lock it everywhere first" (today's text) |

## Remembered revision

Unchanged storage (`key_header_state`, the `header-seen.<library id>` Keychain item). Change: a Face ID / Touch ID
unlock that verifies the header (`KeyHeader::verify`) raises it like a password unlock (research R6).

## Error mapping (D3: messages unchanged)

| From kafkade-core | To ldgr |
| --- | --- |
| `OpenError::Busy`, `StoreError::Busy { .. }`, `LeaseError::Busy` | `StoreBusy` (reset: today's conflict) |
| `SqliteFailure` category `Damaged` | `StoreDamaged` |
| category `ReadOnly`, `OutOfSpace`, `Io` | `IoError` "the vault's files couldn't be read or written; try again" |
| category `Other` | today's mapping (`StorageError` / `StoreUnreadable`) |
| `OpenError::WrongKeyOrDamaged` | `StoreUnreadable`, as today (spec 004: without a key check, a wrong key and damage can't be told apart) |
| `CryptError::UnlockFailed` from `KeyHeader::verify` | `InvalidPassword`: the app forgets the stored key and asks for the password (plan Revisions item 2) |
| `Standing::Newer` after open | `StoreTooNew` |
| `Standing::AnotherSet`, `UnmarkedNotEmpty`, `UnmarkedNumbered`, `NotStarted` | `StoreUnreadable` |
| `LeaseError::File(_)` | `IoError` (as above) |
