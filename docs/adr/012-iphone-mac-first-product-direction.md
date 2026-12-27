# ADR-012: iPhone + Mac First Product Direction (Alpha Re-baseline)

**Status**: Accepted
**Date**: 2026-12-01
**Decision makers**: @kafkade
**Amends**: ADR-001 (positioning), ADR-002 (exports), ADR-003 (transport, pairing, compaction),
ADR-005 (platform priority), ADR-007 (market data out of the alpha), ADR-008 / ADR-011 (server
dormant for the alpha), ADR-010 (Apple key source; watchOS dormant)
**Clarifies**: ADR-004 (the SQLCipher model is the vault's internal canonical form)
**Amended by**: [ADR-016](016-adopt-shared-kafkade-vault-format.md) (2026-12-26) — ldgr adopts kafkade-core's
shared vault format with the Protected policy. D-05 keeps its two roots, the device-only daily unlock, the
wrapped header in iCloud Keychain and the password slot out of CloudKit, but the recovery key becomes the shared
30-character recovery code, and backups open only with their own passphrase. D-07's envelope becomes the shared
sealed record and streams. D-14's format freeze becomes kafkade-core's Phase 4; until then, use only data you
can afford to lose.

> Product-level decision record for the alpha re-baseline. Scope, requirements and acceptance
> criteria live in [release-alpha.md](../release-alpha.md). The vault, key-custody and sync
> protocol details that this ADR only outlines are designed in [ADR-013](013-alpha-vault-key-custody-and-cloudkit-sync.md) (owner approval
> required before code). Modeled on the sibling re-baselines kafkade/toku ADR-017 and
> kafkade/brega ADR-021.

## Context

ldgr grew across every surface at once: a CLI with TUI, a self-hosted Axum sync server with SRP
and two-secret accounts, a Next.js + WASM web app with an admin panel, a Cloudflare market-data
proxy, and SwiftUI apps for iPhone, Mac, Apple Watch, widgets and Siri. The owner now wants to
use ldgr day to day on an **iPhone and a Mac**, and wants a personal alpha on those devices before
anything else advances. Safety, security and privacy stay non-negotiable.

An assessment of `main` (2026-12-01) found:

- **Apple project.** `apps/ios/project.yml` (XcodeGen) defines separate iOS (`ldgr`) and macOS
  (`ldgr-macos`) targets that share bundle ID `com.kafkade.ldgr`, plus a watch app, two widget
  extensions and Siri/App Intents. Floors are iOS 17 / macOS 14 (the Swift package says iOS 16 /
  macOS 13). No signing team, iCloud entitlement or privacy manifest. CI builds the XCFramework,
  runs `swift test` and builds **macOS only**.
- **Thin FFI.** `crates/ldgr-ffi/src/ldgr.udl` exposes vault lifecycle, `add_account`,
  `list_accounts`, `add_transaction`, `list_transactions`, `delete_transaction`, `balance`,
  `import_journal` and the sync outbox. Account rename/archive, a true transaction edit (the app
  creates a new transaction and deletes the old one), register queries, income statement, balance
  sheet, net worth, bank import, rules, prices, export and backup are in `ldgr-core` or the CLI
  but are **not** reachable from the app.
- **Plaintext side channels.** `WidgetDataManager` writes net worth, holdings, budget and spending
  summaries to App Group `UserDefaults` while unlocked; the recovery key can be copied to the
  clipboard and shared; SQLCipher migration keeps a `vault.db.plaintext.bak`; there is no
  app-switcher privacy cover.
- **Sync.** Batches are sealed as `encrypt_item(VK, json(batch))` with a **constant AAD**
  (`crates/ldgr-core/src/sync/framing.rs`), so a record is not bound to its vault, producer,
  sequence or record name. Merge compares incoming events only with unsent local events, so two
  devices that both upload before pulling can each discard the other's concurrent edit as stale.
  The core `Snapshot` type holds plaintext serialized state and its onboarding helper indexes
  batches by event count, so it is not a valid checkpoint for seeding a device; the server
  snapshot exports in `ldgr-ffi` carry ciphertext but belong to the dormant server path. The only app
  transport is the self-hosted server.
- **Device pairing.** CLI `devices join` installs the paired vault key as a session key but never
  adopts it into the local vault and working store (#323): adoption must make the vault key and the
  database key consistent, and must not silently join over a populated vault.
- **Positioning.** README and the architecture doc describe ldgr as "built on plain-text accounting
  principles", while ADR-001 makes the encrypted vault canonical and ADR-004 makes SQLite canonical.
  Plain-text files and zero-knowledge storage pull in opposite directions.

## Decision

| ID | Decision |
| --- | --- |
| D-01 | **Primary platforms are iPhone and macOS.** Dormant: the CLI (including the TUI), `ldgr-server`, `apps/web` + `ldgr-wasm`, `infra/market-proxy`, the watchOS app and complications, widgets, and Siri/App Intents. iPad runs the iPhone layout; iPad-specific work is out of scope. |
| D-02 | **Rust stays the core.** One multiplatform SwiftUI app target over **UniFFI** (`ldgr-ffi`, `LdgrSwift`), bundle ID `com.kafkade.ldgr`, Xcode project generated from committed XcodeGen config. Platform floor iOS 26 / macOS 26. Accounting, import, export, crypto, sync sealing, merge and validation stay in Rust; Swift holds UI and platform glue (Keychain, CloudKit, Files, biometrics). |
| D-03 | **Positioning: privacy-first double-entry bookkeeping with hledger-compatible interchange** — not a plain-text accounting tool. The encrypted vault is the authority (ADR-001); inside it, the SQLCipher working store holds the canonical rows and the sync layer (ADR-004). Neither an exported journal nor CloudKit is authoritative. Plaintext exists only at **explicit, user-initiated boundaries**: reading a file the user picked (import) and writing a file the user asked for (export, behind a warning). The app never creates plaintext copies on its own. |
| D-04 | **Plain-text accounting moves to a future companion** (sketch, not in the alpha). A macOS companion app or mode joins the vault as a normal end-to-end-encrypted sync peer — same transport, same keys, no new trust party — and materializes an hledger journal **on demand** into a location the user chooses on that Mac. Plaintext never syncs. Whether edits to that journal flow back into the vault (as ordinary events) is an open question for its own ADR, because it would relax ADR-001's one-way export rule. |
| D-05 | **Key custody.** The master password (Argon2id) and the recovery key stay the two roots that unwrap the vault key (VK); ADR-008's Account Secret Key is not used in the alpha. Daily unlock uses a **device-only** Keychain item with `SecAccessControl` biometry (passcode fallback); relock closes the store and clears keys. A **second device** receives the *wrapped* vault header — never a raw key — through a **synchronizable iCloud Keychain item**, and the user types the master password to adopt it. The recovery-key-wrapped slot is also published to CloudKit (high-entropy wrap), so a fresh device can recover with the recovery key alone; the **password-wrapped slot is never stored in CloudKit**. Each slot's wrap is bound to its role, the vault id, the key epoch and the revision that created it, and an authenticated header manifest binds both slots to the current revision and commit; enrolled devices pin the accepted revision, and ADR-013 defines the freshness reference a clean device uses, the rollback it cannot detect, and when enrollment must stop instead of creating or joining. Changing the password or recovery key **rewraps the same VK**: older headers and backups stay unlockable with their original credentials, and the alpha cannot revoke a copied VK, so compromise recovery means a new vault (documented procedure). A passphrase policy and a numeric Argon2id floor, benchmarked on the weakest supported device, are specified in ADR-013 and enforced before the first vault is created. Details: ADR-013. |
| D-06 | **Transport: the user's CloudKit private database**, opt-in, foreground and launch sync only. Records carry sealed batches, sealed checkpoints and the recovery slot plus opaque routing identifiers. Swift owns CloudKit I/O; Rust owns everything that touches plaintext. ADR-003's exclusion of iCloud **Drive** for event sync stands — CloudKit records are not iCloud Drive files. The self-hosted server and its client stay in the repository, dormant and out of the shipped app; the transport boundary stays pluggable so the server is a supported path after the alpha (ADR-008 and ADR-011 remain valid for it). |
| D-07 | **Authenticated, ordered sync protocol (format break).** Sync records move to a versioned envelope whose AEAD associated data binds record kind, vault id, key epoch, producer device id, per-producer sequence, and envelope and schema versions, and is checked against the CloudKit zone and record name. Batch id and ciphertext are fixed before upload and reused on retry. Ingest accepts duplicate deliveries of the same record harmlessly, rejects conflicting reuse of an identity, tracks contiguous applied progress per producer, buffers gaps, and commits progress together with ledger changes. A lost CloudKit change token triggers a rescan, never data loss. Checkpoints (for seeding a second device) are sealed in Rust, carry the revision graph, tombstones and conflict state, and are installed atomically before the tail is replayed (ADR-013 starts every producer frontier at zero after the seed). Automatic compaction and pruning are out of the alpha. A shared VK does not prove which device wrote a record; that is accepted for a single-user alpha. |
| D-08 | **Conflicts keep ADR-003's user review.** Changes to different entities merge automatically and independently of delivery order. Concurrent changes to the same transaction or account — detected from per-entity causal revisions, not from the local outbox — become a conflict with a stable identity that the user reviews with all concurrent versions side by side; until it is resolved, registers and reports show a deterministic provisional version (defined in ADR-013) marked as unresolved. A resolution is itself a synced event whose parents are all concurrent head revisions; opposing resolutions on two devices become a new conflict, never a silent winner. Delete-versus-edit, account rename, archive and hierarchy collisions have defined rules. Double-entry invariants are validated before an ingest or a resolution commits. |
| D-09 | **At rest.** SQLCipher working store keyed from the VK (ADR-010) on iPhone and Mac, plus iOS Data Protection (complete protection; foreground-only sync permits it) and the Mac App Sandbox container. The shipped build must prove the store is ciphertext (guard against silently linking plain SQLite); SQLCipher via CommonCrypto rather than vendored OpenSSL is evaluated (as validated in kafkade/toku). No App Group data, widget caches, Spotlight, Handoff or state restoration with financial content; an app-switcher privacy cover; no clipboard or share action for secrets by default. |
| D-10 | **Network.** The alpha app talks only to CloudKit, and only after the user opts in to sync. Live market prices are out; commodity prices are entered manually. |
| D-11 | **Dormant code stays in the repository**: out of default builds, the shipped app, release artifacts and gating CI; a `DORMANT.md` per area; release and Docker publish workflows disabled (tag and manual triggers). Server bindings in `ldgr-ffi` and `LdgrSwift` are gated out of the alpha build. The aggregate `CI` job — the only required status check in kafkade/github-infra `repos/ldgr/main.tf` — keeps its name. |
| D-12 | **Stages.** **M1 local dogfood** (each device alone, offline, including encrypted backup and clean-device restore) → **M2 sync** (seed, bidirectional sync, conflicts, recovery) → **14-day gate** on the TestFlight distribution candidate. |
| D-13 | **Distribution.** Personal first: development and TestFlight internal builds; one App Store Connect record "ldgr" with iOS and macOS; iCloud container `iCloud.com.kafkade.ldgr`. Public App Store release and an external security review come later. |
| D-14 | **No beta data to preserve.** No real ldgr vaults exist, so the vault and sync formats may break once. The app detects an existing or unsupported store, leaves it untouched and offers an explicit reset; it never silently opens an empty vault. Until the freeze, ledgers on alpha builds are disposable (fixtures or re-importable copies). ADR-013's design is approved before affected code; the formats are **frozen** only after two-device Keychain/CloudKit validation, backup/restore, compatibility vectors and convergence tests pass — before first real use. |

## Consequences

**Positive:**

- The alpha targets the owner's actual devices and daily bookkeeping.
- The Rust accounting, import, crypto and sync work is reused; the app gains a real FFI surface.
- No server to run; sync stays end-to-end encrypted, and the protocol gains ordering, binding and
  conflict guarantees it lacked.
- The plain-text tension gets a clear answer: interchange at explicit boundaries now, a companion
  peer later.

**Negative:**

- Apple ID, iCloud Keychain and CloudKit join the trust chain for sync (not for local use).
  CloudKit sees record counts, sizes and timing.
- A copied VK cannot be revoked in the alpha; recovering from compromise means a new vault.
- The CLI, server, web app, market proxy, watch, widgets and Siri stop advancing; features that
  exist there (budgets, goals, loans, market prices, PDF reports) are not in the alpha.
- One sync and vault format break before first real use.

**Neutral:**

- Dormant code can be revived on the same core; the server stays a valid post-alpha transport.
- ADR-008's two-secret accounts and ADR-011's tenant-scoped ids remain valid for the server path.
