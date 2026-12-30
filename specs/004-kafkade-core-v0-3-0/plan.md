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
| FR-001 | `grep -n 'kafkade-core' Cargo.toml apps/ios/project.yml` and `cargo tree -p ldgr-ffi -e normal,dev` show only `0.3.0`; CI builds both Apple jobs | Pending | |
| FR-002 | Code review: no `migrate`/`schema::initialize` after `create`; `interrupted_creation_after_every_step` and `vault_lifecycle_create_lock_unlock` pass | Pending | |
| FR-003 | `interrupted_creation_after_every_step`, `lock_before_the_header_cancels_creation_cleanly`, `c3_c4_an_interrupted_creation` | Pending | |
| FR-004 | `a_foreign_store_appearing_before_creation_survives` (`NotCreated`), `interrupted_creation_after_every_step` at `CreateSchema` and `CreateHeaderTemp` (published library removed by the next creation) | Pending | |
| FR-005 | `creation_leftovers_are_removed_by_exact_name`; reset test with a look-alike file | Pending | |
| FR-006 | `a_foreign_store_appearing_between_the_two_steps_survives`, `a_store_without_a_header_is_not_overwritten` | Pending | |
| FR-007 | `cargo test -p ldgr-ffi` (every refusal and lifecycle test from spec 003); `VaultUITests` on iPhone Simulator and macOS | Pending | |
| FR-008 | Code review against the [error mapping](data-model.md#error-mapping); `c2_no_secret_in_error_text`; `git diff --exit-code main -- crates/ldgr-ffi/src/ldgr.udl bindings/swift/Sources` | Pending | |
| FR-009 | `refusal_l27_wal_with_a_stray_journal`, `refusal_l28_an_open_library_keeps_its_locks`, plus FR-004–FR-006's tests for L23–L26 as they apply | Pending | |
| FR-010 | `cargo test -p ldgr-ffi vault::shared_checks` | Pending | |
| FR-011 | `cargo test -p ldgr-cli -p ldgr-server -p ldgr-wasm --all-features`; `cargo test -p ldgr-ffi --features server-sync` | Pending | |
| FR-012 | `npx markdownlint-cli2`; review of the four documents, `CHANGELOG.md` and the pilot report | Pending | |
| SC-001 | `interrupted_creation_after_every_step` and `c3_c4_an_interrupted_creation` (every point and tick) | Pending | |
| SC-002 | `cargo test -p ldgr-ffi --release key_header_unlock_baseline -- --ignored --nocapture` on `main` and on this branch, same Mac: `VAULT create` median within 10% | Pending | |
| SC-003 | `creation_leftovers_are_removed_by_exact_name` | Pending | |
| SC-004 | `refusal_l28_an_open_library_keeps_its_locks` (child process finds the library busy) | Pending | |
| SC-005 | The pull request's CI: aggregate `CI` green, including both Apple jobs and the shared checks | Pending | |

## Revisions

## Approval

| Date | Gate | Decision |
| --- | --- | --- |
| 2026-12-29 | Plan | Approved by the maintainer. Implementation isn't authorized by this |
