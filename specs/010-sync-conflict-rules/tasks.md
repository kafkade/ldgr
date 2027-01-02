---

description: "Tasks for spec 010: conflict rules for sync, on kafkade-core v0.4.2"
---

# Tasks: Conflict rules for sync, on kafkade-core v0.4.2

**Input**: Design documents from `specs/010-sync-conflict-rules/`

**Prerequisites**: [plan.md](plan.md) (accepted 2027-01-02; ADR-013 §13 as amended accepted 2027-01-02),
[spec.md](spec.md) (accepted 2027-01-02; D1 = A, D2 = A, D3 = A, D4 = A, D5 = A, D6 = B, D7 = A),
[research.md](research.md), [data-model.md](data-model.md), [contracts/](contracts/), [quickstart.md](quickstart.md)

**Tests**: requested (SC-001 to SC-009 and the plan's Verification table), so each story has its tests, written first.

**Organization**: tasks are grouped by user story (US1–US6 in spec.md). Each phase header names the plan's pull
request part (A–E); a part is one pull request that passes every gating check on its own. Implementation of any task
needs the maintainer's separate authorization.

## Format: `[ID] [P?] [Story] Description`

- **[P]**: can run in parallel (different files, no dependencies on incomplete tasks)
- **[Story]**: the user story (US1–US6)

## Path Conventions

- Rust core: `crates/ldgr-core/src/`, integration tests in `crates/ldgr-core/tests/`
- FFI: `crates/ldgr-ffi/src/` (`ldgr.udl`, `lib.rs`, `vault.rs`)
- Swift wrapper: `bindings/swift/Sources/LdgrSwift/`, tests in `bindings/swift/Tests/`
- App: `apps/ios/ldgr/Sources/`, UI tests in `apps/ios/ldgrUITests/`

---

## Phase 1: Setup (Part B)

**Purpose**: empty modules and the simulated-device harness every later phase fills in.

- [ ] T001 Register new empty modules `storage::revisions` (`crates/ldgr-core/src/storage/revisions.rs`), `storage::projection` (`crates/ldgr-core/src/storage/projection.rs`) and `sync::changes` (`crates/ldgr-core/src/sync/changes.rs`) in `crates/ldgr-core/src/storage/mod.rs` and `crates/ldgr-core/src/sync/mod.rs`, each with a module doc linking spec 010 research R1–R12; `cargo build` passes
- [ ] T002 Create the harness in `crates/ldgr-core/tests/sync_devices.rs`: a `Device` (in-memory store migrated with `storage::schema::initialize`), a `World` of two or three devices, helpers to run a scripted local edit on one device, take its unsent change sets, deliver sets in a given order, and `assert_converged` comparing the canonical tables byte for byte; plus an order generator that yields every dependency-respecting order up to 100, else 100 `proptest` samples (research R14); one smoke test that two empty devices converge. Authors, change sets, `item_state` and flags don't exist yet: T029–T031 wire the harness to them and T035 and T052 extend `assert_converged` to `item_state` and flags

---

## Phase 2: User Story 6 — ldgr runs on kafkade-core v0.4.2 (Priority: P1) (Part A)

**Goal**: move to `v0.4.2` and write a new vault's first rows inside the store's creation step
([contracts/vault-create.md](contracts/vault-create.md)).

**Independent Test**: quickstart Part A: creation interruption tests and the upgrade check on the simulator and the
Mac. Doesn't depend on Phase 1 or Phase 3; can ship first.

### Tests for User Story 6

- [x] T003 [US6] In `crates/ldgr-ffi/src/vault/tests.rs`, add `new_library_always_has_first_rows` (every library found at the path after any creation stop has its `vault_metadata` row and remembered revision) and `first_rows_failure_leaves_nothing` (a failure injected inside the first-rows step leaves none of the library's files and returns ldgr's failed-creation error); remove `Step::CreateSchema` from the interruption table at `vault/tests.rs:857`; confirm both new tests fail on `v0.4.1` (verified: both failed on v0.4.1, pass on v0.4.2 with `cargo test -p ldgr-ffi --lib first_rows`; `Step::CreateSchema` became `Step::CreateFirstRows` in `vault/tests.rs` and `vault/shared_checks.rs`)

### Implementation for User Story 6

- [x] T004 [US6] Move `kafkade-crypt`, `kafkade-store` and `kafkade-testkit` to tag `v0.4.2` in `Cargo.toml:35-38`, update `Cargo.lock` with `cargo update -p kafkade-store -p kafkade-crypt -p kafkade-testkit`, and set `KafkadeKit` `exactVersion: 0.4.2` in `apps/ios/project.yml:19` (FR-023) (verified: `Cargo.lock` at `v0.4.2#1c5ab07`; `Package.resolved` 0.4.2 `1c5ab07`; `cargo deny … check licenses` ok)
- [x] T005 [US6] In `crates/ldgr-ffi/src/vault.rs` `publish_new_vault` (`:806-880`), replace `kafkade_store::create` and the later inserts with `kafkade_store::create_with`, writing the `vault_metadata` row and `write_remembered` inside the step on the store's transaction; map `CreateWithError::Store(e)` through `create_error` with `published()` as today, `CreateError::FirstRowsRefused(_)` to `LdgrError::Internal`, and `CreateWithError::FirstRows(e)` to `e` (FR-024, FR-025) (verified: `cargo test -p ldgr-ffi` 154 passed, 6 ignored performance baselines)
- [x] T006 [US6] In `crates/ldgr-ffi/src/vault.rs`, remove `Step::CreateSchema` (`:194`, `:208`, `:866`) and add a failure point inside the first-rows step for T003; update the module docs (`:19`, `:28-31`) so `.create.pending` proves only an attempt that stopped before `library.khdr` (D7 = A, FR-026) (verified: `c3_c4_an_interrupted_creation` passes with the new point list; `cargo clippy -p ldgr-ffi -p uniffi-bindgen --all-targets -- -D warnings` clean)
- [x] T007 [US6] Run `cargo test -p ldgr-ffi` and `cargo test -p ldgr-core --all-features`; then `(cd bindings/swift && ./build-xcframework.sh && swift test)` and the app's hosted tests on the iOS simulator and the Mac; do the quickstart Part A upgrade check (vault from `main` unlocks by password, recovery code and Face ID / Touch ID) (SC-007, SC-008, SC-009) (verified: ldgr-core 794 and ldgr-ffi 154 tests passed; `swift test` 39 passed; iOS 17 Pro Max simulator (iOS 26.5) and Mac: hosted tests and `VaultUITests/testCreateVaultThenUnlockAfterRelaunch` passed; upgrade check: a vault made by the `main` build (v0.4.1) opened with this build by password, vault key and recovery code, with its account)
- [x] T008 [P] [US6] Update AGENTS.md ("kafkade-core `v0.4.0` since spec 007" to `v0.4.2`; the *Vault creation* invariant: first rows inside `create_with`, header last, marker for the header gap), `docs/security/shared-vault.md`, and add `## kafkade-core v0.4.2` to `specs/003-shared-vault-pilot/pilot-report.md` recording kafkade-core spec 014 SC-005 for ldgr (FR-027) (verified: `npx markdownlint-cli2` 0 issues)
- [x] T009 [P] [US6] Add a `### Changed` entry under `Unreleased` in `CHANGELOG.md`: kafkade-core v0.4.2; a vault's name and remembered revision are in it from the moment it appears (verified: `npx markdownlint-cli2` 0 issues)

**Checkpoint**: Part A is a complete pull request; stage it and propose its commit.

---

## Phase 3: Foundational (Part B)

**Purpose**: step 2, the content encoding, a revision on every local write, current versions, and the D3 refusal.
Every later story needs it.

**⚠️ CRITICAL**: no work on US1–US5 can begin until this phase is complete.

### Tests for the foundation

- [ ] T010 [P] In `crates/ldgr-core/src/storage/schema.rs` tests, add `step_2_migrates_step_1_store` (a store at step 1 with the demo ledger reaches step 2; every canonical row unchanged), `baseline_skips_placeholders` (deleted rows and `ensure_symbol_row` placeholders aren't in `baseline`), `step_2_keeps_every_figure` (balance sheet, income statement and register of the demo ledger equal before and after), and keep `released_steps_never_change` passing with two fingerprints
- [ ] T011 [P] In `crates/ldgr-core/src/sync/changes.rs` tests, pin the canonical content encoding of each kind with one fixed example per kind (transaction with two postings, tags and an import key; account; commodity; price; import rule; CSV profile) per [contracts/change-format.md](contracts/change-format.md); a change to field order or spelling fails the test
- [ ] T012 [P] In `crates/ldgr-core/src/storage/revisions.rs` tests, add: one revision per write for every writer in T016–T021 (kind, item, parents, basis, author, number); `deletion_writes_deletion_revision`; `first_edit_materializes_root` (a baseline item's first change writes its root with the pre-change row content and names it as parent); `new_item_has_no_parents`; `revisions_are_never_removed`; `edit_of_conflicted_item_is_refused` for each writer (uses a hand-built second current version)

### Implementation of the foundation

- [ ] T013 Add step 2 to `STEPS` in `crates/ldgr-core/src/storage/schema.rs` (set `CURRENT_STEP = 2`): create `authors`, `revisions`, `revision_parents`, `revision_basis`, `item_state`, `held_changes`, `baseline` per data-model.md (`authors.id`, `authors.applied`, `authors.is_self`, `authors.published`; `revisions.id`, `revisions.kind`, `revisions.item_id`, `revisions.author`, `revisions.number`, `revisions.deleted`, `revisions.content`, `revisions.content_hash`, `revisions.resolves`; `revision_parents.revision`, `revision_parents.parent`; `revision_basis.revision`, `revision_basis.author`, `revision_basis.number`; `item_state.kind`, `item_state.item_id`, `item_state.current`, `item_state.provisional`, `item_state.conflict_id`, `item_state.flags`; `held_changes.id`, `held_changes.author`, `held_changes.first_number`, `held_changes.last_number`, `held_changes.reason`, `held_changes.data`, `held_changes.received_at`; `baseline.kind`, `baseline.item_id`) with their indexes; insert the own author with `lower(hex(randomblob(16)))`; fill `baseline` from non-deleted rows of the six kinds (commodities by non-null `id`); add `transactions.import_key` (data-model.md `transactions.import_key`); drop `sync_events` and `sync_conflicts`; replace `idx_accounts_name_active` with a non-unique index
- [ ] T014 Implement content structs and canonical encoding in `crates/ldgr-core/src/sync/changes.rs` (research R4): one `*Content` per kind from the contract's table, postings with ids in `posting_order`, tags sorted, exact amounts, no timestamps or local version; `encode(&Content) -> Vec<u8>`, `decode(kind, &[u8])`, `content_hash`; plus `Revision`, `Root` and `ChangeSet` types with `CHANGE_FORMAT_VERSION = 1` (research R17)
- [ ] T015 Implement in `crates/ldgr-core/src/storage/revisions.rs`: `own_author`, revision ids (16 random bytes, research R3), root ids (research R6), `record_local(tx, kind, item_id, content_or_deleted, resolves)` that materializes a baseline item's root when needed (data-model.md `revisions.author` and `revisions.number` NULL for roots), reads the item's current versions as parents, writes the basis from every other author's `authors.applied` (data-model.md `revision_basis.number`), takes the next own number (data-model.md `revisions.number`: no gaps), and writes `revision_parents`; and `current_versions(conn, kind, item_id)` with equivalence by content and parents and ancestry closed under it (research R5); `record_local` returns `Conflicted` when the current versions have two distinct contents
- [ ] T016 [P] In `crates/ldgr-core/src/storage/transactions.rs`, make `create_transaction_with_sync_in` (`:364`), `update_transaction_with_sync_in` (`:484`) and `soft_delete_transaction_with_sync_in` (`:727`) call `record_local` instead of `record_event`, keeping the `version` check and posting ids; move the unsynced writers (`:134`, `:262`, `:336`) under `#[cfg(test)]` if no shipped caller remains, else route them through the revision path (research R11)
- [ ] T017 [P] In `crates/ldgr-core/src/storage/accounts.rs`, make `create_account_with_sync_in` (`:314`), `rename_account_with_sync_in` (`:667`) and `set_account_archived_with_sync_in` (`:688`) record revisions; keep `ensure_account_name_free`'s case-insensitive check now that the index isn't unique (FR-021); same treatment for the unsynced writers (`:104`, `:209`, `:286`)
- [ ] T018 [P] In `crates/ldgr-core/src/storage/commodities.rs`, make `define_commodity_with_sync_in` (`:219`), `update_commodity_with_sync_in` (`:277`) and `delete_commodity_with_sync_in` (`:318`) record revisions keyed by `commodity_id(symbol)`; `ensure_symbol_row` (`:151`) stays a placeholder that records nothing
- [ ] T019 [P] In `crates/ldgr-core/src/storage/prices.rs`, make `create_price_with_sync_in` (`:361`), `update_price_with_sync_in` (`:409`) and `soft_delete_price_with_sync_in` (`:471`) record revisions; same treatment for the unsynced writers (`:99`, `:200`, `:262`)
- [ ] T020 [P] In `crates/ldgr-core/src/storage/import_rules.rs` (`:140`, `:185`, `:238`) and `crates/ldgr-core/src/storage/import_profiles.rs` (`:214`, `:258`, `:309`), make every `*_with_sync_in` writer record revisions
- [ ] T021 In `crates/ldgr-core/src/storage/bank_import.rs` (`commit_in`, `:429-496`), set the transaction's import key (data-model.md `transactions.import_key`: account id, commodity and bank id, only for rows with a bank id) and write through `create_transaction_with_sync_in`; confirm `journal_import.rs` (`:904-972`) and `opening_balances.rs` (`:46-173`) write only through the writers above
- [ ] T022 Write `item_state` for every item `record_local` touches (data-model.md `item_state.current`, `item_state.provisional`; `item_state.conflict_id` NULL while settled), in `crates/ldgr-core/src/storage/revisions.rs`
- [ ] T023 Replace `next_sync_context` (`crates/ldgr-ffi/src/lib.rs:2709-2717`) and `SyncContext` (`crates/ldgr-core/src/storage/sync.rs:19-23`) in the shipped write path with the revision path; map `Conflicted` to a new `LdgrError::Conflicted` in `crates/ldgr-ffi/src/ldgr.udl` and `lib.rs` ([contracts/ffi.md](contracts/ffi.md) *Added: errors*) (FR-028)
- [ ] T024 Remove the shipped old-sync exports `sync_status`, `pending_sync_events`, `mark_events_synced`, `list_conflicts`, `resolve_conflict`, `store_conflicts` and the records `FfiSyncEvent`, `FfiSyncConflict`, `FfiSyncStatus` (`crates/ldgr-ffi/src/ldgr.udl:388-412`, `:777-792`; `lib.rs:2394-2500`); keep the `ldgr-core` outbox functions compiled (unused) for the dormant CLI until Phase 9 (plan, Structure Decision)
- [ ] T025 Remove the Swift callers: `LdgrClient.swift:1979-2022` in `bindings/swift/Sources/LdgrSwift/`; `apps/ios/ldgr/Sources/Services/SyncManager.swift`, `Views/Sync/ConflictListView.swift`, `Views/Sync/ConflictDetailView.swift`, `Views/Sync/SyncStatusIndicator.swift`, the sync section of `Views/Mac/MacRootView.swift` (`:99-142`) and the conflict count in `Views/Sync/SyncSettingsView.swift`, keeping its "iCloud sync is coming in a later alpha build" text. Add `LdgrClientError.conflicted` to `bindings/swift/Sources/LdgrSwift/LdgrClient.swift` (the `errorDescription` switch at `:766-790`: "This changed on another device too. Resolve the conflict first.", and `init(from:)` at `:794`), and a `.conflicted` case in `TransactionFormView.message(for:)` (`apps/ios/ldgr/Sources/Views/Transactions/TransactionFormView.swift:157-170`) that reloads the store before showing it; every other sheet already shows `errorDescription`
- [ ] T026 Update AGENTS.md key design constraint 6 (a revision log of full states beside the canonical tables, per ADR-013 §13; the tables stay what screens read) and its *Sync & Conflicts* bullets to match research R2–R9; AGENTS.md governs (constitution I), so Part B's pull request description calls this change out for the maintainer's review, with the Dormant job's expected sync-test failures until Part E (plan, Structure Decision)
- [ ] T027 Run the foundation's checks: T010–T012 pass; `cargo test -p ldgr-core --all-features && cargo test -p ldgr-ffi -p uniffi-bindgen`; both clippy commands; `cargo fmt … --check`; `(cd bindings/swift && ./build-xcframework.sh && swift test)`; `(cd apps/ios && xcodegen generate)` and `scripts/check-apple-artifacts.sh project`; the app's tests on the iOS simulator and the Mac

**Checkpoint**: Part B is a complete pull request. Every local write records history; nothing yet arrives from another
device.

---

## Phase 4: User Story 1 — Changes to different things merge by themselves (Priority: P1) 🎯 MVP (Part C)

**Goal**: change sets out and in, applied all or nothing, re-projected, with identical changes merging.

**Independent Test**: `cargo test -p ldgr-core --test sync_devices us1_` converges in every order with zero conflicts
and flags (SC-001, SC-003).

### Tests for User Story 1

- [ ] T028 [P] [US1] In `crates/ldgr-core/tests/sync_devices.rs`, add `us1_different_items` (each kind, both orders), `us1_two_edits_in_a_row`, `us1_edit_after_receiving`, `us1_duplicate_delivery`, `us1_identical_edits`, `us1_identical_then_edit`, `us1_long_offline` (500 and 300 changes, 20 on shared transactions; only those 20 conflict once US2 lands), and the SC-002 and SC-004 invariant checks run after every fixture

### Implementation for User Story 1

- [ ] T029 [US1] In `crates/ldgr-core/src/storage/revisions.rs`, add `unsent_change_sets(conn)`: the own author's revisions above data-model.md `authors.published`, with any roots they name, as `ChangeSet`s per [contracts/change-format.md](contracts/change-format.md); and `mark_published(conn, number)`
- [ ] T030 [US1] In `crates/ldgr-core/src/storage/revisions.rs`, add `ingest(conn, &ChangeSet) -> IngestOutcome` (`Applied`, `AlreadyApplied`, `Waiting`, `Held`) in one `BEGIN IMMEDIATE` transaction: decode, the waiting checks (basis, previous number, format; research R9), insert revisions, parents, basis and any roots (a known root must match), advance data-model.md `authors.applied` (no gaps), re-project, commit (research R10, FR-006, FR-020)
- [ ] T031 [US1] Implement `project_item(tx, kind, item_id)` in `crates/ldgr-core/src/storage/projection.rs`: write the settled or provisional content into the canonical tables (transactions with postings and tags, accounts, commodities, prices, rules, profiles), soft-deleting for a deletion, raising the local `version`, and updating `item_state` (research R7)
- [ ] T032 [US1] Add kafkade-testkit interruption points to `ingest` (before checks, after inserts, after projection, before commit) and `interruption_*` fixtures in `crates/ldgr-core/tests/sync_devices.rs` proving the ledger is before or after, never between (SC-005); in-memory and fast, so not `#[ignore]`d

**Checkpoint**: US1 converges; Part C continues with US2–US5 before its pull request.

---

## Phase 5: User Story 2 — Two edits of the same thing become one conflict (Priority: P1) (Part C core, Part D reads)

**Goal**: conflicts with a shared identity, the provisional version, and "not final" on every figure that includes one.

**Independent Test**: `sync_devices us2_` plus the read tests: one conflict per item on both devices, the same
provisional version, figures marked `unresolved` only where they include it.

### Tests for User Story 2

- [ ] T033 [P] [US2] In `crates/ldgr-core/tests/sync_devices.rs`, add `us2_edit_edit_same_transaction`, `us2_same_identity_both_devices`, `us2_provisional_is_deterministic`, `us2_account_rename_vs_archive`, `us2_third_version_changes_identity`, and the must-stay-conflict cases `x_to_y_vs_y_to_x`, `x_to_y_vs_z_to_x`, `revert_vs_edit` (research R5)
- [ ] T034 [P] [US2] Add `unresolved_*` tests in `crates/ldgr-core/src/storage/reports.rs`, `register.rs`, `dashboard.rs` and `account_tree.rs`: a figure including a conflicted transaction, or a posting to a conflicted or name-collided account, is `unresolved`; a figure that includes none isn't (FR-011)

### Implementation for User Story 2

- [ ] T035 [US2] In `crates/ldgr-core/src/storage/revisions.rs`, compute the conflict identity and provisional version (research R5) and store them in data-model.md `item_state.conflict_id` and `item_state.provisional` on every re-projection; make `project_item` use the provisional version
- [ ] T036 [US2] Add `flagged_ids(conn) -> FlaggedIds` in `crates/ldgr-core/src/storage/projection.rs` (one query on the partial indexes of data-model.md `item_state.conflict_id` and `item_state.flags`) for reads (research R12)
- [ ] T037 [P] [US2] Add `unresolved` to `ReportValue` and propagate it through lines, sections and totals as `partial` is (`crates/ldgr-core/src/storage/reports.rs:68-97`, `:585-613`), including postings to conflicted or name-collided accounts and valuations using a price in conflict or collision (Part D)
- [ ] T038 [P] [US2] Add `unresolved` and `balance_unresolved` to `RegisterRow` in `crates/ldgr-core/src/storage/register.rs:74-99` (a conflicted or name-collided account's register is unresolved throughout) (Part D)
- [ ] T039 [P] [US2] Add `unresolved` to the Dashboard's net worth, change, month line and tiles in `crates/ldgr-core/src/storage/dashboard.rs:52-104` (Part D)
- [ ] T040 [P] [US2] Add `own_unresolved` and `unresolved` to `AccountNode` in `crates/ldgr-core/src/storage/account_tree.rs:26-44` (Part D)
- [ ] T041 [US2] Expose the new fields and `list_conflicts` per [contracts/ffi.md](contracts/ffi.md) (*Added: reading*, *Changed: quality flags*) in `crates/ldgr-ffi/src/ldgr.udl` and `lib.rs`, with `FfiTransaction`, `FfiAccount`, `FfiCommodity`, `FfiPrice` gaining `conflicted`; add `list_conflicts_shows_every_version` to ldgr-ffi's tests (FR-012) (Part D)
- [ ] T042 [US2] Mirror T041 in `bindings/swift/Sources/LdgrSwift/LdgrClient.swift` and add a wrapper test in `bindings/swift/Tests/` (Part D)

**Checkpoint**: conflicts are detected identically on both devices and every figure says whether it is final.

---

## Phase 6: User Story 3 — The owner's decision travels and settles it everywhere (Priority: P1) (Part C core, Part D FFI)

**Goal**: keep and write resolutions for every kind, synced, with opposing resolutions becoming a new conflict.

**Independent Test**: `sync_devices us3_`: after exchange both devices show the chosen version, no conflict, totals
final; opposing resolutions make one new conflict.

### Tests for User Story 3

- [ ] T043 [P] [US3] In `crates/ldgr-core/tests/sync_devices.rs`, add `us3_keep_each_version`, `us3_write_new_version`, `us3_written_resolution_is_checked` (unbalanced, archived account, name taken, price taken), `us3_opposing_resolutions`, `us3_identical_resolutions`, `us3_unrelated_edit_unaffected`, `us3_price_conflict_resolved_by_write`
- [ ] T044 [P] [US3] In `crates/ldgr-core/src/storage/revisions.rs` tests, add `stale_resolution_is_refused` (FR-016) and `keeping_a_deletion_always_passes`

### Implementation for User Story 3

- [ ] T045 [US3] In `crates/ldgr-core/src/storage/revisions.rs`, add `resolve_keep(tx, conflict_id, revision_id)` and `resolve_write(tx, conflict_id, content)`: refuse with `Conflicted` unless data-model.md `item_state.conflict_id` equals `conflict_id`; parents = all current versions; data-model.md `revisions.resolves` = `conflict_id`; run the kind's edit checks (research R11, FR-013, FR-014)
- [ ] T046 [US3] Add per-kind resolution entry points in the storage modules (`transactions.rs`, `accounts.rs`, `commodities.rs`, `prices.rs`, `import_rules.rs`, `import_profiles.rs`) that build content from the edit's arguments and call `resolve_write`
- [ ] T047 [US3] Add `resolve_keep`, `resolve_transaction`, `resolve_account`, `resolve_commodity`, `resolve_price`, `resolve_import_rule`, `resolve_import_profile` per [contracts/ffi.md](contracts/ffi.md) *Added: resolving* to `crates/ldgr-ffi/src/ldgr.udl` and `lib.rs`, inside the panic guard, with ldgr-ffi tests for each error (Part D)
- [ ] T048 [US3] Mirror T047 in `bindings/swift/Sources/LdgrSwift/LdgrClient.swift` with a wrapper test (Part D)

**Checkpoint**: every conflict has a valid way out, and decisions sync.

---

## Phase 7: User Story 4 — Delete against edit, renames, archived accounts and prices follow set rules (Priority: P2) (Part C)

**Goal**: the flags of research R8, order-independent and self-clearing.

**Independent Test**: `sync_devices us4_` and `flags_clear_`, both orders, same ledger and flags on both devices.

### Tests for User Story 4

- [ ] T049 [P] [US4] In `crates/ldgr-core/tests/sync_devices.rs`, add one fixture per spec User Story 4 scenario 1–8 (`us4_delete_vs_edit`, `us4_delete_vs_delete`, `us4_rename_collision`, `us4_create_collision`, `us4_post_to_archived`, `us4_price_collision`, `us4_commodity_definition`, `us4_parent_rename_vs_child_create`), plus `us4_delete_vs_edit_provisional_is_edit`, `archived_posting_survives_description_edit`, `archived_rename_keeps_period`, `unarchive_clears`, `rearchive_starts_new_period`, `us4_duplicate_import_flagged`, `same_code_not_concurrent_not_flagged`, `heuristic_match_not_flagged`, `same_day_price_choice_is_stable`
- [ ] T050 [P] [US4] In the same file, add `flags_clear_*` (rename either account, keep one price, move the posting, restore the account), each checking the item that didn't change too (FR-018)

### Implementation for User Story 4

- [ ] T051 [US4] In `crates/ldgr-core/src/storage/revisions.rs`, add `saw(r, s)` from bases (research R8: `s.number ≤ r.basis[s.author]`, own author `r.number − 1`, roots always seen) and `concurrent(r, s)`
- [ ] T052 [US4] In `crates/ldgr-core/src/storage/projection.rs`, compute the four flags into data-model.md `item_state.flags`: name collision (case-insensitive, archived included), price collision, posting to an archived account (posting origin and archive start per research R8), duplicate import (data-model.md `transactions.import_key`, concurrent only); recompute for every item sharing a key before or after the change (research R7)
- [ ] T053 [US4] Make same-day price selection use price id order instead of `modified_at` in `crates/ldgr-core/src/storage/reports.rs:812-826` and any other valuation query
- [ ] T054 [US4] Refuse a local account create or rename to a name in collision in `crates/ldgr-core/src/storage/accounts.rs` (`ensure_account_name_free` already covers it; add `name_in_collision_is_refused`) (FR-021)
- [ ] T055 [US4] Add `list_flagged_items` and `FfiFlag` / `FfiFlaggedItem` per [contracts/ffi.md](contracts/ffi.md) to `crates/ldgr-ffi/src/ldgr.udl`, `lib.rs` and `bindings/swift/Sources/LdgrSwift/LdgrClient.swift`, with tests (Part D)

**Checkpoint**: every special case has one defined outcome in both orders.

---

## Phase 8: User Story 5 — A change that was wrong where it was made is held (Priority: P3) (Part C)

**Goal**: check incoming revisions in order against their writer's view; hold, never apply or drop.

**Independent Test**: `sync_devices us5_`: held sets leave the ledger unchanged, later independent changes apply, and
`sync_health` counts the held set.

### Tests for User Story 5

- [ ] T056 [P] [US5] In `crates/ldgr-core/tests/sync_devices.rs`, add `us5_unbalanced_held`, `us5_bad_amount_held`, `us5_unknown_reference_held`, `us5_new_posting_to_archived_held`, `us5_later_sets_wait`, `us5_other_author_still_applies`, `us5_concurrent_is_not_held`, `create_then_post_in_one_set`, `unchanged_posting_to_archived_not_held`, `resolution_current_for_writer_applies`, `reused_id_is_held`

### Implementation for User Story 5

- [ ] T057 [US5] In `crates/ldgr-core/src/storage/revisions.rs`, add `writer_view(tx, revision, set_so_far)`: for a referenced item, the provisional version of the revisions the writer saw (roots and earlier revisions of the set included), via the (`kind`, `item_id`) index, cached per set (research R9)
- [ ] T058 [US5] Add the held checks to `ingest` in order: decode, parents known (data-model.md `revision_parents.parent`), reused id, `check_balanced`, `quantity` grammar, `validate_account_name`, references in the writer's view, new or changed postings to an account archived in the writer's view, a resolution's parents equal to the writer's current versions; on failure store the set in `held_changes` (data-model.md `held_changes.author`, `held_changes.first_number`, `held_changes.last_number`, `held_changes.reason` codes including `bad_resolution`, `held_changes.data`) and return `Held`; later sets from that author return `Waiting` (FR-019)
- [ ] T059 [US5] Add `sync_health` (open conflicts, flagged items, held change sets) per [contracts/ffi.md](contracts/ffi.md) to `crates/ldgr-ffi/src/ldgr.udl`, `lib.rs` and `LdgrClient.swift`, with tests; error text carries reason codes only (Part D)
- [ ] T060 [US5] Tell the owner about held changes (FR-019): in `apps/ios/ldgr/Sources/Views/Sync/SyncSettingsView.swift`, when `syncHealth().heldChangeSets` isn't zero, show one line in the sync section: "Some changes from another device couldn't be applied. They're kept, and nothing in your ledger changed." with identifier `sync.held`; add a UI test with a Debug fixture that holds one set (`LDGR_FIXTURE=held`, in `apps/ios/ldgr/Sources/Services/UITestHooks.swift` inside `#if DEBUG`) in a test file named after its class (Part D)

**Checkpoint**: Part C's core is complete; stage Part C (Phases 1, 4–8 core tasks) and propose its commit, then Part
D (the tasks marked Part D, plus Phase 9's Part D tasks).

---

## Phase 9: Polish & cross-cutting concerns (Parts D and E)

**Purpose**: the export warning, the Debug fixture, performance, and removing the old model.

- [ ] T061 [P] Add `LDGR_FIXTURE=conflicts` in `apps/ios/ldgr/Sources/Services/UITestHooks.swift` (inside `#if DEBUG` as the nearest directive): the demo ledger plus change sets ingested in Rust that leave a transaction, an account and a price in conflict or flagged; document it in the hook list and run `scripts/check-apple-artifacts.sh project` (Part D)
- [ ] T062 In `apps/ios/ldgr/Sources/Views/Export/ExportFlow.swift`, read `syncHealth().openConflicts` before the plaintext warning and add the D5 sentence when it isn't zero; add a UI test in `apps/ios/ldgrUITests/ExportUITests.swift` with `LDGR_FIXTURE=conflicts` that finds the sentence and completes an export (FR-030) (Part D)
- [ ] T063 Add a `TEST_RUNNER_LDGR_PERF_CONFLICTS=10` variant to `apps/ios/ldgrUITests/ReportsPerformanceUITests.swift` and the N-09 fixture, and `local_edit_timing` (`#[ignore]`, median of 200 edits) in `crates/ldgr-core/src/storage/revisions.rs`; record both against `main` (SC-006) (Part D)
- [ ] T064 Remove the dormant server sync (Part E, research R13; follows Part B closely, since the Dormant job's sync tests fail at run time in between): `server-sync` feature and `crates/ldgr-ffi/src/sync.rs` (`Cargo.toml:15-20`, `lib.rs:45-49` and its tests from `:3225`); everything behind `LDGR_SERVER_SYNC` (`ServerConfig.swift`, `EmergencyKitView.swift`, the server parts of `SyncSettingsView.swift` and `SyncManager.swift`) and its row in `apps/ios/DORMANT.md`
- [ ] T065 Remove the old model's code for dormant crates (Part E): `crates/ldgr-cli/src/sync/` and `commands/sync.rs`, `crates/ldgr-wasm/src/sync.rs` and its exports in `src/lib.rs:159-185`, the server end-to-end tests that enable `ldgr-ffi/server-sync`; then the `ldgr-core` outbox and conflict functions (`storage/sync.rs:64-247`, `:334-374`) and the `sync::` modules nothing uses (`events`, `conflicts`, `pipeline`, `snapshot`, `transport`, `onboarding`, `pairing`, `payload`, `framing`), keeping `sync::server` and `vault_id` while `ldgr-server` uses them
- [ ] T066 Run the Dormant job's command `cargo test -p ldgr-cli -p ldgr-server -p ldgr-wasm --all-features` and quickstart Part E's grep; only step 2's `DROP TABLE` lines may mention the old tables (Part E)
- [ ] T067 [P] Update `docs/security/metadata-and-privacy.md` and `docs/security/threat-model.md` for revisions and held sets in the store (no new network data), and `docs/ldgr-architecture.md`'s sync section to point at ADR-013 §13 as amended

---

## Completion rules

- Tick a task only after its check passes, and note the evidence on the task line, for example
  `- [x] T012 … (verified: cargo test -p ldgr-core storage::revisions passed)`.
- If the implementation contradicts the plan, stop and propose a revision for the plan's "Revisions" section instead
  of changing the design silently.
- Follow the repository's Git policy. Never commit: when a part is done, stage it and propose a commit as
  `/speckit-git-commit` describes.
- Before Mac UI tests, check `ps` for other `xcodebuild` runs; keep hands off the keyboard and mouse while they run.

## Phase 10: Verification and documentation

- [ ] TV01 Fill the plan's Verification table (FR-001 to FR-030, SC-001 to SC-009) with each command, result, and evidence
- [ ] TV02 Update directly related documentation and the changelog's Unreleased section: working-store step 2 and change format 1 named as persisted format changes an older build can't read; the conflict rules under *Added*; the old sync views and the dormant server sync under *Removed*
- [ ] TV03 Update the release contract or issue checklists only as far as the evidence supports: R-16's engine part in `docs/release-alpha.md` and #377's checklist; #381 keeps the screens

---

## Dependencies & Execution Order

### Phase dependencies

- **Phase 2 (US6, Part A)**: none. Can start at once and ship first.
- **Phase 1 (Setup)** then **Phase 3 (Foundational, Part B)**: block US1–US5.
- **Phase 4 (US1)**: after Phase 3. Provides ingest and projection for US2–US5.
- **Phases 5–8 (US2–US5)**: after US1. US3 needs US2's conflict identity; US4 and US5 need only US1 and can run
  beside US2/US3.
- **Phase 9**: T061–T063 after US2, US3 and US5 (Part D); T064–T066 after Phase 3 (Part E), best after Part D merges.
- **Phase 10**: after everything chosen for release.

### Part (pull request) order

A → B → C (Phases 1, 4–8 without the Part D tasks) → D (T037–T042, T047–T048, T055, T059–T063) → E (T064–T066).

### Within each story

- Tests first, failing; then storage, then projection, then FFI and Swift.
- A task citing data-model.md follows T013.

### Parallel opportunities

- T003–T009 (Part A) in parallel with anything in Parts B–C.
- T010, T011, T012 together; T016–T020 together (different storage files).
- T033 and T034; T037–T040 (different read modules); T043 and T044; T049 and T050.
- T061, T067.

## Parallel Example: Foundational writers

```bash
Task: "T016 transactions.rs writers record revisions"
Task: "T017 accounts.rs writers record revisions"
Task: "T018 commodities.rs writers record revisions"
Task: "T019 prices.rs writers record revisions"
Task: "T020 import_rules.rs and import_profiles.rs writers record revisions"
```

## Parallel Example: User Story 2 reads

```bash
Task: "T037 ReportValue.unresolved in reports.rs"
Task: "T038 RegisterRow.unresolved in register.rs"
Task: "T039 Dashboard unresolved in dashboard.rs"
Task: "T040 AccountNode.unresolved in account_tree.rs"
```

## Implementation Strategy

### MVP first

1. Part A (US6) on its own: small, independent, asked for by kafkade-core.
2. Setup + Foundational (Part B): history recorded on every write.
3. US1: changes from another simulated device merge. **Stop and validate** with `sync_devices us1_`.

### Incremental delivery

1. US2 then US3: conflicts and resolutions, with the reads and FFI (Parts C and D).
2. US4 and US5: the special cases and held changes.
3. Part E: remove the old model once nothing needs it.
