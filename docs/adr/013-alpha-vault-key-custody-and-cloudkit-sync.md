# ADR-013: Alpha Vault Format v2, Key Custody and CloudKit Sync Protocol

**Status**: Proposed — requires owner approval before any affected code (ADR-012 D-14); partly superseded by
[ADR-016](016-adopt-shared-kafkade-vault-format.md) (2026-12-26)
**Date**: 2026-12-01
**Decision makers**: @kafkade
**Implements**: [ADR-012](012-iphone-mac-first-product-direction.md) D-05, D-07, D-08, D-09, D-14;
[release-alpha.md](../release-alpha.md) R-02, R-12, R-14…R-18, N-01, N-02, N-11, N-12
**Amends**: ADR-001 (vault container layout), ADR-003 (event model, conflict detection, pairing,
compaction), ADR-004 (revision log and sync tables), ADR-010 (database key derivation)
**Issue**: #357

> This ADR fixes the state machines, security invariants, failure behavior and test gates.
> Byte-exact encodings, padding overheads, the pinned strength-estimator version, test vectors and
> the CloudKit schema live in `docs/security/vault-format-spec.md` (v2) and
> `docs/sync-blob-format.md` (v2), written with the code. Layouts below are informative; where a
> spec disagrees with this ADR before the format freeze, this ADR is corrected, not silently
> overridden.

## Amendment — 2026-12-26: Shared vault format (ADR-016)

