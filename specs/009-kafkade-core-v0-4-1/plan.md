# Implementation Plan: Adopt kafkade-core v0.4.1

**Branch**: `009-kafkade-core-v0-4-1` | **Date**: 2027-01-01 | **Spec**: [spec.md](spec.md)

**Input**: Feature specification from `specs/009-kafkade-core-v0-4-1/spec.md` (accepted 2027-01-01; D1 = B,
D2 = B, D3 = A)

## Summary

ldgr moves its Rust and Swift kafkade-core pins from `v0.4.0` to `v0.4.1`. It hands every removal of a library to
kafkade-store's new `remove`:

- **Reset**: removes ldgr's own files by exact name, then calls `remove(lease, RemoveIfEmpty)`, so nothing of the
  vault, nor its empty folder, is left.
- **Creation cleanup**: clearing an interrupted attempt and undoing a failed one pass the creation lease to
  `remove(lease, Keep)`.

ldgr's own deletion of the store's names goes, and AGENTS.md and the vault docs stop saying the lease's file is never
removed. No byte, schema, FFI or Swift API changes. See [research.md](research.md).

## Technical Context

**Language/Version**: Rust 1.100.1 (edition 2024, MSRV 1.95); Swift 6 / SwiftUI, Xcode 26

**Primary Dependencies**: kafkade-core `v0.4.1` (`kafkade-crypt`, `kafkade-store`, test-only `kafkade-testkit`,
Swift `KafkadeKit`). No new dependency.

**Storage**: SQLCipher library in the vault folder; format unchanged (version 0)

**Testing**: `cargo test` (ldgr-ffi vault tests with kafkade-testkit interruption points and child processes), `swift
test`, XCTest app suites on the iOS Simulator and macOS

**Target Platform**: iOS 26 and macOS 26

**Project Type**: mobile and desktop app over a shared Rust core

**Performance Goals**: none new. A reset removes a handful of files.

**Constraints**: R-03 (reset is the only way to delete a vault, refused while open); N-03 (no paths in messages);
no removal of anything not ldgr's or the store's

**Scale/Scope**: 3 pins, about 80 lines in `crates/ldgr-ffi/src/vault.rs`, 4–6 Rust tests, 3 docs

## Constitution Check

*GATE: Must pass before Phase 0 research. Re-check after Phase 1 design.*

| Principle (`.specify/memory/constitution.md`, AGENTS.md) | How this plan meets it | Status |
| --- | --- | --- |
| I. AGENTS.md governs | A Spec Kit feature, because it changes how the vault container is deleted (Spec-Driven Workflow) | Pass |
| II. Product truth and scope | Serves R-03, R-01, N-03, N-05; backup and sync stay paused | Pass |
| III. Approval gates | Spec accepted and plan approved 2027-01-01; implementation needs its own authorization | Pass |
| IV. Evidence over claims | The Verification table names a command per FR and SC. The real-iPhone Face ID check waits for #358 | Pass |
| V. Git and tracker boundaries | Agents stage and propose commits only; the pilot report isn't filed upstream unless asked | Pass |
| VI. Specs are not releases | One `Changed` entry under `Unreleased` | Pass |
| Key hierarchy: "use kafkade-core's and remove ldgr's own" | The store's names are removed only by `kafkade_store::remove` | Pass |
| Apple build invariants: store safety (R-03) | Reset is still explicit, locked and under the exclusive lease; unlocking still never creates or empties | Pass |
| Vault creation invariant | The marker and the header-last order are unchanged; AGENTS.md's file list is updated (the lease's file is removed with the library) | Pass |
| CI / Infrastructure | No workflow change; the aggregate `CI` job is untouched | Pass |

Re-checked after Phase 1 design: no change.

## Project Structure

### Documentation (this feature)

```text
specs/009-kafkade-core-v0-4-1/
├── spec.md
├── plan.md              # this file
├── research.md          # R1–R7
├── data-model.md        # names in the folder, who removes them, states a stop leaves
├── quickstart.md
├── contracts/
│   └── reset-and-cleanup.md
├── checklists/
│   └── requirements.md
└── tasks.md             # /speckit-tasks
```

