# Implementation Plan: Adopt kafkade-core v0.3.0

**Branch**: `004-kafkade-core-v0-3-0` | **Date**: 2026-12-29 | **Spec**: [spec.md](spec.md)

**Input**: Feature specification from `/specs/004-kafkade-core-v0-3-0/spec.md`

## Summary

Move every kafkade-core package (`kafkade-crypt`, `kafkade-store`, `kafkade-testkit`, `KafkadeKit`) from `v0.2.2` to
`v0.3.0`. Creating a vault passes ldgr's migration set to `kafkade_store::create`, so the database appears only once
migrated, and undoes a failed attempt from what `CreateError` says it left. Before creating, ldgr asks
`kafkade_store::inspect` whether any of the library's files is there; every name ldgr checks or removes comes from
kafkade-store's `LibraryPaths` and `Leftover`, or is one of ldgr's own exact names, never a prefix. ldgr keeps its
creation lock, its marker and the key header written last. The FFI, the persisted formats and the screens don't
change. New tests show rows L27 and L28 through ldgr's own calls. The maintainer decided the spec's D1 (C) and D2
(A) on 2026-12-29, as recommended.

## Technical Context

**Language/Version**: Rust 1.100.1 (pinned; MSRV 1.95; kafkade-core's MSRV is 1.91), edition 2024; Swift 6 for the
package pin only

**Primary Dependencies**: kafkade-core `v0.3.0` (`kafkade-crypt`, `kafkade-store` with `sqlcipher`,
`kafkade-testkit` as a dev-dependency, `KafkadeKit`); `rusqlite` with SQLCipher (CommonCrypto on Apple)

**Storage**: SQLCipher working store in the vault folder; formats unchanged ([data model](data-model.md))

**Testing**: `cargo test` (`ldgr-ffi` unit tests in `src/vault/tests.rs` and the shared checks in
`src/vault/shared_checks.rs`), XCTest UI tests on iPhone Simulator and macOS

**Target Platform**: iOS 26 / macOS 26 app; Linux and Windows for the Rust CI jobs

**Project Type**: Rust library behind UniFFI, with a multiplatform SwiftUI app

**Performance Goals**: Creation within 10% of `v0.2.2` on the same Mac (SC-002); Argon2id dominates and is unchanged

**Constraints**: No FFI change; no persisted format change; no new file outside the vault folder; panic guard on every
export

**Scale/Scope**: `crates/ldgr-ffi/src/vault.rs` (creation, cleanup, classify, reset), its tests, the test-only
second-device stand-in in `crates/ldgr-ffi/src/lib.rs`, two manifests, four documents

## Constitution Check

*GATE: Must pass before Phase 0 research. Re-check after Phase 1 design.*

| Principle / `AGENTS.md` section | How this plan complies | Result |
| --- | --- | --- |
| I. `AGENTS.md` governs | Follows the sections below; `AGENTS.md`'s kafkade-core version is updated with the code (R11) | Pass |
| II. Product truth and scope | Traces to R-01, R-03, N-02, N-05, N-11; backups, sync and key custody stay out (spec Out of scope) | Pass |
| III. Approval gates | Spec accepted and D1 (C), D2 (A) decided 2026-12-29; plan approved 2026-12-29; implementation needs separate authorization | Pass |
| IV. Evidence over claims | Verification names a check per FR and SC; nothing here needs hardware beyond the Mac | Pass |
| V. Git and tracker boundaries | Branch from `/speckit-specify`; work staged, commits proposed; the pilot report goes to kafkade-core only when the maintainer asks | Pass |
| VI. Specs are not releases | `Unreleased` changelog entry only; no persisted format changes to call out | Pass |
| Key Design Constraint 1 (no I/O in core) | `ldgr-core` only gains `MIGRATIONS.last_step()` use through `ldgr-ffi`; all file work stays in `ldgr-ffi` | Pass |
| Constraints 2, 3, 4 | Keys stay in Rust; `inspect` uses the key ldgr already holds while creating; no new logs or files outside the vault folder | Pass |
| Constraint 6 (SQLCipher canonical) | Unchanged role; creation now atomic at the store's level | Pass |
| Key Hierarchy (Crypto) | Unchanged; kafkade-core's code is used, ldgr's own file checks are replaced by kafkade-store's names (the user's rule "always adopt what's implemented in kafkade-core") | Pass |
| Conventions (errors, panic guard, `LdgrClient`) | `thiserror`; no new export; new errors map to existing `LdgrError` variants ([data model](data-model.md#error-mapping)) | Pass |
| Apple build invariants (store safety, creation) | Creation stays two steps with the header last and lock-protected; open never creates; reset explicit and exclusive; cleanup by exact name only | Pass |
| Spec-Driven Workflow | Vault container and key work: Spec Kit feature; ADR-016 governs; waits on nothing (kafkade-core Phase 1 code is released) | Pass |
| CI / Infrastructure Dependency | No workflow change; the aggregate `CI` is unchanged; CI fetches the public `v0.3.0` tag | Pass |
| Licensing | kafkade-core stays `AGPL-3.0-only`, already allowed by `deny.toml`; `cargo deny` re-run with the new lockfile | Pass |

Post-design re-check (after Phase 1): all Pass. No violations, so Complexity Tracking is empty.

## Project Structure

### Documentation (this feature)

```text
specs/004-kafkade-core-v0-3-0/
├── spec.md
├── plan.md              # This file
├── research.md          # Phase 0: R1–R12
├── data-model.md        # Files, removal rules, creation states, error mapping
├── quickstart.md        # Validation commands
├── contracts/
│   └── store-use.md     # ldgr's use of kafkade-store; FFI unchanged
├── checklists/
│   └── requirements.md
└── tasks.md             # /speckit-tasks (not created here)
```

### Source Code (repository root)

```text
Cargo.toml, Cargo.lock                     # kafkade-* to v0.3.0 (R1)
apps/ios/project.yml                       # KafkadeKit exactVersion 0.3.0 (R1)
crates/ldgr-ffi/src/vault.rs               # create with the set, CreateError, inspect, exact names, reset (R2–R7)
crates/ldgr-ffi/src/vault/tests.rs         # L27, L28, exact-name cleanup, foreign store cases (R8–R10)
crates/ldgr-ffi/src/vault/shared_checks.rs # C1–C4 unchanged points; re-run on v0.3.0 (R10)
crates/ldgr-ffi/src/lib.rs                 # test-only second-device stand-in (server-sync) (R2)
AGENTS.md, apps/ios/README.md, docs/security/shared-vault.md, CHANGELOG.md (R11)
specs/003-shared-vault-pilot/pilot-report.md                               (R11, R12)
```

**Structure Decision**: Changes stay in `ldgr-ffi`'s vault module and its tests; `ldgr-core`'s schema module is
unchanged (its `MIGRATIONS` static is passed to `create`). No Swift source changes.

## Complexity Tracking

None.

## Architecture decisions

- None. D1 and D2 are recorded in the spec; neither adds a lasting trade-off beyond ADR-016 (use kafkade-core's
  code) and ADR-013 (key custody, untouched).

## Data, security, and recovery design *(mandatory)*

- **Migrations and compatibility**: No format or schema change. Libraries created by spec 003's builds open
  unchanged: `v0.3.0` changes how a library is made, not what it is. Rolling back to `v0.2.2` reads the same files.
- **Failure and interruption handling**: Each boundary and what it leaves is in the
  [data model](data-model.md#creation-states). The store's `create` is atomic; ldgr's protocol around it (marker,
  header last) decides whether a ledger exists. A failed attempt undoes only what `CreateError` says it published
  (R3). Every stop leaves a folder the next launch can read without a reset, except a library with neither header nor
  marker, which was never ldgr's.
- **Security boundaries**: The database key for `inspect` is the new vault's, already in memory for `create`; it
  isn't stored or logged. `inspect` refuses unsafe database code before touching a file. The L28 fix keeps another
  process from writing while ldgr holds the library in a transaction. Cleanup removes only exact names, so it can't
  delete a file ldgr didn't account for.
- **Unchanged guarantees**: Unlock, recovery, password and code changes, the remembered revision, key-check and
  journal repair (only with consent), reset's exclusivity, the panic guard, `LdgrClient`'s single ownership, and
  every refusal test from spec 003.

## Verification *(mandatory)*

| Criterion | Command or procedure | Result | Evidence |
| --- | --- | --- | --- |
| FR-001 | `grep -n 'kafkade-core' Cargo.toml apps/ios/project.yml` and `cargo tree -p ldgr-ffi -e normal,dev` show only `0.3.0`; CI builds both Apple jobs | Pass | `Cargo.lock`: kafkade-crypt, -store, -testkit `v0.3.0#b8be6546`; `project.yml` KafkadeKit `exactVersion: 0.3.0`; both Apple builds ran locally |
| FR-002 | Code review: no `migrate`/`schema::initialize` after `create`; `interrupted_creation_after_every_step` and `vault_lifecycle_create_lock_unlock` pass | Pass | `publish_new_vault` calls `create(…, &schema::MIGRATIONS, last_step())` with no `initialize` after it; `interrupted_creation_after_every_step`, `vault_lifecycle_create_lock_unlock` pass |
| FR-003 | `interrupted_creation_after_every_step`, `lock_before_the_header_cancels_creation_cleanly`, `c3_c4_an_interrupted_creation` | Pass | Those tests plus `lock_before_the_header_cancels_creation_cleanly` and `c3_c4_an_interrupted_creation` pass |
| FR-004 | `a_foreign_store_appearing_before_creation_survives` (`NotCreated`), `interrupted_creation_after_every_step` at `CreateSchema` and `CreateHeaderTemp` (published library removed by the next creation) | Pass | `create_error` + `created.set(e.published())`; `a_foreign_store_appearing_before_creation_survives` (`NotCreated(AlreadyExists)`) and the `CreateSchema`/`CreateHeaderTemp` interruption cases pass |
| FR-005 | `creation_leftovers_are_removed_by_exact_name`; reset test with a look-alike file | Pass | `creation_leftovers_are_removed_by_exact_name`, `reset_removes_library_and_v1_files` (look-alikes kept) pass |
| FR-006 | `a_foreign_store_appearing_between_the_two_steps_survives`, `a_store_without_a_header_is_not_overwritten` | Pass | `a_foreign_store_appearing_between_the_two_steps_survives`, `a_store_without_a_header_is_not_overwritten` pass |
| FR-007 | `cargo test -p ldgr-ffi` (every refusal and lifecycle test from spec 003); `VaultUITests` on iPhone Simulator and macOS | Pass | `cargo test -p ldgr-ffi -p uniffi-bindgen`: 141 passed; `VaultUITests` 5/5 on iPhone Simulator and macOS; ldgrTests 47 (iOS) / 46 (macOS) |
| FR-008 | Code review against the [error mapping](data-model.md#error-mapping); `c2_no_secret_in_error_text`; `git diff --exit-code main -- crates/ldgr-ffi/src/ldgr.udl bindings/swift/Sources` | Pass | Mapping as data-model; `c2_no_secret_in_error_text` passes; `git diff --exit-code main -- crates/ldgr-ffi/src/ldgr.udl bindings/swift/Sources` empty |
| FR-009 | `refusal_l27_wal_with_a_stray_journal`, `refusal_l28_an_open_library_keeps_its_locks`, plus FR-004–FR-006's tests for L23–L26 as they apply | Pass | `refusal_l27_wal_with_a_stray_journal`, `refusal_l28_an_open_library_keeps_its_locks` pass; L23–L26 through FR-004–FR-006 tests; L25 left to kafkade-store (research R10) |
| FR-010 | `cargo test -p ldgr-ffi vault::shared_checks` | Pass | `cargo test -p ldgr-ffi vault::shared_checks`: C1–C4 pass with unchanged expected points |
| FR-011 | `cargo test -p ldgr-cli -p ldgr-server -p ldgr-wasm --all-features`; `cargo test -p ldgr-ffi --features server-sync` | Pass (with a pre-existing failure) | Dormant crates: 145 passed. `cargo test -p ldgr-ffi --features server-sync`: 5 sync tests fail at the stand-in's device-unlock refusal, identically on `main` (Revision 4); the stand-in moved to the new `create` |
| FR-012 | `npx markdownlint-cli2`; review of the four documents, `CHANGELOG.md` and the pilot report | Pass | `AGENTS.md`, `apps/ios/README.md`, `docs/security/shared-vault.md`, `CHANGELOG.md`, pilot report updated; `npx markdownlint-cli2`: 0 issues |
| SC-001 | `interrupted_creation_after_every_step` and `c3_c4_an_interrupted_creation` (every point and tick) | Pass | `interrupted_creation_after_every_step` and `c3_c4_an_interrupted_creation` (every point and tick) pass |
| SC-002 | `cargo test -p ldgr-ffi --release vault_creation_write_baseline -- --ignored --nocapture` on `main` and on this branch, same Mac: `VAULT write` median within 10% (Revision 1) | Pass | `VAULT write` median 29.7 / 30.2 ms (v0.3.0) vs 29.1 / 30.2 ms (v0.2.2), maintainer's Mac, release |
| SC-003 | `creation_leftovers_are_removed_by_exact_name` | Pass | `creation_leftovers_are_removed_by_exact_name` passes |
| SC-004 | `refusal_l28_an_open_library_keeps_its_locks` (child process finds the library busy) | Pass | `refusal_l28_an_open_library_keeps_its_locks`: the child finds the library busy after ldgr's second open |
| SC-005 | The pull request's CI: aggregate `CI` green, including both Apple jobs and the shared checks | Pending | Local equivalents pass (gating Rust checks, both Apple platforms); CI on the pull request will confirm |

## Revisions

### 2026-12-29 — implementation (for the maintainer's review)

1. **SC-002's measurement.** `key_header_unlock_baseline` times only kafkade-crypt's `create_vault` (password
   hashing), which `v0.3.0` doesn't change, so it can't show creation time. Implementation adds
   `vault_creation_write_baseline` (`#[ignore]`, in `crates/ldgr-ffi/src/vault/tests.rs`), which times
   `confirm_vault_creation`: the library, its name, the header and the unlock after it. The verification row uses it.
2. **T010** updated the existing `reset_removes_library_and_v1_files` instead of adding a separate reset test: it
   used `library.khdr.tmp-1` and `library.db.creating-1`, which only the old prefix rule removed. It now uses the
   generated names and checks look-alikes stay.
3. **Order.** Removing `DATABASE_FILES` and `LIBRARY_PREFIX` (T003) needed the exact-name cleanup and reset
   (T012, T013) in the same step to build, so those were written before their tests (T008, T010).
4. **Dormant `server-sync` tests.** Five tests that use the second-device stand-in fail with "unlock with your
   master password once to use device unlock again", on `main` (`v0.2.2`) as on this branch: spec 003's rule for a
   vault-key unlock with nothing remembered. The stand-in moved to the new `create` (T006); the dormant sync path is
   paused (ADR-016), so the failures are left as they are and reported here.

## Approval

| Date | Gate | Decision |
| --- | --- | --- |
| 2026-12-29 | Plan | Approved by the maintainer. Implementation isn't authorized by this |
| 2026-12-29 | Implementation | Authorized by the maintainer (`/speckit-implement`) |
