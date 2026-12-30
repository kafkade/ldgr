# Contract: ldgr's use of kafkade-store v0.3.0

ldgr's foreign-function surface doesn't change: `crates/ldgr-ffi/src/ldgr.udl`, the generated Swift bindings and
`LdgrSwift` keep every function, record and error. The verification checks it with `git diff` on those paths. This
file is the internal contract between `ldgr-ffi` and kafkade-store, from kafkade-core's
[store contract](https://github.com/kafkade/kafkade-core/blob/v0.3.0/specs/010-store-inspect-create/contracts/store.md).

## Calls ldgr makes

| kafkade-store item | Where in ldgr | Purpose |
| --- | --- | --- |
| `create(path, key, app, provider, &schema::MIGRATIONS, schema::MIGRATIONS.last_step())` | `vault.rs` `publish_new_vault`; test-only `open_as_second_device_now` (`server-sync`) | Create a migrated library ([research R2](../research.md#r2-creating-with-the-migration-set)) |
| `CreateError` and `CreateError::published()` | `publish_new_vault` | Undo only this attempt ([R3](../research.md#r3-undoing-a-failed-creation-from-createerror)) |
| `inspect(path, key, app, provider)` and `Present::any_library_file()` | `publish_new_vault`, before writing the marker | Create only into an empty place ([R4](../research.md#r4-inspecting-before-creating-d1-c)) |
| `LibraryPaths::new(path)` and its five paths, `LibraryPaths::leftover(name)` | `classify`, creation cleanup, abort, `reset` | Exact names ([R5](../research.md#r5-exact-names-for-cleanup-and-reset-d1-b-part-of-c)) |
| `open`, `Opened`, `Repair`, `KeyCheckState`, `Library::repair_key_check`, `OpenError` | `open_store`, `finish_open` | Unchanged |
| `MigrationSet`, `Migration`, `Progress`, `StoreError`, `MigrationSet::last_step()` | `ldgr-core` `storage::schema` | Unchanged set; `last_step()` is new and used for `create` |

ldgr never calls `create` and then `MigrationSet::migrate` on the new library.

## Guarantees ldgr relies on

- A library at `library.db` has reached the step ldgr named (vault format, "Creating"); an interrupted `create`
  leaves only leftovers, which the next `create` at the path removes.
- `inspect` changes no file when ldgr holds no connection to the library, and returns `UnsafeEngine` before touching
  any file.
- `open` and `inspect` never close a handle on the database file outside SQLite, so a connection ldgr holds keeps
  its locks (L28).
- ldgr serializes creation at the path (`.create.lock`) and opening against reset (`.open.lock`), as kafkade-core
  requires of apps.

## Guarantees ldgr gives

- Every new kafkade-store error maps to an existing `LdgrError` ([data model](../data-model.md#error-mapping)), with
  no path, key or content added to its message.
- Every exported FFI function stays inside the panic guard.
- Files ldgr removes are named exactly ([data model](../data-model.md#what-each-operation-may-remove)).
