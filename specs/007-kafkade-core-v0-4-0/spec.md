# Feature Specification: Adopt kafkade-core v0.4.0

**Feature Branch**: `007-kafkade-core-v0-4-0`

**Created**: 2026-12-31

**Status**: Accepted

**Input**: User description: "adopt kafkade-core v0.4.0"

ldgr is kafkade-core's pilot for the Protected key policy and runs on kafkade-core `v0.3.0` since
[spec 004](../004-kafkade-core-v0-3-0/spec.md). kafkade-core released
[`v0.4.0`](https://github.com/kafkade/kafkade-core/releases/tag/v0.4.0) on 2026-12-31 from its specs
[011](https://github.com/kafkade/kafkade-core/blob/v0.4.0/specs/011-pilot-fixes-store-keychain/spec.md) and
[012](https://github.com/kafkade/kafkade-core/blob/v0.4.0/specs/012-pilot-remaining-fixes/spec.md), which fix the
findings the three pilots reported, including ldgr's S1, S2, S4, S5, S8, S9, S12, S13, S15, S17, S18 and S19
([pilot report](../003-shared-vault-pilot/pilot-report.md)). Its handoff
([kafkade/kafkade-core#61](https://github.com/kafkade/kafkade-core/issues/61)) asks each pilot to move to it and drop
its own code for the fixed cases; that is SC-006 of both kafkade-core specs. kafkade-core's
"Moving from 0.3.x to 0.4.0" in
[docs/conventions.md](https://github.com/kafkade/kafkade-core/blob/v0.4.0/docs/conventions.md) is the checklist. The
[vault format](https://github.com/kafkade/kafkade-core/blob/v0.4.0/docs/vault-format.md) is the contract: this spec
links to it and doesn't restate it.

What `v0.4.0` changes for ldgr:

- **Breaking**: store errors carry a SQLite failure with a category instead of SQLite's own error; the migration
  runner reports another connection's lock as busy; the Keychain store requires `exists` and `list`; the Face ID
  option `none` is renamed; the file-protection check reports a folder it can't read instead of an empty report; the
  store no longer turns on rusqlite's default features.
- **New shared code** that replaces ldgr's own: a lease on the library's path (ldgr's lock files), checking the key
  header with a key ldgr already holds (Face ID unlock), the header opening read after a rollback, which library
  files are there without the key, sorting a library's folder, a prompt-free Keychain `exists` and `list`, a cover
  above every sheet, comparing recovery codes, the normalized new password, the password slot's settings, and test
  helpers for a second process and a run's own secrets.
- **No byte changes**: the vault format stays version 0; the key header, key check and database are unchanged.

## User Scenarios & Testing *(mandatory)*

### User Story 1 - Nothing changes for the person using ldgr (Priority: P1)

The owner creates a vault, writes down and types back the recovery code, unlocks with the password, the recovery code
or Face ID / Touch ID, locks, and resets, on iPhone and Mac, exactly as before. Every message, refusal and repair
prompt they could see before is the same.

**Why this priority**: the move must be invisible except where it fixes something; a dependency upgrade that changes
behaviour unannounced breaks trust in the vault.

**Independent Test**: the vault UI tests, the hosted vault tests and the Rust vault tests pass on kafkade-core
`v0.4.0` unchanged, apart from tests that named ldgr's removed code.

**Acceptance Scenarios**:

1. **Given** no vault, **When** the owner creates one and confirms the recovery code, **Then** it opens and holds
   their data as before.
2. **Given** a vault, **When** they unlock with the password, the recovery code or Face ID, **Then** it opens; a wrong
   password or code is refused with today's message.
3. **Given** a damaged library, one needing repair, or a newer one, **When** they open the app, **Then** they see
   today's screen for that state.

---

### User Story 2 - Two windows never trip over one vault (Priority: P1)

On the Mac the owner has two windows open, or a second process of the app starts. While one has the vault open,
another can't create over it, reset it, or remove its files; it is told the vault is busy. Opening the same vault in
two windows still works.

**Why this priority**: losing a vault to a reset in another window is the worst failure the app can have (R-03). ldgr
guards against it today with its own lock files; the shared lease replaces them.

**Independent Test**: a test opens the vault in one process and tries to reset or create from another; the second
is refused as busy and the vault's files are untouched.

**Acceptance Scenarios**:

1. **Given** a vault open in one process, **When** another process asks to reset it, **Then** it's refused as busy
   and nothing is deleted.
2. **Given** a vault open in one window, **When** a second window unlocks it, **Then** both work.
3. **Given** a creation in progress in one process, **When** another starts one at the same path, **Then** the second
   waits or is refused, and at most one vault results.

---

### User Story 3 - Face ID unlock checks the key header too (Priority: P2)

When the owner unlocks with Face ID / Touch ID, ldgr now checks the key header with the key it got from the Keychain,
as a password unlock already does. A header that was changed, belongs to another vault, or was rolled back to an
older revision is refused, and a valid newer header raises what ldgr remembers, so a later rollback is caught.

Because the header is now proven, Face ID works from the first unlock after the key is saved; the one-time
master-password request goes (plan PD1).

**Why this priority**: today a biometric unlock proves the key only by opening the database and never raises the
remembered revision (finding S1), so rollback protection is weaker on the most common unlock path.

**Independent Test**: tests unlock with a held vault key against a header that was altered, one from another vault,
and a newer valid one, and check refusal or the raised revision.

**Acceptance Scenarios**:

1. **Given** a vault whose `library.khdr` was altered, **When** the owner unlocks with Face ID, **Then** it's refused
   and nothing changes, and the app forgets the stored key and asks for the password, whose unlock then refuses the
   altered header as before.
2. **Given** a vault whose password was changed on this device, **When** the owner unlocks with Face ID afterwards,
   **Then** the new header is accepted and the remembered revision is the new one.

---

### User Story 4 - A rolled-back library is judged before anything else changes (Priority: P2)

When the app opens a library left with a rollback journal, it judges the library as it stands after the rollback,
in the same open. If that library is newer than this build or isn't ldgr's, it's refused, and the only change left on
disk is the rollback itself.

**Why this priority**: today a journal may be repaired before ldgr can refuse the library (finding S9); the person
agreed to a repair of their vault, not to a change in someone else's.

**Independent Test**: a test leaves a hot journal on a library that, once rolled back, is newer than the build, and
checks that it's refused with only the rollback applied.

**Acceptance Scenarios**:

1. **Given** a library needing repair, **When** the owner agrees to repair it and it's ldgr's and current, **Then** it
   opens as today.
2. **Given** a library needing repair that turns out newer than this build, **When** it's repaired, **Then** it's
   refused as too new and nothing but the rollback changed.

---

### User Story 5 - The privacy cover covers every sheet (Priority: P3)

When ldgr goes to the background or the app switcher on iPhone, a cover hides every screen, including open sheets,
as it does today, now through kafkade-core's shared cover.

**Why this priority**: N-03 holds already through ldgr's own cover window (finding S12); this replaces it with the
shared one without a visible change.

**Independent Test**: on the iPhone Simulator, with a sheet open, open the app switcher and check the cover hides the
sheet (manual, as XCUITest can't see a scene that isn't active); a hosted test checks the app installs the shared
cover.

**Acceptance Scenarios**:

1. **Given** a transaction sheet open, **When** the app becomes inactive, **Then** the cover hides the sheet.

---

### User Story 6 - ldgr keeps no copy of what kafkade-core now does (Priority: P3)

For the maintainer: every piece of ldgr written only because kafkade-core lacked it, and now in kafkade-core, is gone,
and the pilot report records it, so kafkade-core's SC-006 can be checked.

**Why this priority**: two copies drift; the shared code is what the other apps run (AGENTS.md: "Where kafkade-core
implements something, use it and remove ldgr's own").

**Independent Test**: a search of the shipped code and tests finds none of the items listed in FR-009.

**Acceptance Scenarios**:

1. **Given** the change, **When** the maintainer searches for ldgr's lock files, its direct Keychain queries, its
   cover window and the other items in FR-009, **Then** none remains, and the pilot report says which kafkade-core
   item replaced each.

### Edge Cases

- **Folders with ldgr's old lock files** (`.create.lock`, `.open.lock`) from earlier builds on a test device: they are
  left alone and never block anything (D2); no real-world vault exists (R-03 amendment).
- **The lease's file**: a new, empty file beside the library. It is never removed, never backed up or exported, and
  never shown as damage.
- **Busy while migrating**: another connection's lock during a migration step reads as busy, not as damage.
- **A Keychain item that needs Face ID**: `exists` reports it as there without a prompt, so the unlock screen offers
  Face ID as today.
- **A folder the file-protection check can't read**: the app doesn't inspect its folder's protection; ldgr's tests
  handle kafkade-core's `.unreadable` result.
- **Reset while locked**: listing and deleting ldgr's Keychain items happens only during a reset the person
  confirmed, while the device is unlocked.

## Requirements *(mandatory)*

### Functional Requirements

- **FR-001**: ldgr MUST build against kafkade-core `v0.4.0` for both Rust (`kafkade-crypt`, `kafkade-store`,
  `kafkade-testkit`) and Swift (`KafkadeKit`), from the release tag, with the same version everywhere and the lock
  files committed.
- **FR-002**: Every behaviour the person sees in creating, unlocking, locking, repairing and resetting a vault MUST be
  unchanged, except where FR-005 and FR-006 make a refusal stricter, and where the plan's PD1 removes the request to
  unlock with the master password once before Face ID can be used.
- **FR-003**: Store errors MUST map to today's ldgr errors from the shared categories; another connection's lock,
  including during a migration step, MUST be reported as busy (D3).
- **FR-004**: Creating, opening, repairing and resetting a vault MUST hold the library's lease (exclusive to create,
  repair or remove; shared while open), and ldgr's own lock files MUST go (D2).
- **FR-005**: A Face ID / Touch ID unlock MUST check the key header with the held vault key, refuse an altered or
  foreign header like a password unlock, and raise the remembered revision when the header is newer (finding S1).
- **FR-006**: After a journal repair, ldgr MUST judge the library from the header read in the same open and refuse a
  newer or foreign library leaving only the rollback (finding S9).
- **FR-007**: ldgr MUST check whether its Keychain items exist without a prompt, and list and delete them for a
  confirmed reset, through kafkade-core's Keychain store; ldgr's own Keychain queries for these MUST go (finding S13).
- **FR-008**: The privacy cover MUST hide every sheet when a scene isn't active, through kafkade-core's shared cover;
  ldgr's own cover window MUST go (finding S12, N-03).
- **FR-009**: ldgr MUST replace its own code with kafkade-core's for: which library files are there before unlock
  (S17), sorting its folder into the library's files, leftovers and its own (S19), comparing recovery codes (S5), the
  normalized new password for strength scoring (S8), the password slot's settings in tests (S4), a second process in
  tests (S18), and a run's own secrets in interruption tests (S15).
- **FR-010**: Files ldgr keeps beside its library (the key header and its pending and temporary forms) MUST keep their
  names and meaning; backup and export MUST skip the lease's file as they skip the others.
- **FR-011**: The pilot report MUST record, for each finding above, the kafkade-core item that replaced ldgr's code;
  S7, S11 and S14 as answered in kafkade-core's documentation; S6, S10 and S16 as fixed earlier; and S3 (hashing
  lanes) as open, waiting for #358.

### Key Entities

- **Library lease**: a hold on the vault's path between processes on one device, exclusive or shared, through an
  empty file beside the library. Needs no key, so it's taken before unlocking.
- **Remembered revision**: the highest key-header revision ldgr has seen for a vault (spec 003); now also raised by a
  biometric unlock.

## Success Criteria *(mandatory)*

### Measurable Outcomes

- **SC-001**: Every gating check and every vault, privacy and reports UI suite passes on iPhone and Mac on `v0.4.0`.
- **SC-002**: In a two-process test, 100% of attempts to reset an open vault, or to create while another process is
  creating at the same path, are refused as busy, with the folder's files byte-identical afterwards. Creating over an
  existing vault keeps today's conflict.
- **SC-003**: A biometric unlock refuses each of an altered header, another vault's header and an older header, and
  accepts a newer valid one, raising the remembered revision.
- **SC-004**: A library that is newer than the build once rolled back is refused with only the rollback applied.
- **SC-005**: A search of ldgr's code and tests finds zero of the replaced items in FR-004, FR-007, FR-008 and
  FR-009.
- **SC-006**: The pilot report lists every ldgr finding with its replacement or why it stays open.

## Assumptions

- ldgr has no real-world vaults (R-03 amendment, ADR-016), so no transition is kept for its old lock files.
- Face ID's access control stays `userPresence` with the passcode fallback (finding S11 is a documentation answer in
  kafkade-core, R-02).
- The hashing lanes (S3, kafkade-core O5) wait for the A13 timings in #358 and are out of scope.
- The dormant server client's Keychain items (server token, device id, secret key) are dormant code and keep their
  own queries; they're not in the shipped app.
- kafkade-core's spec status and its SC-006 record are updated in kafkade-core, not here; this spec supplies the
  evidence.

## Traceability *(mandatory)*

- **Release requirements**: R-01 (creation), R-02 (unlock and lock), R-03 (store safety), N-02 (encryption at rest),
  N-03 (no plaintext side channels: the cover), N-12 (crypto hygiene: constant-time comparison)
- **Issue**: #455 (the pilot), kafkade/kafkade-core#61 (the handoff); a tracking issue for this move to be opened by
  the maintainer if wanted
- **Related ADRs**: ADR-016 (shared vault format), ADR-013 (proposed; what stays ldgr's own)

## Current behavior and evidence *(mandatory)*

| Surface | Current behavior | Source |
| --- | --- | --- |
| Version | kafkade-core `v0.3.0` for Rust and Swift | `Cargo.toml` (kafkade-crypt, -store, -testkit), `apps/ios/project.yml` (`exactVersion: 0.3.0`) |
| Locks (S2) | ldgr's own `.create.lock`, `.create.pending` and `.open.lock` files, shared and exclusive file locks | `crates/ldgr-ffi/src/vault.rs` (module docs, lock types near line 469) |
| Store errors | `OpenError` mapped to ldgr's errors, busy included; migration failures arrive as database errors | `vault.rs` `open_error`, `create_error` |
| Store state before unlock (S17) | ldgr checks its own file names to classify the folder without a key | `vault.rs` `classify`, `library_files`, `has_database_files` |
| Folder sorting (S19) | ldgr's own leftover names (`is_ldgr_leftover`, `named_leftovers`) | `vault.rs` near lines 96 and 752 |
| Recovery code (S5) | confirmation compares `display()` strings | `vault.rs` `confirm_creation` |
| Biometric unlock (S1) | proves the key only by opening the database; the remembered revision isn't raised | spec 003 pilot report S1; `vault.rs` remembered revision |
| Rollback (S9) | a journal may be repaired before ldgr can refuse the library | spec 003 pilot report S9 |
| Keychain (S13) | ldgr's own attributes-only existence check, account listing and delete-all | `apps/ios/ldgr/Sources/Services/KeychainManager.swift` (`itemExists`, `accounts`, `deleteAll`) |
| Cover (S12) | ldgr's own cover window above all sheets | `apps/ios/ldgr/Sources/LdgrApp.swift` |
| Password (S8) | ldgr normalizes the password again to score it | `crates/ldgr-core/src/crypto/passphrase.rs` |
| File protection | `FileProtector` used to protect the vault folder | `apps/ios/ldgr/Sources/AppState.swift` |
| Tests (S4, S15, S18) | header settings read at byte offsets; interruption runs scan for the password only; tests run the binary again as a child | `crates/ldgr-ffi/src/vault/tests.rs`, spec 003 pilot report |
| rusqlite cache | not used (`prepare_cached` appears nowhere), so v0.4.0 turning it off changes nothing | search of `crates/` |

## Data, security, and recovery *(mandatory)*

- **Persisted data and migrations**: Unchanged formats: the vault format stays version 0 with no byte changes; the
  key header, key check, database and ldgr's migration set are unchanged. New: the lease's empty file beside the
  library. ldgr's old lock files are no longer written (D2).
- **Encryption, keys, and secrets**: Stricter: a biometric unlock now checks the header's authentication with the
  held key (FR-005). Recovery codes compare in constant time. No key leaves Rust differently; no new secret is stored.
- **Interruption and recovery**: The lease is released when the process ends, so a crash never leaves a vault locked
  out. A rollback is judged before any other change (FR-006). Interruption tests keep their shared checks, now with a
  run's own secrets (S15).
- **Privacy**: Unchanged: the shared cover hides sheets as ldgr's own did (N-03); errors never hold SQL text or
  amounts.

## Out of scope

- The hashing lanes and Argon2 settings (S3, waiting for #358).
- Distinct messages for out-of-space or read-only failures (D3).
- kafkade-core's own records (spec status, SC-006) and its open items (#57, #59, #40).
- Backups and sync (kafkade-core Phases 2 and 3; #373, #376–#380 stay paused).
- The dormant server client's Keychain items.

## Decisions

### D1: How much to adopt in this spec

- **Options**: A: the version and every replacement that applies to ldgr (FR-001 to FR-011). B: only the version and
  the breaking changes now; the replacements later.
- **Recommendation**: A. The handoff asks for both, the replacements are what the pilot asked for, and B leaves two
  copies of the lock and Keychain code in place for another round. The plan may still split the work into two pull
  requests.
- **Status**: Decided 2026-12-31: A (maintainer accepted the recommendation)

### D2: ldgr's own lock files

- **Options**: A: take the lease and drop ldgr's lock files in the same change. B: hold both for one release, as
  kafkade-core allows while moving.
- **Recommendation**: A. ldgr has no real-world vaults or older builds in use (R-03 amendment), so nothing needs the
  old files honoured.
- **Status**: Decided 2026-12-31: A (maintainer accepted the recommendation)

### D3: SQLite failure categories in ldgr's messages

- **Options**: A: map busy to today's busy error and every other category to today's errors; messages unchanged. B:
  also give "out of space" and "read-only" their own messages.
- **Recommendation**: A, with B as a separate issue: B adds user-facing text and UI states, which this upgrade
  shouldn't change.
- **Status**: Decided 2026-12-31: A (maintainer accepted the recommendation)

## Approval

| Date | Gate | Decision |
| --- | --- | --- |
| 2026-12-31 | Spec | Accepted by the maintainer with the recommendations (D1–D3: A). Planning authorized; implementation not yet authorized. |
| 2026-12-31 | Spec wording | Maintainer approved the analysis fixes: FR-002 and US3 name PD1; SC-002 separates creating while another creation runs (busy) from creating over a vault (conflict); the unreadable-folder edge case and US3 scenario 1 reworded |
| 2027-01-01 | Spec wording | Maintainer asked to apply plan revision 2: US3 scenario 1 reads "refused, and the app asks for the password" instead of "refused as damaged" |
