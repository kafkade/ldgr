# Implementation Plan: Conflict rules for sync, on kafkade-core v0.4.2

**Branch**: `010-sync-conflict-rules` | **Date**: 2027-01-02 | **Spec**: [spec.md](spec.md)

**Input**: Feature specification from `specs/010-sync-conflict-rules/spec.md` (accepted 2027-01-02, D1 = A, D2 = A,
D3 = A, D4 = A, D5 = A, D6 = B, D7 = A)

## Summary

Every change to a synced item records a **revision**: the item's full state, a random id, the revisions it replaces
(parents), and what its writer had applied from each other installation (basis). An item's current versions, the
provisional version, conflicts and their identities are pure functions of its revisions, so every device reaches the
same answer in any delivery order. The tables screens read stay as they are and become the projection. Resolutions
are revisions whose parents are all current versions. Cross-item rules (name and price collisions, postings to
concurrently archived accounts, duplicate imports) are flags derived from the projection and the bases. Incoming
revisions are checked with the same checks as local edits; a change that fails where it was made is held, never
applied or dropped. ldgr's revisions travel as a versioned **change set**, the `data` of a kafkade-core batch, and are
proven now between simulated devices. The old outbox, conflict table, FFI sync calls and the dormant server sync go
(D2). Separately, ldgr moves to kafkade-core `v0.4.2` and writes a new vault's first rows inside the store's creation
step.

## Technical Context

**Language/Version**: Rust 1.100.1 (edition 2024, MSRV 1.95); Swift 6 with Xcode 26+

**Primary Dependencies**: `kafkade-store`, `kafkade-crypt`, `kafkade-testkit` at `v0.4.2`; `KafkadeKit` 0.4.2;
`rusqlite` (SQLCipher); `serde_json`, `sha2`, `rand`, `rust_decimal` (existing); `proptest` (existing dev-dependency).
No new dependency.

**Storage**: the SQLCipher working store; `ldgr` migration set step 2 ([data-model.md](data-model.md))

**Testing**: `cargo test` (unit, plus a new integration suite `crates/ldgr-core/tests/sync_devices.rs`), kafkade-testkit
interruption points, `swift test` for `LdgrSwift`, XCTest/XCUITest for the app, the N-09 performance UI test

**Target Platform**: iOS 26 and macOS 26 (the app); `ldgr-core` stays WASM-compilable

**Project Type**: Rust library plus FFI plus SwiftUI app (monorepo)

**Performance Goals**: N-09's budgets with 10 open conflicts on 50,000 transactions; a local edit at most 20% slower
(SC-006)

**Constraints**: no I/O in `ldgr-core`; every ingest all or nothing; results independent of delivery order; nothing of
a held change in logs; no plaintext outside the store

**Scale/Scope**: two or three authors; revision log unpruned (50,000 transactions, 50,000+ revisions after edits)

## Constitution Check

*GATE: Must pass before Phase 0 research. Re-check after Phase 1 design.*