> Approved by the maintainer on 2026-12-26. ldgr adopts kafkade-core's shared
> [vault format](https://github.com/kafkade/kafkade-core/blob/main/docs/vault-format.md) with the Protected
> policy ([ADR-016](016-adopt-shared-kafkade-vault-format.md)). Where this ADR differs, ADR-016 and the shared
> format win. The shared code isn't built yet.
>
> - **Superseded by the shared format:** the record format, cipher and backup. That is §1's package layout,
>   §2 (header v2 and manifest), §3 (key derivation), §4's Argon2id bounds and 256-bit recovery key, §7's
>   header-change steps, §9 (CloudKit layout and the registry), §10 (`LDS2` envelope), §11's producers and
>   seed parts, §12 (registry, seeding, joining and restore), §14 (move to a new vault) and the format parts of
>   §19. The registry becomes the shared pointer `p`. Backups are the shared backup file, open only with their
>   own passphrase, and no longer include the key header. §6's rule that a backup from a recovery-only device
>   needs the recovery key no longer applies.
> - **Kept, now in the shared format:** the password-wrapped vault key; the password slot never in CloudKit;
>   pinned headers; recovery with the code alone; no key change in place (move to a new library); streams in
>   order.
> - **Still ldgr's proposal (#357):** §4's `zxcvbn` policy, §5's biometric daily unlock, §8, §15's behaviour and
>   §16's states, rebuilt on the shared steps. §13 (revisions, conflicts and projection, #377) was amended by spec 010
>   and accepted on 2027-01-02.
> - **Dropped:** no import, carry-over or compatibility path for vault v1, this ADR's formats or its registry.
>   No real ldgr data exists.
> - **When:** storage and keys in kafkade-core's Phase 1, where ldgr is the Protected pilot; backups in
>   Phase 2; sync in Phase 3. Phase 4 fixes the format, replacing this ADR's freeze.

## Context

The alpha keeps the master password and the recovery key as the roots of a vault key (VK), shares
a *wrapped* vault header between the owner's iPhone and Mac through iCloud Keychain, and syncs
through the owner's CloudKit private database (ADR-012). The current formats were designed for a
single-file vault and a server relay:

- **Vault v1** (`crypto/vault.rs`) is one file, `vault.ldgr`: salt, Argon2 parameters, a
  password-wrapped VK, a recovery-wrapped VK, encrypted metadata and an item list (empty on Apple;
  the ledger lives in the SQLCipher `vault.db`). The header has **no vault id, revision or epoch**,
  and both wraps use constant AAD, so an old header for the same VK stays valid forever and can't
  be told apart from the current one.
- The **database key** is `HKDF(VK, info = "ldgr-sqlcipher-key-v1")` with no vault binding.
- **Sync batches** are `encrypt_item(VK, json(EventBatch))` with constant AAD
  (`sync/framing.rs`); nothing binds a record to its vault, producer, sequence or name, and the
  batch id is minted after sealing, so a retry produces a different batch.
- **Ingest** skips a whole batch when the local vector clock dominates it (`sync/conflicts.rs`), so
  a later batch can hide an earlier unseen one. Conflicts are detected only against *unsent* local
  events and a remote change applies only if its `version` is strictly greater
  (`storage/transactions.rs`), so two devices that both upload before pulling can each drop the
  other's concurrent edit.
- **Snapshots** (`sync/snapshot.rs`) hold plaintext state and index batches by event count.
- **Synced entity kinds** are Transaction, Account, Price, Budget and Goal; the alpha also needs
  commodities, import rules and CSV profiles (R-08, R-11).
- Active account names are unique in SQLite (`storage/schema.rs`), so valid concurrent renames can
  violate the index during ingest before a conflict is recorded.

No real vaults exist (ADR-012 D-14), so this ADR defines new formats rather than migrations.

## Decision

### 1. Vault package (format v2)

A vault is a directory `<local-instance-id>.ldgrvault/` containing:

| File | Content |
| --- | --- |
| `header` | The binary `VaultHeader` (§2). Written atomically: temp file, `fsync`, rename, directory `fsync`. |
| `header.pending` | Present only during a header change (§7). |
| `vault.db` (+ `-wal`, `-shm`) | SQLCipher 4 database, raw 32-byte key (no SQLCipher PBKDF2), keyed per §3. |
| `staging/` | Adoption, restore and seed work files (§8, §12). |

`local_instance_id` is 16 random bytes created with the package. It names the package and the
device Keychain item (§5), so a restored copy of a vault never collides with the original on the
same device. v1 single-file vaults (`vault.ldgr`) are refused with `VaultNeedsReset`; the app leaves
them untouched and offers an explicit reset (R-03). There is no v1 → v2 migration.

### 2. Header v2 and the manifest

The header carries: magic and versions (`format_version` = 2, `min_compatible_version` = 2);
`vault_id` (16 random bytes, never reused); `created_at`; `key_epoch` (= 1 in the alpha);
`header_revision` (u64, +1 per committed change); `commit_id` and `parent_commit_id` (16 random
bytes; zero parent for revision 1); a **password slot** and a **recovery slot**; and
`manifest_mac`.

- **Slots.** Each slot has a `role`, the `created_revision` at which it was made, a nonce and the
  AES-256-GCM-wrapped VK; the password slot also has the KDF id (`argon2id-v0x13`), `m`, `t`, `p`
  and a 32-byte salt. Wrap AAD = `"ldgr/v2/slot" ‖ role ‖ vault_id ‖ key_epoch ‖
  created_revision ‖ format_version` (plus, for the password slot, `‖ kdf_id ‖ m ‖ t ‖ p ‖ salt`).
  Binding a wrap to its *creation* revision means a password change re-creates only the password
  slot and a recovery-key reset only the recovery slot.
- **Manifest.** `manifest_mac` = HMAC-SHA256 under the header MAC key (§3) over a canonical
  *logical* manifest: every header field except the slot bytes, plus for each slot a commitment
  `role ‖ created_revision ‖ SHA-256(slot bytes)`. The manifest is the same however the header is
  transported. A **recovery-only projection** carries the password slot's commitment but not its
  bytes; wherever slot bytes are present, the reader recomputes their commitment and checks it.
  "Bytes omitted" (projection) is distinct from "slot absent", which is invalid: a v2 header always
  has both roots.
- **Unlock** = unwrap a slot → candidate VK → verify the manifest → only then use the VK (open the
  store, install Keychain items). Every failure — wrong secret, tampered slot, bad MAC, missing
  commitment — is the single error `InvalidVaultOrCredentials`.

### 3. Key derivation

All HKDF is HKDF-SHA256; `‖` is concatenation with u16 big-endian length prefixes for
variable-length strings.

| Key | Derivation |
| --- | --- |
| Password MK | `Argon2id(password, salt, m, t, p)`, 32 bytes. Password = UTF-8 after Unicode NFC normalization, 1–1,024 bytes. |
| Password wrap key | `HKDF(ikm = MK, salt = vault_id, info = "ldgr/v2/password-wrap")` |
| Recovery wrap key | `HKDF(ikm = recovery key, salt = vault_id, info = "ldgr/v2/recovery-wrap")` |
| Header MAC key | `HKDF(VK, salt = vault_id, info = "ldgr/v2/header-mac" ‖ key_epoch)` |
| Database key | `HKDF(VK, salt = vault_id, info = "ldgr/v2/sqlcipher" ‖ key_epoch)` |
| Sync root key | `HKDF(VK, salt = vault_id, info = "ldgr/v2/sync" ‖ key_epoch)` |
| Producer record key | `HKDF(sync root, salt = producer_id, info = "ldgr/v2/producer")` |
| Seed record key | `HKDF(sync root, salt = seed_id, info = "ldgr/v2/seed")` |

### 4. Passphrase policy, KDF bounds and recovery key

- **Policy** (enforced in Rust at creation and password change): at least 12 characters after NFC,
  and a `zxcvbn` score ≥ 3 with the vault name as user dictionary. The estimator version is pinned
  in the format spec and frozen with it.
- **Argon2id candidate floor:** `m = 128 MiB`, `t = 3`, `p = 1…4`. Before M1 vault creation, a
  signed build on the weakest supported iPhone (A13-class) and Mac measures latency and peak RSS
  under foreground memory pressure; the measured floor and per-platform targets (~0.5–1 s) are
  recorded here by amendment. Open refuses parameters below the floor.
- **Pre-authentication ceiling** (checked before any KDF work, because parameters are unauthenticated
  until the MAC verifies): `m ≤ 256 MiB` on iOS and `m ≤ 1 GiB` on macOS, `t ≤ 10`, `p ≤ 8`; parser
  lengths are bounded. A header created on a Mac uses parameters within the iOS ceiling so both
  devices can open it.
- **Recovery key:** 256 bits, 52 Crockford Base32 characters in groups (unchanged). Entry tolerates
  case, separators, `O→0` and `I/L→1`. Creating or resetting it requires **full** re-entry before
  commit.

### 5. Key custody on Apple

| Where | What | Protection |
| --- | --- | --- |
| Keychain `device:<local_instance_id>` | VK | `kSecAttrAccessibleWhenUnlockedThisDeviceOnly`; `SecAccessControl` = `[.biometryCurrentSet, .or, .devicePasscode]` (device password on Macs without Touch ID). Mac uses the Data Protection keychain (`kSecUseDataProtectionKeychain`). |
| Keychain `header:<vault_id>:<commit_id>` | complete header (wrapped slots only) | `kSecAttrSynchronizable`, `AfterFirstUnlock`. One item per commit; superseded items are deleted once the newer commit is adopted locally. |
| CloudKit `Header` record | recovery-only projection of the current header | §9. No password-derived material. |
| Package `header` file | complete header, or recovery-only (§6) | File protection §8. |

The device item is written only after a key has opened the vault and the manifest verified, and is
never deleted because an open failed. A biometry change invalidates it, so the next unlock uses the
master password (or the recovery key) and recreates it. VK crosses the FFI only as session-key bytes
to and from the Keychain; Rust zeroizes its FFI buffers on success and error, and Swift holds its
copies only for the call (Swift buffers aren't reliably zeroizable).

### 6. Header adoption and freshness

- **Pins.** An enrolled device pins `(header_revision, commit_id)` in SQLCipher `sync_state` and in
  a device-only Keychain attribute. The effective pin is the higher revision of the two; equal
  revisions with different commits are an integrity error (sync paused). A device never opens a
  header below its effective pin.
- **Clean device, master password.** It reads the CloudKit `Header` record, then uses only the iCloud
  Keychain item for that exact `commit_id` whose manifest equals the CloudKit record's manifest. If
  that item hasn't arrived, it shows **"Vault setup hasn't synced to this device yet"** and offers
  the recovery key; it never reveals that a password matched a retired header, and never picks "the
  highest revision it can find".
- **Clean device, recovery key.** It unwraps the CloudKit projection's recovery slot and verifies the
  manifest. The device is then **recovery-only**: it installs the projection as its package header,
  writes the device Keychain item, and works normally (biometric unlock, sync, backup). It can't
  unlock with the master password until it has the complete header: when the matching Keychain item
  arrives it upgrades silently; otherwise the user can set a new master password, which is an
  ordinary header change (§7) committing a new password slot for every device. Setting a password is
  the only header change a recovery-only device can make (it can't build a complete header for a
  recovery-key reset until it has one). A backup taken while recovery-only restores **only** with the
  recovery key (R-12).
- **Limits (documented).** A clean device has no independent proof that the CloudKit record is the
  latest: an attacker who controls the owner's CloudKit (recovery path), or CloudKit and iCloud
  Keychain (password path), can present an older consistent header — which still requires the
  matching old credential. A tail of sync records deleted before a device ever saw them is likewise
  undetectable; a gap or deletion a device *has* observed is detected (§11).
- **Enrollment stops** — no create, no join — when the zone has records but no valid `Header`, the
  header's `vault_id` doesn't match the zone, the iCloud account changed, or a fork is seen. A
  CloudKit encryption-key or zone reset is never permission to seed (§12).

### 7. Header changes (password change, recovery-key reset)

- **Preconditions (sync on).** A header change on a synced vault needs the synchronizable Keychain
  write of the complete candidate to succeed *before* the CAS; when iCloud Keychain is off or
  failing, the change is unavailable (shown as such) rather than committed without it. A successful
  write only means the item is queued for iCloud Keychain — it isn't proof of propagation; other
  devices wait in "hasn't synced" (§6) until it arrives. A recovery-only device may only set a new
  master password (§6), and only once iCloud Keychain is available. With sync off, header changes are
  local rewraps and need neither CloudKit nor iCloud Keychain.
- **Commit point** (sync on) is a CloudKit save of the **fetched** `Header` record — with its server
  change tag — using `.ifServerRecordUnchanged`. There is no create fallback: if the record has been
  deleted between fetch and save, the change fails and the vault goes to `PausedIntegrity`. Changes
  require being online; offline, the action is unavailable rather than queued.
- **Sequence:** build the candidate (new slot, revision + 1, new `commit_id`, `parent_commit_id` =
  base) → write `header.pending` (candidate + base commit) → write the Keychain item
  `header:<vault_id>:<new commit_id>` → CAS-save → promote `header.pending` to `header`, raise both
  pins, delete the superseded Keychain item. A recovery-key reset confirms full re-entry locally
  *before* the CAS, so there is exactly one commit.
- **Lost CAS:** fetch the winner and verify it; discard the candidate and its Keychain item; tell
  the user another device changed the vault setup. Never retry over the winner automatically.
- **Recovery after a crash or ambiguous save.** On launch, a leftover `header.pending` is resolved by
  fetching and verifying the CloudKit record: its commit is the candidate → promote; it is the
  base → the save didn't land → discard; it is a different verified commit → discard and adopt the
  winner; it is missing, unreadable or invalid → keep `header.pending`, keep opening with the
  current `header` (never a lower pin), pause header changes, and retry later.
- **Sync off:** the same steps without the CAS; there is no second device.
- **No VK rotation in the alpha.** Older headers and backups stay unlockable with the credentials
  current when they were made; a password change protects future copies only. Compromise recovery
  is §14.

### 8. Local protection

- **iOS:** the whole package — `header`, `vault.db`, `-wal`, `-shm`, journals, `staging/` — uses
  `NSFileProtectionComplete` (sync is foreground-only). On leaving the foreground the app stops
  starting new work and asks for a background-task assertion to finish the current SQLite
  transaction; if the assertion expires or protected data becomes unavailable, the transaction is
  aborted (SQLite rolls back) and the work deferred. On lock the store actor cancels work, closes the
  store and clears keys. Tests lock the device during a write and during adoption.
- **Mac:** App Sandbox container; Data Protection keychain.
- **Backups:** `staging/` is excluded from iCloud Backup and Time Machine; the ciphertext store may
  be included.
- **SQLCipher guard:** every open checks `PRAGMA cipher_version` is non-empty (plain SQLite silently
  ignores `PRAGMA key`); CI and a signed build also scan the store's bytes.

### 9. CloudKit layout

- **Private database.** One custom zone per vault, `ldgr-<vault_id hex>`, and a registry zone
  `ldgr-registry` with one record, `active` (§12). The alpha supports **one synced vault per iCloud
  account**.
- **Records** (deterministic names; ingest checks name ↔ envelope fields):

| Type | Name | Content |
| --- | --- | --- |
| `Registry` | `active` (registry zone) | `vault_id`, `state` (`preparing` / `active` / `replacing`), `seed_id`; sealed with that vault's seed key once a seed exists |
| `Header` | `header` | recovery-only projection of the current header |
| `SeedPart` | `s-<seed_id>-<part 08x>` | sealed checkpoint part |
| `Seed` | `seed` | sealed seed descriptor, written last |
| `Batch` | `b-<producer_id hex>-<seq 016x>` | sealed event batch |
| `Retired` | `retired` | sealed (old vault's key) retirement notice: successor `vault_id`, snapshot frontier (§14) |

- Each record stores its bytes in one ordinary `Data` field. **No `encryptedValues`:** CloudKit's
  encrypted fields depend on iCloud Keychain material and can become unreadable after a Keychain
  reset, which would defeat recovery with the recovery key alone (R-17). ldgr's envelope is already
  end-to-end encrypted and authenticated.
- No references, no queries; zones are fetched with change tokens.

### 10. Record envelope (v2, informative)

```text
magic "LDS2" | env_version | kind (batch | seed-part | seed | registry) | vault_id | key_epoch |
producer_or_seed_id | seq | part | part_count | schema_version | deps (producer_id, seq)* |
nonce | ciphertext+tag            -- ciphertext = AEAD(len ‖ plaintext ‖ padding)
```

- AES-256-GCM with the producer (or seed) record key and a random nonce; **AAD = `"ldgr/v2/record"`
  ‖ every field before `nonce`**. The plaintext length is **inside** the ciphertext, so only the
  padding bucket is visible; the reader checks the decrypted length fits the bucket.
- **Padding:** power-of-two buckets from 1 KiB to 512 KiB of padded plaintext. A single entity change
  that can't fit (e.g. a transaction with thousands of postings) is refused at write time; batches
  split at entity boundaries.
- **`deps`** are delivery prerequisites (§11), distinct from each revision's authorship basis (§13).
- **Bounds:** at most 64 dependency entries (never truncated — a device that would exceed it
  refuses to seal and reports, which can't happen with the alpha's two devices); `part_count ≤
  1,024`; a reassembled seed ≤ 512 MiB.
- **AEAD budget:** each producer or seed key has a persisted seal counter, incremented in SQLite
  *before* sealing (so abandoned seals count); at 2^31 the producer rotates (§11). Byte-identical
  retries don't seal again.

### 11. Producers, ordering and idempotency

- **Producer id** = 16 random bytes bound to one package instance and its counters (`sync_state`).
- **Sealing** assigns the next `seq` and stores the sealed bytes in
  `sync_outbox_batches(seq, bytes, sha256, state)` in the same SQLite transaction that consumes the
  pending changes. Retries upload the identical bytes.
- **Create-only, contiguous publication.** Batch records are saved create-only (the save fails if
  the record exists), so no install can overwrite a published batch. Batch `n + 1` is uploaded only
  after `n` is durable: a successful save, or an ambiguous save resolved by fetching the record —
  identical bytes → durable; absent → retry the same bytes; different bytes or "already exists" with
  other bytes → `ConflictingReuse` (two installs share a producer id): sync pauses and the install
  rotates (below).
- **Continuity check before every upload session:** fetch the highest published `seq` for this
  producer. If it is ahead of the local counter, or holds bytes this install didn't seal, the
  install has lost continuity (restore, reinstall, copied package): rotate to a new producer id and
  **re-seal the unpublished changes** under it, in their original order. Revision ids, parents and
  authorship bases (§13) don't depend on the producer stream, so resealing changes no revision
  identity or reference; their delivery dependencies are recomputed from the bases, so work the
  author published under the old producer id becomes an explicit dependency. Already published
  records stay as they are.
- **Rotation** also happens after restore, adoption and at the AEAD budget. Before a planned
  rotation, the old producer's sealed batches are published first.
- **Dependencies** (delivery prerequisites) = the union of the batch's revisions' authorship bases,
  resolved as in §13: records the author **verified and applied** from other producers, and its own
  records published under earlier producer ids — all durable in CloudKit. The current producer's own
  earlier batches are implicit by contiguity. Nothing depends on another device's unpublished work.
- **Inbox.** Fetched records go to `sync_inbox` (ciphertext); the CloudKit change token is committed
  only after they're durably staged. A record applies when it verifies, its `seq` =
  applied[producer] + 1, and every dependency is applied; otherwise it waits.
- **Duplicates:** `sync_seen(producer, seq, sha256)` — same hash → no-op; different hash →
  `ConflictingReuse`, sync paused, never applied.
- **Own echoes** are checked against `sync_outbox_batches.sha256` and mark the batch acknowledged;
  the device's own changes were applied when authored, so its own frontier advances without
  re-applying anything.
- **Atomic progress.** Applied frontier, revisions and projection commit in one SQLite transaction.
- **Lost change token** → full zone refetch; idempotent by the rules above.
- **Missing published record** (a gap that never fills after refetch): sync pauses for records that
  depend on it; the app shows which device's changes are missing and offers a non-destructive
  rescue (encrypted backup, or §14 from current local state). The sequence is never skipped.
  Unpublished changes on a wiped device are lost unless they were backed up — documented.

### 12. Registry, seeding, joining and restore

- **Discovery is account-scoped.** Enabling sync lists `ldgr-*` zones and reads the registry
  before anything else.
- **Seed (first device; its local vault may be empty or populated).** Seeding is allowed only when
  the registry record is **absent** and there are no vault zones — or, for a replacement (§14), when
  the registry is `replacing` by this device. In a replacement, steps 1 and 5 are skipped: §14 owns
  the single commit point.
  0. **Cutover**, one SQLite transaction before any upload: choose `seed_id`, record the seed boundary
     (every revision and outbox entry up to now belongs to the seed; later local changes go to batches
     from `seq` 1 with an empty basis), and persist both. A crash resumes from this record, and an
     edit during preparation lands after the boundary, so nothing is replayed or omitted.
  1. Create-only save of `Registry/active` = `{vault_id, state: preparing}` (a concurrent seeder loses
     and sees "Another device is setting up sync").
  2. Create the vault zone, write the complete header to the synchronizable Keychain item
     `header:<vault_id>:<commit_id>` (§5), and save the `Header` record. As for header changes (§7),
     the Keychain write must succeed first; if iCloud Keychain is unavailable, sync can't be enabled
     yet (shown as such), so a password-path join never waits for an item that was never written.
  3. Build the checkpoint in Rust from exactly the boundary's state — canonical rows with their
     revision graph (revision ids unchanged), tombstones and open conflicts — seal every `SeedPart`
     and the `Seed` descriptor (`seed_id`, `part_count`, SHA-256 over the ordered part ciphertexts,
     seeding producer id), and persist all sealed bytes in `staging/` **before** any upload. After a
     crash the same bytes are uploaded; nothing is resealed.
  4. Save the parts create-only, then, after every part is durable, the descriptor. An ambiguous save
     is resolved by fetching and comparing bytes, as for batches (§11).
  5. CAS-update `Registry/active` to `{vault_id, state: active, seed_id}`, sealed with the seed key so
     it's authenticated.
  Every step is resumable; a crash leaves `preparing`, which only the device whose local vault
  matches can resume. **All producer frontiers start at zero after the seed**; every batch is newer
  than the boundary.
- **Join (second device):** requires an empty local vault (a populated one is refused without data
  loss) and an `active` registry whose authenticated `seed_id` equals the zone's authenticated `Seed`
  descriptor; adopt the header (§6) → download every part and verify it against the descriptor → build the store in `staging/` → validate (§13), check row counts and the manifest →
  swap in → frontiers at zero → install the device Keychain item → apply batches. Each step records
  completion in `staging/` and resumes after termination.
- **Missing, corrupt or stale registry** is not an empty account. A device seeds only when the
  record is absent *and* no vault zones exist. Otherwise it never auto-seeds: it goes to
  `NeedsRepair`, where an enrolled device whose header verifies against exactly one zone can
  conditionally replace the record (fetched record + `.ifServerRecordUnchanged`, or create-only when
  absent); anything else needs an explicit user decision.
- **A different remote vault:** if the registry names another vault, the device offers to join it
  (empty local vault only) or keep its local vault unsynced; it never seeds a second vault.
- **Restore** (R-12) produces a detached vault: new `local_instance_id`, a persistent `detached`
  marker in `sync_state`, new producer id, no zone binding. It can't enable sync on the source
  vault's zone; publishing restored data uses §14. Deleting and reseeding a zone under the **same**
  vault id is not allowed: stale peers would mistake the replacement for their original zone.

### 13. Revisions, conflicts and projection

> **Amended 2027-01-02** by [spec 010](../../specs/010-sync-conflict-rules/spec.md) (its D6 = B), rebased on
> kafkade-core's delivery (ADR-016): kafkade-core orders and delivers batches; ldgr owns what is inside them and the
> rules below. Producer streams, sealing order and delivery prerequisites are kafkade-core's and no longer defined
> here. Details: the spec's [research](../../specs/010-sync-conflict-rules/research.md) R1–R12,
> [data model](../../specs/010-sync-conflict-rules/data-model.md) and
> [change format](../../specs/010-sync-conflict-rules/contracts/change-format.md). **Accepted by the maintainer on
> 2027-01-02**, as amended; the rest of this ADR stays `Proposed`.

- **Synced item kinds:** Account, Transaction (with its postings and tags, atomic), Commodity definition, Price,
  ImportRule, CsvProfile. Budget and Goal stay defined for dormant clients but aren't produced by the alpha.
- **Revision** = full item state (canonical content: no timestamps or local counters) + a random 128-bit id +
  `parents` (the revisions of the same item it replaces) + **basis** (for each other ldgr **author**, the highest
  revision number of that author the writer had applied) + its own author and number. An author is one installation:
  a random id made with the library. Revision ids never depend on kafkade-core streams, so a new stream after a join,
  restore or reinstall renames nothing. At sealing, the basis gives kafkade-core's `needs`.
- **Change set** = one author's consecutive revisions, the `data` of one kafkade-core batch, with ldgr's own
  `data_version` (change format 1). It is applied all or nothing, together with the author's applied number.
- **Baseline and roots.** The migration records which items exist (membership only). A baseline item has a root
  revision, id `SHA-256("ldgr/v1/root" ‖ kind ‖ item id)[..16]`, whose content is materialized from its row just
  before its first change and never changes after; that change names it as parent. Items created later have no root.
  Nothing is back-filled; a seed carries the baseline and the roots.
- **Current versions.** Two revisions of one item are **equivalent** when they have the same content and the same
  parents; seeing one counts as seeing all. An item's current versions are its revisions that aren't an ancestor of
  another (ancestry closed under equivalence). One distinct content: settled. More: **conflict**, identity
  `SHA-256("ldgr/v1/conflict" ‖ kind ‖ item id ‖ sorted current ids)`, the same on every device. Equal content alone
  isn't equivalence: X→Y on one device and Y→X on the other is a conflict.
- **Provisional version** for registers, reports, the Dashboard and export: among current versions that aren't
  deletions (or all, if all are), the one with the greatest id in byte order. No clocks. Totals that include it are
  marked unresolved (R-16).
- **Resolution** = a revision whose `parents` are **all** current versions, naming the conflict identity it was made
  for; refused locally if that identity is no longer current. Keep one version or write a new one, for every kind,
  with an edit's checks (keeping a deletion always passes), so a valid way out always exists. Different resolutions
  that meet are a new conflict; identical ones settle.
- **Deletes** are deletion revisions; delete against a concurrent edit is a conflict; delete against delete isn't.
- **Local edits of a conflicted item** are refused with `Conflicted`; the owner resolves first.
- **Projection.** The canonical tables hold each item's settled or provisional version and are recomputed for every
  item whose revisions change, in the same transaction; `item_state` records current versions, conflict identity and
  flags. The revision log (no pruning in the alpha) is never replayed to build the tables.
- **Flags**, derived from the projection and the bases, clear themselves when their cause is gone:
  - **name collision**: two non-deleted accounts with the same name ignoring case, archived included. Account
    identity is its id; a rename is an edit. Hierarchy comes from names, so a parent's rename never breaks a child.
    The active-name index is not unique; local writes refuse any taken name, including one in collision;
  - **price collision**: two non-deleted prices for one commodity, currency and day with different values;
  - **posting to an archived account**, per posting: the revision where the posting got its current account and
    amount didn't see the start of the account's current archive period (postings keep their ids across edits; a
    rename while archived isn't a new start, unarchiving ends the period);
  - **duplicate import**: two transactions with the same import key (account, commodity and bank id, set only by
    statement import), written concurrently.
  - "Saw" is exact from the basis: r saw s when `s.number ≤ r.basis[s.author]` (r's own author: `r.number − 1`).
- **Checking incoming revisions, with the functions local writes use** (balance per commodity, exact amounts, valid
  names, known references):
  1. **Where it was made**: each revision of a set, in order, against its writer's view (everything it saw, earlier
     revisions of the set and roots included): references must exist there, and a new or changed posting's account
     must not be archived there; parents must be known revisions or roots of the same item; a known id must have the
     same content; a resolution's parents must be the writer's current versions. A failure **holds** the whole change
     set: kept, not applied, not dropped; later sets from that author wait; the owner is told. A set whose basis isn't
     applied yet, or with a newer change format, **waits**.
  2. **Against the result**: clashes that only come from concurrency (a posting to a concurrently archived account,
     two accounts given one name) are applied and flagged.
- **Accounts and postings.** The app doesn't delete accounts; if it ever does, deleting one that postings reference
  stays refused locally.
- **Order independence** is a test gate: every fixture, in every delivery order its bases allow, ends with the same
  projection, conflicts and flags on every simulated device.

### 14. Move to a new vault (compromise recovery and publishing a restore)

Replacement is a **snapshot** operation, resumable from a replacement record persisted locally at
the start. Rust copies a verified ledger store-to-store into a new vault: new VK, `vault_id`, slots
(new recovery key; master password re-entered or changed), `local_instance_id` and producer id. The
**registry CAS in step 5 is the single commit point**; before it, the old vault remains the active
one.

**Snapshot source and authorization.**

- From an **enrolled device** (compromise recovery), the source is its own store after fetching and
  applying everything in the old zone; it is already authorized for the old vault.
- From a **detached restore** with **no remote vault** in the account, there is nothing to replace:
  the copy is moved to a new vault and seeded normally (§12) — no old zone, key or registry claim.
- From a **detached restore** while an **active vault exists**, the source is the detached package
  only; it never attaches to the old zone. Writing `replacing` or `Retired` needs the active vault's
  key, so the user must first authorize to that vault (master password or recovery key, verified
  against its CloudKit header per §6). The old zone is inspected for its per-producer frontier, and
  the user confirms that changes published there after the backup won't be in the new vault.

With sync on:

1. Conditionally update the registry to `{old vault_id, state: replacing, operation_id}`, sealed with
   the old seed key so old peers can verify it. `operation_id` is 16 random bytes identifying this
   replacement; commit and cancel are conditional on the exact claim (record change tag **and**
   `operation_id`). Peers that see it stop uploading to the old zone, keep new changes
   pending, and show "Another device is replacing this vault". `Replacing` is not terminal: any
   enrolled device can cancel that exact claim (conditional update back to `active`), and a cancelled
   or abandoned replacement leaves the old vault active. A device whose claim was cancelled while it
   was offline finds a different registry state on its next read and abandons its operation without
   cleanup.
2. Take the snapshot from the source above and record the old zone's per-producer frontier.
3. Seed the new zone from the snapshot (§12 replacement variant: parts, descriptor and the new
   header's Keychain item staged and verified; no activation).
4. Re-check the old zone: records beyond the recorded frontier mean a peer published during the
   switch. They're listed, and the user decides whether to restart from step 2 or continue without
   them.
5. **Commit:** conditionally update the registry, on the exact claim, to
   `{new vault_id, state: active, seed_id: new}`. **No cleanup follows an ambiguous result** (timeout,
   network loss): both zones are kept until a verified registry read establishes the outcome. If the
   read shows the new vault, the commit happened; if it shows this exact claim still `replacing`, the
   commit can be retried or cancelled; anything else means the claim's outcome is unknown, because the
   registry only proves what is active *now* (A→B may have committed and then been replaced by B→C).
   Once a commit has been **attempted**, the new zone is never deleted automatically: it is kept
   (and listed to the user) unless there is durable proof it never committed — a definite rejection of
   the CAS by CloudKit. The commit-attempt marker is persisted locally **before** the CAS is sent, and a
   rejected *retry* is not proof that an earlier timed-out attempt failed. Without an attempted commit, a cancelled or lost claim may delete its own
   unactivated zone. In every case the vault the registry names stays active.
6. After the commit, save the `Retired` notice in the old zone (sealed with the old key: successor
   `vault_id` and the snapshot frontier) so old peers can verify the replacement without the new
   key. A crash between steps 5 and 6 resumes at step 6; peers already treat a registry naming
   another vault as replaced.

Old peers that see the registry naming another vault, or a verified `Retired` notice **after** that
registry change, go to `Replaced`: they stop syncing, keep their old vault as a detached copy so
pending or later changes aren't lost, and offer to join the successor as a new, empty enrollment, or
to export those changes. The new vault is an ordinary `active` vault; clean devices join it normally
(§12).

The old zone is **never deleted automatically** — only on explicit user action, with a warning that
names any device whose changes postdate the snapshot. The old VK is never used again but can't be
revoked from copies made before. Fallback if this isn't ready: encrypted backup → restore →
export/import (documented). Tests include a stale peer uploading during replacement, a failed commit
CAS, a commit that succeeds server-side but returns a timeout, the same timeout followed by a second
replacement (A→B→C) before the first device reconnects, cancel-and-restart while the first
device is offline, a crash immediately after a successful commit, and a crash at every other step.

### 15. Version safety

An unknown `env_version`, `kind`, or a `schema_version` newer than this build keeps the record in the
inbox, pauses sync, and shows "Update ldgr to keep syncing". Local data stays intact; later records
from that producer wait behind it (§11).

### 16. Enrollment state machine

Rust owns the decisions; Swift feeds observations (account status, zone list, registry, `Header`,
Keychain items) and performs side effects.

```text
SyncOff (incl. detached restores: enabling sync offers §14 instead)
 └─ enable → CheckingAccount
      ├─ no iCloud account / restricted ─────────────────────────────→ AccountUnavailable
      ├─ account differs from the enrolled one ──────────────────────→ AccountChanged (no upload, no delete)
      ├─ registry absent & no vault zones ────────────────────────────→ Seeding → Enrolled
      ├─ registry missing/corrupt/stale & vault zones exist ─────────→ NeedsRepair
      ├─ registry preparing (other device) ──────────────────────────→ WaitingForSeed
      ├─ registry preparing (this vault) ────────────────────────────→ Seeding (resume)
      ├─ registry active = this vault & enrolled ────────────────────→ Enrolled
      ├─ registry active & local vault empty
      │     → AwaitingHeader ("hasn't synced") → AwaitingCredential (password | recovery key)
      │     → Adopting [header ✓ parts ✓ built ✓ validated ✓ swapped ✓ key ✓] → Enrolled
      ├─ registry active = other vault & local vault populated ─────→ RefusedDifferentVault
      └─ records without Header, id mismatch, fork ──────────────────→ PausedIntegrity
      ├─ registry replacing (other device) ─────────────────────────→ PausedReplacing (cancelable)
      ├─ registry replacing (this device) ───────────────────────────→ Replacing (resume §14)
      ├─ registry active = other vault & this vault was enrolled ───→ Replaced (§14)
Enrolled ⇄ PausedVersion | PausedIntegrity | Quarantined | AccountChanged | Replaced (§14)
```

A missing Keychain item never means "new vault".

### 17. FFI and Swift split

- **Rust:** header encode/decode, slots, manifest, KDF and policy, envelopes, producers, outbox,
  inbox, ordering, seed build/verify/install, revisions, projection, conflicts, validation, the
  enrollment state machine, §14.
- **Swift:** Keychain items and access control, CloudKit (zones, records, change tokens, CAS saves),
  `LAContext`, file protection and backup exclusion, staging directories, background-task
  assertions.
- **Across the FFI for sync:** record names and envelope bytes only; plaintext never crosses for
  sync. The store actor (N-11) owns cancellation and key clearing on lock.

### 18. What Apple can observe

CloudKit and iCloud Keychain see: the zone names (vault ids); record names (producer ids, sequence
numbers, seed id, part numbers and count); the envelope's authenticated header fields, including
**dependency lists** (which producers' sequence numbers a batch builds on), `schema_version` and
`key_epoch`; record counts; **padded** sizes (bucket); timing; Keychain item names (vault id, commit
ids); the registry pointer; and the iCloud account. They don't see amounts, payees, account names,
commodities, exact plaintext lengths, keys or credentials. The wrapped password slot is in iCloud
Keychain (end-to-end encrypted by Apple) and on devices; offline guessing against it needs that
material plus the Argon2id cost (§4). The threat model and privacy inventory are updated in #384.

### 19. Freeze criteria

The formats in §§2, 3, 9, 10 and 13 freeze (ADR-012 D-14) when all of these pass:

1. **Vectors** for header v2 (complete and recovery-only), slots, manifest, every derived key and the
   record envelope, generated and checked in CI.
2. **Convergence fixtures** (R-15/R-16) in both delivery orders, plus: lost change token, ambiguous
   save, continuity loss with pending edits (reseal keeps revision ids and parents), a copied install
   racing the continuity check (create-only refusal), a consumer waiting on a quarantined predecessor,
   an offline posting sealed after a concurrent account deletion, a reference straddling rotation, an
   edit during seed preparation, a crash after a seed part save and after the descriptor save,
   a stale peer uploading during replacement, CAS race
   and delete-before-save on a header change, `header.pending` recovery in each outcome, concurrent
   seed, registry missing/stale/repair, interrupted adoption at every step, collision and
   delete/posting order independence, and §14.
3. **Signed two-device runs** on the owner's iPhone and Mac: seed, join, offline edits on both,
   password change propagating, recovery-key-only recovery with iCloud Keychain unavailable
   (relaunch, backup and offline restore with the recovery key, all while Keychain is unavailable;
   then setting a new password once it returns), iCloud sign-out, lock during a write.
4. **Measurements:** the Argon2id floor (§4), and replay time and storage on an import-heavy 10-year
   fixture (N-09) with the full revision log and a single seed.

## Consequences

**Positive:**

- Every sync record is bound to its vault, producer, sequence and name; reordering, duplicates,
  retries and lost tokens can't lose or double-apply data, and observed gaps are never skipped.
- Concurrent edits are detected from revision history, projection is order-independent, and
  resolutions converge across devices.
- Enrolled devices can't be rolled back to old headers, header changes have one exact commit point,
  and recovery with the recovery key works from CloudKit alone.

**Negative:**

- Much more machinery than v1: revision log, projection, inbox, outbox, registry, staged adoption.
- Header changes need connectivity when sync is on; a recovery-only device can't use the master
  password until the complete header arrives or a new password is set.
- A device wiped before uploading loses its unpublished changes; a missing published record pauses
  dependants until rescued.
- No VK rotation; compromise recovery means moving to a new vault.
- The revision log grows without pruning in the alpha.

**Neutral:**

- The dormant server path can adopt the v2 envelope later (ADR-008 and ADR-011 stay valid).
- Budget and Goal entity kinds remain for dormant clients.

## Alternatives considered

- **Keep v1 and wrap it:** rejected — constant-AAD wraps and batches can't be bound after the fact.
- **CloudKit `encryptedValues`:** rejected — depends on iCloud Keychain material and can block
  recovery with the recovery key alone.
- **Vector clocks only:** rejected — no causal delivery and no ancestry, the root of the stale-drop
  bug.
- **Lamport-ordered provisional heads:** rejected — the clock is sender-chosen; revision-id order is
  deterministic and can't be skewed.
- **Last-writer-wins:** rejected by ADR-003 and ADR-012 D-08 for accounting data.
- **Raw VK in iCloud Keychain (brega/toku "Model A"):** rejected by the owner (ADR-012 D-05).
- **Periodic checkpoints and pruning:** deferred past the alpha; one seed and a full log are simpler
  to reason about at alpha volume.