### Source Code (repository root)

```text
Cargo.toml                                   # kafkade-core pins to v0.4.1
Cargo.lock                                   # cargo update -p kafkade-crypt -p kafkade-store -p kafkade-testkit
crates/ldgr-ffi/src/vault.rs                 # reset, creation cleanup via kafkade_store::remove; drop own removal helpers
crates/ldgr-ffi/src/vault/tests.rs           # reset and creation tests
apps/ios/project.yml                         # KafkadeKit exactVersion 0.4.1
apps/ios/ldgr.xcodeproj/project.xcworkspace/xcshareddata/swiftpm/Package.resolved
AGENTS.md                                    # Apple build invariants: the lease's file goes with the library
docs/security/shared-vault.md                # reset and cleanup
specs/003-shared-vault-pilot/pilot-report.md # kafkade-core v0.4.1 section (SC-005)
CHANGELOG.md                                 # Unreleased › Changed
```

**Structure Decision**: all behaviour stays in `ldgr-ffi`'s `vault.rs`, where the vault's files are managed today.

## Complexity Tracking

None.

## Architecture decisions

- None. ADR-016 already adopts kafkade-core's format and code. This follows it.

## Data, security, and recovery design *(mandatory)*

- **Migrations and compatibility**: No format, schema or key change. A vault from the `v0.4.0` build opens unchanged
  (SC-001). `Package.resolved` and `Cargo.lock` move to the tag.
- **Failure and interruption handling**: The states a stop leaves are in [data-model.md](data-model.md). Each reads as
  `OrphanStore` (reset offered again) or `Empty`, and none opens. A creation cleanup stopped part way is finished by the
  next creation, because the marker stays until the store's removal is done (research R5).
- **Security boundaries**: The removal needs no key and opens nothing. Errors carry no path or name. The Keychain
  items are still removed by the app after a reset (`AppState.didReset`).
- **Unchanged guarantees**:
  - unlocking never creates or empties a library;
  - a library with a header is removed only by an explicit reset;
  - reset is refused while the vault is open anywhere;
  - the creation order: marker, library, schema, header last.

## Verification *(mandatory)*

