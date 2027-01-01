# Implementation Plan: Adopt kafkade-core v0.4.0

**Branch**: `007-kafkade-core-v0-4-0` | **Date**: 2026-12-31 | **Spec**: [spec.md](spec.md)

**Input**: Feature specification from `specs/007-kafkade-core-v0-4-0/spec.md` (accepted 2026-12-31, D1–D3: A)

## Summary

Move ldgr's Rust and Swift dependencies on kafkade-core from `v0.3.0` to `v0.4.0` in one pull request, adapt to its
breaking changes, and replace ldgr's own code with kafkade-core's where `v0.4.0` now provides it: the library lease
instead of `.open.lock` and `.create.lock`, `KeyHeader::verify` for Face ID unlock, the opening's header for judging a
rolled-back library, `present` and `folder` for the vault folder, `KeychainStore.exists` and `list`, the shared
privacy cover on iOS, constant-time recovery-code comparison, the normalized password for scoring, and the shared
test helpers. Header changes serialize through the library's write lock instead of `.create.lock`. The FFI and
`LdgrSwift` API don't change. See [research.md](research.md).

## Technical Context

**Language/Version**: Rust 1.100.1 (edition 2024, MSRV 1.95); Swift 6 / SwiftUI, Xcode 26

**Primary Dependencies**: kafkade-core `v0.4.0` (`kafkade-crypt`, `kafkade-store`, `kafkade-testkit`; `KafkadeKit`:
`KafkadeKeychain`, `KafkadeProtection`, `KafkadeTestSupport`), `rusqlite` 0.44 with SQLCipher

**Storage**: SQLCipher library through `kafkade-store`; vault format version 0, no byte changes

**Testing**: `cargo test` (vault tests with second processes and interruption runs), `swift test`, XCTest hosted and
UI tests on iOS Simulator and macOS

**Target Platform**: iOS 26 and macOS 26

**Project Type**: mobile and desktop app over a shared Rust core

**Performance Goals**: unlock time unchanged (one extra MAC check for Face ID unlock, microseconds)

**Constraints**: no key material in errors or logs; nothing written before a refusal after a rollback (row L29);
`ldgr-core` free of platform I/O

**Scale/Scope**: about 10 files in `crates/ldgr-ffi`, `crates/ldgr-core`, `apps/ios`; docs and the pilot report

## Constitution Check

*GATE: Must pass before Phase 0 research. Re-check after Phase 1 design.*

| Principle (`.specify/memory/constitution.md`, AGENTS.md) | How this plan meets it | Status |
| --- | --- | --- |
| I. AGENTS.md governs | Spec Kit feature: keys, store and Keychain custody (Spec-Driven Workflow); "Where kafkade-core implements something, use it and remove ldgr's own" | Pass |
| II. Product truth and scope | R-01, R-02, R-03, N-02, N-03, N-12; kafkade-core Phase 1 (ADR-016), not paused | Pass |
| III. Approval gates | Spec accepted 2026-12-31; this plan awaits approval, with PD1 and PD2 below; implementation needs its own | Pass |
| IV. Evidence over claims | Verification table per FR and SC; the cover's no-flash check is a recorded manual step | Pass |
| V. Git and tracker boundaries | Agents stage and propose commits; kafkade-core's own records are updated there, not here | Pass |
| VI. Specs are not releases | One `Changed` entry under `Unreleased` (Face ID unlock checks the key header) | Pass |
| Key Hierarchy (Crypto) | Every key operation stays kafkade-crypt's; ldgr's own copies (code comparison, normalization) go | Pass |
| Apple build invariants | Store safety (R-03): lease taken before unlocking; reset still explicit, locked and exclusive; files removed by exact name | Pass |
| Conventions: UniFFI / Swift | FFI unchanged; panic guard unchanged | Pass |
| CI / Infrastructure | No workflow change; aggregate `CI` untouched. `deny.toml` has no `[sources]` section, and CI runs only `check licenses`, so the tag change needs nothing there; kafkade-core's recommended source rule is a separate hardening step | Pass |

Re-checked after Phase 1 design: no change.

## Project Structure

### Documentation (this feature)

```text
specs/007-kafkade-core-v0-4-0/
├── spec.md
├── plan.md              # this file
├── research.md          # R1–R12
├── data-model.md        # vault folder, lease per operation, error mapping
├── quickstart.md
├── contracts/
│   └── boundaries.md
├── checklists/
│   └── requirements.md
└── tasks.md             # /speckit-tasks
```

### Source Code (repository root)

```text
Cargo.toml, Cargo.lock                              # kafkade-* tag v0.4.0
crates/ldgr-ffi/src/vault.rs                        # lease, verify, standing, present/folder, header-change transaction
crates/ldgr-ffi/src/vault/tests.rs                  # child processes, interruption secrets, password settings
crates/ldgr-ffi/src/lib.rs                          # error mapping, session lease type
crates/ldgr-core/src/crypto/passphrase.rs           # NewPassword::as_str
apps/ios/project.yml (+ committed Package.resolved) # KafkadeKit exactVersion 0.4.0
apps/ios/ldgr/Sources/Services/VaultKeychain.swift, KeychainManager.swift, LegacyCleanup.swift
apps/ios/ldgr/Sources/LdgrApp.swift, Services/ActivityMonitor.swift (PrivacyCover)
apps/ios/ldgrTests/AppTests.swift                   # Keychain double, FolderInspection
AGENTS.md, docs/security/shared-vault.md, specs/003-shared-vault-pilot/pilot-report.md, CHANGELOG.md
```