| Principle | Check | Result |
| --- | --- | --- |
| I. AGENTS.md governs | Plan follows AGENTS.md's constraints; where it changes one (constraint 6, below) it says so and proposes the AGENTS.md edit | Pass, with the note below |
| II. Product truth and scope | Serves R-16, R-15 (convergence fixtures), R-01/R-03 (creation), N-09; M2 work the roadmap (#390) marks "not paused" | Pass |
| II. ADR-013 before sync code | D6 = B: §13 is amended in place (see *Architecture decisions*); ADR-013 stays `Proposed`. **Parts B–E need §13 as amended accepted before their code**; Part A doesn't touch sync | Gate for Parts B–E |
| III. Approval gates | Spec accepted 2027-01-02; this plan needs acceptance; implementation needs its own authorization | Pending |
| IV. Evidence over claims | Every FR and SC has a named check in *Verification* | Pass |
| V. Git boundaries | Agents stage and propose commits only | Pass |
| VI. Specs aren't releases | Changelog entries under `Unreleased`; release notes must call out working-store step 2 and change format 1 | Pass |
| Key constraint 1 (no I/O in core) | Revisions, change sets, projection and checks are pure Rust over a `rusqlite` connection, as storage is today | Pass |
| Key constraint 2 (Rust owns plaintext) | Merge, checks and projection in Rust; Swift only reads results and calls resolutions | Pass |
| Key constraint 4 (no side channels) | Held sets stay inside the store; errors carry reason codes, never content | Pass |
| Key constraint 5 (transactions atomic) | One revision per transaction with its postings and tags | Pass |
| Key constraint 6 ("thin outbox, not full event sourcing") | The revision log keeps full states per change, beyond a thin outbox. ADR-012 D-08 and ADR-013 §13 require per-item causal revisions; the canonical tables stay the rows screens read. Proposed AGENTS.md edit in Part B | Justified (Complexity Tracking) |
| Apple build invariants | Part A changes creation order as [contracts/vault-create.md](contracts/vault-create.md) says; the key header is still written last | Pass |
| CI | No workflow change; the aggregate `CI` job is untouched. The Dormant job keeps passing after Part E | Pass |

Re-check after Phase 1: unchanged. The design adds no dependency, no network access and no new file beside the
library.

## Project Structure

### Documentation (this feature)

```text
specs/010-sync-conflict-rules/
├── spec.md
├── plan.md              # this file
├── research.md          # R1–R17
├── data-model.md        # step 2 tables, entities, states
├── quickstart.md        # validation per part
├── contracts/
│   ├── change-format.md # ldgr's change set, version 1
│   ├── ffi.md           # UDL and LdgrSwift changes
│   └── vault-create.md  # creation on kafkade-core v0.4.2
├── checklists/requirements.md
└── tasks.md             # /speckit-tasks
```

### Source Code (repository root)

```text
Cargo.toml, Cargo.lock                       # A: kafkade-* at v0.4.2
apps/ios/project.yml                         # A: KafkadeKit 0.4.2
crates/ldgr-ffi/src/vault.rs, vault/tests.rs # A: create_with, interruption points
crates/ldgr-core/src/
├── storage/schema.rs                        # B: step 2
├── storage/revisions.rs                     # B, C: record, current versions, provisional, ingest, resolutions (new)
├── storage/projection.rs                    # C: re-project an item; flags (new)
├── storage/{transactions,accounts,commodities,prices,import_rules,import_profiles}.rs
│                                            # B: *_with_sync_in write revisions; D3 refusal
├── storage/{bank_import,journal_import,opening_balances}.rs
│                                            # B: through the writers above (no direct change expected)
├── storage/{reports,register,dashboard,account_tree,transactions}.rs
│                                            # D: unresolved flags (research R12)
├── storage/sync.rs                          # B: author helpers; E: outbox and conflict functions removed
└── sync/changes.rs                          # B, C: content structs, change set, encoding (new)
crates/ldgr-core/tests/sync_devices.rs       # C: simulated devices, every delivery order (new)
crates/ldgr-ffi/src/{ldgr.udl,lib.rs}        # B: old sync exports out; D: contracts/ffi.md
crates/ldgr-ffi/src/sync.rs, Cargo.toml      # E: server-sync removed
bindings/swift/Sources/LdgrSwift/LdgrClient.swift     # B, D: wrapper changes
apps/ios/ldgr/Sources/Services/SyncManager.swift, Views/Sync/*, Views/Mac/MacRootView.swift
                                             # B: old sync UI removed; Settings keeps "iCloud sync comes later"
apps/ios/ldgr/Sources/Views/Export/ExportFlow.swift   # D: D5 warning sentence
apps/ios/ldgr/Sources/Services/UITestHooks.swift      # D: LDGR_FIXTURE=conflicts (Debug)
crates/ldgr-cli/src/sync/, commands/sync.rs; crates/ldgr-wasm/src/sync.rs; server e2e tests
                                             # E: removed with the dormant server sync
docs/adr/013-alpha-vault-key-custody-and-cloudkit-sync.md   # §13 amended (D6 = B)
AGENTS.md, docs/security/shared-vault.md, specs/003-shared-vault-pilot/pilot-report.md, apps/ios/DORMANT.md,
CHANGELOG.md                                 # docs per part
```

**Structure Decision**: five pull requests, each passing every gating check on its own:

| Part | Scope | Needs |
| --- | --- | --- |
| **A** | kafkade-core `v0.4.2` (User Story 6, FR-023–FR-027) | Plan accepted, implementation authorized |
| **B** | Step 2; revisions on every local write; D3 refusal; shipped old-sync exports and Swift views removed (FR-001, FR-002, FR-008, FR-021, FR-022, FR-028, the shipped part of D2) | ADR-013 §13 (amended) accepted |
| **C** | Change sets, ingest, projection, conflicts, resolutions, rules, checks, the simulated-device suite (FR-003–FR-007, FR-009, FR-010, FR-013–FR-020, FR-029) | B |
| **D** | Read flags, the FFI and `LdgrSwift` contract, export warning, Debug fixture, performance (FR-011, FR-012, FR-030, SC-006) | C |
| **E** | Dormant server sync and the old model's code removed (the rest of D2) | B |

In Part B the old outbox functions stay compiled, unused by shipped code, so the dormant CLI keeps building until
Part E removes both. Step 2 drops the old tables in Part B, so the **Dormant** job's sync tests (the CLI's sync
commands and the server end-to-end tests with `ldgr-ffi/server-sync`) fail at run time from Part B until Part E. That
job doesn't gate `CI`; Part E should follow Part B closely, and Part B's pull request says so.

