---

description: "Tasks for 004-kafkade-core-v0-3-0: adopt kafkade-core v0.3.0"
---

# Tasks: Adopt kafkade-core v0.3.0

**Input**: Design documents from `specs/004-kafkade-core-v0-3-0/` ([plan.md](plan.md), [spec.md](spec.md),
[research.md](research.md), [data-model.md](data-model.md), [contracts/store-use.md](contracts/store-use.md),
[quickstart.md](quickstart.md))

**Prerequisites**: Spec accepted, D1 (C) and D2 (A) decided, and plan approved by the maintainer on 2026-12-29.
Implementation needs separate authorization.

**Tests**: Included. The spec requires them (FR-009, SC-001, SC-003, SC-004) and the plan's Verification table
names each one; write each new test before its implementation and see it fail.

**Organization**: Grouped by user story in priority order: US1 (creating never leaves a half-made ledger, P1), US2
(an open ledger keeps its protection, P1), US3 (the pilot runs the shared checks on v0.3.0, P2).

**Rule for every task**: use kafkade-store's names and calls for anything they cover
([contract](contracts/store-use.md)); never hard-code a library file name or remove a file by prefix. If a task can't
be done that way, stop and propose a plan revision.

## Format: `[ID] [P?] [Story] Description`

- **[P]**: Can run in parallel (different files, no dependencies on incomplete tasks)
- **[Story]**: The spec user story (US1…US3)
- Paths are from the repository root

## Path Conventions

- Vault module: `crates/ldgr-ffi/src/vault.rs`, tests in `crates/ldgr-ffi/src/vault/tests.rs`, shared checks in
  `crates/ldgr-ffi/src/vault/shared_checks.rs`
- FFI crate root: `crates/ldgr-ffi/src/lib.rs`
- Migration set: `crates/ldgr-core/src/storage/schema.rs` (unchanged)

---

## Phase 1: Setup