**Structure Decision**: the existing layout; no new modules.

## Complexity Tracking

No violations.

## Architecture decisions

- None. Adopting kafkade-core's shared code is ADR-016's decision; the header-change serialization (research R3) is
  local to `vault.rs`.

## Decisions for the maintainer

### PD1: Face ID unlock when nothing is remembered yet

- **Today**: a vault-key unlock with no remembered revision is refused with "unlock with your master password once to
  use device unlock again", because the header couldn't be proven with the vault key alone (S1).
- **Options**: A: drop that refusal; `KeyHeader::verify` proves the header, so the revision is pinned at that unlock.
  B: keep it.
- **Recommendation**: A. The refusal existed only because of S1, which `v0.4.0` fixes.
- **Status**: Decided 2026-12-31: A (maintainer accepted the recommendation)

### PD2: `LegacyCleanup`'s Keychain sweep

- **Today**: at every launch, it deletes Keychain items of earlier builds, found by listing every ldgr item.
- **Options**: A: remove the sweep (no real-world installs of earlier builds; no code for old data). B: port it to
  `KeychainStore.list`.
- **Recommendation**: A. The App Group part of `LegacyCleanup` is out of scope here.
- **Status**: Decided 2026-12-31: A (maintainer accepted the recommendation)

## Data, security, and recovery design *(mandatory)*

- **Migrations and compatibility**: none. Vault format version 0, no byte changes; the working-store schema and
  migration set are unchanged. New empty file `library.db.lease`; `.create.lock` and `.open.lock` are no longer
  written and old copies are ignored.
- **Failure and interruption handling**: the lease is released when the process ends, so a crash never locks a vault
  out. A refusal after a rollback writes nothing (research R7). A header change interrupted at any point leaves the
  old or the new header, as today; the write transaction only replaces the lock file.
- **Security boundaries**: Face ID unlock gains the header's MAC check (research R6); rollback checks (K5) are
  unchanged and now also pin on Face ID unlock. Recovery codes compare in constant time. Errors carry no SQL text
  (kafkade-core) and no key material.
- **Unchanged guarantees**: the key hierarchy and Keychain custody (device-only, `userPresence` with passcode); reset
  remains explicit, locked and exclusive, removing files by exact name; backups and exports skip every coordination
  file; the FFI surface and panic guard.

## Verification *(mandatory)*

| Criterion | Command or procedure | Result | Evidence |
| --- | --- | --- | --- |
| FR-001 | `Cargo.toml`/`Cargo.lock` and `project.yml`/`Package.resolved` at `v0.4.0`; `cargo deny … check licenses` | Pass | Cargo.lock kafkade-* at `cc5f892` (tag `v0.4.0`); `Package.resolved` 0.4.0 at `cc5f892`, kept by `xcodegen generate`; `cargo deny` licenses ok |
| FR-002 | Vault tests (`cargo test -p ldgr-ffi vault`), hosted vault tests, `VaultUITests` on iOS and macOS | Pass | `cargo test -p ldgr-ffi` 147 passed, 5 ignored; hosted tests iOS 56/0 failures, macOS 54 (1 skipped)/0; `VaultUITests` pass on both |
| FR-003 | `cargo test -p ldgr-ffi vault` busy and error-mapping cases | Pass | `store_failures_map_by_category`, `refusal_l15_busy`, `only_confirmed_damage_routes_to_reset` pass; `WrongKeyOrDamaged` stays `StoreUnreadable` (Revisions 1) |
| FR-004 | Two-process tests with `kafkade_testkit::child`; quickstart §3 search | Pass | `another_process_holding_the_vault_keeps_it`, `two_handles_share_the_vault_and_its_changes` pass through `kafkade_testkit::child`; §3 finds no `.open.lock`/`.create.lock` code |
| FR-005 | Vault-key unlock tests: altered header, another vault's header, newer header | Pass | `biometric_unlock_verifies_and_raises_remembered` (newer header raised; another vault's key refused), `biometric_unlock_refuses_a_changed_or_foreign_header`, `biometric_unlock_with_nothing_remembered_pins_the_header` pass; refusal is `InvalidPassword` (Revisions 2) |
| FR-006 | Hot-journal test over a library newer once rolled back | Pass | `a_rolled_back_library_is_judged_before_anything_changes` passes (contents compared, Revisions 3) |
| FR-007 | Hosted Keychain tests with `KeychainDouble`; quickstart §3 search | Pass | Hosted `testVaultKeyExistsWithoutAPrompt` and the reset sweep through `list` pass on iOS and macOS; `SecItem*` only in the dormant server credentials |
| FR-008 | Quickstart §4 (manual, Simulator) | Pass | Recorded `ExportUITests/testLockAtReviewClosesTheSheet` on iOS 26 Simulator (iPhone 17), auto-lock immediate, sheet open: the leave snapshot is the cover and 91 frames at 25 fps around the return show the cover then the unlock screen, no ledger content. The app switcher itself is for the owner to glance at |
| FR-009 | Quickstart §3 searches; tests using `password_settings`, `child`, `secrets_from` | Pass | §3 searches clean; tests use `password_settings`, `child`, `secrets_from`; S8 only for accepted passwords (Revisions 4) |
| FR-010 | T011's reset test (the lease's file remains); `docs/security/shared-vault.md` and `AGENTS.md` list it among files backups and exports skip (T025). No backup exists yet, and export doesn't read the vault folder | Pass | `reset_is_explicit_and_refused_while_the_vault_is_open` leaves only `library.db.lease`; `AGENTS.md`, `shared-vault.md`, architecture §4.3 list it |
| FR-011 | Pilot report updated | Pass | `specs/003-shared-vault-pilot/pilot-report.md` §kafkade-core v0.4.0, S1–S19 |
| SC-001 | Gating checks; hosted and UI suites on iOS and macOS | Pass | core 774 passed; ffi 147; both clippy runs and fmt clean; dormant 22 suites ok; `check-apple-artifacts.sh project` ok; markdownlint 0; iOS 56 hosted + 20 UI, macOS 54 hosted + 18 UI, 0 failures |
| SC-002 | Two-process reset and create tests, files byte-identical | Pass | `another_process_holding_the_vault_keeps_it`: reset and create refused, folder snapshots equal |
| SC-003 | Vault-key unlock tests | Pass | The three `biometric_unlock_*` tests |
| SC-004 | Rollback test | Pass | `a_rolled_back_library_is_judged_before_anything_changes` |
| SC-005 | Quickstart §3 | Pass | §3: no matches apart from dormant server credentials and the dated `docs/validations/apple-xcframework-sqlcipher.md` |
| SC-006 | Pilot report | Pass | Pilot report S1–S19 table |

