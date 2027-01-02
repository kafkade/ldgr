# Feature Specification: Adopt kafkade-core v0.4.1

**Feature Branch**: `009-kafkade-core-v0-4-1`

**Created**: 2027-01-01

**Status**: Accepted

**Input**: User description: "adopt the new version of kafkade-core v0.4.1"

ldgr runs on kafkade-core `v0.4.0` since [spec 007](../007-kafkade-core-v0-4-0/spec.md). kafkade-core released
[`v0.4.1`](https://github.com/kafkade/kafkade-core/releases/tag/v0.4.1) on 2027-01-01 from its
[spec 013](https://github.com/kafkade/kafkade-core/blob/v0.4.1/specs/013-store-remove-library/spec.md). That spec
answers the "stop-and-check" item from the pilots' move to `v0.4.0`: each pilot wrote its own removal of a library.
ldgr's reset deletes the library's files by exact name, and leaves the lease's file behind. kafkade-core's SC-005 asks
each pilot to replace its own removal with the shared one when it adopts the release. kafkade-core's
[conventions](https://github.com/kafkade/kafkade-core/blob/v0.4.1/docs/conventions.md) ("From 0.4.1, to remove a
library…") are the checklist. The [vault format](https://github.com/kafkade/kafkade-core/blob/v0.4.1/docs/vault-format.md)
is the contract: this spec links to it and doesn't restate it.

What `v0.4.1` changes for ldgr:

- **New shared code**: removing a library under its lease held exclusively. It removes the database first, then its
  journal files, key check and leftovers, then the lease's file last. On request it also removes the folder, if empty.
  A removal stopped part way leaves nothing that opens, and removing again finishes.
- **Changed**: taking a lease where the library's folder is being removed reports the folder missing on every system.
  macOS reported an invalid argument before. ldgr reports every lease error except busy the same way, so nothing
  it shows changes.
- **Fixed**: on Windows only, taking a lease while another process removes its file waits. ldgr doesn't ship on
  Windows.
- **Nothing breaks**, and **no byte changes**: the vault format stays version 0, and the key header, key check and
  database are unchanged. kafkade-core's Swift code (Keychain, privacy cover) is unchanged.

## User Scenarios & Testing *(mandatory)*

### User Story 1 - Nothing changes for the person using ldgr (Priority: P1)

The owner keeps using ldgr as before. A vault made with the `v0.4.0` build unlocks with the password, the recovery
code and Face ID / Touch ID, and the owner's data, settings and Face ID setting stay as they were.

**Why this priority**: an update of shared code must never cost the owner a vault. Everything else is internal.

**Independent Test**: make a vault with the current `main` build (before this feature), add the demo ledger, then
update to this build and unlock it every way.

**Acceptance Scenarios**:

1. **Given** a vault made with the `v0.4.0` build, **When** the owner updates and unlocks with the password, **Then**
   it opens with every transaction, account and setting as before.
2. **Given** the same vault, **When** the owner unlocks with the recovery code or Face ID / Touch ID, **Then** it
   opens as before.
3. **Given** the whole app test suite on iPhone and Mac, **When** it runs on this build, **Then** it passes unchanged,
   apart from tests of what the store now does for ldgr.

---

### User Story 2 - A reset leaves nothing of the vault behind (Priority: P1)

The owner resets the vault from the store-problem screen, after typing the confirmation. ldgr removes its own files
beside the library and asks kafkade-core to remove the library: the database, its journal files, key check and
leftovers, and the lease's file last. Afterwards nothing of the vault is left at its place, and ldgr offers to create
a new one. Today the lease's file stays behind.

**Why this priority**: reset is the one way to delete a vault (R-03). Whether the owner's data is really gone, and
whether an interrupted reset can be finished, is what it's for.

**Independent Test**: reset a vault and list its folder. Then reset again with the removal stopped at each step, and
check what's left after each stop.

**Acceptance Scenarios**:

1. **Given** an unlocked-then-locked vault, **When** the owner confirms a reset, **Then** none of the vault's files
   remain, including the lease's file, and the app shows vault setup.
2. **Given** a reset stopped part way (the app is ended, or a file can't be removed), **When** the owner opens ldgr
   again, **Then** nothing left opens as a vault, no new vault is created over what's left, and the store-problem
   screen offers the reset again. Resetting again leaves none of the vault's files.
3. **Given** the vault open in another window or process, **When** the owner asks for a reset, **Then** it's refused
   and nothing changes, as today.
4. **Given** files in the vault folder that are neither ldgr's nor the store's, **When** the owner resets, **Then**
   they're left as they are.
5. **Given** a vault from an earlier test build (vault v1), **When** the owner resets, **Then** its files are removed
   too, as today.

---

### User Story 3 - An unfinished or failed vault creation is cleared the shared way (Priority: P2)

If vault creation stops part way (the app is ended, or a step fails), what it left is removed by the same shared
removal before the next attempt, or when the failing attempt gives up. The next creation then starts from nothing.

**Why this priority**: it's the other place ldgr removes a library's files itself. kafkade-core names "discarding an
unfinished first launch" as a use of its removal (D1).

**Independent Test**: stop creation at each step (the existing crash and failure points), then create again and
check the new vault opens and nothing of the failed attempt is left.

**Acceptance Scenarios**:

1. **Given** a creation stopped after the library was published but before its header, **When** the owner creates a
   vault again, **Then** the earlier attempt's library files and leftovers are removed and the new vault opens.
2. **Given** a creation that fails after publishing the library, **When** it gives up, **Then** the library files it
   published are removed, and a later creation succeeds.
3. **Given** a library with no creation marker and no header, **When** the owner tries to create a vault, **Then** ldgr
   still refuses to remove or overwrite it, as today.

---

### User Story 4 - ldgr keeps no copy of what kafkade-core now does (Priority: P3)

ldgr's own code for deleting a library's files goes. ldgr keeps removing only its own files, by exact name: the key
header and its pending and temporary copies, the creation marker, and vault v1 files. Its documentation says the lease's
file is removed with the library.

**Why this priority**: kafkade-core asks every pilot to drop its own removal (its SC-005). It's the maintainer's rule
for kafkade-core adoption. It's internal, so it comes last.

**Independent Test**: search ldgr's shipped code for deletions of the library's files or the lease's file outside the
shared removal; there are none.

**Acceptance Scenarios**:

1. **Given** ldgr's shipped code, **Then** no code deletes the database, its journal files, key check, leftovers or
   the lease's file except through the shared removal.
2. **Given** AGENTS.md and ldgr's vault documentation, **Then** they say the lease's file is removed with the library,
   not that it's never removed.

### Edge Cases

- **A stop between ldgr's own files and the store's removal**: the key header is gone but the library is there. Today
  that reads as a library without a header. The store-problem screen offers the reset again, which finishes.
- **The vault folder is missing**: reset reports an empty place, as today, without taking a lease.
- **The lease's file is held by another process when it would be removed**: this can't happen on Apple systems, because
  the removal holds the lease until after the file is gone. If the store keeps it anyway, ldgr still reports the
  reset done; what's left opens nothing.
- **A file the store can't remove** (permissions): the reset stops there and reports that the vault couldn't be fully
  deleted, with no path in the message. Resetting again continues.
- **The folder after a reset** (D2): whether the vault's folder goes too, when nothing else is in it.

## Requirements *(mandatory)*

### Functional Requirements

- **FR-001**: ldgr MUST build against kafkade-core `v0.4.1` for every kafkade-core package it uses, Rust and Swift
  (D3), taken from the release tag as today.
- **FR-002**: A vault made by the `v0.4.0` build MUST open unchanged with every unlock method; no data, setting or
  Keychain item may change.
- **FR-003**: Reset MUST, under the library's lease held exclusively and after discarding any pending creation or code
  change, first remove ldgr's own files by exact name, then remove the library through kafkade-core's shared removal.
  Ldgr's own files are the vault v1 files, the creation marker, the key header and its pending and temporary copies.
- **FR-004**: After a completed reset, none of the vault's files MUST remain at its place, including the lease's file.
  Every name that is neither ldgr's nor the store's MUST remain.
- **FR-005**: A reset stopped at any point MUST leave nothing that opens as a vault, and MUST NOT let a new vault be
  created over what's left. Resetting again MUST finish it.
- **FR-006**: Reset MUST still be refused while the vault is unlocked, or held open by another window or process, with
  nothing changed (R-03).
- **FR-007**: When a removal stops, ldgr MUST report that the vault couldn't be fully deleted. The report MUST NOT
  contain a path, a name or anything read from a file (N-03).
- **FR-008**: Clearing what an unfinished or failed creation left MUST also use the shared removal, under the lease
  creation already holds exclusively (D1). It MUST never remove a library that has a key header, or one without the
  creation marker.
- **FR-009**: No shipped ldgr code MUST delete a library file, leftover or the lease's file other than through the
  shared removal.
- **FR-010**: AGENTS.md, ldgr's vault documentation and the pilot report MUST describe the new removal, and the pilot
  report MUST record kafkade-core's SC-005 for ldgr. Filing the report upstream stays "when asked".
- **FR-011**: The gating checks and the app test suites on iPhone and Mac MUST pass, with tests for FR-003 to FR-008.

### Key Entities

- **ldgr's own files**: the names ldgr keeps beside the library: `library.khdr`, `library.khdr.pending`,
  `library.khdr.tmp-…`, `.create.pending`, and vault v1's files.
- **The store's names**: the library's files, its leftovers and the lease's file, as the vault format defines them.

## Success Criteria *(mandatory)*

### Measurable Outcomes

- **SC-001**: A vault made by the `v0.4.0` build opens on this build with the password, the recovery code and Face ID /
  Touch ID, with the same data. This is checked on the iPhone Simulator and the Mac; a real iPhone waits for #358.
- **SC-002**: After a reset the vault's folder holds none of ldgr's or the store's names, in every test.
- **SC-003**: For a reset stopped at each of its steps, nothing opens as a vault, creation is refused, and one more
  reset leaves none of the vault's names.
- **SC-004**: ldgr's shipped code has no deletion of the store's names outside the shared removal.
- **SC-005**: Every gating check and both app test suites pass.

## Assumptions

- Apple systems only: the Windows fix doesn't apply to the shipped app.
- The removal's guarantees (order, stop, finish, no paths in errors) are kafkade-core's and tested there. ldgr tests
  how it calls the removal, not the removal itself.
- The macOS change in the lease's "folder missing" error needs no ldgr change: `lease_error` maps every error except
  busy to one retry message.
- Forgetting the vault key in the Keychain on reset stays ldgr's part, as today (`AppState.didReset`, after
  `resetVault`, in `StoreProblemView`).

## Traceability *(mandatory)*

- **Release requirements**: R-03 (store safety: reset is the only way to delete a vault), R-01 (creation), N-03 (no
  paths or data in messages), N-05 (shared core).
- **Issue**: none yet; this follows spec 007 on #455 (kafkade-core Phase 1, ldgr as the Protected pilot).
- **Related ADRs**: [ADR-016](../../docs/adr/016-adopt-shared-kafkade-vault-format.md) (adopts kafkade-core's shared
  vault format).

## Current behavior and evidence *(mandatory)*

| Surface | Current behavior | Source |
| --- | --- | --- |
| kafkade-core pins | Rust packages and the Swift package `KafkadeKit` pinned to `v0.4.0` | [Cargo.toml](../../Cargo.toml) `[workspace.dependencies]`, [project.yml](../../apps/ios/project.yml) `KafkadeKit` |
| Reset | Locked only. Takes the exclusive lease, then deletes by exact name: vault v1 files, the creation marker, `library.khdr`, the library's files and the leftovers. Leaves the lease's file | [vault.rs](../../crates/ldgr-ffi/src/vault.rs) `reset` |
| Interrupted creation | With `.create.pending`, deletes the library's files and leftovers by exact name, never `library.khdr` | `vault.rs` `remove_creation_leftovers`, `ensure_empty_for_creation` |
| Failed creation | Deletes the library files this attempt published, then the marker | `vault.rs` `publish_new_vault` (`abort`) |
| Reset in the app | Only on the store-problem screen, after typed confirmation; then the Keychain items are removed, and "Some files couldn't be deleted. Try again." shows when the place isn't empty | [StoreProblemView.swift](../../apps/ios/ldgr/Sources/Views/StoreProblemView.swift) `reset()` |
| Lease errors | Busy is `StoreBusy`; everything else is one retry I/O error | `vault.rs` `lease_error` |
| Documentation | "vault directories contain the lease's file `library.db.lease` (never removed)" | [AGENTS.md](../../AGENTS.md) Apple build invariants |

## Data, security, and recovery *(mandatory)*

- **Persisted data and migrations**: Unchanged bytes: the vault format stays version 0, and no schema step is added.
  What a reset deletes grows by the lease's file (and the folder, under D2).
- **Encryption, keys, and secrets**: Unchanged. The removal needs no key and opens nothing. Forgetting the vault key
  in the Keychain on reset stays as it is.
- **Interruption and recovery**: A reset or creation cleanup stopped at any point leaves nothing that opens, and
  creation is refused while any library file remains. The next reset, or the next creation for a marked attempt,
  finishes it (FR-005, FR-008).
- **Privacy**: Errors carry no path, name or file contents; the removal logs nothing (kafkade-core's FR-015).

## Out of scope

- Backup, restore and sync (kafkade-core Phases 2 and 3; #373, #376 and the others stay paused).
- Any change to the key header, key check, database or Keychain custody.
- Filing the pilot report upstream (when asked).
- The Windows behaviour.

## Decisions

### D1: Which removals move to the shared code

- **Options**:
  - **A: Reset only.** Creation keeps its own exact-name cleanup.
  - **B: Reset, and clearing an unfinished or failed creation.** Every removal of a library's files goes through the
    shared code.
- **Recommendation**: **B**. kafkade-core names an unfinished first launch as a use of the removal. Its SC-005 asks for
  every own removal to go. Your rule for kafkade-core adoption is to use its code and drop ldgr's own.
- **Status**: Decided 2027-01-01 by the maintainer: B.

### D2: The vault's folder after a reset

- **Options**:
  - **A: Keep it** (`FolderChoice::Keep`): the empty folder stays, as today.
  - **B: Remove it if empty** (`FolderChoice::RemoveIfEmpty`): nothing of the vault is left. Creation already makes
    the folder when it's missing.
- **Recommendation**: **B** for reset, so a reset leaves no trace; **A** for creation cleanup, which goes on in the
  same folder.
- **Status**: Decided 2027-01-01 by the maintainer: B.

### D3: The Swift package's pin

- **Options**:
  - **A: Move `KafkadeKit` to `0.4.1` too**, so Rust and Swift come from one kafkade-core release.
  - **B: Leave it at `0.4.0`**: its Swift code didn't change.
- **Recommendation**: **A**. kafkade-core's conventions pin both to the same tag, and a mixed pin would hide which
  release the app is on.
- **Status**: Decided 2027-01-01 by the maintainer: A.

## Approval

| Date | Gate | Decision |
| --- | --- | --- |
| 2027-01-01 | Spec | Accepted by the maintainer, with D1 = B, D2 = B, D3 = A. |
