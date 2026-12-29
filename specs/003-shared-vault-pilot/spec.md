# Feature Specification: Adopt kafkade-core's Protected key header and safe store (Phase 1 pilot)

**Feature Branch**: `003-shared-vault-pilot`

**Created**: 2026-12-27

**Status**: Accepted

**Input**: User description: "#455"

ldgr is kafkade-core's pilot for the **Protected** key policy
([Phase 1](https://github.com/kafkade/kafkade-core/blob/main/docs/roadmap.md#phase-1-storage-and-keys)). This spec
moves ldgr's vault from its own format to the shared one, through kafkade-core's `v0.2.0` release, as
[ADR-016](../../docs/adr/016-adopt-shared-kafkade-vault-format.md) decided. The
[vault format](https://github.com/kafkade/kafkade-core/blob/main/docs/vault-format.md) is the contract: this spec
links to it and doesn't restate its byte layouts. Where the two disagree, the vault format wins.

A requirement that rests on an open decision names it, such as (D1). Rows such as K2 or L7 are the format's
[records that must be refused](https://github.com/kafkade/kafkade-core/blob/main/docs/vault-format.md#records-that-must-be-refused).

Words used here:

- **Library**: the person's encrypted ledger on this device: the database, its key check and the key header.
  ldgr's screens keep calling it the vault.
- **Vault key**: the secret that the password or the recovery code unlocks. Every other key in the library comes
  from it.
- **Key header**: the small record that holds the vault key, wrapped once for the password and once for the
  recovery code ([key header](https://github.com/kafkade/kafkade-core/blob/main/docs/vault-format.md#protected-the-key-header)).
- **Recovery code**: the shared 30-character code with a typo check
  ([the code](https://github.com/kafkade/kafkade-core/blob/main/docs/vault-format.md#the-code)). It replaces
  ldgr's 52-character recovery key.
- **Key check**: a small hint beside the database that helps tell a wrong key from a damaged file
  ([local library](https://github.com/kafkade/kafkade-core/blob/main/docs/vault-format.md#local-library)).
- **Remembered revision**: the highest key-header revision and its commit that this device has seen, kept so an
  older header is refused.

## User Scenarios & Testing *(mandatory)*

### User Story 1 - Create a ledger and unlock it (Priority: P1)

A person installs ldgr, chooses a master password, writes down the recovery code, and types it back. ldgr makes
the library with the shared format. Later they unlock it with the password, or with Face ID or Touch ID.

**Why this priority**: Nothing else in ldgr works without a library, and this is the first app to prove the
Protected policy through shared code (J1, R-01, R-02).

**Independent Test**: On iPhone Simulator and on the Mac, create a ledger with a made-up password, lock it, and
unlock it with the password and with the biometric fallback the test can drive. Inspect the files the app made.

**Acceptance Scenarios**:

1. **Given** a new install, **When** the person enters a password that passes ldgr's strength policy, **Then**
   ldgr shows a 30-character recovery code in six groups, once, and nothing is saved yet.
2. **Given** the code on screen, **When** the person types it back correctly, in small letters or with spaces
   or dashes, **Then** the library is created and opens empty, ready for accounts.
3. **Given** the code on screen, **When** the person types it back with one wrong character, **Then** ldgr says
   there is a typing error and nothing is saved (C1).
4. **Given** the code on screen, **When** the person leaves the screen, locks the app or quits before
   confirming, **Then** nothing is saved and the next launch starts creation again.
5. **Given** a password under 12 characters, or one the strength policy rejects, **When** it is entered,
   **Then** it is refused with the reason, before any key is made.
6. **Given** a created library, **When** the app relaunches and the person types the password, **Then** the
   ledger opens with its data.
7. **Given** a created library with Face ID or Touch ID turned on, **When** the app relaunches, **Then** the
   ledger opens after the biometric check, and the password is never stored.
8. **Given** a wrong password, **When** the person tries to unlock, **Then** ldgr says the password is wrong,
   opens nothing, and changes no file (K2).

---

### User Story 2 - Recover with the code on this device (Priority: P1)

A person who forgot the master password types the recovery code. ldgr opens the library with it and asks for a
new password, which replaces only the password slot.

**Why this priority**: Today ldgr shows a recovery key at creation but nothing in the app opens a vault with it,
so a forgotten password loses the ledger. Phase 1 covers the whole life of a key, recovery included (D1).

**Independent Test**: Create a library, lock it, recover with its code, set a new password, then check that the
new password opens it, the old one doesn't, and the code still does.

**Acceptance Scenarios**:

1. **Given** a locked library, **When** the person chooses to use the recovery code and types it, **Then** the
   library opens and ldgr asks for a new master password before showing the ledger.
2. **Given** the new password, **When** it is confirmed, **Then** the old password no longer opens the library,
   the recovery code still does, and Face ID or Touch ID still works.
3. **Given** a code with a typo, the wrong length, a `U`, or a newer code version, **When** it is typed,
   **Then** ldgr shows the matching message ("typing error", "check the code", "needs a newer version of ldgr"),
   and nothing changes (C1 to C3).
4. **Given** a valid code from another ldgr library, or an older code after a new one was made, **When** it is
   typed, **Then** ldgr says the code doesn't open this ledger (C4, C8).

---

### User Story 3 - Change the password or make a new recovery code (Priority: P2)

From Settings, a person who has unlocked the ledger sets a new master password, or makes a new recovery code.
Each replaces only its own slot of the key header.

**Why this priority**: A password or code someone else may have seen needs replacing. It completes the life of a
key that Phase 1 proves, after creation and recovery (D1).

**Independent Test**: Change the password, then make a new code, and check which credentials open the library
after each step.

**Acceptance Scenarios**:

1. **Given** an unlocked ledger, **When** the person types the current password and a new one that passes the
   policy, **Then** only the new password opens the library from then on, and the recovery code is unchanged.
2. **Given** an unlocked ledger, **When** the person types the current password and asks for a new code,
   **Then** ldgr shows the new code once, and saves it only after it is typed back. The old code stops opening
   the library (C8).
3. **Given** a new code was made, **When** ldgr confirms it, **Then** it says plainly that someone who saw the
   old code could still open older copies of the ledger, and that a new code doesn't change the key.
4. **Given** the app is quit or the device restarts at any moment during a change, **When** ldgr next opens,
   **Then** either the old or the new password and code work, never neither, and no half-made header is used.

---

### User Story 4 - A ledger that can't be opened is never replaced (Priority: P1)

When the library can't be opened, ldgr tells the person why, as precisely as the key check allows, and never
creates, empties or replaces it unless the person asks to reset.

**Why this priority**: This is the shared safeguard against losing a ledger because of a misleading failure
(R-03, [safe opening](https://github.com/kafkade/kafkade-core/blob/main/docs/design.md#safe-opening)).

**Independent Test**: Build each local-library refusal case from made-up data, launch ldgr on it, and check the
message and that no file changed.

**Acceptance Scenarios**:

1. **Given** a database whose first page was damaged and a key check that matches, **When** ldgr opens it,
   **Then** it says the ledger is probably damaged, keeps the file, and offers only an explicit reset (L8).
2. **Given** a database that opens and a key check that is missing or doesn't match, **When** ldgr opens it,
   **Then** the ledger opens and ldgr repairs the key check (L10).
3. **Given** a journal that must be repaired before the database can be read, **When** ldgr opens it, **Then**
   it asks the person first, and repairs only if they agree and the key check matches (L12 to L14).
4. **Given** a key header or key check with a newer version, **When** ldgr reads it, **Then** it says a newer
   version of ldgr is needed and leaves the file alone (K10, L11).
5. **Given** a vault made by an earlier ldgr build (vault v1), **When** ldgr launches, **Then** it says the
   ledger was made by an earlier build and can't be opened, offers an explicit reset, and changes no file
   (R-03).
6. **Given** a header older than the device's remembered revision, or the same revision with another commit,
   **When** ldgr reads it, **Then** it refuses it as rolled back and opens nothing (K5).
7. **Given** any of these states, **When** the person confirms a reset, **Then** ldgr deletes the library's
   files and its Keychain items, and starts creation again.

---

### User Story 5 - Measure password hashing and report back (Priority: P2)

The maintainer runs ldgr on the slowest iPhone that iOS 26 supports and on a Mac, measures how long unlocking
takes at ldgr's Argon2id settings, and reports the timings and any special cases to kafkade-core.

**Why this priority**: The format's lower limits stay provisional until this measurement
([kafkade-core spec 004 D2](https://github.com/kafkade/kafkade-core/blob/main/specs/004-crypt-keys/spec.md#d2-the-provisional-password-hashing-limits)),
and Phase 1's stop and check (kafkade/kafkade-core#25) needs the pilot's findings.

**Independent Test**: Follow the measurement procedure on each device and compare the recorded numbers with
the report filed in kafkade-core.

**Acceptance Scenarios**:

1. **Given** a release build on the slowest supported iPhone, **When** the procedure is run, **Then** it records
   the median and the slowest of 10 password unlocks and of 10 creations, and the peak memory.
2. **Given** the measurement and every special case found during this work, **When** they are reported,
   **Then** kafkade-core has an issue or comment for each, linked from #455.

---

### Edge Cases

- The device runs out of memory during password hashing: unlocking fails with a message, and nothing changes.
- Face ID or Touch ID is turned off, re-enrolled or no longer matches: the biometric item no longer opens, and
  the password or the code still does. ldgr offers to turn biometric unlock on again after a password unlock.
- The person locks the app (or it auto-locks) during recovery or a change: the step in progress is discarded,
  and the old state remains.
- Two windows on the Mac: both use the one open library. A second process holding it gets "busy" (L15).
- The system's secure random source fails: creation and changes stop with an error, and nothing is saved.
- The remembered revision in the database and the one in the Keychain differ after a crash: the higher one
  counts and the other is repaired from it.
- The Keychain item for the remembered revision is missing (for example after the app was reinstalled while
  files remained): ldgr uses the one in the database and saves it again.
- A password with letters in a decomposed Unicode form: it unlocks the same as the composed form, because the
  format normalizes it.
- A password over 1,024 bytes: refused.

## Requirements *(mandatory)*

### Functional Requirements

#### Shared code

- **FR-001**: ldgr MUST create, read and unlock its key header, recovery code, database key and key check only
  through kafkade-core's `v0.2.0` release (`kafkade-crypt`), and MUST NOT copy or reimplement any part of the
  shared format.
- **FR-002**: ldgr MUST create and open the library's database only through kafkade-core's safe opening
  (`kafkade-store`), on SQLCipher 4 with a raw key, using Apple's CommonCrypto provider on Apple platforms.
- **FR-003**: The shipped app MUST NOT be able to create or open an ldgr vault v1, a plaintext store, or any
  other earlier format. It keeps no import, carry-over or compatibility path for them (ADR-016).
- **FR-004**: Wherever kafkade-core implements something ldgr also does, ldgr MUST use kafkade-core's
  implementation and remove its own, even where ldgr's differs. This covers what `v0.2.0` ships (keys, the
  recovery code, the key check, safe opening with its guards and "busy" result, and the migration runner) and,
  within this spec, any later kafkade-core release ldgr adopts. ldgr keeps its own only where kafkade-core has
  nothing yet (D5), and policy the format leaves to the app, such as the stronger password rule (FR-006).
- **FR-005**: The working-store schema MUST be applied as decided in D2.

#### Creating

- **FR-006**: Creating MUST check the password against ldgr's strength policy (at least 12 characters and a
  `zxcvbn` score of at least 3, ADR-013 §4) and the format's rules (normalized, at most 1,024 bytes) before
  any key is made.
- **FR-007**: Creating MUST show the recovery code once, and save nothing until it is typed back correctly.
  The code MUST NOT be copied to the clipboard or offered to the share sheet by default (R-01).
- **FR-008**: Creating MUST be all or nothing: an interruption at any moment leaves either no library, or a
  complete one that opens with the password and the code.
- **FR-009**: Creating MUST use the Argon2id settings decided in D3, within the format's limits.

#### Unlocking and recovering

- **FR-010**: The password MUST unlock the library; a wrong password MUST give one message that doesn't say
  which check failed (K2 to K4).
- **FR-011**: Face ID or Touch ID MUST unlock through a device-only Keychain item that requires the current
  biometric set or the device passcode, and the password MUST never be stored (ADR-012 D-05).
- **FR-012**: The recovery code MUST unlock the library on this device, with the format's four results for a
  typed code (C1 to C4, C8), and MUST then require a new master password before the ledger is shown (D1).
- **FR-013**: Header settings outside the format's limits MUST be refused before any password hashing (K1).
- **FR-014**: The device MUST remember the highest key-header revision and its commit, in the database and in a
  device-only Keychain item, and MUST refuse an older header or the same revision with another commit (K5).
- **FR-015**: Locking MUST discard any step in progress, close the library and clear keys, as R-02 requires.

#### Changing

- **FR-016**: Setting a new password and making a new recovery code MUST each replace only its own slot, raise
  the revision, and require the current password first (D1).
- **FR-017**: A new recovery code MUST be shown once and saved only after it is typed back. ldgr MUST then say
  that older copies still open with the old code and that a new code doesn't change the key.
- **FR-018**: A change MUST count only when the new header replaces the old one on the device in one atomic
  step. A leftover pending header MUST be discarded, and the remembered revision raised to match the current
  header ([changing them, Protected](https://github.com/kafkade/kafkade-core/blob/main/docs/vault-format.md#changing-them-protected),
  library never synced).

#### Opening safely

- **FR-019**: Every result of safe opening MUST reach the person as its own message: not found, not an encrypted
  library, probably the wrong key, probably damaged, unknown, needs repair, busy, unsupported and unsafe
  database code (L1 to L18).
- **FR-020**: ldgr MUST NOT create, reset, replace or delete a library, its journals or its key check, except
  through the explicit reset (R-03), the person-approved journal repair (L13), and key-check repair after a
  successful open (L10).
- **FR-021**: Reset MUST delete the key header, database, key check and journals, and the library's Keychain
  items. It MUST take the library's exclusive lease first, and refuse while the library is open (R-03).

#### Proof and reporting

- **FR-022**: ldgr's tests MUST cover every refusal row that reaches the app (K1, K2, K5, K10, C1 to C4, C8,
  and L1 to L18 through the app's messages), each with the exact message and a check that no file changed
  unless the row says so.
- **FR-023**: No error, log, crash report or `Debug` output MUST contain a key, password, recovery code, slot
  contents or ledger content (N-12), checked automatically.
- **FR-024**: The maintainer MUST measure password hashing on the slowest iPhone iOS 26 supports and on a Mac,
  and report the timings and every special case to kafkade-core (User Story 5, D3).

### Key Entities

- **Library**: the person's ledger on this device: the key header (complete form), the encrypted database and
  its key check, plus SQLite's journal files and ldgr's lock files.
- **Key header**: format `KHDR` version 0, policy Protected, app id, library id, revision, commit and parent,
  the password slot and the recovery slot, and its `mac`.
- **Recovery code**: 30 characters; version, 128 random bits and a typo check.
- **Key check**: `KCHK` version 0, beside the database.
- **Remembered revision**: the highest revision and commit seen, in the database and in a device-only Keychain
  item.
- **Biometric item**: the vault key in a device-only Keychain item that needs Face ID, Touch ID or the device
  passcode.

## Success Criteria *(mandatory)*

### Measurable Outcomes

- **SC-001**: One end-to-end test on iPhone Simulator and on the Mac creates a ledger, locks and unlocks it with
  the password, recovers it with the code and sets a new password, changes the password, makes a new code and
  resets it, with made-up data, and passes in CI.
- **SC-002**: Every refusal row in FR-022 has a test that checks the exact message and that every file is
  byte-for-byte unchanged unless the row says otherwise.
- **SC-003**: A test that stops the app at every write during creation and each change finds, every time, that
  either the old or the new credentials open the library, and never neither.
- **SC-004**: On a newly created library, no file the app wrote contains the SQLite plaintext header or any
  made-up ledger text, checked byte by byte against the shipped build configuration (N-02).
- **SC-005**: No error, log or debug text from any test contains any byte of the password, code or keys used in
  it, checked automatically.
- **SC-006**: The median password unlock on the slowest supported iPhone is recorded with its procedure, and
  the report is linked from #455. If no such iPhone is available, this criterion is marked blocked, not passed.
- **SC-007**: A vault v1 made by the previous build is detected, left byte-for-byte unchanged, and reset only
  when the person confirms.

## Assumptions

- No real ldgr data exists, so nothing is migrated (ADR-016). The format stays at version 0, for test data only,
  until kafkade-core's Phase 4.
- kafkade-core `v0.2.0` (`kafkade-crypt` and `kafkade-store` with safe opening) is released and is what ldgr
  adopts. A later release with fixes may replace it within this spec.
- The `KafkadeKeychain` and `KafkadeProtection` Swift modules aren't released yet. ldgr keeps its own Keychain
  code for the biometric item and the remembered revision until they are (D5).
- The slowest iPhone iOS 26 supports has an A13 chip (iPhone 11 or iPhone SE, 2nd generation). Measuring needs
  one, and the maintainer provides it.
- Recovery always asks for a new password, because a person who uses the code has usually forgotten it.
- Changing the password or making a new code asks for the current password, even when the ledger is already
  unlocked, so an unattended unlocked device can't take over the ledger.
- The passphrase policy constants of ADR-013 §4 stay provisional, as AGENTS.md says.

## Traceability *(mandatory)*

- **Release requirements**: J1; R-01 (creation), R-02 (unlock and lock), R-03 (store safety); the local part of
  R-17 (changing the password or code replaces only its slot; a stale header is refused); N-02 (encryption at
  rest), N-11 (FFI safety), N-12 (crypto hygiene). J8, J11, R-12, the rest of R-17 and N-01 wait for Phases 2
  and 3.
- **Issue**: #455. Related: #357 (stays open for what remains ldgr's own), kafkade/kafkade-core#25 (stop and
  check), kafkade/kafkade-core#26 (Phase 1 roadmap).
- **Related ADRs**: [ADR-016](../../docs/adr/016-adopt-shared-kafkade-vault-format.md),
  [ADR-013](../../docs/adr/013-alpha-vault-key-custody-and-cloudkit-sync.md) (proposed; §4 and §5 stay),
  [ADR-012](../../docs/adr/012-iphone-mac-first-product-direction.md) D-05,
  [ADR-010](../../docs/adr/010-local-working-store-at-rest-encryption.md); kafkade-core
  [spec 004](https://github.com/kafkade/kafkade-core/blob/main/specs/004-crypt-keys/spec.md) and
  [spec 005](https://github.com/kafkade/kafkade-core/blob/main/specs/005-store-safe-opening/spec.md).

## Current behavior and evidence *(mandatory)*

Checked on 2026-12-27 against `main` (`505b7f7`) and kafkade-core `v0.2.0` (`542b1b2`).

| Surface | Current behavior | Source |
| --- | --- | --- |
| Vault format | ldgr's own vault v1: `vault.ldgr` header (`FORMAT_VERSION` 1, `KDF_VERSION` 1), AES-256-GCM key wrapping (`WRAP_VERSION` 1), HKDF-derived SQLCipher key | `crates/ldgr-core/src/crypto/vault.rs`, `wrap.rs`, `kdf.rs` |
| Password hashing | Argon2id at `Argon2Params::alpha_floor()`: 128 MiB, 3 passes, 4 lanes | `crates/ldgr-core/src/crypto/kdf.rs:52` |
| Recovery | A 52-character Crockford recovery key, shown and confirmed at creation; nothing in the app or the FFI opens a vault with it | `crates/ldgr-ffi/src/ldgr.udl` (`LdgrVault`), `apps/ios/ldgr/Sources/Views/RecoveryKeyView.swift` |
| Password change | Not offered | `crates/ldgr-ffi/src/ldgr.udl` |
| Creation | Two steps, `begin_vault_creation` then `confirm_vault_creation`; lock-protected publication, header written last | `crates/ldgr-ffi/src/lib.rs` |
| Opening | `open` / `open_with_session_key` through `open_existing_store` with ldgr's own SQLCipher guard and `.open.lock` lease | `crates/ldgr-ffi/src/lib.rs` |
| Plaintext migration | `needs_migration` / `migrate` still exported, from before ADR-016 | `crates/ldgr-ffi/src/ldgr.udl` |
| Biometric unlock | `exportSessionKey` stored in a device-only Keychain item (`.biometryCurrentSet, .or, .devicePasscode`) | `apps/ios/ldgr/Sources/Services/KeychainManager.swift` |
| Schema migrations | ldgr's own loop over a `schema_version` table, version 9 | `crates/ldgr-core/src/storage/schema.rs` |
| kafkade-core | `v0.2.0` released 2026-12-27: Protected key header, recovery code and key check (`kafkade-crypt`); safe opening and the migration runner without `adopt` (`kafkade-store`); both on `rusqlite` 0.44, as ldgr is | kafkade-core specs 004 to 006, `Cargo.toml` |

## Data, security, and recovery *(mandatory)*

- **Persisted data and migrations**: The vault container and key wrapping are replaced by the shared key header
  (`KHDR` version 0), key check (`KCHK` version 0) and recovery code. The database stays SQLCipher, now created
  and opened through safe opening. The working-store schema is applied as D2 decides. No data migrates: a vault
  v1 is detected and left alone, with an explicit reset. The `LdgrVault` FFI and `LdgrSwift` API change
  (creation, unlock, recovery, changes, reset and their errors). Release notes must say that earlier vaults
  can't be opened.
- **Encryption, keys, and secrets**: The vault key never leaves the device except wrapped in the key header.
  Only the vault key goes into the biometric Keychain item, which is device-only. The password is never stored.
  No fallback to an unencrypted library exists. All key handling is in the shared Rust code; Swift holds only
  the biometric item and the remembered revision's Keychain copy.
- **Interruption and recovery**: Creation is all or nothing. A change counts only at the atomic replacement of
  the header; a leftover pending header is discarded. Locking discards any step in progress. Nothing is ever
  reset without the person's confirmation.
- **Privacy**: No telemetry. The measurement report contains timings and device models only. Errors name what
  went wrong, never keys, passwords, codes or ledger content.

## Out of scope

- Sync, the recovery-only header in CloudKit (`k`), the pointer (`p`), and the synced Keychain copy of the
  complete header: Phase 3. Recovery on a new device (the rest of R-17, J11) comes with them.
- Backups (R-12, J8): Phase 2. #373 stays paused.
- Moving to a new library when the key may be known.
- Recovery and device QR codes.
- Adopting the `KafkadeKeychain` and `KafkadeProtection` Swift modules (D5).
- The dormant CLI and server, and their use of ldgr's own crypto code (D4).
- Any change to the format itself. A finding that needs one goes to kafkade-core.

## Decisions

### D1: How much of a key's life this pilot covers

- **Options**:
  - **A: the whole local life of a key**: create, unlock with the password or Face ID, recover with the code on
    this device, change the password, make a new code, and reset.
  - **B: create, unlock and reset only.** Recovery and changes come with sync in Phase 3.
- **Recommendation**: **A**. kafkade-core's Phase 1 covers "create, unlock, recover, change and delete", its
  stop and check needs the Protected change rules tried in an app, and today a forgotten password loses the
  ledger even though ldgr shows a recovery key.
- **Status**: Decided by the maintainer on 2026-12-27: **A**

### D2: The working-store schema and kafkade-store's migration runner

- **Options**:
  - **A: adopt the runner now**, with ldgr's nine schema steps folded into one first step, since every library
    is new.
  - **B: keep ldgr's own `schema_version` loop**, and adopt the runner in a later spec.
- **Recommendation**: **A**. kafkade-core settled that every app migrates with the store's runner, the library
  is created afresh here anyway, and no data needs the nine steps.
- **Status**: Decided by the maintainer on 2026-12-27: **A**

### D3: ldgr's Argon2id settings

- **Options**:
  - **A: the format's lower limits everywhere** (128 MiB, 3 passes, 4 lanes, as today) until the measurement;
    raising them later is a kafkade-core format decision.
  - **B: higher settings on the Mac** (up to 256 MiB and more passes), the lower limits on iPhone.
  - **C: measure first**, then choose before any library is created.
- **Recommendation**: **A**. It matches ldgr's current settings and the provisional limits, a header records its
  own settings, and no data exists to protect yet.
- **Status**: Decided by the maintainer on 2026-12-27: **A**

### D4: ldgr's own crypto code

- **Options**:
  - **A: remove it from the shipped path**: the FFI and the app stop using vault v1, the 52-character recovery
    key and the plaintext migration, and those exports are removed. The modules that only the dormant CLI and
    server use stay in `ldgr-core` until they return or are retired.
  - **B: delete all of ldgr's vault and key code now**, and stop building the dormant crates that use it.
  - **C: keep both paths** behind a temporary adapter.
- **Recommendation**: **A**. The shipped app has one path, and AGENTS.md asks only that dormant code keep
  building.
- **Status**: Decided by the maintainer on 2026-12-27: **A**

### D5: The Keychain on Apple platforms

- **Options**:
  - **A: keep ldgr's own Keychain code** for the biometric item and the remembered revision, and adopt
    `KafkadeKeychain` when it is released.
  - **B: wait for `KafkadeKeychain`** before starting this spec.
- **Recommendation**: **A**. Only the Rust packages are released, the Keychain part is small, and the pilot
  shouldn't wait for it.
- **Status**: Decided by the maintainer on 2026-12-27: **A**. Under FR-004, ldgr's Keychain code is replaced by `KafkadeKeychain` once that is
  released

## Approval

| Date | Gate | Decision |
| --- | --- | --- |
| 2026-12-27 | Decisions | D1 to D5 decided by the maintainer: **A** for each, as recommended |
| 2026-12-27 | Spec | Accepted by the maintainer, with the rule "always adopt what's implemented in kafkade-core over any particular implementation in ldgr" (FR-004). Planning and implementation aren't authorized by this |
