# Data model: Adopt kafkade-core v0.3.0

No persisted format changes: the key header, the key check and the working-store schema (step 1 of the `ldgr`
migration set) are byte-for-byte as in spec 003. What changes is how ldgr names, creates and removes the files in the
vault folder. Decisions referenced: [research](research.md) R3–R7.

## Vault folder

| Name | Owner | What it is | Counts as |
| --- | --- | --- | --- |
| `library.khdr` | ldgr (kafkade-crypt format) | Key header; written last when creating | The ledger exists |
| `library.khdr.pending` | ldgr | A changed header before its rename | ldgr leftover |
| `library.khdr.tmp-<32 lowercase hex>` | ldgr | The header's temporary file while publishing | ldgr leftover |
| `library.db`, `library.db-journal`, `library.db-wal`, `library.db-shm`, `library.db.kchk` | kafkade-store (`LibraryPaths`) | The library's files | A library is here |
| `library.db.creating-<16 lowercase hex>` (and `-journal`) | kafkade-store (`Leftover::Creating`, `CreatingJournal`) | A database being created | Store leftover; never a library |
| `library.db.kchk.tmp-<16 lowercase hex>` | kafkade-store (`Leftover::WritingKeyCheck`) | A key check being written | Store leftover; never a library |
| `.create.lock`, `.open.lock` | ldgr | Locks | Coordination |
| `.create.pending` | ldgr | Creation marker | Proves an unfinished creation (D2) |
| `vault.ldgr`, `vault.db*`, … | earlier builds | Vault v1 | Unsupported; only reset removes |
| anything else | nobody | — | Ignored, never removed |

Only exact names match. `library.db.creating-xyz`, `library.khdr.tmp-1` or `library.notes` are "anything else".

## What each operation may remove

| Operation | Removes | Never removes |
| --- | --- | --- |
| Creation, marker present, no header (interrupted attempt) | Library's files, store leftovers, ldgr leftovers | `library.khdr`, anything else |
| Creation failed after the store published the library | Library's files | Store leftovers (the next `create` removes them), anything else |
| `kafkade_store::create` itself | Its own leftovers at this path | Everything else |
| Reset (locked, exclusive lease) | `library.khdr`, library's files, store and ldgr leftovers, `.create.pending`, vault v1 names | Anything else, the lock files |
| Unlock | `library.khdr.pending` (a change that never counted) | Everything else |

## Creation states

Within one `confirm_vault_creation`, under `.create.lock`:

```text
start ──(marker present, no header)──▶ remove leftovers by exact name
  │
  ▼
inspect(new key) ── any library file ──▶ refuse (Conflict), nothing changed
  │ none (leftovers don't count)
  ▼
write marker ─▶ create(set, last step) ─┬─ NotCreated / Migration ─▶ remove marker, error
                                         ├─ Published* ─────────────▶ remove library's files and marker, error
                                         ▼ Ok (library migrated, key check written)
                 write name + remembered revision ─▶ publish library.khdr ─▶ remove marker ─▶ best-effort unlock
```

A stop (crash) at any arrow leaves one of these, which the next launch reads:

| Left in the folder | `store_state` | Next step |
| --- | --- | --- |
| Nothing new, or store leftovers only | Empty | Create again; `create` removes the store's leftovers |
| Marker, with or without a library and leftovers | Empty | Create again; the marker lets ldgr remove them |
| A library and `library.khdr` (marker may remain) | Vault | Unlock. A marker left beside a header is ignored, and reset removes it |
| A library without header or marker | OrphanStore | Refused; only reset removes it |

## Error mapping

| From kafkade-store | ldgr error (FFI) |
| --- | --- |
| `inspect` / `CreateError::NotCreated` / `Published*` carrying `OpenError::UnsafeEngine(_)` | `StoreUnsafe` |
| … `OpenError::Busy` | `StoreBusy` |
| … `OpenError::AlreadyExists` | `Conflict` ("a working store exists without a vault header; not overwriting it") |
| … `OpenError::File(_)`, `CantWrite` | `IoError` (try again) |
| … any other `OpenError` | as `open_error` today |
| `inspect` reporting any library file | `Conflict` (as above), nothing changed |
| `CreateError::Migration(e)` | `LdgrError::from(StorageError::Migration(e))`, as `schema::initialize` today |

No new `LdgrError` variant; `ldgr.udl` and `LdgrSwift` don't change.