## Revisions

### 2026-12-31 — during implementation

1. **`WrongKeyOrDamaged` keeps `StoreUnreadable`.** Research R8 first mapped it like `ProbablyWrongKey`. It isn't new
   in `v0.4.0`, and spec 004 maps it to `StoreUnreadable` on purpose: without a key check, a wrong key and damage
   can't be told apart, so ldgr must not say "wrong password" (`refusal_l9_wrong_key_or_damage`,
   `only_confirmed_damage_routes_to_reset`). R8 and the data model are corrected.
2. **A failed `KeyHeader::verify` is `InvalidPassword`, not `StoreDamaged`.** `verify` fails alike for a changed
   header and for a stored key that isn't this vault's. `StoreDamaged` would send a stale key to the reset screen;
   `InvalidPassword` makes the app forget the key and ask for the password, whose unlock then refuses a changed header
   as today. This matches FR-005 ("refuse … like a password unlock"); spec User Story 3 scenario 1 ("refused as
   damaged") should read "refused, and the app asks for the password"; the maintainer accepted it on 2027-01-01 and the spec
   now says so.
   `refusal_l9_wrong_key_or_damage` now reaches the store's wrong-key-or-damage case with this vault's header over
   another vault's database, since another vault's key is now caught at the header.
3. **The rollback judgement replaces ldgr's own read; it adds no new refusal.** `open_store` already refused a newer or
   foreign library through `schema::check_progress` before any write, so S9's exposure was only the journal repair
   inside `open`, which row L29 now makes the only change. T016 replaces that read with `opened.header.standing`, the
   header the store read in the same open after any rollback (FR-009). `a_rolled_back_library_is_judged_before_anything_changes`
   passes with either, so it guards the behaviour rather than proving the change; SQLCipher's fresh IV per page write
   means it compares the library's contents, not its bytes.
4. **S8 is used only for accepted passwords.** `NewPassword::as_str` exists only when the format accepts a password;
   a refused one (too short or too long) still needs its hint counted in NFC characters
   (`length_is_counted_after_nfc`), so `check_passphrase` keeps its own NFC pass for that case and
   `unicode-normalization` stays.
5. **A header change left pending is discarded only under the exclusive lease.** `.create.lock` used to stop an
   unlock from deleting `library.khdr.pending` while another session's change was about to rename it. Now an unlock
   first tries the exclusive lease without waiting: if it gets it, nothing else has the vault open and it may discard
   the pending file (and repair); if not, it takes the shared lease and leaves the file, which is then another
   session's change in flight.

## Approval

| Date | Gate | Decision |
| --- | --- | --- |
| 2026-12-31 | Plan | Accepted by the maintainer as written, with PD1: A and PD2: A. Implementation not yet authorized. |
| 2026-12-31 | Implementation | Authorized by the maintainer by running /speckit-implement after accepting the plan: all phases |
