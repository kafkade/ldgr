# Feature Specification: Adopt kafkade-core v0.3.0

**Feature Branch**: `004-kafkade-core-v0-3-0`

**Created**: 2026-12-29

**Status**: Accepted

**Input**: User description: "adopt kafkade-core v0.3.0"

ldgr is kafkade-core's pilot for the Protected key policy, and runs on kafkade-core `v0.2.2` since
[spec 003](../003-shared-vault-pilot/spec.md). kafkade-core released
[`v0.3.0`](https://github.com/kafkade/kafkade-core/releases/tag/v0.3.0) on 2026-12-30 (UTC), from its
[spec 010](https://github.com/kafkade/kafkade-core/blob/v0.3.0/specs/010-store-inspect-create/spec.md). Its handoff
([kafkade/kafkade-core#54](https://github.com/kafkade/kafkade-core/issues/54)) asks each pilot to move to it. This spec
moves ldgr. The [vault format](https://github.com/kafkade/kafkade-core/blob/v0.3.0/docs/vault-format.md) is the
contract: this spec links to it and doesn't restate it. Rows such as L23 are the format's
[records that must be refused](https://github.com/kafkade/kafkade-core/blob/v0.3.0/docs/vault-format.md#records-that-must-be-refused).

What `v0.3.0` changes for ldgr:

- **Creating** builds and migrates the library under a temporary name, and only then puts it in place, followed by
  its key check. A library at its path has always reached the step the app named; an interrupted creation leaves
  only the store's own leftovers, which the next creation removes. This changes how ldgr calls it (breaking).
- **Inspecting** reports what is at a library's path (its files, leftovers, key check, and the database's header and
  migration standing) without changing any file. It needs the database key.
- **Names**: kafkade-store now names a library's five files and its exact leftover names, so apps don't hard-code
  them.
- **Fixed**: opening no longer opens the database file outside SQLite. Under `v0.2.2`, on macOS and Linux, closing
  that handle dropped the file locks of a connection the app already held on the library, so another process could
  write at the same time (row L28). Opening also no longer creates `-shm` and `-wal` beside a write-ahead-log
  library with a stray journal before it decides (row L27).
- The key header, recovery code, key check, Keychain code (`KafkadeKit`) and every byte format are unchanged.

Words used here are spec 003's: **library** (the encrypted ledger on this device: database, key check, key header),
**vault key**, **key header** (`library.khdr`), **key check**. Also:

- **Library's files**: the database and the four files kafkade-store keeps beside it (journal, log, log index, key
  check). If any is there, a library is there.
- **Leftovers**: files kafkade-store makes while creating a database or writing a key check, under exact generated
  names. They are never a library.
- **Creation marker**: ldgr's own `.create.pending`, written before a creation touches the folder; with no key
  header, it proves which files the next creation may remove.

## User Scenarios & Testing *(mandatory)*

### User Story 1 - Creating a ledger never leaves a half-made one (Priority: P1)

A person creates a ledger. Whether creation finishes, fails or is interrupted at any moment (the app quits, the
device restarts, the vault is locked), the next launch either opens a complete ledger or starts creation again. It
never opens a blank database that looks like a ledger, and never refuses a folder that holds only what an interrupted
creation left.

**Why this priority**: Creation is the first thing every person does (J1, R-01), and a library that appears before
it is migrated is the case `v0.3.0` exists to remove (R-03). It's also the breaking change: ldgr doesn't build on
`v0.3.0` without it.

**Independent Test**: In `ldgr-ffi`'s tests, interrupt creation at each point ldgr can place and at kafkade-store's
own stages, then launch again and check the folder's state and what the app offers. On iPhone Simulator and the Mac,
create a ledger, lock, relaunch and unlock.

**Acceptance Scenarios**:

1. **Given** a new install, **When** the person confirms the recovery code, **Then** the ledger is created and opens
   empty and ready, as today.
2. **Given** creation stopped before the database appeared at its path (including part way through its migrations),
   **When** ldgr next launches, **Then** it offers creation again, and the next creation removes only the leftovers
   (L23).
3. **Given** creation stopped after the database appeared and before the key header was written, **When** ldgr next
   launches, **Then** it offers creation again, and the next creation removes that attempt's files and nothing else.
4. **Given** a migration step fails while creating, **When** creation reports it, **Then** nothing is left at the
   library's path and the person can try again (L25).
5. **Given** a database file is already at the path with no key header and no creation marker, **When** the person
   tries to create, **Then** ldgr refuses and changes no file, as today.
6. **Given** a file in the folder whose name only starts like a library file or a leftover, **When** a creation
   cleans up, **Then** that file is left untouched.

---

### User Story 2 - An open ledger keeps its protection from other writers (Priority: P1)

While a person has the ledger open, opening or checking the library again in the same app (a second unlock attempt,
a state check, a recovery) never lets another process write to it at the same time.

**Why this priority**: Concurrent writes can damage the ledger. The fix is kafkade-core's (L28); ldgr receives it
by moving to `v0.3.0`, and should prove it applies to ldgr's own calls (R-03, N-11).

**Independent Test**: In `ldgr-ffi`'s tests, hold the library open, open or inspect it again through ldgr's code in
the same process, close that second handle, and check that another process still finds the library busy.

**Acceptance Scenarios**:

1. **Given** the ledger is open, **When** ldgr opens or inspects the same library again in the same process and
   closes that handle, **Then** another process still finds the library busy until the ledger is locked (L28).
2. **Given** a write-ahead-log library with a stray rollback journal and no log, **When** ldgr opens it, **Then**
   its check creates no file, and a refusal leaves every file as it was (L27).

---

### User Story 3 - The pilot runs kafkade-core's shared checks on v0.3.0 (Priority: P2)

The maintainer sees ldgr build, pass its tests and kafkade-core's shared checks (C1–C4) on `v0.3.0`, and reads what
ldgr found in the pilot report sent to kafkade-core.

**Why this priority**: ldgr is the Protected pilot (#455); its report to kafkade-core
([kafkade/kafkade-core#25](https://github.com/kafkade/kafkade-core/issues/25)) should describe the release apps will
use, not the one before it.

**Independent Test**: CI on the pull request: the gating Rust jobs, both Apple jobs, and the shared-check tests
(C1–C4) all pass with every `kafkade-*` dependency at `v0.3.0`.

**Acceptance Scenarios**:

1. **Given** the change, **When** CI runs, **Then** every gating job passes, and no `kafkade-*` crate or
   `KafkadeKit` remains on `v0.2.2`.
2. **Given** the shared checks, **When** they run on creating, unlocking, the migration and one save, **Then** C1–C4
   pass, with creation's points placed where `v0.3.0` allows (its migrations run inside the store's call).
3. **Given** the move is done, **When** the maintainer reads the pilot report, **Then** it records the release, what
   changed in ldgr, and any finding for kafkade-core.

---

### Edge Cases

- A lock or cancel arriving while kafkade-store is creating: creation either finishes or leaves the folder as
  scenario 1.2 or 1.3 describes; the vault stays locked.
- A library created by kafkade-store but not yet given ldgr's name and remembered revision: it never counts as a
  ledger until `library.khdr` is written.
- The test-only second-device stand-in (`server-sync`, dormant) also creates a library; it must build and behave the
  same way, without being advanced.
- Two creations in one folder at once (two windows or processes): ldgr's creation lock still serializes them, as
  kafkade-core requires apps to.
- A vault from an earlier build (vault v1) or a key header too new for this build: refused as today; nothing in the
  move changes these.

## Requirements *(mandatory)*

### Functional Requirements

- **FR-001**: ldgr MUST use kafkade-core `v0.3.0` for every `kafkade-*` crate (`kafkade-crypt`, `kafkade-store`,
  `kafkade-testkit`) and for `KafkadeKit`, all at the same release, pinned by tag (Rust) and exact version (Swift).
- **FR-002**: Creating a library MUST use kafkade-store's creation with ldgr's whole migration set, so the database
  appears at its path only once migrated to ldgr's last step; ldgr MUST NOT run the migrations separately after
  creating.
- **FR-003**: ldgr MUST keep its own creation protocol around the store's: the in-memory vault until the recovery
  code is typed back, the creation lock, the vault's name and remembered revision written before `library.khdr`, and
  `library.khdr` written last. A library without `library.khdr` MUST never be treated as a ledger (D2).
- **FR-004**: When creation fails, ldgr MUST undo only what this attempt put in place, using what kafkade-store
  reports it left: nothing, the library without its key check, or the library with it. ldgr MUST NOT remove a
  database it didn't create in this attempt.
- **FR-005**: ldgr MUST name the library's files and leftovers through kafkade-store rather than its own list, and a
  cleanup MUST remove only exact names: the library's files, kafkade-store's leftovers, and ldgr's own known files
  (`library.khdr.pending`). It MUST NOT remove a file by prefix (D1).
- **FR-006**: Before creating, ldgr MUST confirm that none of the library's files is at the path, other than files
  an interrupted ldgr creation provably left; otherwise it refuses and changes nothing (D1).
- **FR-007**: Opening, unlocking, recovery, key-check repair, journal repair (only after the person agrees), reset
  and the advisory store state MUST behave as they do today, including every refusal spec 003 tested.
- **FR-008**: Every new or changed error from kafkade-store MUST map to one of ldgr's existing typed errors, with no
  path, key, key check bytes or content in it, and no new panic across the FFI.
- **FR-009**: ldgr's tests MUST show rows L23 to L28 as they apply to ldgr's calls, and keep the existing refusal
  and interruption tests passing.
- **FR-010**: The shared checks C1–C4 MUST run and pass on `v0.3.0`.
- **FR-011**: The dormant crates MUST still build and pass their tests; the second-device stand-in MUST move to the
  new creation without new features.
- **FR-012**: Documentation that names kafkade-core's version or ldgr's vault files MUST be updated (`AGENTS.md`,
  `apps/ios/README.md`, [ldgr's vault](../../docs/security/shared-vault.md)), and `CHANGELOG.md` gains an
  `Unreleased` entry. The pilot report records the move.

### Key Entities

- **Library**: database, its journal files and key check (kafkade-store's), plus `library.khdr` (ldgr writes it last).
  Unchanged on disk.
- **Leftover**: a file kafkade-store makes while working, under an exact generated name; never a library.
- **Creation marker** (`.create.pending`): ldgr's proof that files without a key header came from an interrupted
  creation (D2).

## Success Criteria *(mandatory)*

### Measurable Outcomes

- **SC-001**: An interruption at every point of creation that the tests can place leads, on the next launch, to
  either a ledger that opens with its name or an offer to create again: 0 runs end with a blank database opened as a
  ledger, or with a folder that needs a reset.
- **SC-002**: A person creates, locks and unlocks a ledger on iPhone and on the Mac with no visible change from
  today, and creation takes no more than 10% longer than on `v0.2.2` on the same Mac.
- **SC-003**: After the move, no file the store or ldgr didn't name is ever removed by a creation (checked with
  look-alike file names).
- **SC-004**: With the ledger open, another process finds the library busy in 100% of runs after ldgr opens or
  inspects it again in the same process.
- **SC-005**: Every gating CI job and the shared checks C1–C4 pass on the pull request, with no `kafkade-*`
  dependency below `v0.3.0`.

## Assumptions

- No real-world ldgr data exists, so no library created under `v0.2.2` needs a special path; libraries made by
  `v0.2.2` open unchanged anyway, because no byte format changed.
- ldgr doesn't save a new vault key before creating (it holds it in memory until `library.khdr` is written), so
  kafkade-core's rule for reusing a saved key after a failed creation doesn't apply.
- `inspect` needs the database key; ldgr's keyless store state at launch (setup or unlock) stays keyless, and can use
  kafkade-store's file names without opening anything.
- `KafkadeKit` has no code changes in `v0.3.0`; its version moves only so all of kafkade-core stays on one release.
- kafkade-core's `v0.3.0` is final for this spec; a later `0.3.x` fix would be a separate bump.

## Traceability *(mandatory)*

- **Release requirements**: R-01 (vault creation), R-03 (store safety), N-02 (encryption at rest), N-11 (FFI
  safety), N-05 (shared core)
- **Issue**: #455 (Phase 1 pilot); kafkade/kafkade-core#54 (pilots move to `v0.3.0`), kafkade/kafkade-core#26
  (Phase 1 roadmap)
- **Related ADRs**: [ADR-016](../../docs/adr/016-adopt-shared-kafkade-vault-format.md) (shared vault format),
  [ADR-013](../../docs/adr/013-alpha-vault-key-custody-and-cloudkit-sync.md) (proposed; what stays ldgr's own)

## Current behavior and evidence *(mandatory)*

| Surface | Current behavior | Source |
| --- | --- | --- |
| kafkade-core version | Every `kafkade-*` crate at tag `v0.2.2`; `KafkadeKit` `exactVersion: 0.2.2` | `Cargo.toml:35-38`, `apps/ios/project.yml:17-19` |
| Creating | Under `.create.lock`, writes `.create.pending`, calls `kafkade_store::create`, then runs the `ldgr` migration set itself (`schema::initialize`), writes the vault's name and remembered revision, and writes `library.khdr` last | `crates/ldgr-ffi/src/vault.rs:720-841` |
| Failed creation | If `create` fails and database files exist, ldgr assumes they are this attempt's and removes them with the marker | `crates/ldgr-ffi/src/vault.rs:773-783` |
| Interrupted creation | With `.create.pending` and no `library.khdr`, the next creation removes every file whose name starts with `library.` except the header | `crates/ldgr-ffi/src/vault.rs:701-712` |
| Library file names | ldgr's own list of the database's five files | `crates/ldgr-ffi/src/vault.rs:83-89` (`DATABASE_FILES`) |
| Store state | Keyless: v1 files, header present, database length, creation marker | `crates/ldgr-ffi/src/vault.rs:560-585` (`classify`) |
| Opening | `kafkade_store::open`, then key-check repair and migrations (`finish_open`) | `crates/ldgr-ffi/src/vault.rs:862-909` |
| Migration set | One `MigrationSet` named `ldgr`, last step 1 | `crates/ldgr-core/src/storage/schema.rs:233-254` |
| Second-device stand-in | Test-only (`server-sync`): `create`, then `schema::initialize` | `crates/ldgr-ffi/src/lib.rs:2775-2797` |
| Shared checks | C1–C4 on creating, unlocking, the migration and one save, with ldgr's points and ticks | `crates/ldgr-ffi/src/vault/shared_checks.rs` |
| Docs naming the version or files | `AGENTS.md:19`, `apps/ios/README.md:80`, `docs/security/shared-vault.md:35-44` | — |

## Data, security, and recovery *(mandatory)*

- **Persisted data and migrations**: Unchanged. No byte format changes in `v0.3.0`; the working-store schema stays at
  step 1. Libraries made by earlier builds of spec 003 open as before.
- **Encryption, keys, and secrets**: Unchanged key hierarchy and Keychain items. The database key is used for
  creation as today and, if D1 chooses it, for inspecting before creating; it never leaves Rust and never appears in
  an error. The L28 fix keeps another process from writing to an open library.
- **Interruption and recovery**: Creation is safer: the database appears only once migrated, and ldgr's header-last
  rule still decides whether a ledger exists. An interrupted creation leaves leftovers or an unfinished library that
  the next creation removes by exact name; a finished one opens. Opening and repair are unchanged.
- **Privacy**: Unchanged. No new logs, files outside the vault folder, or network requests. kafkade-store's
  leftovers live in the vault folder and are encrypted like the database; backup and export, when they land, skip
  them as they skip ldgr's coordination files.

## Out of scope

- Backups and sync (kafkade-core Phases 2 and 3), and any change to the key header, recovery code or Keychain items.
- Using `inspect` to change what the person sees at launch: the setup and unlock screens stay as they are.
- Saving a new vault key before creating, or any change to how the vault key is held during creation.
- The A13 iPhone timing (T040) and the rest of #461's handoff, which wait for the signing team (#358).
- Advancing dormant code beyond what keeps it building.

## Decisions

### D1: How far ldgr uses kafkade-store's inspecting and names

- **Options**: A: Only the required change: pass the migration set to `create` and map its errors; keep ldgr's own
  file list and prefix cleanup. B: A, plus kafkade-store's file and leftover names everywhere ldgr names library
  files (store state, cleanup), removing only exact names. C: B, plus `inspect` with the new key before creating, so
  "none of the library's files is here" is kafkade-store's decision, as its conventions describe; unlocking keeps
  relying on `open`, which already decides.
- **Recommendation**: C. B removes the prefix cleanup that could delete a file the store didn't make, and drops
  ldgr's hard-coded names, as kafkade-core asks of pilots. Inspecting before creating costs one read, with a key ldgr
  already holds, and makes ldgr follow kafkade-core's shared launch rule rather than restating it. `inspect` at
  unlock would add nothing `open` doesn't check.
- **Status**: Decided by the maintainer on 2026-12-29: **C**, as recommended

### D2: Keep ldgr's creation marker (`.create.pending`)

- **Options**: A: Keep it. With `v0.3.0` a library can still be in place without `library.khdr` (stopped after the
  store's creation and before the header), and the marker is what proves those files are an interrupted attempt's.
  B: Drop it, and treat any library without `library.khdr` as an interrupted creation. C: Drop it by saving the
  vault key before creating, as kafkade-core's "reusing a saved key" rule allows.
- **Recommendation**: A. B would let ldgr delete a database it can't prove it made (R-03). C changes when a key
  exists outside memory before the recovery code is confirmed, which is key custody (ADR-013) and out of scope here.
  kora drops its marker because it saves the key first; ldgr doesn't.
- **Status**: Decided by the maintainer on 2026-12-29: **A**, as recommended

## Approval

| Date | Gate | Decision |
| --- | --- | --- |
| 2026-12-29 | Spec | Accepted by the maintainer. D1 and D2 stay open; the plan follows their recommendations until the maintainer decides. Implementation isn't authorized by this |
| 2026-12-29 | Decisions | D1 and D2 decided by the maintainer: **C** and **A**, as recommended |
