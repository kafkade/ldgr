---

description: "Tasks for spec 007: adopt kafkade-core v0.4.0"
---

# Tasks: Adopt kafkade-core v0.4.0

**Input**: Design documents from `specs/007-kafkade-core-v0-4-0/`

**Prerequisites**: [plan.md](plan.md) (accepted 2026-12-31, PD1: A, PD2: A), [spec.md](spec.md),
[research.md](research.md), [data-model.md](data-model.md), [contracts/boundaries.md](contracts/boundaries.md),
[quickstart.md](quickstart.md)

**Tests**: Included. The spec's success criteria and the plan's Verification table name a test for each requirement.

**Organization**: Tasks are grouped by user story. Most Rust work is in one file, `crates/ldgr-ffi/src/vault.rs`, so
its tasks run in order; tasks in other files are marked [P].

## Format: `[ID] [P?] [Story] Description`

- **[P]**: Can run in parallel (different files, no dependencies)
- **[Story]**: Which user story this task belongs to (US1–US6)

---

## Phase 1: Setup

- [x] T001 Record the baseline on `abee23a`: `cargo test -p ldgr-core --all-features && cargo test -p ldgr-ffi -p uniffi-bindgen` and `(cd bindings/swift && ./build-xcframework.sh && swift test)`; note any failure that exists before this feature in the plan's Revisions (verified on abee23a: ldgr-core 774, ldgr-ffi 142, swift test 38 passed; no failure before this feature)
- [x] T002 Move to `v0.4.0` (research R1): the three `kafkade-*` lines in `Cargo.toml` (tag and version), `cargo update -p kafkade-crypt -p kafkade-store -p kafkade-testkit` for `Cargo.lock`, `exactVersion: 0.4.0` in `apps/ios/project.yml`, then `(cd apps/ios && xcodegen generate)` and resolve packages so `apps/ios/ldgr.xcodeproj/project.xcworkspace/xcshareddata/swiftpm/Package.resolved` records `0.4.0`; confirm a second `xcodegen generate` leaves it in place, and track it with `git add -f` (`apps/ios/.gitignore` ignores `*.xcodeproj/`; a tracked file stays tracked; research R1) (verified: Cargo.lock at kafkade-core cc5f892; project.yml exactVersion 0.4.0; Package.resolved records 0.4.0 / cc5f892 and survives a second xcodegen generate)

---

## Phase 2: Foundational (compile and pass on v0.4.0)

**Purpose**: adapt to the breaking changes with today's behaviour, so every later task starts from green.

**⚠️ CRITICAL**: No user story work can begin until this phase is complete.

- [x] T003 Map errors per data-model.md "Error mapping" in `crates/ldgr-ffi/src/vault.rs` (`open_error`, `create_error`) and `crates/ldgr-ffi/src/lib.rs` (`From<StorageError>`): `OpenError::Database(f)` and `StoreError::{Database, StepFailed}` by `f.category()`, `StoreError::Busy { .. }` to `StoreBusy`, `OpenError::WrongKeyOrDamaged` as `ProbablyWrongKey`; no new message text (D3); keep every match exhaustive where the types allow, with a fallback where they're `#[non_exhaustive]` (verified: cargo test -p ldgr-ffi refusal_/only_confirmed/errors_carry 35 passed; WrongKeyOrDamaged keeps StoreUnreadable, plan Revisions 1)
- [x] T004 [P] Adapt Swift to `v0.4.0`'s breaking changes: `FileProtector.inspect`'s `FolderInspection` (`.inspected` / `.unreadable`) in `apps/ios/ldgrTests/AppTests.swift`; build the app for iOS Simulator and macOS (verified: FolderInspection in AppTests; FaceID.none → .notRequired in AppTests:561; app builds)
- [x] T005 Checkpoint: the gating Rust checks, `swift test`, and the hosted tests on macOS pass on `v0.4.0` with ldgr's own code still in place; confirm no `FaceID.none` and no `KeychainStore` conformer of ldgr's own (tests use kafkade-core's `KeychainDouble`) (verified: swift test 38; hosted on macOS 54 run, 2 skipped, 0 failures, after clearing DerivedData Build; no ldgr KeychainStore conformer)

---

## Phase 3: User Story 1 - Nothing changes for the person using ldgr (Priority: P1) 🎯 MVP

**Goal**: creating, unlocking, locking, repairing and resetting behave as before on `v0.4.0`.

**Independent Test**: vault tests (Rust, hosted, UI) pass unchanged apart from tests that named removed code.

- [x] T006 [US1] In `crates/ldgr-ffi/src/vault/tests.rs`, extend `refusal_l15_busy` (or add a test beside it) so another connection's lock during a migration step reports `StoreBusy` (data-model.md "Error mapping": `StoreError::Busy`), and a damaged-category failure reports `StoreDamaged` (FR-003) (verified: store_failures_map_by_category passes; another connection's lock maps to StoreBusy)
- [x] T007 [US1] Run `VaultUITests` and the hosted vault tests on iOS Simulator and macOS; record the result (FR-002) (verified: `VaultUITests` and hosted tests pass on iOS 26 Simulator (iPhone 17: 56 hosted, 0 failures) and macOS (54 hosted, 1 skipped, 0 failures))

