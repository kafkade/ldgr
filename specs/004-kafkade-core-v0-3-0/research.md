# Research: Adopt kafkade-core v0.3.0

Phase 0 for [plan.md](plan.md). Sources: kafkade-core `v0.3.0` (`b8be654`) and its
[spec 010](https://github.com/kafkade/kafkade-core/blob/v0.3.0/specs/010-store-inspect-create/spec.md) with its
[store contract](https://github.com/kafkade/kafkade-core/blob/v0.3.0/specs/010-store-inspect-create/contracts/store.md),
the [conventions](https://github.com/kafkade/kafkade-core/blob/v0.3.0/docs/conventions.md) ("Using a release"), and
ldgr's `main` at `f8d8aac`. The maintainer decided the spec's D1 (C) and D2 (A) on 2026-12-29.

## R1: What moves, and what doesn't

- **Decision**: Move `kafkade-crypt`, `kafkade-store` and `kafkade-testkit` to tag `v0.3.0` (`version = "0.3.0"`) in
  the workspace `Cargo.toml`, and `KafkadeKit` to `exactVersion: 0.3.0` in `apps/ios/project.yml`, in one change.
  Update `Cargo.lock` with `cargo update -p kafkade-crypt -p kafkade-store -p kafkade-testkit`.
- **Rationale**: kafkade-core's rule is one release for every package. `git diff v0.2.2 v0.3.0` touches no Swift
  file and no `kafkade-crypt` source, so only `kafkade-store` changes behaviour. kafkade-core's MSRV is 1.91, under
  ldgr's 1.95. `security/affected.json` lists no fix for `0.3.0`, so no advisory forces the timing.
- **Alternatives considered**: Moving only `kafkade-store` (rejected: mixed releases break the rule and the shared
  `version` check). Waiting for a `0.3.x` (rejected: nothing is pending, and the L28 fix is worth having now).

## R2: Creating with the migration set

- **Decision**: In `publish_new_vault`, call
  `kafkade_store::create(path, &db_key, &app, PROVIDER, &schema::MIGRATIONS, schema::MIGRATIONS.last_step())` and
  drop the `schema::initialize` that followed it. The vault's name and remembered revision are still written on the
  returned connection, under `tick_on`, before `library.khdr`.
- **Rationale**: This is the breaking change (FR-002). Since the database now appears only once migrated, a library
  at `library.db` is never blank. ldgr's name and remembered revision are per-library data, not schema, so they can't
  move into the migration set.
- **Alternatives considered**: `create(…, &SET, 1)` followed by `migrate` (what kafkade-testkit's example does to
  interrupt migrations; rejected: ldgr's set has one step, and the shared checks don't need ldgr to stop inside it,
  R9).

## R3: Undoing a failed creation from `CreateError`

- **Decision**: Map `CreateError` by what it says the call left:

  | `CreateError` | Left at the path | ldgr undoes | Error to the app |
  | --- | --- | --- | --- |
  | `NotCreated(e)` | No library file; maybe leftovers | Removes the marker only; the next `create` removes the leftovers | `open_error(e, Password)` |
  | `Migration(e)` | Nothing | Removes the marker | `LdgrError::from(StorageError::Migration(e))`, as `schema::initialize` maps today |
  | `PublishedWithoutKeyCheck(e)` / `Published(e)` | The library (with or without its key check) | Removes the library's files by exact name (R5) and the marker | `open_error(e, Password)` |

  `CreateError::published()` decides whether this attempt created files; ldgr no longer infers it from "database
  files exist now".
- **Rationale**: Today ldgr guesses that database files after a failed `create` are its own (`vault.rs:773-783`).
  `v0.3.0` reports it exactly, so ldgr never removes a database it didn't make (FR-004).
- **Alternatives considered**: Keep the guess (rejected: the store now says it). Leave a published library in place
  after a failure (rejected: without `library.khdr` it can never open, and the marker would make the next creation
  remove it anyway; removing it now leaves a cleaner folder).

## R4: Inspecting before creating (D1: C)

- **Decision**: Under the creation lock, after any marker cleanup (R5), call
  `kafkade_store::inspect(path, &db_key, &app, PROVIDER)` with the new vault's database key. Create only when
  `inspection.present.any_library_file()` is `false`; otherwise refuse with the existing `Conflict` ("a working
  store exists without a vault header; not overwriting it") and change nothing. Map `inspect`'s errors with
  `open_error` (`UnsafeEngine` → `StoreUnsafe`, before any file is touched; `Busy` → `StoreBusy`; `File` →
  `IoError`).
- **Rationale**: kafkade-core's launch rule ("none of the library's files is there: create") becomes kafkade-store's
  decision instead of ldgr's `has_database_files` (FR-006). ldgr already holds the key at this point, so `inspect`
  costs one read. Leftovers don't count, as the rule says.
- **Alternatives considered**: `inspect` at unlock too (rejected: `open` already refuses every case, and the spec
  keeps the launch screens unchanged). Keep `has_database_files` (D1 option B; rejected by the recommendation).

## R5: Exact names for cleanup and reset (D1: B, part of C)

- **Decision**: One function lists what an interrupted ldgr creation may leave, by exact name only:
  - the library's files from `LibraryPaths::new(library.db)`: `database()`, `journal()`, `log()`, `log_index()`,
    `key_check()`;
  - kafkade-store's leftovers: any folder entry where `paths.leftover(name)` is `Some`;
  - ldgr's own: `library.khdr.pending`, and `library.khdr.tmp-` followed by exactly 32 lowercase hexadecimal digits
    (the name `publish_new_file` makes from `Uuid::now_v7().simple()`).

  `remove_creation_leftovers` (marker present, no header) removes these and never `library.khdr`. `reset` removes
  these plus `library.khdr`, `.create.pending` and the vault v1 names, and no longer sweeps the `library.` prefix.
  `remove_database_files` (abort after a published library) removes only the five library files.
  `classify` names the library's files through `LibraryPaths` instead of `DATABASE_FILES`, which goes.
- **Rationale**: FR-005: kafkade-store now names its files and leftovers exactly and asks apps not to hard-code
  them; a prefix sweep could remove a file nobody named. A look-alike file left behind blocks nothing: `classify`
  and `inspect` don't count it.
- **Alternatives considered**: Keep the prefix sweep in `reset` only, as "delete everything" (rejected: the spec's
  SC-003 forbids removing unnamed files, and an explicit reset that leaves a stranger's file is harmless).

## R6: Keeping the creation marker (D2: A)

- **Decision**: Keep `.create.pending` and the creation protocol around the store's call.
- **Rationale**: With `v0.3.0` the store's own creation is atomic, but ldgr's isn't: between `create` returning and
  `library.khdr` being linked, a stop leaves a migrated library with no header. Only the marker proves ldgr made it,
  so the next creation may remove it (R-03). kafkade-core's "reuse a saved key" rule doesn't apply: ldgr holds the
  new key in memory only (spec Assumptions).
- **Alternatives considered**: As spec D2 options B and C.

## R7: The keyless store state stays keyless

- **Decision**: `classify` (`store_state`) keeps reading only names and the database's length, now through
  `LibraryPaths`. No `inspect` at launch.
- **Rationale**: `inspect` needs the database key, which ldgr doesn't have before unlock (Protected policy). The
  setup and unlock screens stay unchanged (spec out of scope). `classify` is advisory; `open` decides.
- **Alternatives considered**: Inspect after a biometric unlock reads the vault key (rejected: no screen uses it,
  and `open` follows immediately).

## R8: Row L28 in ldgr: a holder in a transaction, another process

- **Decision**: Add a test-only helper in `ldgr-ffi`'s tests that runs the same test binary as a child process
  (`std::env::current_exe()`, an environment variable naming the job) to try a read of `library.db` with the
  library's key and report `SQLITE_BUSY` or success. The test: create a vault with handle A; hold its database in
  this process with a keyed connection in `BEGIN EXCLUSIVE` (as a write in flight would); check the child finds it
  busy; then, through a second `LdgrVault` handle B on the same folder, unlock with the password (which opens the
  library and gets `StoreBusy`); check the child still finds it busy; release. (`store_state` reads only names, so
  it can't reach this row.)
- **Rationale**: The bug only shows across processes: SQLite shares locks between connections of one process, and
  POSIX `close()` drops the process's locks. An idle ldgr connection in rollback-journal mode holds no lock, so the
  holder must be in a transaction, which is when it matters (a save in flight). Written for ldgr, not copied from
  kafkade-core's test helper (user preference).
- **Alternatives considered**: Rely on kafkade-store's own L28 test (rejected: SC-004 asks to show it for ldgr's
  calls). Fork a process with `fork()` (rejected: unsafe with threads in the test runner).

## R9: Row L27 and the other new rows in ldgr

- **Decision**: Add `refusal_l27_wal_with_a_stray_journal`: make a vault, switch its database to WAL with a keyed
  connection, close it, write a stray `library.db-journal` of zero bytes, then (1) unlock with a wrong 32-byte vault
  key and check every file is byte-for-byte unchanged and no `-wal`/`-shm` appeared; (2) unlock with the password and
  check it opens. Rows L21–L22 (inspecting) are covered by R4's use and kafkade-store's tests; L23–L26 by the
  interruption and failure tests in R10. ldgr never makes WAL libraries itself; the test is for a library from
  elsewhere.
- **Rationale**: FR-009 asks for the rows as they apply to ldgr's calls. L27 reaches ldgr through `unlock`.
- **Alternatives considered**: Skip L27 because ldgr doesn't use WAL (rejected: a restored or copied library might).

## R10: Interruption and failure tests

- **Decision**:
  - `interrupted_creation_after_every_step` and the shared check `c3_c4_an_interrupted_creation` keep their points.
    `create database made` now follows a migrated library; `create schema written` now marks the name and remembered
    revision (the point names stay, so the shared check's expected points don't change).
  - `a_foreign_store_appearing_before_creation_survives` already places a database at the `before_store_create`
    hook, after ldgr's check and before `create`: under `v0.3.0` that is `NotCreated(AlreadyExists)`, and the test
    keeps checking the foreign file survives and the marker is gone. New
    `a_foreign_store_appearing_between_the_two_steps_survives`: the database appears after `begin_vault_creation`
    and before confirming, so `inspect` refuses it (`Conflict`), unchanged. L25 (a failing migration step) can't be
    injected into ldgr's `static` migration set without a test-only path in shipped code, so it stays with
    kafkade-store's own tests; the `Migration` arm is mapped like `schema::initialize` today.
  - New `creation_leftovers_are_removed_by_exact_name`: with a marker and no header, place each name from R5 plus
    look-alikes (`library.db.creating-xyz`, `library.db.creating-0123456789abcdef0`, `library.khdr.tmp-1`,
    `library.notes`), create, and check only the named ones went (SC-003).
- **Rationale**: SC-001 and SC-003; FR-004 to FR-006.
- **Alternatives considered**: A ldgr-side migration failure via a second migration set (rejected: the set is a
  `static`, and adding a test-only set to the shipped path isn't worth it for a row kafkade-core already tests).

## R11: Documentation and the pilot report

- **Decision**: Update `AGENTS.md` (the version in "Shared vault format"), `apps/ios/README.md` (the KafkadeKit
  tag), the vault module's doc comment and `docs/security/shared-vault.md` (creation and the leftovers' names), add
  an `Unreleased` entry to `CHANGELOG.md`, and add a `v0.3.0` section to
  `specs/003-shared-vault-pilot/pilot-report.md` with findings (R12).
- **Rationale**: FR-012; the pilot report goes to kafkade-core with #455.

## R12: Findings for kafkade-core

- **S-a**: A Protected app can't use `inspect` before unlock, because it needs the database key; the conventions'
  "at launch" rule reads as if every app has its key at launch. A keyless "which names are present" (`Present`
  without the key) would let ldgr drop its own file checks in `classify` too.
- **S-b**: The L28 check needs a second process; kafkade-testkit could offer that helper so each app doesn't write
  its own.
- **S-c**: ldgr's own temporary names (`library.khdr.tmp-…`, `library.khdr.pending`) sit beside the store's; a
  documented reserved namespace for app files beside a library would make exact-name cleanup safer for every app.