## Complexity Tracking

| Violation | Why Needed | Simpler Alternative Rejected Because |
| --- | --- | --- |
| A revision log beside the canonical tables (AGENTS.md key constraint 6: "thin outbox, not full event sourcing") | FR-001–FR-004 need each change's full state and parents to find concurrent versions; ADR-012 D-08 and ADR-013 §13 (which amends ADR-004) require it | The thin outbox is what loses edits today (spec *Current behavior*). The tables remain what screens read; the log is never replayed to build them |
| Two kinds of causal information (parents and basis) | Parents decide one item's versions; the basis decides between items (archive vs posting, duplicate import, "valid where made") | A vector clock alone works but loses the explicit "this resolution replaces exactly these versions" that FR-013/FR-016 check (research R2) |

## Architecture decisions

- [ADR-013](../../docs/adr/013-alpha-vault-key-custody-and-cloudkit-sync.md) §13 "Revisions, conflicts and
  projection", **amended in place** (D6 = B), status stays `Proposed`: rebased on kafkade-core's delivery (ldgr authors
  and bases instead of producer streams and sealing order), implicit roots for existing items, the identical-content
  rule, a non-deletion preferred as provisional, flags derived from the projection, the duplicate-import flag, and the
  change-set outcomes (applied, waiting, held). Accepting §13 as amended is the gate for Parts B–E.
- No new ADR.

## Data, security, and recovery design *(mandatory)*

- **Migrations and compatibility**: working-store step 2 ([data-model.md](data-model.md)): new tables, the baseline
  of existing items, `transactions.import_key`, the old outbox and conflict tables dropped, the account-name index
  made non-unique, the own author created. A step-1 store migrates at unlock in one all-or-nothing step; an older
  build refuses a step-2 store as too new. No back-fill: a baseline item's root is materialized just before its first
  change (research R6). Change format 1 is new ([contracts/change-format.md](contracts/change-format.md))
  and written only in tests until Phase 3. kafkade-core `v0.4.2` changes no byte. Release notes must name step 2 and
  change format 1.