| Criterion | Command or procedure | Result | Evidence |
| --- | --- | --- | --- |
| FR-001 | `grep v0.4.1 Cargo.toml apps/ios/project.yml`; `cargo tree -i kafkade-store`; `Package.resolved` at 0.4.1 | Pass | `Cargo.toml` tags `v0.4.1`, `Cargo.lock` and `Package.resolved` at `352eab8`; `project.yml` `exactVersion: 0.4.1` |
| FR-002 | Upgrade check (quickstart §5) on the iOS Simulator and the Mac; full app suites | Pass (simulator and Mac; Face ID waits for #358) | A vault made by `main` (v0.4.0) opened on this branch at FFI level: 2 transactions, net worth 1408.15 USD, recovery-code unlock (Revisions 2); full app suites below |
| FR-003 | `cargo test -p ldgr-ffi reset_removes_library_and_v1_files` (own files first, exact names); review of `Vault::reset` order | Pass | `reset_removes_library_and_v1_files` passed; `Vault::reset` removes `V1_FILES`, `.create.pending`, `library.khdr`, ldgr's leftovers, then `kafkade_store::remove` |
| FR-004 | `reset_is_explicit_and_refused_while_the_vault_is_open` (folder gone); `reset_removes_library_and_v1_files` (other names kept) | Pass | Both tests passed: folder gone; unrelated names kept; `library.db.lease` gone |
| FR-005 | New: reset stopped at `reset own files removed`; reset whose removal stops at the key check; both finished by a second reset | Pass | `c3_c4_an_interrupted_reset` (shared checks; Revisions 2) and `reset_whose_removal_stops_reports_without_a_path` passed |
| FR-006 | `reset_is_explicit_and_refused_while_the_vault_is_open`; the another-process reset test (spec 007) | Pass | `reset_is_explicit_and_refused_while_the_vault_is_open` and `another_process_holding_the_vault_keeps_it` passed |
| FR-007 | The stopped-removal test asserts the message has no path or file name | Pass | `reset_whose_removal_stops_reports_without_a_path`: `IoError` without path, `library` or `kchk` |
| FR-008 | `creation_leftovers_are_removed_by_exact_name` (incl. the lease's file); the `fail_after` creation tests; `a_foreign_store_appearing_between_the_two_steps_survives` | Pass | `creation_leftovers_are_removed_by_exact_name` (old lease file; new lease present), `a_failed_creation_removes_what_it_published` (Revisions 2), `a_foreign_store_appearing_between_the_two_steps_survives` passed |
| FR-009 | `grep -n 'remove_file\|remove_dir' crates/ldgr-ffi/src/vault.rs`: only ldgr's names | Pass | The `remove_file` calls left in `vault.rs` name `.create.pending`, `library.khdr.tmp-…`, `library.khdr.pending` and, through `remove_if_there`, ldgr's own names; `remove_database_files`, `library_files`, `named_leftovers`, `remove_creation_leftovers` deleted |
| FR-010 | Review: AGENTS.md, `docs/security/shared-vault.md`, pilot report v0.4.1 section | Pass | AGENTS.md (Vault creation, Store safety), `docs/security/shared-vault.md` (lease row, cleanup paragraph), pilot report `## kafkade-core v0.4.1`; `npx markdownlint-cli2` 0 issues |
| FR-011 | Gating checks; `cargo deny … check licenses`; full iOS and macOS app suites | Pass | core 794, ffi 152, bindgen passed; both clippy and fmt clean; `cargo deny` licences ok; `check-apple-artifacts.sh project` ok; `swift test` 39 passed; iOS Simulator (iPhone 17 Pro Max, iOS 26.5): 56 hosted and 60 UI tests, 11 opt-in skipped, 0 failures; macOS: 54 hosted (1 skipped) and 57 UI tests (11 opt-in skipped), 0 failures |
| SC-001 | As FR-002; Face ID on a real iPhone waits for #358 | Pass (Face ID waits for #358) | As FR-002 |
| SC-002 | As FR-004 | Pass | As FR-004 |
| SC-003 | As FR-005 | Pass | As FR-005 |
| SC-004 | As FR-009 | Pass | As FR-009 |
| SC-005 | As FR-011 | Pass | As FR-011; pilot report records it |

## Revisions

1. **Analysis remediations** (2027-01-01, `/speckit-analyze`; the maintainer asked to apply all):
   - F1: the tests check the lease's file explicitly, because `names()` leaves it out (T006, T007, T008, T011);
   - U1: T007 names the interruption harness;
   - U2: T009 runs the shared interruption checks;
   - C1: T005 records why the Keychain is unchanged;
   - C2: research R2 states `LeaseFile::Kept` is untestable on Apple;
   - T1: "cleanup" throughout.
2. **Implementation** (2027-01-01):
   - T005's upgrade check ran at FFI level: a vault made by `main`'s code (`git archive` to a temporary folder, a
     throwaway example, since deleted) opened with this branch's `LdgrVault`, by password and recovery code, with its
     data. The app screens themselves are covered by the full suites; Face ID waits for #358.
   - T007's interrupted reset is `c3_c4_an_interrupted_reset` in `vault/shared_checks.rs`, beside the other
     `Interruption` checks, rather than in `tests.rs`. Over what the stopped reset leaves, a new vault is refused either
     by `begin_vault_creation` (which refuses `OrphanStore`) or by `confirm_vault_creation`; the check accepts both.
   - T012: `fail_after` marks the run crashed, so it can't drive a failure that cleans up. The new
     `a_failed_creation_removes_what_it_published` does: a lock requested at `before_store_create` makes the header
     step return `Cancelled` after the library is published; the folder is empty afterwards and the next creation
     succeeds. The crash tests still leave everything.
   - `publish_new_vault` exceeded clippy's line limit, so the interrupted-attempt cleanup is `creation_lease` and the
     failure cleanup `undo_creation`; the order is the contract's.

## Approval

| Date | Gate | Decision |
| --- | --- | --- |
| 2027-01-01 | Plan | Approved by the maintainer. |
| 2027-01-01 | Implementation | Authorized by the maintainer (`/speckit-implement`). |