**Checkpoint**: the app runs on `v0.4.0` as before.

---

## Phase 4: User Story 2 - Two windows never trip over one vault (Priority: P1)

**Goal**: the shared lease replaces `.open.lock` and `.create.lock` (D2); header changes serialize through the library's write lock.

**Independent Test**: a second process can't reset or create over an open vault; files stay byte-identical.

### Tests for User Story 2

- [x] T008 [US2] In `crates/ldgr-ffi/src/vault/tests.rs`, replace ldgr's child helper (`CHILD_*` env vars, `current_exe`, `child_process_opens_the_library`) with `kafkade_testkit::child::{start, role}` (research R11, S18), and add: a child holding the vault open while the parent resets (refused with today's "open elsewhere" conflict) and creates over it (refused with today's "vault already exists" conflict, by the existence check); a child holding the exclusive lease at a path with no vault while the parent confirms a creation there (refused as busy); the folder's files byte-identical after each refusal (SC-002); two handles unlocking the same vault, in one process as the Mac's windows do and across two processes (both open); two sessions changing the password one after the other, the second building on the first (verified: kafkade_testkit::child Child::start with roles busy, opens, holds-vault, creating, lease-busy; no current_exe in crates/ldgr-ffi/src)

### Implementation for User Story 2

- [x] T009 [US2] In `crates/ldgr-ffi/src/vault.rs` and `crates/ldgr-ffi/src/lib.rs` (the session's lease field), replace `OpenLease`, `CreationLock`, `OPEN_LOCK` and `CREATE_LOCK` with `kafkade_store::Lease` per data-model.md "Lease per operation" (research R2): shared for the session, taken before reading the header; exclusive with a 5 s wait for creation and for an unlock that may repair, then shared for the session; exclusive with no wait for reset; `LeaseError` mapped per data-model.md "Error mapping"; add a test that after an unlock that repaired a journal, a reset from a `kafkade_testkit::child` process is refused, showing the session holds the shared lease (verified: `Lease::exclusive`/`shared` with `LEASE_WAIT`, session holds `_lease`; `.open.lock` and `.create.lock` gone (T028); cargo test -p ldgr-ffi vault:: 77 passed)
- [x] T010 [US2] In `crates/ldgr-ffi/src/vault.rs`, split `raise_remembered` into `raise_remembered_in(&Transaction, Remembered)` and a wrapper that opens its own immediate transaction (unlock keeps the wrapper); `commit_header_change` opens one immediate transaction on `s.conn`, reads and checks the remembered revision, writes the pending header, renames it, calls `raise_remembered_in`, then commits, instead of `CreationLock` (research R3); the `raise_remembered` tests (`vault/tests.rs`, near line 689), `interrupted_change_after_every_step` and T008's change test pass (verified: commit_header_change runs in one BEGIN IMMEDIATE transaction through raise_remembered_in; two_handles_share_the_vault_and_its_changes passes)
- [x] T011 [US2] In `crates/ldgr-ffi/src/vault.rs`, use `kafkade_store::present` in `classify` and `kafkade_store::folder` in `named_leftovers`, `remove_creation_leftovers` and `reset` (research R5, S17, S19); remove `library_files` and `has_database_files`; ldgr's own names (`library.khdr`, `library.khdr.pending`, `library.khdr.tmp-…`, `.create.pending`, vault v1) stay ldgr's; the lease's file is never removed (data-model.md "Vault folder"); add a test that reset leaves `library.db.lease` and removes everything else it names (verified: classify uses present, named_leftovers uses folder)
- [x] T012 [US2] Update `crates/ldgr-ffi/src/vault.rs`'s module docs (files table, creating, unlocking) for the lease, the header-change transaction and `.create.pending`'s role (verified: module docs list library.db.lease, the lease on create, unlock and reset, and the header-change transaction)

**Checkpoint**: `cargo test -p ldgr-ffi vault` passes with no ldgr lock file.

---

## Phase 5: User Story 3 - Face ID unlock checks the key header too (Priority: P2)

**Goal**: a vault-key unlock verifies the header and raises the remembered revision (S1, PD1: A).

**Independent Test**: altered, foreign and newer headers behave as SC-003 says.

- [x] T013 [US3] In `crates/ldgr-ffi/src/vault/tests.rs`, add vault-key unlock tests: an altered `library.khdr` is refused as `StoreDamaged`; another vault's header is refused; after a password change, a vault-key unlock accepts the new header and returns its revision as remembered; with nothing remembered, a vault-key unlock opens and pins the header (PD1); update any test that expected the "unlock with your master password once" conflict (verified: biometric_unlock_* tests pass; a changed header is refused as InvalidPassword, plan Revisions 2)
- [x] T014 [US3] In `crates/ldgr-ffi/src/vault.rs` `unlock`, call `header.verify(&vault_key, &app)` for `Credential::VaultKey` before opening (`UnlockFailed` → `StoreDamaged`, data-model.md "Error mapping"), then treat the header as proven: remove the `(UnlockedBy::VaultKey, None)` refusal and the "never raised" branch so the remembered revision is raised to the header as for a password unlock (research R6) (verified: unlock calls header.verify for Credential::VaultKey; the master-password-once refusal is gone (PD1); seen advances to the current revision)

**Checkpoint**: T013 passes; password and code unlocks unchanged.

---

## Phase 6: User Story 4 - A rolled-back library is judged before anything else changes (Priority: P2)

**Goal**: refuse a library that is newer or foreign once rolled back, leaving only the rollback (S9, row L29).

**Independent Test**: SC-004.

- [x] T015 [US4] In `crates/ldgr-ffi/src/vault/tests.rs`, add a test: a vault whose committed migration standing is newer than `schema::MIGRATIONS`, with a hot rollback journal over a change that would have made it current (build it as kafkade-core's L29 test does); an unlock with repair allowed is refused as `StoreTooNew`, and afterwards the database matches the rolled-back state with nothing else written (no `key_header_state` raise, no key-check repair) (verified: a_rolled_back_library_is_judged_before_anything_changes passes, comparing contents)
- [x] T016 [US4] In `crates/ldgr-ffi/src/vault.rs` `open_store`, check `opened.header.standing(&schema::MIGRATIONS)` before any write, mapped per data-model.md "Error mapping" (`Standing` rows), and drop `Opened` unchanged on refusal (research R7) (verified: open_store checks standing before writing, replacing check_progress; no new refusal, plan Revisions 3)

**Checkpoint**: T015 passes; `interrupted_*` tests still pass.

---

## Phase 7: User Story 5 - The privacy cover covers every sheet (Priority: P3)

**Goal**: kafkade-core's cover replaces ldgr's on iOS (S12), with the lock still happening before content shows.

**Independent Test**: quickstart §4 (manual).

- [x] T017 [P] [US5] In `apps/ios/ldgr/Sources/LdgrApp.swift`, apply `coverScenesWhenInactive { … }` with ldgr's cover content to the `WindowGroup` root under `#if os(iOS)`; `handleScenePhase` keeps locking on background and return but no longer shows or hides a window; remove `PrivacyCover` from `apps/ios/ldgr/Sources/Services/ActivityMonitor.swift` and update its comment about the cover window (research R10) (verified: coverScenesWhenInactive applied once at the scene root under iOS; PrivacyCover removed; PrivacyTests cover test through CoverWindow passes)
- [x] T018 [US5] Run quickstart §4 on the iOS Simulator (a sheet covered in the app switcher; a screen recording of returning after the auto-lock limit shows no frame of ledger content); if a frame shows, restore `PrivacyCover` and record a plan revision (verified: recorded `ExportUITests/testLockAtReviewClosesTheSheet` on the iPhone 17 Simulator with auto-lock immediate and a sheet open; the leave snapshot is the cover, and 91 frames at 25 fps around the return show the cover then the unlock screen, no ledger content; `PrivacyCover` not restored; the owner glances at the app switcher)

---

## Phase 8: User Story 6 - ldgr keeps no copy of what kafkade-core now does (Priority: P3)

**Goal**: every remaining replacement in FR-007 and FR-009, and the pilot report (FR-011).

**Independent Test**: quickstart §3 searches find nothing.

- [x] T019 [P] [US6] In `apps/ios/ldgr/Sources/Services/VaultKeychain.swift`, drop the `exists` and `sweep` closures: `hasVaultKey` uses `store.exists` (`.exists` or `.notAvailableNow` count as there), and the reset sweep lists with `store.list(service:accessGroup:)` and deletes each name; in `apps/ios/ldgr/Sources/Services/KeychainManager.swift` remove `itemExists`, `accounts`, `deleteAll`, `deleteItem` and `silentContext` if unused, keeping the dormant server-credential functions; update `apps/ios/ldgrTests/AppTests.swift` (`doubleKeychain`, `Sweeps`) to the double's `exists` and `list` (research R9, S13) (verified: hasVaultKey through KeychainStore.exists, sweep through list plus delete; testVaultKeyExistsWithoutAPrompt passes)
- [x] T020 [P] [US6] Remove `LegacyCleanup`'s Keychain sweep (`removeLegacyKeychainItems` and its call in `run()`) from `apps/ios/ldgr/Sources/Services/LegacyCleanup.swift`, `KeychainManager.legacyAccounts` and `legacyAccountPrefixes`, and `testLegacyCleanupRemovesOldKeyItems` in `apps/ios/ldgrTests/AppTests.swift`; update the file's doc comment; the App Group cleanup stays (PD2: A) (verified: removeLegacyKeychainItems removed (PD2); only dormant server credentials use SecItem*)
- [x] T021 [US6] In `crates/ldgr-ffi/src/vault.rs`, compare recovery codes with `==` in `confirm_creation` and `confirm_new_code_in` instead of `display()` strings (S5) (verified: recovery codes compared with RecoveryCode ==)
- [x] T022 [P] [US6] In `crates/ldgr-core/src/crypto/passphrase.rs`, score `NewPassword::as_str()` with `zxcvbn` and remove ldgr's own normalization (and the `unicode-normalization` dependency from `crates/ldgr-core/Cargo.toml` if nothing else uses it) (S8); `cargo test -p ldgr-core --all-features crypto::passphrase` passes (verified: accepted passwords scored through NewPassword::as_str; refused ones keep the NFC count, plan Revisions 4; crypto::passphrase 7 passed)
- [x] T023 [US6] In `crates/ldgr-ffi/src/vault/tests.rs`, read hashing settings with `KeyHeader::password_settings()` where tests read header bytes (S4), and add each run's random keys to the interruption scans with `Interruption::secrets_from` in `interrupted_creation_after_every_step` and `interrupted_change_after_every_step` (S15) (verified: tests read password_settings(); run_keys feeds .secrets_from on three interruption runs; scan_for_keys removed)
- [x] T024 [P] [US6] Update `specs/003-shared-vault-pilot/pilot-report.md`: for S1–S19, what replaced ldgr's code in `v0.4.0` (S1, S2, S4, S5, S8, S9, S12, S13, S15, S17, S18, S19), what kafkade-core answered in its documentation (S7, S11, S14), what was fixed earlier (S6, S10, S16), and S3 open pending #358 (FR-011) (verified: pilot report gains a kafkade-core v0.4.0 S1–S19 table)

**Checkpoint**: quickstart §3 searches find nothing of ldgr's own.

---

## Phase 9: Polish & Cross-Cutting Concerns

- [x] T025 [P] Update `AGENTS.md` (Apple build invariants: the vault directory's files, the lease instead of `.create.lock` and `.open.lock`) and `docs/security/shared-vault.md` (files, locks, Face ID unlock verification, backups and exports skip the lease's file) (FR-010) (verified: AGENTS.md and shared-vault.md describe library.db.lease; docs/ldgr-architecture.md §4.3 updated; markdownlint 0 issues)
- [x] T026 Run the gating checks from quickstart §1, including `cargo deny --manifest-path crates/ldgr-ffi/Cargo.toml --locked check licenses`, `npx markdownlint-cli2` and `scripts/check-apple-artifacts.sh project` (verified: ldgr-core 774 passed, 1 ignored; ldgr-ffi 147 passed, 5 ignored; uniffi-bindgen ok; both clippy runs clean after three fixes; fmt clean; dormant crates 22 suites ok; cargo deny licenses ok; check-apple-artifacts.sh project ok)
- [x] T027 Run quickstart §2 on iOS Simulator and macOS: hosted tests and `VaultUITests`, `PrivacyUITests`, `ReportsUITests`, `AccountsUITests` (verified: iOS 56 hosted + 20 UI (Vault, Privacy, Reports, Accounts), macOS 54 hosted (1 skipped) + 18 UI, 0 failures)
- [x] T028 Run quickstart §3's searches and record them (SC-005) (verified: no OPEN_LOCK, CREATE_LOCK, OpenLease, CreationLock, PrivacyCover or current_exe; SecItem* only in KeychainManager's dormant server credentials; .open.lock/.create.lock only in the dated validation record docs/validations/apple-xcframework-sqlcipher.md)

---

## Completion rules

- Tick a task only after its check passes, and note the evidence on the task
  line, for example `- [x] T012 … (verified: cargo test -p core passed)`.
- If the implementation contradicts the plan, stop and propose a revision for
  the plan's "Revisions" section instead of changing the design silently.
- Follow the repository's Git policy. Never commit: when a phase of tasks is
  done, stage it and propose a commit as `/speckit-git-commit` describes.

## Phase N+1: Verification and documentation

- [x] TV01 Fill the plan's Verification table with each command, result, and evidence (verified: plan Verification table filled, all Pass)
- [x] TV02 Update directly related documentation and the changelog's Unreleased section (`Changed`: Face ID / Touch ID unlock now checks the vault's key header, so a changed header is refused and no longer asks for the master password first; `Security` if the maintainer prefers) (verified: CHANGELOG Unreleased `Changed` entry; `AGENTS.md` and `apps/ios/README.md` name `v0.4.0`; architecture §4.3 lists the lease)
- [x] TV03 Update the release contract or issue checklists only as far as the evidence supports (verified: docs/release-alpha.md needs no change (R-02/R-03 wording still holds); no issue checklist changed)

---

## Dependencies & Execution Order

### Phase Dependencies

- **Setup (T001–T002)** → **Foundational (T003–T005)** → stories
- **US1 (T006–T007)**: after Foundational
- **US2 (T008–T012)**: after Foundational; T008 before T009–T011
- **US3 (T013–T014)** and **US4 (T015–T016)**: after US2 (same file, `vault.rs`; the lease changes `unlock`)
- **US5 (T017–T018)**: after Foundational; independent of the Rust stories
- **US6**: T019, T020, T022, T024 after Foundational, in parallel with the Rust stories; T021 and T023 after US4 (same files)
- **Polish and verification**: after every story

### Parallel Opportunities

- T004 alongside T003 (Swift vs Rust)
- T017, T019, T020, T022 and T024 alongside the `vault.rs` stories (different files)
- T025 alongside T026

---

## Parallel Example

```text
Task: "T017 coverScenesWhenInactive in apps/ios/ldgr/Sources/LdgrApp.swift"
Task: "T019 VaultKeychain exists/list in apps/ios/ldgr/Sources/Services/VaultKeychain.swift"
Task: "T022 NewPassword::as_str in crates/ldgr-core/src/crypto/passphrase.rs"
Task: "T024 pilot report in specs/003-shared-vault-pilot/pilot-report.md"
```

---

## Implementation Strategy

### MVP First

1. Setup and Foundational: ldgr on `v0.4.0` with today's behaviour (T001–T005)
2. US1: confirm nothing changed (T006–T007); stage and propose a commit

### Incremental Delivery

1. US2 → the lease (the largest change)
2. US3 → Face ID verification
3. US4 → rollback judged in the same open
4. US5 and US6 → the cover, Keychain and the smaller replacements
5. Polish, verification, changelog; one pull request (research R1)

---

## Notes

- `vault.rs` tasks run in order; each leaves `cargo test -p ldgr-ffi vault` green.
- Before Mac UI tests, check `ps` for other projects' `xcodebuild` UI runs; use an idle simulator for iOS.
