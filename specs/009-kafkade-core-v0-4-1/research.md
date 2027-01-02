# Research: Adopt kafkade-core v0.4.1

**Feature**: [spec.md](spec.md), accepted 2027-01-01 (D1 = B, D2 = B, D3 = A). Sources are the repository and
kafkade-core at tag `v0.4.1`, read on 2027-01-01.

## R1: What moves, and what stays ldgr's

- **Decision**: three places move to `kafkade_store::remove`:
  - reset (`Vault::reset`);
  - clearing an interrupted creation (`remove_creation_leftovers`, from `ensure_empty_for_creation`);
  - undoing a failed creation (`publish_new_vault`'s `abort`, via `remove_database_files`).

  Both creation helpers go. ldgr keeps removing only its own files by exact name: vault v1's files, `.create.pending`,
  `library.khdr`, and `library.khdr.pending` / `library.khdr.tmp-…` (`is_ldgr_leftover`). The header-change cleanup
  (`discard_pending_header`) and `publish_new_file`'s temporary file are ldgr's own files and stay as they are.
- **Rationale**: D1 = B. kafkade-core's conventions ("From 0.4.1, to remove a library…") list a reset and "discard an
  unfinished first launch". Its SC-005 asks each pilot to drop its own removal.
- **Alternatives considered**: reset only (D1 = A); not chosen.

## R2: Reset's order and its lease

- **Decision**: reset keeps its checks (locked, pending creation and code change discarded, a missing folder is
  `Empty`) and takes `Lease::exclusive(db, Duration::ZERO)` as today (busy is `Conflict`). Then:
  1. ldgr's own files, by exact name, ignoring "not found". Any other failure stops reset with the same I/O error as
     today, before the store's removal.
  2. A test point, `reset own files removed`.
  3. `kafkade_store::remove(lease, FolderChoice::RemoveIfEmpty)` (D2 = B).

  Then `classify()` as today. A missing folder classifies `Empty`. If the store reports the lease's file `Kept`, reset
  still returns `classify()`, because what's left opens nothing. On Apple systems that can't happen: kafkade-core
  removes the lease's file while still holding the lease (its contract). So it has no ldgr test.
- **Rationale**: kafkade-core's calling order is: take the lease exclusively, close the app's connections (reset
  already requires a locked vault), remove the app's files, then `remove`. A stop between steps 1 and 3 leaves a
  library without a header. `classify` calls that `orphanStore`, and the store-problem screen offers the reset
  again. A stop inside step 3 leaves nothing that opens (kafkade-core L41).
- **Alternatives considered**: removing the header after the library. The header would then briefly outlive the
  database, which reads as `MissingStore`, also recoverable. kafkade-core asks for the app's files first, so its
  stop guarantees cover the whole tail.

## R3: Reporting a stopped removal

- **Decision**: `RemoveError::Stopped { .. }` becomes `LdgrError::IoError("the vault's files couldn't all be deleted;
  try again")`. `RemoveError::NotExclusive` can't happen, because reset holds an exclusive lease; it maps to
  `Internal`. Neither carries a path or a name (FR-007). The app already shows "Some files couldn't be deleted. Try
  again." when the state after reset isn't `empty`; an error surfaces through its existing `error` text.
- **Rationale**: matches today's wording, and kafkade-core's errors hold no paths (its FR-015).
- **Alternatives considered**: naming the kind of file (`RemovedName`). That isn't useful to the owner, and it's a
  name.

## R4: The folder after a reset (D2 = B)

- **Decision**: `FolderChoice::RemoveIfEmpty` for reset only. Nothing else in ldgr depends on the folder existing:
  - `publish_new_vault` runs `create_dir_all(&self.vault_dir)` before taking the lease;
  - `reset` and `store_state` treat a missing folder as `Empty`;
  - the app's `protectVaultFolder()` returns `nil` without a folder and runs again after creation
    (`AppState.swift`).
- **Rationale**: after a reset nothing of the vault remains. A folder holding anything else (the owner's or the
  system's files) stays, with those files.

## R5: Creation cleanup under the creation lease

- **Decision**: `publish_new_vault` already holds the library's exclusive lease (`creating`) before it checks anything.
  - **Interrupted attempt** (`.create.pending` there and no `library.khdr`):
    1. remove ldgr's leftovers (`is_ldgr_leftover` names);
    2. `kafkade_store::remove(creating, FolderChoice::Keep)`;
    3. take `Lease::exclusive(db, LEASE_WAIT)` again and re-check the header, as the code already does after taking
       it.

    The marker stays until the new attempt rewrites it (unchanged).
  - **Failed attempt** (`abort` after this call published the library): `kafkade_store::remove(creating,
    FolderChoice::Keep)`, then remove the marker only if it still holds this attempt's number. The store's removal
    releases the lease, so the check keeps a later attempt's marker. Crash-simulating tests (`crashed()`) still leave
    everything.
- **Rationale**: `remove` consumes the lease, so the creation code is arranged to hand it over and, for the
  interrupted case, take it again. The marker stays until after the store's removal: it's the proof that lets the
  next creation finish a cleanup stopped part way.
- **Alternatives considered**: removing the marker first, as kafkade-core's general order suggests for app files. A
  stop after that would leave library files with neither marker nor header, which creation refuses. The owner
  would then need a reset for what is only a failed first launch.

## R6: Pins and lockfile

- **Decision**:
  - `Cargo.toml`: `kafkade-crypt`, `kafkade-store` and `kafkade-testkit` move to `tag = "v0.4.1", version = "0.4.1"`;
    `cargo update -p kafkade-crypt -p kafkade-store -p kafkade-testkit` updates `Cargo.lock`.
  - `apps/ios/project.yml`: `KafkadeKit` `exactVersion: 0.4.1` (D3 = A). `xcodegen generate` and resolving packages
    update `Package.resolved`.
  - v0.4.1 adds no dependency (its workspace `Cargo.toml` changes only versions), so `cargo deny … check licenses`
    is unchanged.
- **Rationale**: one kafkade-core release for Rust and Swift, as its conventions show.

## R7: Tests

- **Decision**:
  - **Change** `reset_is_explicit_and_refused_while_the_vault_is_open`: after the reset, the folder is gone.
  - **Keep** `reset_removes_library_and_v1_files`: the folder stays because unrelated files are in it, and no lease file
    remains.
  - **New**: a reset stopped at `reset own files removed` leaves an `orphanStore` that doesn't open and refuses
    creation, and a second reset finishes.
  - **New**: a reset whose removal stops (a folder where the key check would be) returns the path-free I/O error, with
    the library unopenable; once that's cleared, reset finishes.
  - **Extend** `creation_leftovers_are_removed_by_exact_name`: the lease's file is removed with the old attempt and
    made again by the new one.
  - **Extend** the failed-creation tests (`fail_after` steps): nothing of the library and no marker remain.
  - App tests are unchanged. Reset has no UI test today, so the Rust tests cover it.
- **Rationale**: kafkade-core tests the removal itself (its rows L39 to L45); ldgr tests how it calls it.
