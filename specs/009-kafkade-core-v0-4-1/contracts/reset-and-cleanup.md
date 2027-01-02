# Contract: reset and creation cleanup

The FFI surface doesn't change: `reset_vault()`, `begin_vault_creation`, `confirm_vault_creation` and `store_state()`
keep their signatures and their `ldgr.udl` entries. This contract states how their behaviour changes. The names are in
[data-model.md](../data-model.md).

## `reset_vault() -> FfiStoreState`

1. Refused with `Conflict` unless the vault is locked here (unchanged).
2. Discards a pending creation and a pending recovery-code change (unchanged).
3. No folder: `Empty`, with nothing taken or changed (unchanged).
4. Takes the library's lease exclusively, without waiting. If it's busy, returns `Conflict` ("the vault is open
   elsewhere; lock it everywhere first") with nothing changed (unchanged).
5. Removes ldgr's own files by exact name; "not found" is fine. If one can't be removed, returns `IoError` and the
   store's removal isn't attempted.
6. **New**: `kafkade_store::remove(lease, RemoveIfEmpty)`. If it stops, returns `IoError("the vault's files couldn't
   all be deleted; try again")`, with no path or name. `NotExclusive` is `Internal`.
7. Returns `classify()`: `Empty` after a complete reset, even if the folder is gone.

Test hook: `reset_locked` (after step 4, unchanged). Test point: `reset own files removed` (after step 5, new).

## Creation (`confirm_vault_creation` → `publish_new_vault`)

- Makes the folder and takes the library's lease exclusively (unchanged).
- **New, interrupted attempt** (`.create.pending` and no `library.khdr`): removes ldgr's leftovers, calls
  `kafkade_store::remove(lease, Keep)`, then takes the lease exclusively again (waiting up to `LEASE_WAIT`). Then it
  continues with the existing checks (header present is `Conflict`; any library file is `Conflict`).
- **New, failed attempt** after this call published the library: `kafkade_store::remove(lease, Keep)`, then removes
  `.create.pending` if it holds this attempt's number. In crash-simulating tests (`crashed()`) it leaves everything, as
  today.
- Everything else is unchanged, including the order: marker, library, schema, header last.

## Unchanged guarantees

- A library with `library.khdr`, or library files without `.create.pending`, is never removed except by an explicit
  reset.
- No removal needs or reads the vault key. Errors carry no path, name or file contents (N-03).
- `store_state()` never changes anything.
