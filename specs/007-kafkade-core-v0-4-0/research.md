# Research: Adopt kafkade-core v0.4.0

Spec: [spec.md](spec.md) (accepted 2026-12-31, D1–D3: A). API facts are from kafkade-core at tag `v0.4.0`
(`cc5f892`); ldgr facts from `main` at `abee23a`.

## R1: One version everywhere, one pull request

- **Decision**: move `kafkade-crypt`, `kafkade-store`, `kafkade-testkit` (`Cargo.toml`, tag `v0.4.0`) and
  `KafkadeKit` (`apps/ios/project.yml`, `exactVersion: 0.4.0`) together, commit `Cargo.lock` and the project's
  `Package.resolved`, and land the move and the replacements in one pull request, in phased commits. Committing
  `Package.resolved` is new for ldgr (specs 003 and 004 didn't): it lives in the ignored `ldgr.xcodeproj`, so it's
  tracked with `git add -f` as kafkade-core's conventions say; `scripts/check-apple-artifacts.sh` reads only
  `project.pbxproj`, so nothing refuses it.
- **Rationale**: kafkade-core's rule is the same version for Rust and Swift; the Swift breaking changes
  (`KeychainStore` requirements) and the Rust ones land together anyway, and spec 004 did the same.
- **Alternatives considered**: two pull requests (version, then replacements): the first would have to write
  throwaway adapters for ldgr's lock files and Keychain queries.

## R2: The lease replaces `.open.lock` and `.create.lock`

- **Decision**: `Lease::shared(db, WAIT)` for the session (taken before reading the header, held until lock, as
  `OpenLease::shared` is now); `Lease::exclusive(db, Duration::ZERO)` for reset (busy → today's "open elsewhere"
  conflict); `Lease::exclusive(db, WAIT)` for creation and for an unlock that may repair a journal. `WAIT` is 5 s,
  ldgr's `busy_timeout`. `LeaseError::Busy` maps to `StoreBusy` (open, create) or the reset conflict;
  `LeaseError::File(_)` to today's `IoError`.
- **Repair**: the open that may repair runs under the exclusive lease; after `finish_open` ldgr takes the shared lease
  and drops the exclusive one. A lease can't be downgraded in place, so there is a moment with no lease; a reset
  in another process in that moment would still find the database open in SQLite. Accepted: it needs a person to
  reset in another window within milliseconds of agreeing to a repair here, and SQLite's own locks still protect the
  data.
- **Rationale**: kafkade-core's conventions: exclusive to inspect, create, repair or remove; shared while open; taken
  before unlocking, since it needs no key.
- **Alternatives considered**: keeping `.open.lock` beside the lease for one release (D2: no).

## R3: Header changes serialize through the library's write lock

- **Decision**: `commit_header_change` runs its read, check, write, rename and raise inside one immediate write
  transaction on the session connection (`BEGIN IMMEDIATE`, `busy_timeout` 5 s), instead of `.create.lock`.
  `raise_remembered` is split: `raise_remembered_in(&Transaction, …)` does the read, compare and write inside a
  transaction the caller holds; `raise_remembered(&Connection, …)` keeps opening its own for the unlock path. (SQLite
  refuses a transaction inside another, and `raise_remembered` opens one today.)
- **Rationale**: the session already holds the shared lease, and an exclusive lease from the same process would
  conflict with it. A database write lock is held by one connection at a time across processes, and
  `raise_remembered` already writes inside it, so two windows changing the password one after the other still build
  on each other (`check_builds_on`).
- **Alternatives considered**: keeping `.create.lock` for header changes only: a second ldgr lock file, which FR-004
  removes.

## R4: `.create.pending` stays

- **Decision**: keep `.create.pending`. It isn't a lock: it proves that database files without `library.khdr` were
  left by ldgr's own interrupted creation (classified as empty), not an orphan store (S6, spec 004).
- **Rationale**: kafkade-store can't know when ldgr's creation is finished (the header is written after the database).
- **Alternatives considered**: inferring it from `present()`: can't tell an interrupted creation from an orphan.

## R5: Classifying and cleaning the folder

- **Decision**: `classify` uses `kafkade_store::present(db)` for the library's files instead of `library_files()`
  existence checks (S17); `named_leftovers` and reset use `kafkade_store::folder(db)`: the store's library files and
  leftovers as named, plus names in `other` that ldgr recognises as its own (`is_ldgr_leftover`, `library.khdr`,
  `.create.pending`, vault v1 names) (S19). The lease's file is never removed. `classify` takes no lease: it's
  advisory, and opening checks again.
- **Rationale**: the store names its own files; app files are `Other` by design, so ldgr keeps naming its own.

## R6: Face ID unlock verifies the header (S1)

- **Decision**: for `Credential::VaultKey`, call `header.verify(&vault_key, &app)` before opening. `UnlockFailed`
  maps to `InvalidPassword`: it can't tell a changed header from a stored key that isn't this vault's, and the
  password unlock that follows refuses a changed header (plan Revisions item 2). After it
  verifies, the header counts as proven: the remembered revision is raised to it exactly as for a password unlock.
- **Consequence**: the refusal "unlock with your master password once to use device unlock again" (a vault key with
  nothing remembered) is no longer needed; the header is now proven. Maintainer decision PD1 in the plan.
- **Rationale**: `verify` checks the header's MAC with the vault key and refuses another app or key; rollback is still
  caught by `check_not_older` against the Keychain and database copies.

## R7: A rolled-back library is judged in the same open (S9)

- **Decision**: in `open_store`, before any write (`raise_remembered`, key-check repair, migrations), check
  `opened.header.standing(&schema::MIGRATIONS)`: `Newer` → `StoreTooNew`; `AnotherSet`, `UnmarkedNotEmpty`,
  `UnmarkedNumbered` and `NotStarted` → `StoreUnreadable` (as today); then drop `Opened` unchanged.
- **Rationale**: row L29: a refusal after a rollback leaves only the rollback, provided the app writes nothing before
  refusing.

## R8: Errors (D3)

- **Decision**: exhaustive matches. `OpenError::Busy` and `StoreError::Busy { .. }` → `StoreBusy`;
  `OpenError::Database(f)` and `StoreError::{Database, StepFailed}` by `f.category()`: `Damaged` → `StoreDamaged`,
  `ReadOnly`, `OutOfSpace`, `Io` → today's retryable `IoError` text, `Other` → today's mapping. Other `OpenError`
  variants (`NotFound`, `NotEncrypted`, `WrongKeyOrDamaged`, `KeyCheckFine`) keep today's fallback
  (`StoreUnreadable`); `WrongKeyOrDamaged` stays there on purpose (plan Revisions 2026-12-31, item 1).
- **Rationale**: D3 A: no new messages; busy is now reliable.

## R9: Keychain through `KeychainStore.exists` and `list` (S13)

- **Decision**: `VaultKeychain` drops its `exists` and `sweep` closures: `hasVaultKey` uses `store.exists(item)`
  (`.exists` or `.notAvailableNow` → there, as `errSecInteractionNotAllowed` is now); the reset sweep is
  `store.list(service:accessGroup:)` then `store.delete` for each name. `KeychainManager.itemExists`, `accounts`,
  `deleteAll` and `deleteItem` go; its dormant server-credential functions stay.
- **`LegacyCleanup`'s Keychain sweep** deletes earlier builds' items through `accounts()`. ldgr has no real users and
  keeps no code for old data, so the plan removes that sweep instead of porting it (maintainer decision PD2). The App
  Group cleanup in the same file is out of scope.
- **Test doubles**: any `KeychainStore` conformer in `ldgrTests` or `LdgrSwiftTests` adds `exists` and `list`, or uses
  kafkade-core's `KeychainDouble`.

## R10: The shared cover (S12), iOS only

- **Decision**: apply `coverScenesWhenInactive { … }` once to the `WindowGroup`'s root view under `#if os(iOS)`, with
  ldgr's cover content, and remove `PrivacyCover`. `handleScenePhase` keeps locking (background and return) and stops
  showing or hiding a window.
- **Risk**: ldgr locks before uncovering today. The shared cover hides in its own `onChange(of: scenePhase)`, and
  SwiftUI doesn't promise the order of two `onChange` handlers, so content could show for a frame before the lock
  replaces it. Checked by a screen recording on the Simulator (quickstart §4). If a frame shows, the fallback is to
  keep `PrivacyCover`, recorded as a plan revision.
- **Mac**: the modifier falls back to `coverWhenInactive` there, which ldgr doesn't use today; applying it only on iOS
  keeps the Mac unchanged.

## R11: Passwords, codes and tests

- **Decision**: `passphrase::new_password` scores `NewPassword::as_str()` with `zxcvbn` and drops its own NFC pass
  (S8); recovery codes compare with `==` (`RecoveryCode: PartialEq`, constant time) (S5); tests read hashing
  settings with `KeyHeader::password_settings()` (S4), use `kafkade_testkit::child::{start, role}` for second
  processes (S18), and `Interruption::secrets_from` to add each run's random keys to the scan (S15).

## R12: rusqlite default features, `FileProtector.inspect`, `FaceID.none`

- **Decision**: no change needed: ldgr never calls `prepare_cached` and builds `rusqlite` with its own features;
  `FaceID.none` isn't used; `FileProtector.inspect` is used only in `AppTests` and gets the `FolderInspection` cases.
