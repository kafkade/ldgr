# Alpha release scope — source of truth

**Status:** Approved 2026-12-01 (owner). Product direction: [ADR-012](adr/012-iphone-mac-first-product-direction.md).
GitHub milestone: *Alpha — ldgr iPhone + Mac (personal)*; order of work in the [roadmap issue](https://github.com/kafkade/ldgr/issues/390).
**Amended:** 2026-12-26 by [ADR-016](adr/016-adopt-shared-kafkade-vault-format.md): ldgr adopts kafkade-core's
shared [vault format](https://github.com/kafkade/kafkade-core/blob/main/docs/vault-format.md) with the Protected
policy (J1, J8, J11, the stages, R-01, R-12, R-17, N-01, N-12). None of the shared code is built yet.

## Which document governs

| Question | Governing document |
| --- | --- |
| What is in or out of the alpha, and how readiness is judged | **This file** |
| Why consequential decisions were made | [ADRs](adr/); the alpha product direction is [ADR-012](adr/012-iphone-mac-first-product-direction.md) |
| Vault, key-custody and sync protocol details | kafkade-core's [vault format](https://github.com/kafkade/kafkade-core/blob/main/docs/vault-format.md), adopted in [ADR-016](adr/016-adopt-shared-kafkade-vault-format.md); [ADR-013](adr/013-alpha-vault-key-custody-and-cloudkit-sync.md) (proposed) for what stays ldgr's own |
| Long-term vision, history and the full system design | [roadmap.md](roadmap.md), [ldgr-architecture.md](ldgr-architecture.md) — where they disagree with this file on scope or platform priority, **this file wins** |

Requirement IDs below are stable; issues and tests reference them.

## Target user and problem

- **User:** the owner first — a person with an iPhone and a Mac who keeps real double-entry books
  and treats financial data as the most sensitive data they own.
- **Problem:** existing tools force a choice between plain-text files (portable, but readable by
  anything that touches the disk, the sync provider or a backup) and cloud finance apps (convenient,
  but the provider reads everything). Bookkeeping also happens away from the desk: an expense
  entered at the counter on the iPhone, a bank statement imported on the Mac.
- **Core value:** one private, local-first ledger on both devices where financial data at rest and
  in transit is encrypted with keys only the user holds. What remains observable (CloudKit record
  counts, sizes and timing) is documented, and plaintext leaves ldgr only in files the user
  explicitly imports or exports.

## Essential journeys

| ID | Journey | Boundary |
| --- | --- | --- |
| J1 | Create a vault with a master password, save the recovery code, and unlock it on every relaunch with Face ID / Touch ID. | No account, Apple ID, server or network required. |
| J2 | Set up accounts (assets, liabilities, equity, income, expenses) with opening balances; rename and archive them. | Hierarchical accounts; one commodity per posting amount. |
| J3 | Add, edit and delete balanced transactions. | Two or more postings; one amount may be inferred. |
| J4 | Browse an account's register with a running balance; search and filter. | Per account and across accounts. |
| J5 | Import a bank CSV or OFX/QFX statement with a preview, duplicate detection and payee rules, then commit. | Column-mapping profiles for CSV. |
| J6 | Import an existing hledger journal. | The strict subset in [journal-subset.md](journal-subset.md); one-way. |
| J7 | See a balance sheet, an income statement for a period, and net worth over time, in multiple commodities with manually entered prices. | No live market prices. |
| J8 | Back up the vault, encrypted with the backup's own passphrase, to Files and restore it on a clean device. | Offline; needs neither Apple ID nor network. |
| J9 | Opt in to sync: entries made on the iPhone appear on the Mac and back, including offline entries on both. | Same Apple ID; CloudKit private database; ciphertext only. |
| J10 | Review and resolve a conflict when the same transaction or account changed on both devices. | No silent winner for accounting data. |
| J11 | Set up sync on a fresh device with the master password, or with the recovery code when no other device is available. | No server-side recovery. |
| J12 | Export an hledger journal or CSV after an explicit plaintext warning. | User-initiated only. |

## Stages

| Stage | Exit criteria |
| --- | --- |
| **M1 — local dogfood** | Until formats freeze at the end of M2, alpha ledgers are disposable (fixtures or re-importable copies of real statements). Signed build on both devices, each used alone and offline: vault and unlock (R-01…R-03); accounts with opening balances (R-04); transactions and register (R-05, R-06); bank and journal import (R-07…R-09); reports with manual prices (R-10, R-11); encrypted backup and clean-device restore (R-12); plaintext export (R-13); no plaintext side channels (N-03). Since 2026-12-26 (ADR-016), vault and unlock wait for kafkade-core's [Phase 1](https://github.com/kafkade/kafkade-core/blob/main/docs/roadmap.md#phase-1-storage-and-keys), where ldgr is the Protected pilot, and backup and restore for [Phase 2](https://github.com/kafkade/kafkade-core/blob/main/docs/roadmap.md#phase-2-backups-and-deletion). |
| **M2 — sync** | Since 2026-12-26 (ADR-016), waits for kafkade-core's [Phase 3](https://github.com/kafkade/kafkade-core/blob/main/docs/roadmap.md#phase-3-sync), the shared sync; formats are fixed by its [Phase 4](https://github.com/kafkade/kafkade-core/blob/main/docs/roadmap.md#phase-4-fix-the-format-then-real-data), not here. ADR-013 implemented: enrollment and adoption (R-14); convergence proven on the R-15/R-16 regression fixtures and on the owner's devices (N-01); conflict review (R-16); fresh-device recovery (R-17); version safety (R-18); threat model and privacy inventory updated for iCloud Keychain and CloudKit. Formats frozen (ADR-012 D-14). |
| **Gate** | The 14-day dogfood runs on the TestFlight distribution candidate (see "Release is ready when"). |

## Requirements

### Functional

| ID | Requirement | Acceptance criteria |
| --- | --- | --- |
| R-01 | Vault creation (J1) | The master password must pass a strength policy. The recovery code (the shared 30-character code, ADR-016) is shown once and confirmed by re-entry before the vault is usable; it is not copied to the clipboard or offered to the share sheet by default. Argon2id parameters are within the shared format's limits, whose lower limits are measured on the weakest supported device during ldgr's pilot (N-12). |
| R-02 | Unlock and lock (J1) | Relaunch unlocks with Face ID / Touch ID (passcode fallback) or the master password. Auto-lock after inactivity and on leaving the foreground per setting. Relock closes the store, cancels or defers protected work, clears keys and sensitive UI state. Cancel or failure leaves data inaccessible. An app-switcher privacy cover hides content. |
| R-03 | Store safety (J1) | An existing, legacy or unsupported store is detected and left untouched, with an explicit reset path; the app never silently opens an empty vault. *Amended 2026-12-26 (ADR-016): no cleanup of files from earlier builds and no upgrade fixture. No real-world ldgr data exists, so a test device is reset by deleting the app instead.* |
| R-04 | Accounts and opening balances (J2) | Create accounts in the five-root hierarchy; rename keeps identity and history; archive hides the account and refuses new postings while keeping history; hierarchy name collisions are rejected. An opening-balance flow posts balanced entries against an equity account. |
| R-05 | Transactions (J3) | Add, edit and delete transactions with two or more postings that balance per commodity (one amount may be inferred). Edit is a true versioned edit, not delete-and-recreate. Posting dates are civil dates (no time-zone shift) with a stable same-day order. Amount entry is locale-aware and exact (no floating point). Status (cleared, pending), payee/description, note and tags are supported. |
| R-06 | Register (J4) | Per-account register with running balance per commodity; search by payee, description and amount; filter by date range, status and account; data survives relaunch. |
| R-07 | Bank import (J5) | CSV (saved column-mapping profiles) and OFX/QFX. The preview shows new, duplicate and uncertain rows; duplicate detection is scoped to account and currency; uncertain matches require a user choice. Commit is atomic. Re-importing the same file creates no duplicates. |
| R-08 | Import rules (J5) | Create, edit and delete payee → account rules; rules apply in the import preview and the user's choice in the preview wins. Rules are vault-wide and sync. |
| R-09 | hledger journal import (J6) | Strict subset only. A preview shows what will be created. Any unsupported feature is a clear error with the line number and nothing is imported. Supported (single-commodity) balance assertions are validated in posting order against a defined baseline; a failing assertion or a late write failure leaves accounts, transactions, prices and the sync outbox unchanged. Commodity and price directives are imported or rejected explicitly, never dropped. |
| R-10 | Reports (J7) | Balance sheet at a date, income statement for a period, and net worth over time. Numbers match the `ldgr-core` report engine for the same data. Amounts show per commodity and are converted only when a price exists; a missing price is shown as missing, never as zero. |
| R-11 | Commodities and prices (J7) | Define commodities with display precision; enter, edit and delete manual prices; display rounding never changes stored amounts. Prices sync. |
| R-12 | Encrypted backup and restore (J8) | Amended 2026-12-26 by ADR-016. Backup to Files is the shared kafkade [backup file](https://github.com/kafkade/kafkade-core/blob/main/docs/vault-format.md#backup-file): age with a passphrase typed for that backup, around a restricted tar archive, taken from a consistent snapshot. It contains no keys, key header, password slot or recovery code, and only its own passphrase opens it, never the master password or the recovery code ([D3](https://github.com/kafkade/kafkade-core/blob/main/docs/vault-format.md#why-one-ldgr-backup-cant-have-two-secrets-d3)). Restore on a clean device works offline, follows the shared [restoring](https://github.com/kafkade/kafkade-core/blob/main/docs/vault-format.md#restoring) rules (checked before it replaces anything), and produces a library with new keys, a new master password and a new recovery code, and no link to sync. Turning sync on later makes it a new library, so it can never attach to an existing CloudKit zone. A test restores an older backup and proves it cannot publish into the live zone. Waits for kafkade-core's Phase 2. |
| R-13 | Plaintext export (J12) | hledger journal and CSV export through the save interface (Save to Files on iPhone, the save panel on Mac; no share sheet), only after a warning that names the risk. App-owned staging files are protected and deleted after saving, cancel, lock, or at next launch. Never automatic. |
| R-14 | Sync enrollment and adoption (J9) | Opt-in. One device seeds a new zone (its local vault may be empty or populated); the other device joins empty — a populated local vault is refused without data loss. Enrollment distinguishes: no remote vault, remote vault with a verified local header, remote vault awaiting the master password or recovery key, header not yet propagated (delayed), stale header, and iCloud unavailable or a changed account; when freshness can't be established (ADR-013) enrollment stops rather than creating or joining. A missing Keychain item never means "new vault". Adoption stages and verifies the header, checkpoint and store before installing the device-only key, resumes safely after interruption at any step, and leaves the vault key and store key consistent. Tests cover delayed Keychain propagation, a stale header after rewrap, an account switch, and interruption at each install step. |
| R-15 | Sync convergence (J9) | Foreground and launch sync, both directions. Offline entries on both devices converge. Regression fixtures, in both delivery orders where relevant: byte-identical retry after restart; duplicate delivery applied once; conflicting reuse of a record identity rejected; records bound to the wrong zone or record name rejected; gap recovery after a lost change token; checkpoint plus tail equivalent to full replay; both devices uploading before pulling. No data loss on fixtures or on the owner's devices. |
| R-16 | Conflict review (J10) | Concurrent changes to the same transaction or account are flagged with all concurrent versions side by side; until resolved, registers and reports show a deterministic provisional version (ADR-013) and mark affected totals as unresolved. Resolve by keeping one version or editing. A resolution syncs; opposing resolutions on two devices become a new conflict. Delete-versus-edit, rename and hierarchy-collision rules are defined and covered by fixtures in both delivery orders, as are opposing resolutions. Double-entry invariants are validated before an ingest or resolution commits. |
| R-17 | Recovery and key changes (J11) | Amended 2026-12-26 by ADR-016. A fresh device recovers with the master password (complete key header from iCloud Keychain) or the recovery code (recovery-only header from CloudKit, working even when iCloud Keychain is unavailable; such a device can later set a new master password); a wrong credential is rejected. Changing the password or the recovery code replaces only its slot of the shared key header and propagates ([Changing them, Protected](https://github.com/kafkade/kafkade-core/blob/main/docs/vault-format.md#changing-them-protected)); a stale header is refused on enrolled devices. Older headers remain unlockable with their original credentials (documented); a backup opens only with its own passphrase (R-12). iCloud sign-out pauses sync without deleting or re-uploading local data. The compromise procedure, moving to a new library, is documented. |
| R-18 | Version safety | Records carry envelope and schema versions. A device that receives records it cannot apply pauses sync, keeps them pending, keeps local data intact and tells the user to update. |

### Non-functional

| ID | Constraint | Acceptance criteria |
| --- | --- | --- |
| N-01 | Zero-knowledge transport | Amended 2026-12-26 by ADR-016: the records are the shared sealed records, the header is the shared recovery-only key header `k`, and the registry is the shared pointer `p`. CloudKit holds only sealed, authenticated record envelopes with opaque routing identifiers, the authenticated recovery-only header projection, and the registry pointer. Tests reject tampered, swapped, wrong-zone, conflicting-reuse and cross-vault records (including deletes), apply legitimate duplicates once, and find no plaintext markers in uploads. The password-wrapped slot is never written to CloudKit; the recovery-wrapped slot is. |
| N-02 | Encryption at rest | SQLCipher keyed from the vault key plus iOS Data Protection and the Mac sandbox container; a byte-level test runs against the shipped build configuration so plain SQLite cannot be linked silently. |
| N-03 | No plaintext side channels | Verified on both platforms: no App Group data, widgets, Spotlight items, `NSUserActivity`/Handoff, or state restoration with financial content; no financial data or secrets in OSLog or crash diagnostics; no default clipboard or share for secrets; autocorrect and keyboard learning off for amount, payee and secret fields; Quick Look/thumbnail generation avoided for staged files; picked-file `Inbox` and staging copies cleaned on cancel, failure, lock and next launch (tested with forced termination); staging paths excluded from iCloud Backup and Time Machine (the encrypted store may be backed up as ciphertext). The app-switcher cover is promised; screenshot prevention and copies made by a recipient are not. |
| N-04 | Local-first, minimal network | Every journey except J9–J11 works in airplane mode without an Apple ID. The app makes no network request other than CloudKit, and none before sync is enabled. |
| N-05 | Shared core | Accounting, import, export, crypto, sealing, merge and validation in Rust; Swift holds UI and platform glue (Keychain, CloudKit, biometrics, Files). |
| N-06 | One app codebase | One multiplatform SwiftUI target for iPhone and Mac; Xcode project generated from committed XcodeGen config. |
| N-07 | CI | Rust tests for shipped crates, iOS Simulator and macOS app builds, and app-level tests on every PR that touches shipped inputs: `crates/ldgr-core`, `crates/ldgr-ffi`, `crates/uniffi-bindgen`, `bindings/swift`, `apps/ios`, root `Cargo.toml`/`Cargo.lock`, `rust-toolchain` files and the CI workflow. The aggregate `CI` job fails when an applicable job is skipped (expected path-filter skips allowed) and no longer depends on dormant jobs. The shipped SQLCipher configuration is built in CI. Pull requests run the key UI journeys; the whole UI suite runs nightly on `main` and has passed on the release commit ([when they run](ci-ui-tests.md)). Signed device checks before the release gate. |
| N-08 | Exact amounts | `rust_decimal` end to end; amounts cross the FFI as exact decimal strings, never `Double`. |
| N-09 | Responsiveness | With 10 years of data (50,000 transactions, 150,000 postings): lists render and actions complete in < 100 ms; reports in < 1 s on the owner's devices. |
| N-10 | Accessibility baseline | VoiceOver labels on all controls, Dynamic Type, no meaning by color alone (including debit/credit and gain/loss). |
| N-11 | FFI safety | No panics cross the FFI; one owner actor opens, uses and closes the store; CloudKit and file work never borrow the store handle; cancellation on lock and restore is defined and tested. |
| N-12 | Crypto hygiene | Passphrase policy (ADR-013) and Argon2id within the shared format's limits (ADR-016), whose provisional lower limits are benchmarked on the weakest supported device during ldgr's kafkade-core Phase 1 pilot, and enforced and tested before M1 vault creation; all keys `Zeroize`; no key material or financial plaintext in errors, logs or `Debug` output. |
| N-13 | Distribution readiness | Privacy manifest and required-reason API declarations, export-compliance answers and the CloudKit production schema are in place before the distribution candidate. |

Platform floor: iOS 26 / macOS 26. Distribution: development and TestFlight internal builds for
the owner.

## Explicitly not in the alpha

- CLI and TUI, self-hosted sync server, SRP and two-secret accounts, web app and admin panel,
  WASM build, market-data proxy.
- watchOS app and complications, widgets, Siri / App Intents, iPad-specific layouts.
- Live market prices, investment lots and capital gains, budgets, goals, loans, reconciliation,
  recurring transactions, PDF reports.
- QR device pairing (the second device adopts through iCloud Keychain instead).
- Plain-text accounting workflows beyond one-way import and warned export — reserved for the
  companion described in ADR-012 D-04.
- Background or push-driven sync, automatic compaction and pruning, merging two populated vaults,
  revoking a copied vault key.
- Languages other than English.
- Public App Store release and external security review (both required before a public release,
  not for this personal alpha).

## Release is ready when

1. R-01…R-18 and N-01…N-13 pass their acceptance criteria.
2. The owner has used the TestFlight distribution candidate daily on both devices for 14
   consecutive days, including at least one bank-statement import, with no data loss and no
   ledger that fails validation; a data-integrity fix restarts the clock.
3. A clean-device recovery (J11) and an offline backup restore (J8) have each succeeded at least
   once.
4. No open `security` issue and no open bug that loses or corrupts data in the milestone.

## Existing out-of-scope code (containment)

Out-of-scope code stays in the repository **dormant**: excluded from default builds, the shipped
app, release artifacts and gating CI; a `DORMANT.md` note per area; revived or removed later.

| Area | Containment |
| --- | --- |
| `ldgr-cli` (incl. TUI) | Outside `default-members`; `publish = false`; no release artifacts; may build in a non-gating CI job. |
| `ldgr-server`, `ldgr-wasm`, `apps/web`, `infra/market-proxy` | Outside `default-members` (Rust crates); `publish = false`; `DORMANT.md`; their CI jobs become non-gating; Docker images stop publishing. |
| Server client inside the shipped app | `ldgr-ffi` server-client exports and `LdgrSwift` server sync (`ServerSync.swift`) gated behind a non-default feature and excluded from the alpha build; verified on the built artifact. |
| `ldgrWatch`, `ldgrWidgets`, `ldgrWatchWidgets`, Siri/App Intents, separate `ldgr-macos` target | Removed from the generated project; watch slices removed from the XCFramework; one multiplatform `ldgr` app target. Summary writers and watch transport excluded. Sources marked dormant in `apps/ios/DORMANT.md`; legacy App Group cleanup done in #363 (cleanup-only entitlement; provisioning in #358). |
| `release.yml` (CLI and server binaries, crates.io), `docker-publish.yml` (server and web images) | Disabled: moved to `.github/dormant-workflows/` (GitHub runs only `.github/workflows/`), so neither tag pushes nor manual dispatch trigger them. |
| Core crates the app uses (`ldgr-core`, `ldgr-ffi`, `bindings/swift`) | Stay active. Core modules used only by dormant clients (market providers, budget, goals, loans, server protocol) stay compiled and tested but are not exposed through the alpha FFI surface. |
| Required status checks | kafkade/github-infra `repos/ldgr/main.tf` requires only the aggregate `CI` job. Its name stays stable; child jobs may change without an IaC change. Changing the aggregate's name needs a coordinated IaC update or PRs block. |

## Dependencies, assumptions, risks

- **Dependencies:** Apple Developer Program membership (signing, CloudKit, iCloud Keychain);
  bundle ID `com.kafkade.ldgr` and iCloud container `iCloud.com.kafkade.ldgr` registered; one App
  Store Connect record "ldgr" with iOS and macOS platforms; kafkade-core's shared code for storage
  and keys (Phase 1), backups (Phase 2) and sync (Phase 3), adopted per ADR-016, before the matching
  ldgr format code.
- **Assumptions:** one user, one Apple ID, two devices; up to 10 years of history (N-09).
- **Risks:**
  - App Store name "ldgr" may be taken; not confirmed until reserved.
  - iCloud Keychain and CloudKit put Apple ID security in the sync trust chain; CloudKit sees
    record counts, sizes and timing.
  - CloudKit is eventually consistent and quota-limited; ordering and idempotency are the protocol's
    job (D-07).
  - Master-password strength bounds offline guessing against a copied iCloud Keychain header.
  - SQLCipher on Apple uses CommonCrypto (validated in #359,
    [docs/validations/apple-xcframework-sqlcipher.md](validations/apple-xcframework-sqlcipher.md)).
  - Plaintext the user exports leaves ldgr's protection by design.

## Resolved decisions

Recorded from the owner's answers on 2026-12-01:

- **OD-1 Key model:** master password + recovery key (since ADR-016, the shared recovery code) remain the roots; biometric daily unlock; the
  wrapped header reaches a second device through iCloud Keychain and the master password adopts it.
- **OD-2 Transport:** CloudKit only in the alpha; the self-hosted server is dormant and returns as a
  supported transport after the alpha.
- **OD-3 Conflicts:** user review (ADR-003), not automatic last-writer-wins.
- **OD-4 Features:** accounts, transactions, register, backup, reports, bank import, rules, journal
  import and manual multi-currency prices are in; market prices, budgets, goals, loans,
  reconciliation and recurring transactions are out.
- **OD-5 Exports:** hledger and CSV export allowed behind a plaintext warning.
- **OD-6 Companion:** recorded as a sketch (ADR-012 D-04), post-alpha.
- **OD-7 Dormant:** CLI, server, web and WASM, market proxy, watch, widgets and Siri.
- **OD-8 Existing issues:** self-host and CLI issues (#300–#312, #323) move to the *Post-alpha
  (dormant)* milestone; #328 stays active.
- **OD-9 Format:** one format break is acceptable before first real use.
- **OD-10 Platform:** iOS 26 / macOS 26, one multiplatform target, bundle ID `com.kafkade.ldgr`,
  TestFlight internal.