**Purpose**: Move every kafkade-core package to `v0.3.0` ([research R1](research.md#r1-what-moves-and-what-doesnt)).

- [x] T001 Change `kafkade-crypt`, `kafkade-store` and `kafkade-testkit` to `tag = "v0.3.0", version = "0.3.0"` in `Cargo.toml` and run `cargo update -p kafkade-crypt -p kafkade-store -p kafkade-testkit` to update `Cargo.lock` (verified: Cargo.lock at kafkade-core `v0.3.0#b8be6546` for all three crates)
- [x] T002 [P] Change `KafkadeKit` to `exactVersion: 0.3.0` in `apps/ios/project.yml`, then run `(cd apps/ios && xcodegen generate)` and `scripts/check-apple-artifacts.sh manifests` (verified: `xcodegen generate` ok; `check-apple-artifacts.sh manifests`: no system SQLite linkage)

---

## Phase 2: Foundational (Blocking Prerequisites)

**Purpose**: Make the workspace build on `v0.3.0` and give every later task one source of exact names.

**⚠️ CRITICAL**: No user story work can begin until this phase is complete; `cargo build` fails after T001 until T004
and T005 are done.

- [x] T003 Add exact-name helpers to `crates/ldgr-ffi/src/vault.rs`: the library's five files from `kafkade_store::LibraryPaths::new(&self.path(DATABASE))`, a check whether a folder entry is a store leftover (`LibraryPaths::leftover`), and a check for ldgr's own leftovers (`PENDING_HEADER`, and `library.khdr.tmp-` followed by exactly 32 lowercase hexadecimal digits, the name `publish_new_file` makes), as listed in data-model.md "Vault folder"; delete `DATABASE_FILES` and `LIBRARY_PREFIX` and move `has_database_files` and `remove_database_files` onto the helpers (verified: `cargo build` ok; `DATABASE_FILES` and `LIBRARY_PREFIX` removed; `library_files`, `named_leftovers`, `is_ldgr_leftover` added)
- [x] T004 In `publish_new_vault` in `crates/ldgr-ffi/src/vault.rs`, call `kafkade_store::create(…, &schema::MIGRATIONS, schema::MIGRATIONS.last_step())` and remove the `schema::initialize` after it; keep `tick_on`, the name and remembered-revision writes and `fail_after(Step::CreateSchema)` on the returned connection ([research R2](research.md#r2-creating-with-the-migration-set)) (verified: `interrupted_creation_after_every_step`, `vault_lifecycle_create_lock_unlock` pass)
- [x] T005 In the same function, replace the "database files exist now" guess with `CreateError`: `NotCreated` and `Migration` remove only the marker, `Published`/`PublishedWithoutKeyCheck` (`CreateError::published()`) set `created` so the abort removes the library's files; map errors as data-model.md "Error mapping" (`Migration(e)` through `LdgrError::from(StorageError::Migration(e))`) ([research R3](research.md#r3-undoing-a-failed-creation-from-createerror)) (verified: `create_error` maps `CreateError`; `a_foreign_store_appearing_before_creation_survives` passes)
- [x] T006 [P] Move the test-only second-device stand-in `open_as_second_device_now` in `crates/ldgr-ffi/src/lib.rs` (`server-sync`) to `create(…, &MIGRATIONS, MIGRATIONS.last_step())` without `schema::initialize`, mapping `CreateError` through the same function as T005 (verified: `cargo clippy -p ldgr-ffi --features server-sync --all-targets -- -D warnings` clean; the five failing `server-sync` sync tests fail identically on `main` (plan Revision 4))
- [x] T007 Run `cargo build`, `cargo test -p ldgr-ffi` and `cargo test -p ldgr-ffi --features server-sync`; every existing test passes, including `interrupted_creation_after_every_step` and `a_foreign_store_appearing_before_creation_survives` (verified: `cargo test -p ldgr-ffi`: 141 passed after T010 updated the reset test (plan Revision 2))

**Checkpoint**: The workspace builds and behaves as on `v0.2.2`, with creation migrated inside the store's call.

---

## Phase 3: User Story 1 - Creating a ledger never leaves a half-made one (Priority: P1) 🎯 MVP

**Goal**: Creation decides "empty" through kafkade-store, and every cleanup removes exact names only.

**Independent Test**: `cargo test -p ldgr-ffi vault::tests` — interruption at every step, foreign stores before and
between the steps, look-alike files untouched; then create, lock and unlock in the app (quickstart §4).

### Tests for User Story 1

- [x] T008 [P] [US1] Write `creation_leftovers_are_removed_by_exact_name` in `crates/ldgr-ffi/src/vault/tests.rs`: with `.create.pending` and no header, place the library's five files, one leftover of each kind, `library.khdr.pending`, a `library.khdr.tmp-` + 32-hex file, and the look-alikes `library.db.creating-xyz`, `library.db.creating-0123456789abcdef0`, `library.khdr.tmp-1` and `library.notes`; create a vault and check only the named files went and the look-alikes are byte-for-byte unchanged (SC-003, data-model.md "Vault folder") (verified: passes; written after T012, which T003 needed to build (plan Revision 3))
- [x] T009 [P] [US1] Write `a_foreign_store_appearing_between_the_two_steps_survives` in `crates/ldgr-ffi/src/vault/tests.rs`: write a foreign `library.db` after `begin_vault_creation` and before `confirm_vault_creation`; confirming returns `Conflict` and every file is unchanged (FR-006) (verified: passes)
- [x] T010 [P] [US1] Write `reset_removes_only_named_files` in `crates/ldgr-ffi/src/vault/tests.rs`: a vault plus each look-alike from T008; after `reset_vault` only the look-alikes and the lock files remain, and `store_state` is `Empty` (FR-005, data-model.md "What each operation may remove") (verified: done by updating `reset_removes_library_and_v1_files` to generated names plus look-alikes (plan Revision 2); passes)

### Implementation for User Story 1

- [x] T011 [US1] In `publish_new_vault` in `crates/ldgr-ffi/src/vault.rs`, after the marker cleanup and before writing the marker, call `kafkade_store::inspect` with the new vault's database key; create only when `present.any_library_file()` is `false`, else return the existing `Conflict`; map its errors with `open_error` ([research R4](research.md#r4-inspecting-before-creating-d1-c)); T009 passes (verified: `ensure_empty_for_creation` calls `kafkade_store::inspect`; T009 passes)
- [x] T012 [US1] Rewrite `remove_creation_leftovers` in `crates/ldgr-ffi/src/vault.rs` to remove the library's files, store leftovers and ldgr's leftovers by exact name, never `library.khdr` ([research R5](research.md#r5-exact-names-for-cleanup-and-reset-d1-b-part-of-c)); T008 passes (verified: T008 passes; uppercase look-alike replaced, since macOS file names ignore case)
- [x] T013 [US1] Rewrite `reset` in `crates/ldgr-ffi/src/vault.rs` to remove `library.khdr`, the library's files, store and ldgr leftovers, `.create.pending` and the vault v1 names, with no prefix sweep; T010 passes (verified: `reset_removes_library_and_v1_files`, `reset_is_explicit_and_refused_while_the_vault_is_open` pass)
- [x] T014 [US1] Make `classify` in `crates/ldgr-ffi/src/vault.rs` read the library's files through the T003 helpers (keyless, [research R7](research.md#r7-the-keyless-store-state-stays-keyless)); `store_state` results are unchanged (verified: `classify` uses `library_files` (T003); store-state tests pass)
- [x] T015 [US1] Update the module documentation at the top of `crates/ldgr-ffi/src/vault.rs` ("Files" and "Creating") for creation with the migration set, `inspect`, and exact-name cleanup (verified: "Files" table and "Creating" updated; clippy clean)
- [x] T016 [US1] Run `cargo test -p ldgr-ffi vault::tests` and check `interrupted_creation_after_every_step`, `lock_before_the_header_cancels_creation_cleanly`, `a_foreign_store_appearing_before_creation_survives` (now `NotCreated(AlreadyExists)`, foreign file kept, marker removed) and `a_store_without_a_header_is_not_overwritten` pass (FR-003, FR-004, SC-001) (verified: `cargo test -p ldgr-ffi vault::`: 69 passed, 0 failed)

**Checkpoint**: US1 complete: creation is store-atomic, ldgr's protocol around it unchanged, cleanup exact.

---

## Phase 4: User Story 2 - An open ledger keeps its protection from other writers (Priority: P1)

**Goal**: Show rows L27 and L28 through ldgr's own calls.

**Independent Test**: `cargo test -p ldgr-ffi refusal_l27 refusal_l28`.

### Tests for User Story 2

- [x] T017 [P] [US2] Add a test-only child-process helper in `crates/ldgr-ffi/src/vault/tests.rs`: a `#[test]` that does nothing unless an environment variable names its job, and a function that runs `std::env::current_exe()` with `--exact <that test> --nocapture` and the variable set, to open `library.db` with a given database key and report whether a read got `SQLITE_BUSY` ([research R8](research.md#r8-row-l28-in-ldgr-a-holder-in-a-transaction-another-process)); write it for ldgr, don't copy kafkade-core's helper (verified: `child_process_opens_the_library` + `another_process_finds`; the holder makes the child see "busy")
- [x] T018 [US2] Write `refusal_l28_an_open_library_keeps_its_locks` in `crates/ldgr-ffi/src/vault/tests.rs`: create a vault, hold `library.db` with a keyed connection in `PRAGMA locking_mode = EXCLUSIVE; BEGIN EXCLUSIVE`, check the child finds it busy, unlock a second `LdgrVault` handle on the same folder with the password (expect `StoreBusy`), check the child still finds it busy, then release (SC-004) (verified: passes; the child finds the library busy before and after ldgr's second open)
- [x] T019 [P] [US2] Write `refusal_l27_wal_with_a_stray_journal` in `crates/ldgr-ffi/src/vault/tests.rs`: create a vault, switch its database to WAL with a keyed connection, close it, write an empty `library.db-journal`; unlocking with a wrong 32-byte vault key refuses and leaves every file byte-for-byte unchanged with no `-wal` or `-shm`; unlocking with the password opens ([research R9](research.md#r9-row-l27-and-the-other-new-rows-in-ldgr)) (verified: passes)

### Implementation for User Story 2

- [x] T020 [US2] Run T018 and T019 on `v0.3.0`; both pass with no change to ldgr's opening code. If either fails, stop and propose a plan revision (verified: T018 and T019 pass with no change to opening code)

**Checkpoint**: US2 complete: the store fixes reach ldgr's calls, shown by tests.

---

## Phase 5: User Story 3 - The pilot runs kafkade-core's shared checks on v0.3.0 (Priority: P2)

**Goal**: The shared checks pass on `v0.3.0`, and the pilot report records the move.

**Independent Test**: `cargo test -p ldgr-ffi vault::shared_checks`; the pilot report's new section.

- [x] T021 [US3] Run `cargo test -p ldgr-ffi vault::shared_checks`; C1–C4 pass with `c3_c4_an_interrupted_creation`'s expected points unchanged (`create database made` now follows a migrated library). If a point or tick is no longer reached, update the expected list in `crates/ldgr-ffi/src/vault/shared_checks.rs` and say why in the task's evidence ([research R10](research.md#r10-interruption-and-failure-tests)) (verified: `vault::shared_checks` C1–C4 pass; expected points unchanged)
- [x] T022 [P] [US3] Add a "kafkade-core v0.3.0" section to `specs/003-shared-vault-pilot/pilot-report.md`: the release, what changed in ldgr (T004–T014), the L27/L28 results, and findings S-a, S-b and S-c from [research R12](research.md#r12-findings-for-kafkade-core) (verified: S6 marked fixed, S17–S19 and a "kafkade-core v0.3.0" section added)

**Checkpoint**: US3 complete: the pilot's evidence is on the release apps will use.

---

## Phase 6: Polish & Cross-Cutting Concerns

- [x] T023 [P] Update the kafkade-core version in `AGENTS.md` ("Shared vault format": `v0.3.0`) and `apps/ios/README.md` (KafkadeKit tag and `exactVersion`) (verified: `AGENTS.md:19`, `apps/ios/README.md:80` updated)
- [x] T024 [P] Update `docs/security/shared-vault.md` "Files in the vault directory": kafkade-store's leftovers (`library.db.creating-…`, `library.db.kchk.tmp-…`), ldgr's header temporary file, and that only exact names are removed (verified: table and exact-name paragraph added)
- [x] T025 [P] Add an `Unreleased` entry to `CHANGELOG.md`: ldgr uses kafkade-core `v0.3.0`; a new ledger's database appears only once it is complete; cleanup and reset remove only files they name; no format change (verified: `Unreleased` › Changed entry added)
- [x] T026 Run the gating checks from `AGENTS.md`: `cargo test -p ldgr-core --all-features && cargo test -p ldgr-ffi -p uniffi-bindgen`, both `cargo clippy` lines, `cargo fmt … -- --check`, `cargo deny --manifest-path crates/ldgr-ffi/Cargo.toml --locked check licenses`, `npx markdownlint-cli2`, and the dormant `cargo test -p ldgr-cli -p ldgr-server -p ldgr-wasm --all-features` (verified: ldgr-core 790 passed; ldgr-ffi 141 passed; both clippy lines clean; fmt ok; `cargo deny` licenses ok; markdownlint 0 issues; dormant 145 passed)
- [x] T027 Run `git diff --exit-code main -- crates/ldgr-ffi/src/ldgr.udl bindings/swift/Sources` (FR-008: no FFI change) (verified: `git diff --exit-code main -- crates/ldgr-ffi/src/ldgr.udl bindings/swift/Sources` empty)
- [x] T028 Build the XCFramework and run `swift test` (`bindings/swift`), then `VaultUITests` on iPhone Simulator and macOS as quickstart §4 (FR-007) (verified: XCFramework built; `swift test` 38 passed; iOS Simulator (iPhone 17 Pro, ldgr sim) ldgrTests 47 + VaultUITests 5 passed; macOS ldgrTests 46 + VaultUITests 5 passed; `check-apple-artifacts.sh app` ok on both)
- [x] T029 Measure creation time on `main` and on this branch with `cargo test -p ldgr-ffi --release key_header_unlock_baseline -- --ignored --nocapture` on the same Mac; record both `VAULT create` medians (SC-002) (verified: `key_header_unlock_baseline` times hashing only, so `vault_creation_write_baseline` was added (plan Revision 1): `VAULT write` median 29.7 / 30.2 ms on v0.3.0, 29.1 / 30.2 ms on v0.2.2)

## Phase 7: Verification and documentation

- [x] TV01 Fill the plan's Verification table in `specs/004-kafkade-core-v0-3-0/plan.md` with each command, result, and evidence (verified: plan Verification table filled)
- [x] TV02 Check the documentation and changelog from T023–T025 against the final code (verified: docs and changelog match the code)
- [ ] TV03 (waits for the maintainer to ask) Update #455's checklist (and `docs/release-alpha.md` only if the evidence changes a requirement's status) as far as the evidence supports, when the maintainer asks

---

## Dependencies & Execution Order

### Phase Dependencies

- **Setup (Phase 1)**: none. T001 breaks the build until Phase 2 ends.
- **Foundational (Phase 2)**: after T001; blocks every story.
- **US1 (Phase 3)**: after Phase 2.
- **US2 (Phase 4)**: after Phase 2; independent of US1 (its tests use creation and unlock only).
- **US3 (Phase 5)**: T021 after Phase 2; best run after US1, since US1 changes creation's cleanup. T022 after US1 and
  US2, to report their results.
- **Polish (Phase 6)** and **Verification (Phase 7)**: after the stories.

### Within Each User Story

- Tests (T008–T010, T017–T019) before implementation, and seen failing where they test new behaviour (T008–T010).
  T018 and T019 test the store's fixes and may pass at once on `v0.3.0`; that is their purpose.
- `vault.rs` tasks (T011–T015) touch one file: run them in order.

### Parallel Opportunities

- T002 with T001.
- T006 with T003–T005 (different file).
- T008, T009, T010 together (one test file, separate functions; coordinate edits).
- T017 and T019 together; T018 after T017.
- T022 with T023–T025.

---

## Parallel Example: User Story 1

```bash
# Write the three failing tests together:
Task: "T008 creation_leftovers_are_removed_by_exact_name in crates/ldgr-ffi/src/vault/tests.rs"
Task: "T009 a_foreign_store_appearing_between_the_two_steps_survives in crates/ldgr-ffi/src/vault/tests.rs"
Task: "T010 reset_removes_only_named_files in crates/ldgr-ffi/src/vault/tests.rs"
```

## Parallel Example: User Story 2

```bash
Task: "T017 child-process helper in crates/ldgr-ffi/src/vault/tests.rs"
Task: "T019 refusal_l27_wal_with_a_stray_journal in crates/ldgr-ffi/src/vault/tests.rs"
```

---

## Implementation Strategy

### MVP First (User Story 1 Only)

1. Phase 1 and Phase 2: ldgr builds and behaves as before on `v0.3.0`.
2. Phase 3: creation through `inspect`, exact-name cleanup and reset.
3. Stop and validate: `cargo test -p ldgr-ffi vault::tests`, then the app journey.

### Incremental Delivery

1. Setup + Foundational → a working bump.
2. US1 → safe creation (MVP).
3. US2 → L27/L28 evidence.
4. US3 → shared checks and the pilot report.
5. Polish and verification → one pull request.

---

## Notes

- [P] tasks = different files, no dependencies
- [Story] label maps task to specific user story for traceability
- Each user story should be independently completable and testable
- Verify tests fail before implementing
- Stop at any checkpoint to validate story independently
- Avoid: vague tasks, same file conflicts, cross-story dependencies that break independence

## Completion rules

- Tick a task only after its check passes, and note the evidence on the task
  line, for example `- [x] T012 … (verified: cargo test -p core passed)`.
- If the implementation contradicts the plan, stop and propose a revision for
  the plan's "Revisions" section instead of changing the design silently.
- Follow the repository's Git policy. Never commit: when a phase of tasks is
  done, stage it and propose a commit as `/speckit-git-commit` describes.
