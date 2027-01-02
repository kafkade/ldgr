---

description: "Tasks for spec 009: adopt kafkade-core v0.4.1"
---

# Tasks: Adopt kafkade-core v0.4.1

**Input**: Design documents from `specs/009-kafkade-core-v0-4-1/`

**Prerequisites**: [plan.md](plan.md) (approved 2027-01-01), [spec.md](spec.md) (accepted 2027-01-01; D1 = B, D2 = B,
D3 = A), [research.md](research.md), [data-model.md](data-model.md), [contracts/reset-and-cleanup.md](contracts/reset-and-cleanup.md),
[quickstart.md](quickstart.md)

**Tests**: requested (FR-011 and the plan's Verification table), so each story has its tests.

**Organization**: tasks are grouped by user story (US1–US4 in spec.md).

## Format: `[ID] [P?] [Story] Description`

- **[P]**: can run in parallel (different files, no dependencies on incomplete tasks)
- **[Story]**: the user story

---

## Phase 1: Setup

**Purpose**: build on kafkade-core `v0.4.1`.

- [x] T001 Move `kafkade-crypt`, `kafkade-store` and `kafkade-testkit` in `Cargo.toml` `[workspace.dependencies]` to
  `tag = "v0.4.1", version = "0.4.1"`, then run `cargo update -p kafkade-crypt -p kafkade-store -p kafkade-testkit` to
  update `Cargo.lock` (research R6). Verify with `cargo tree -p ldgr-ffi -i kafkade-store | head -3` and `cargo deny
  --manifest-path crates/ldgr-ffi/Cargo.toml --locked check licenses`. (verified: tags `v0.4.1`, `Cargo.lock` at `352eab8`, `cargo deny … check licenses` ok)
- [x] T002 [P] Set `KafkadeKit` to `exactVersion: 0.4.1` in `apps/ios/project.yml` (D3 = A). Then run `(cd apps/ios &&
  xcodegen generate)` and resolve packages (`xcodebuild -resolvePackageDependencies -project ldgr.xcodeproj -scheme
  ldgr`), so `apps/ios/ldgr.xcodeproj/project.xcworkspace/xcshareddata/swiftpm/Package.resolved` names `0.4.1`. (verified: xcodegen and package resolution, `Package.resolved` at `352eab8`)

---

## Phase 2: Foundational

**Purpose**: the one helper that both reset and creation use.

- [x] T003 In `crates/ldgr-ffi/src/vault.rs`:
  - Add a helper that removes ldgr's own leftovers by exact name (`library.khdr.pending` and `library.khdr.tmp-…`, the
    `is_ldgr_leftover` names), ignoring "not found" and returning the first other I/O error. This is data-model.md's
    "Names in the vault folder" table, the ldgr leftovers row.
  - Add `remove_error(e: kafkade_store::RemoveError) -> LdgrError`. `Stopped { .. }` is `IoError("the vault's files
    couldn't all be deleted; try again")` and `NotExclusive` is `Internal`, with no path or name (research R3,
    contract step 6).
  - Then `cargo build -p ldgr-ffi`. (verified: `remove_ldgr_leftovers`, `remove_error`, `remove_if_there`, `remove_own_marker`; clippy clean)

**Checkpoint**: builds on v0.4.1; nothing calls the new removal yet.

---

## Phase 3: User Story 1 — Nothing changes for the person using ldgr (Priority: P1) 🎯 MVP

**Goal**: the upgrade alone changes nothing: every existing test passes and an existing vault opens.

**Independent Test**: the gating checks and the app suites pass on v0.4.1 before any behaviour change, and a vault
made on `main` opens here.

- [x] T004 [US1] Run the gating checks from AGENTS.md (`cargo test -p ldgr-core --all-features && cargo test -p
  ldgr-ffi -p uniffi-bindgen`, both clippy commands, `cargo fmt … -- --check`) and `(cd bindings/swift &&
  ./build-xcframework.sh && swift test)` on the new pins, before the behaviour changes below. This shows the upgrade
  alone breaks nothing. (verified on the new pins: core 794, ffi 149 passed, clippy and fmt clean, XCFramework built, `swift test` 39 passed)
