# Contract: creating a vault on kafkade-core v0.4.2

What User Story 6 changes in `crates/ldgr-ffi/src/vault.rs` (`publish_new_vault`). Follows kafkade-core's
[conventions](https://github.com/kafkade/kafkade-core/blob/v0.4.2/docs/conventions.md) ("From 0.4.2…") and its
[spec 014](https://github.com/kafkade/kafkade-core/blob/v0.4.2/specs/014-store-create-first-rows/spec.md).

## Order of creation

| # | Today (`v0.4.1`) | With `v0.4.2` |
| --- | --- | --- |
| 1 | Exclusive lease; clear an attempt proved by `.create.pending` | Same |
| 2 | Write `.create.pending` | Same |
| 3 | `kafkade_store::create(…)`: the library appears, migrated | `kafkade_store::create_with(…, \|tx\| { name; remembered revision })`: the library appears, migrated, **with its first rows** |
| 4 | Insert `vault_metadata (1, name)` and the remembered revision (`key_header_state`) | — (moved into 3) |
| 5 | Write `library.khdr` last (temporary file, link) | Same |
| 6 | Remove `.create.pending` | Same |

The step inside `create_with` writes rows only: no commit, rollback, `PRAGMA` or key change (kafkade-store refuses
them with `CreateError::FirstRowsRefused`).

## Errors

| kafkade-store returns | ldgr returns | Left at the path |
| --- | --- | --- |
| `CreateWithError::Store(e)` | As `create_error(e)` today; `published()` decides the cleanup | As today |
| `CreateWithError::Store(CreateError::FirstRowsRefused(_))` | `LdgrError::Internal` (ldgr's step never causes it) | None of the library's files |
| `CreateWithError::FirstRows(e)` | `e`, ldgr's own error | None of the library's files |

## Interruption points (kafkade-testkit)

| Point | Today | With `v0.4.2` |
| --- | --- | --- |
| `create marker written` | Yes | Yes |
| `create database made` | Library without rows | Library **with** rows |
| `create schema written` | Library with rows, no header | Removed: no such state |
| `create header temp` / `create header` | Yes | Yes |
| Inside the first-rows step (failure injected) | — | New: nothing of the library left |

## Files

Unchanged: the key header file, the key check, the library and the lease file keep their names and bytes.
`.create.pending` keeps its name; its documentation says it proves only an attempt that stopped before the key header
(D7 = A).