- **Failure and interruption handling**:
  - local write: row, revision and `item_state` in the caller's existing transaction, as the outbox event is today;
  - ingest: one `BEGIN IMMEDIATE` transaction for checks, revisions, applied numbers, projection and flags (research
    R10); interruption points before and after each phase; a retry is harmless (FR-006);
  - resolution: one transaction, refused if the conflict identity changed (FR-016);
  - creation: [contracts/vault-create.md](contracts/vault-create.md); nothing, or a library with its first rows.
- **Security boundaries**: no key, secret or cipher changes. Revisions and held sets live only inside SQLCipher.
  Errors crossing the FFI carry codes (`Conflicted`, reason codes), never content. Before Phase 3 nothing leaves the
  device; with Phase 3, change sets travel only inside kafkade-core's sealed batches.
- **Unchanged guarantees**: every figure of a vault with no conflicts (SC-007); the stale-editor `version` check; the
  R-04, R-05 and R-11 rules on local writes; `panic = "unwind"` and the panic guard on every export; the key header
  written last; reset and its exact-name removal.

## Verification *(mandatory)*

| Criterion | Command or procedure | Result | Evidence |
| --- | --- | --- | --- |
| FR-001 | `cargo test -p ldgr-core storage::revisions` (one revision per write, per kind; parents; basis) | Pending | |
| FR-002 | Same suite: a deletion writes a deletion revision | Pending | |
| FR-003 | `cargo test -p ldgr-core --test sync_devices us2_` (concurrency from parents only; no clocks) | Pending | |
| FR-004 | `storage::revisions` current-version tests | Pending | |
| FR-005 | `sync_devices` `us1_identical_edits`, `us1_identical_then_edit`, `us3_identical_resolutions`; must stay conflicts: `x_to_y_vs_y_to_x`, `x_to_y_vs_z_to_x`, `revert_vs_edit` | Pending | |
| FR-006 | `sync_devices` `us1_duplicate_delivery`; `storage::revisions` `reused_id_is_held` | Pending | |
| FR-007 | `sync_devices`: every fixture in every dependency-respecting order (proptest) | Pending | |
| FR-008 | `storage::revisions` `revisions_are_never_removed` (edits, deletes, resolutions) | Pending | |
| FR-009 | `sync_devices` `us2_same_identity_both_devices`, `us2_third_version_changes_identity` | Pending | |
| FR-010 | `sync_devices` `us2_provisional_is_deterministic`, `us4_delete_vs_edit_provisional_is_edit` | Pending | |
| FR-011 | `cargo test -p ldgr-core storage::reports storage::register storage::dashboard storage::account_tree` (`unresolved_*`) | Pending | |
| FR-012 | `cargo test -p ldgr-ffi list_conflicts_shows_every_version`; `swift test` wrapper test | Pending | |
| FR-013 | `sync_devices` `us3_keep_each_version`, `us3_write_new_version` | Pending | |
| FR-014 | `sync_devices` `us3_written_resolution_is_checked` (unbalanced, archived, name taken) | Pending | |
| FR-015 | `sync_devices` `us3_opposing_resolutions`, `us3_identical_resolutions` | Pending | |
| FR-016 | `storage::revisions` `stale_resolution_is_refused` | Pending | |
| FR-017 | `sync_devices` `us4_*` (one per scenario 1–8), both orders; `archived_posting_survives_description_edit`, `archived_rename_keeps_period`, `unarchive_clears`, `rearchive_starts_new_period`; `same_day_price_choice_is_stable` | Pending | |
| FR-018 | `sync_devices` `flags_clear_*` (rename either account, keep price, move posting, restore account), each checking the account that didn't change too | Pending | |
| FR-019 | `sync_devices` `us5_*` (unbalanced, bad amount, unknown reference, new posting to an archived account); `us5_concurrent_is_not_held`, `create_then_post_in_one_set`, `unchanged_posting_to_archived_not_held`, `resolution_current_for_writer_applies`; app UI test with `LDGR_FIXTURE=held` finds `sync.held` in Settings | Pending | |
| FR-020 | `sync_devices` `interruption_*` with kafkade-testkit points | Pending | |
| FR-021 | `storage::accounts` `name_in_collision_is_refused`; existing R-04/R-05/R-11 tests unchanged | Pending | |
| FR-022 | `storage::schema` `step_2_migrates_step_1_store`, `baseline_skips_placeholders`; `storage::revisions` `first_edit_materializes_root` | Pending | |
| FR-023 | `grep -n 'v0.4.2' Cargo.toml`; `grep -n 'exactVersion: 0.4.2' apps/ios/project.yml`; `cargo deny --manifest-path crates/ldgr-ffi/Cargo.toml --locked check licenses` | Pending | |
| FR-024 | `cargo test -p ldgr-ffi new_library_always_has_first_rows` | Pending | |
| FR-025 | `cargo test -p ldgr-ffi first_rows_failure_leaves_nothing` | Pending | |
| FR-026 | `cargo test -p ldgr-ffi vault::` interruption table ([contracts/vault-create.md](contracts/vault-create.md)) | Pending | |
| FR-027 | Review: AGENTS.md, `docs/security/shared-vault.md`, `vault.rs` module docs, pilot report section `kafkade-core v0.4.2` | Pending | |
| FR-028 | `storage::revisions` `edit_of_conflicted_item_is_refused` (each writer); `cargo test -p ldgr-ffi conflicted_error` | Pending | |
| FR-029 | `sync_devices` `us4_duplicate_import_flagged`, `same_code_not_concurrent_not_flagged`, `heuristic_match_not_flagged` | Pending | |
| FR-030 | App UI test with `LDGR_FIXTURE=conflicts`: the export warning names the open conflicts; export still completes | Pending | |
| SC-001 | `cargo test -p ldgr-core --test sync_devices` (all orders up to 100, else 100 random) | Pending | |
| SC-002 | `sync_devices` invariant check after every fixture: each change is in the ledger, in an open conflict, or replaced by one that saw it | Pending | |
| SC-003 | `sync_devices` `us1_*`: zero conflicts and flags | Pending | |
| SC-004 | `sync_devices` invariant check: balanced per commodity, no unknown account, after every fixture | Pending | |
| SC-005 | `sync_devices` `interruption_*` | Pending | |
| SC-006 | Quickstart Part D performance commands; median edit timing against `main` | Pending | |
| SC-007 | Quickstart Part A upgrade check on the simulator and the Mac; `storage::schema` `step_2_keeps_every_figure` | Pending | |
| SC-008 | `cargo test -p ldgr-ffi vault::` creation interruption tests | Pending | |
| SC-009 | The gating checks in AGENTS.md and both app test suites (iOS simulator, Mac) | Pending | |

## Revisions

- **2027-01-02, before acceptance: independent review** (rubber-duck) of research R5–R12. Its findings changed the
  design before this plan was proposed: equivalence needs equal content **and** equal parents (content alone could
  drop both of two real edits, R5); roots are materialized from a migration baseline instead of staying implicit, so
  checks see the starting state (R6); postings keep ids and the archive flag follows each posting's origin and the
  account's archive period (R8); incoming revisions are checked in order against their writer's view (R9); every kind
  can be resolved by writing a new version (R11); reads mark postings to conflicted or colliding accounts, and
  same-day prices are chosen by id (R8, R12); a new import key replaces `code` for duplicate imports (R8).

## Approval

| Date | Gate | Decision |
| --- | --- | --- |
| 2027-01-02 | Plan | Accepted by the maintainer. Implementation not yet authorized |
| 2027-01-02 | ADR-013 §13 (amended) | Accepted by the maintainer: the gate for Parts B–E is met. The rest of ADR-013 stays `Proposed` |
| 2027-01-02 | Implementation | Authorized by the maintainer (`/speckit-implement`); delivered part by part (A–E), each staged for the maintainer's commit |