- [x] T005 [US1] Upgrade check (quickstart §5):
  - with `main`'s build, seed a vault with `LDGR_FIXTURE=demo` in a fixed `LDGR_DATA_DIR`;
  - open it with this branch's build on the iOS Simulator and the Mac;
  - unlock with the password and the recovery code, and see the demo ledger. (verified at FFI level, plan Revisions 2: a `main` vault opened by password and recovery code, 2 transactions, 1408.15 USD; Face ID waits for #358)

  Record the result in the plan's Verification row FR-002. Keychain items are unchanged by construction: no Swift code
  changes, and `KafkadeKit`'s Swift code is identical between `0.4.0` and `0.4.1`. Check this with `git diff v0.4.0
  v0.4.1 --stat -- '*.swift'` in kafkade-core, and record it in the same row. Face ID on a real iPhone waits for #358.

**Checkpoint**: US1 holds on v0.4.1.

---

## Phase 4: User Story 2 — A reset leaves nothing of the vault behind (Priority: P1)

**Goal**: reset removes ldgr's files, then the library through `kafkade_store::remove(lease, RemoveIfEmpty)`.

**Independent Test**: a reset leaves neither names nor folder; a reset stopped part way leaves nothing that opens, and a
second reset finishes it.

### Tests for User Story 2

- [x] T006 [US2] In `crates/ldgr-ffi/src/vault/tests.rs`:
  - change `reset_is_explicit_and_refused_while_the_vault_is_open`: after the reset, the vault folder no longer exists
    (D2 = B; data-model.md, the folder row);
  - in `reset_removes_library_and_v1_files`, keep the `names()` check, so a folder with unrelated names stays with
    exactly those names. Add `assert!(!dir.path().join(lease_name()).exists())`: `names()` leaves the lease's file out
    (`snapshot`), so without this nothing checks it's gone (FR-004, SC-002). (verified: both tests passed)
- [x] T007 [US2] Add `reset_stopped_after_ldgr_files_is_finished_by_reset` in `crates/ldgr-ffi/src/vault/tests.rs`.
  Stop the reset with `kafkade_testkit::interrupt::Interruption` at `Stop::Point("reset own files removed")`, as
  `c3_c4_an_interrupted_creation` in `crates/ldgr-ffi/src/vault/shared_checks.rs` stops creation. After the stop:
  - `store_state` is `OrphanStore`;
  - no unlock opens it;
  - `confirm_vault_creation` is refused;
  - then `reset_vault` returns `Empty` and the folder is gone; check this with `dir.path().exists()` or `read_dir`, not
    `names()`, which leaves out the lease's file (data-model.md, "States a reset can stop in", first row). (verified: `c3_c4_an_interrupted_reset` in `vault/shared_checks.rs` passed, plan Revisions 2)
- [x] T008 [US2] Add `reset_whose_removal_stops_reports_without_a_path` in `crates/ldgr-ffi/src/vault/tests.rs`: put a
  non-empty folder where `library.db.kchk` would be. Then:
  - `reset_vault` is `IoError` whose text contains no path, no `library` and no `kchk`;
  - nothing opens;
  - after removing that folder, `reset_vault` returns `Empty` with no store names left, the lease's file included,
    checked with `read_dir` (FR-005, FR-007). (verified: passed)

### Implementation for User Story 2

- [x] T009 [US2] Rewrite `Vault::reset` in `crates/ldgr-ffi/src/vault.rs` per contracts/reset-and-cleanup.md steps 1–7:
  - keep the checks and the `Lease::exclusive(…, Duration::ZERO)`;
  - remove ldgr's own files by exact name (`V1_FILES`, `CREATE_MARKER`, `HEADER`, then T003's leftovers helper);
  - call `test_point("reset own files removed")`;
  - call `kafkade_store::remove(lease, FolderChoice::RemoveIfEmpty).map_err(remove_error)?`;
  - return `self.classify()`. (verified: reset tests 5 passed, shared checks passed)

  Keep the `reset_locked` hook. Make T006–T008 pass. Then run `cargo test -p ldgr-ffi shared_checks`, and add the new
  point to a `c3_c4_*` list in `vault/shared_checks.rs` only if a shared check drives reset through it.
- [x] T010 [US2] Run `cargo test -p ldgr-ffi reset` and the spec 007 another-process reset test (FR-006). (verified: `cargo test -p ldgr-ffi reset` and `another_process_holding_the_vault_keeps_it` passed)

**Checkpoint**: US2 is done; reset uses the shared removal.

---

## Phase 5: User Story 3 — An unfinished or failed vault creation is cleared the shared way (Priority: P2)

**Goal**: creation cleanup hands its exclusive lease to `kafkade_store::remove(lease, Keep)` (research R5).

**Independent Test**: after an interrupted or failed creation, the next creation succeeds with nothing of the old
attempt left; a library without a marker is still refused.

### Tests for User Story 3

- [x] T011 [US3] Extend `creation_leftovers_are_removed_by_exact_name` in `crates/ldgr-ffi/src/vault/tests.rs`. Create
  `library.db.lease` among the old attempt's files before creating. Keep the `names()` expectation (the look-alikes,
  `library.db`, `library.db.kchk`, `library.khdr`): `names()` leaves out the lease's file. Separately assert
  `dir.path().join(lease_name()).exists()` for the new attempt's lease (data-model.md, the lease's file row). (verified: passed)
- [x] T012 [US3] Extend the `fail_after` creation test (the loop over `Step::CreateMarker` … `Step::CreateHeader` in
  `crates/ldgr-ffi/src/vault/tests.rs`). For a non-crashed failure after `CreateDatabase`, no library file and no
  `.create.pending` remain, and the next creation succeeds. Crash-simulated stops still leave everything. Keep
  `a_foreign_store_appearing_between_the_two_steps_survives` passing (FR-008). (verified: `a_failed_creation_removes_what_it_published` passed, plan Revisions 2; crash tests and the foreign-store test passed)

### Implementation for User Story 3

- [x] T013 [US3] In `publish_new_vault` (`crates/ldgr-ffi/src/vault.rs`), after taking `creating`, handle the
  interrupted attempt (`.create.pending` present, `library.khdr` absent):
  - remove ldgr's leftovers (T003);
  - call `kafkade_store::remove(creating, FolderChoice::Keep).map_err(remove_error)?`;
  - take `Lease::exclusive(db, LEASE_WAIT).map_err(lease_error)?` again;
  - continue with the existing header check and `ensure_empty_for_creation`. (verified: `creation_lease`, creation tests passed)

  `ensure_empty_for_creation` drops its cleanup call; delete `remove_creation_leftovers` (contract, "interrupted
  attempt").
- [x] T014 [US3] In `publish_new_vault`'s failure path (`crates/ldgr-ffi/src/vault.rs`):
  - when this call published the library and the failure isn't `crashed()`, pass `creating` to
    `kafkade_store::remove(…, FolderChoice::Keep)`;
  - then remove `.create.pending` only if its content equals this attempt's number;
  - delete `remove_database_files`. (verified: `undo_creation`; helpers deleted; creation tests passed)

  Restructure the `abort` closure as needed (it can't move the lease), for example an inner function returning
  `Result` with the cleanup done once by the caller (contract, "failed attempt"; research R5). Make T011–T012 pass.
- [x] T015 [US3] Run `cargo test -p ldgr-ffi creation` and the whole `cargo test -p ldgr-ffi` vault suite. (verified: `cargo test -p ldgr-ffi` 152 passed)

**Checkpoint**: US3 is done; every library removal goes through kafkade-store.

---

## Phase 6: User Story 4 — ldgr keeps no copy of what kafkade-core now does (Priority: P3)

**Goal**: no own removal of the store's names; the docs say the lease's file goes with the library.

**Independent Test**: the search finds only ldgr's names; the docs match.

- [x] T016 [US4] Check that `grep -n 'remove_file\|remove_dir' crates/ldgr-ffi/src/vault.rs` only names ldgr's own
  files (data-model.md, "Names in the vault folder"). Remove any remaining helper that deletes the store's names
  (FR-009, SC-004). (verified: only ldgr's names remain)
- [x] T017 [P] [US4] Update AGENTS.md, "Apple build invariants", Vault creation and Store safety:
  - the lease's file `library.db.lease` is removed with the library, by kafkade-store's removal;
  - reset removes ldgr's files, then the library, and the folder when empty;
  - creation cleanup uses the same removal. (verified: markdownlint 0 issues)
- [x] T018 [P] [US4] Update `docs/security/shared-vault.md`:
  - the `library.db.lease` row: removed with the library;
  - the cleanup paragraph (lines 50–52): reset and creation cleanup remove ldgr's names by exact name, then the
    library through kafkade-store; reset removes the folder when empty. (verified: markdownlint 0 issues)
- [x] T019 [P] [US4] Add a "## kafkade-core v0.4.1" section to `specs/003-shared-vault-pilot/pilot-report.md`, after the
  v0.4.0 section. Record the move (spec 009), kafkade-core's SC-005 for ldgr (its own removal replaced), and anything
  found while adopting. Don't file it upstream unless asked. (verified: section added; not filed upstream)

**Checkpoint**: every story is done.

---

## Phase 7: Polish & cross-cutting concerns

- [x] T020 Run the gating checks, `npx markdownlint-cli2`, `scripts/check-apple-artifacts.sh project`, and, after the
  `ps` check, the full app suites on the iOS Simulator and macOS (hands off during the Mac run). (verified: gating checks, markdownlint, `check-apple-artifacts.sh project` ok; iOS 56 + 60 UI, macOS 54 + 57 UI, 0 failures)
- [x] T021 Add a `Changed` entry under `## [Unreleased]` in `CHANGELOG.md`: ldgr runs on kafkade-core v0.4.1, and a
  reset now removes every file of the vault, its lease's file and its empty folder, through kafkade-core's shared
  removal. A reset interrupted part way can be finished by resetting again. (verified: markdownlint 0 issues)

---

## Completion rules

- Tick a task only after its check passes, and note the evidence on the task line, for example
  `- [x] T012 … (verified: cargo test -p core passed)`.
- If the implementation contradicts the plan, stop and propose a revision for the plan's "Revisions" section instead
  of changing the design silently.
- Follow the repository's Git policy. Never commit: when a phase of tasks is done, stage it and propose a commit as
  `/speckit-git-commit` describes.

## Phase 8: Verification and documentation

- [x] TV01 Fill the plan's Verification table with each command, result, and evidence (verified: every row filled)
- [x] TV02 Update directly related documentation and the changelog's Unreleased section (T017–T019, T021) (verified: T017–T019, T021)
- [x] TV03 Update the release contract or issue checklists only as far as the evidence supports (#455's notes for the
  maintainer; nothing is filed upstream unless asked) (verified: nothing in #455 or release-alpha.md changes; no issue edited)

---

## Dependencies & Execution Order

- **Setup (T001, T002)**: first. T002 is independent of T001.
- **Foundational (T003)**: after T001.
- **US1 (T004, T005)**: after Setup. T004 runs before US2 and US3 change behaviour.
- **US2 (T006–T010)**: after T003 and T004. Tests T006–T008, then T009.
- **US3 (T011–T015)**: after T003. It shares `vault.rs` with US2, so it runs after US2 for one person.
- **US4 (T016–T019)**: T016 after US2 and US3; T017–T019 can run at any time.
- **Polish and verification**: last.

### Parallel opportunities

- T002 with T001 and T003.
- T017, T018 and T019 (three different files) with any code task.
- T006–T008 and T011–T012 all edit `vault/tests.rs`, so they aren't marked [P].

## Parallel Example: User Story 4

```bash
Task: "T017 AGENTS.md Apple build invariants"
Task: "T018 docs/security/shared-vault.md"
Task: "T019 pilot report v0.4.1 section"
```

## Implementation Strategy

### MVP first (User Story 1)

Move the pins and show nothing changed (T001–T005). That alone is a valid stopping point: ldgr runs on v0.4.1 with
its own removal.

### Incremental delivery

1. US2: reset through the shared removal.
2. US3: creation cleanup through it.
3. US4: drop what's left and update the docs.
4. Polish and verification, then one PR.
