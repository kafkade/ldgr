# ADR-016: Adopt the Shared kafkade Vault Format

**Status**: Accepted (the maintainer approved it on 2026-12-26)
**Date**: 2026-12-26
**Decision makers**: @kafkade
**Supersedes**: [ADR-013](013-alpha-vault-key-custody-and-cloudkit-sync.md) (proposed) for the record format,
cipher, key header, recovery key, registry and backup
**Amends**: [ADR-012](012-iphone-mac-first-product-direction.md) D-05, D-07 and D-14;
[ADR-010](010-local-working-store-at-rest-encryption.md) (database key);
[ADR-006](006-licensing.md) (licence); and in [release-alpha.md](../release-alpha.md) J1, J8, J11, R-01, R-12,
R-17, N-01 and N-12
**Issue**: #357

## Context

[kafkade-core](https://github.com/kafkade/kafkade-core) holds one privacy and vault design for every kafkade
app: the [design](https://github.com/kafkade/kafkade-core/blob/main/docs/design.md) and the
[vault format](https://github.com/kafkade/kafkade-core/blob/main/docs/vault-format.md), approved on 2026-12-25 as
the basis for work, at version 0 and for test data only. ldgr uses the **Protected** key policy
([two key policies](https://github.com/kafkade/kafkade-core/blob/main/docs/design.md#two-key-policies)): a password
or the recovery code unlocks the vault key.

kafkade-core's roadmap lists the
[ldgr decisions it reopens](https://github.com/kafkade/kafkade-core/blob/main/docs/roadmap.md#accepted-decisions-this-reopens):
ADR-013, still a proposal (record format, cipher and backup; the password-wrapped key stays); R-12 and R-17 (a
backup no longer includes the key header, and only its own passphrase opens it); the registry, which becomes a
simple pointer; and ADR-006 (licence). Each app approves those changes in its own repository.

Since 2026-12-25, ldgr has [paused](https://github.com/kafkade/kafkade-core/blob/main/docs/roadmap.md#paused)
building the parts that would be replaced: #373 (backup), #376 (sync envelope), #378 (checkpoint), #379 (iCloud
transport) and #380 (enrollment). #357 stays open: its decisions feed the Protected policy.

Nothing in kafkade-core is built except `kafkade-store`'s migration runner (`v0.1.0`). kafkade-core's
[spec 004](https://github.com/kafkade/kafkade-core/blob/main/specs/004-crypt-keys/spec.md), accepted on
2026-12-26, builds the Protected key header, password hashing and recovery code first, with ldgr as the
Protected pilot. ldgr's own vault v1 code (`crates/ldgr-core/src/crypto/`) is built. This ADR doesn't change that
code. Everything below is a decision, not shipped behaviour.

## Decision

ldgr adopts the shared vault format with the **Protected** key policy. The format lives in kafkade-core. ldgr
links to it and doesn't copy it.

### What changes

| Area | Before | After, in the shared format |
| --- | --- | --- |
| Recovery | A 256-bit recovery key, 52 Crockford Base32 characters (ADR-013 §4) | The shared 30-character recovery code: 128 random bits with a typo check, still opening its own slot. [D2](https://github.com/kafkade/kafkade-core/blob/main/docs/vault-format.md#why-a-short-recovery-code-is-enough-d2); [The code](https://github.com/kafkade/kafkade-core/blob/main/docs/vault-format.md#the-code) |
| Cipher and hashing | AES-256-GCM, HKDF-SHA256 and SHA-256, with `ldgr/v2/…` labels (ADR-013 §3) | XChaCha20-Poly1305, HKDF-SHA256 and SHA-256, with the shared labels. [D6](https://github.com/kafkade/kafkade-core/blob/main/docs/vault-format.md#decisions); [Common rules](https://github.com/kafkade/kafkade-core/blob/main/docs/vault-format.md#common-rules) |
| Key header | Header v2 with a manifest MAC (ADR-013 §2) | The shared Protected key header (`KHDR`), with a password slot and a recovery slot. [Protected: the key header](https://github.com/kafkade/kafkade-core/blob/main/docs/vault-format.md#protected-the-key-header) |
| Password hashing | Argon2id, ceilings of 256 MiB on iOS and 1 GiB on macOS, `p` up to 8 (ADR-013 §4) | Argon2id within the format's limits. Its lower limits are provisional and are measured during ldgr's pilot ([spec 004](https://github.com/kafkade/kafkade-core/blob/main/specs/004-crypt-keys/spec.md) D2) |
| Keys | `ldgr/v2/sqlcipher`, `ldgr/v2/sync` and producer and seed keys (ADR-013 §3) | The vault key derives the database key and the root key, and the root key derives record keys. [Keys](https://github.com/kafkade/kafkade-core/blob/main/docs/vault-format.md#keys) |
| Sealed record | `LDS2` with its delivery dependencies in the clear (ADR-013 §10) | One shared sealed record. What a batch needs from other streams is inside the encryption. [Sealed record](https://github.com/kafkade/kafkade-core/blob/main/docs/vault-format.md#sealed-record); [Batches](https://github.com/kafkade/kafkade-core/blob/main/docs/vault-format.md#batches-kind-3) |
| Ordering | Producers, sequences and seed parts (ADR-013 §11, §12) | Shared streams, stream heads, checkpoints and snapshots. Streams still apply in order, and a gap is never skipped |
| Registry | A registry zone with a sealed `active` record in `preparing`, `active` or `replacing` state (ADR-013 §9, §12, §14) | A simple pointer, `p`, that names the current library. It is a signpost, not proof. [Where a library lives](https://github.com/kafkade/kafkade-core/blob/main/docs/vault-format.md#where-a-library-lives) |
| Backup | An archive with the key header, opened with the master password or the recovery key (R-12) | The shared backup file: age with a passphrase, around a restricted tar archive. It holds no keys, header, slots or recovery code, and only its own passphrase opens it. [D3](https://github.com/kafkade/kafkade-core/blob/main/docs/vault-format.md#why-one-ldgr-backup-cant-have-two-secrets-d3); [Backup file](https://github.com/kafkade/kafkade-core/blob/main/docs/vault-format.md#backup-file) |
| Restore | A detached vault that opens with the backup's old credentials (ADR-013 §12) | The shared [restoring](https://github.com/kafkade/kafkade-core/blob/main/docs/vault-format.md#restoring) rules. A restored library has new keys, a new password and a new recovery code, and no link to sync |
| Local library | ldgr's own package layout and keyed open (ADR-013 §1, ADR-010) | The shared [safe opening](https://github.com/kafkade/kafkade-core/blob/main/docs/design.md#safe-opening) and key check. [Local library](https://github.com/kafkade/kafkade-core/blob/main/docs/vault-format.md#local-library) |

### What ldgr keeps

As kafkade-core
[lists for ldgr](https://github.com/kafkade/kafkade-core/blob/main/docs/vault-format.md#what-changes-in-each-app):

- The vault key is wrapped by the password and by the recovery code, and nothing else.
- The password slot never goes to the cloud. Only the recovery-only form of the header does.
- Devices pin the header's revision and commit, and refuse anything older.
- Recovery with the code works without iCloud Keychain.
- The key never changes in place. If it may be known, ldgr moves to a new library
  ([D5](https://github.com/kafkade/kafkade-core/blob/main/docs/vault-format.md#decisions),
  [Moving to a new library](https://github.com/kafkade/kafkade-core/blob/main/docs/vault-format.md#moving-to-a-new-library)).
  A new password or code replaces only its slot
  ([Changing them, Protected](https://github.com/kafkade/kafkade-core/blob/main/docs/vault-format.md#changing-them-protected)).
- Streams apply in order.

Encryption at rest is always on, with no setting to turn it off and no fallback to an unencrypted library
([Encryption is always on](https://github.com/kafkade/kafkade-core/blob/main/docs/design.md#encryption-is-always-on)).
A missing key or a failed check never creates, resets or replaces a library.

ldgr's own policy stays in ldgr:

- Merge and conflict rules: ADR-003, ADR-012 D-08 and ADR-013 §13 (revisions, projection and user review,
  #377). They are ldgr's app data inside each batch.
- The passphrase policy beyond the format's minimum (ADR-013 §4: a `zxcvbn` score of at least 3), which the
  format allows.
- Daily unlock with a device-only biometric Keychain item (ADR-012 D-05, ADR-013 §5), local file protection
  (ADR-013 §8), store safety (R-03) and screens.
- The warned plaintext export ([ADR-015](015-plaintext-export.md)). It is the separate unencrypted copy the
  design allows.

### Dropped

No real ldgr library, backup or archive exists, so nothing is carried over. ldgr keeps no import,
carry-over or compatibility path for vault v1 (`vault.ldgr`), ADR-013's v2 package, header and `LDS2`
envelope, the sync blob v1, the 52-character recovery key, or the old registry. Existing stores stay as R-03
says: left untouched, with an explicit reset.

There are no per-app options beyond what the shared format defines. The dormant CLI, if it returns, uses the
same shared format and backup file as the app.

### When it lands

ldgr adopts the shared code in kafkade-core's phases, and nothing here works before then:

- [Phase 1](https://github.com/kafkade/kafkade-core/blob/main/docs/roadmap.md#phase-1-storage-and-keys): storage
  and keys. ldgr is the pilot for the Protected policy. Vault creation, unlock and recovery (R-01, R-02) move to
  the shared code here, and the Argon2id lower limits are measured on the slowest supported iPhone.
- [Phase 2](https://github.com/kafkade/kafkade-core/blob/main/docs/roadmap.md#phase-2-backups-and-deletion):
  backups. R-12, and with it stage M1, waits for this phase. #373 stays paused until then.
- [Phase 3](https://github.com/kafkade/kafkade-core/blob/main/docs/roadmap.md#phase-3-sync): sync. Stage M2
  (R-14…R-18) waits for this phase. #376, #378, #379 and #380 stay paused until then.
- [Phase 4](https://github.com/kafkade/kafkade-core/blob/main/docs/roadmap.md#phase-4-fix-the-format-then-real-data)
  fixes the format at version 1. That replaces ADR-012 D-14's format freeze. Nothing waits for Phase 4, but until
  it is done, use only data you can afford to lose.

Each step that changes a saved format gets its own spec. ldgr's current crypto stays as it is until then, and
may sit behind a temporary adapter that a later phase removes.

### Licence

ldgr moves to `AGPL-3.0-only`, with the kafkade
[names policy](https://github.com/kafkade/kafkade-core/blob/main/TRADEMARKS.md)
([licensing](https://github.com/kafkade/kafkade-core/blob/main/docs/licensing.md)). ADR-006 records it. The
relicensing was done on 2026-12-26, so ldgr may ship a shared package.

## Consequences

**Positive:**

- ldgr gets storage, keys, backups and sync once, shared with six other apps, instead of building and reviewing
  ADR-013 alone.
- A backup opens with the standard `age` and `tar` tools, without ldgr.
- Batch dependencies are no longer visible to CloudKit.

**Negative:**

- A backup no longer opens with the master password or the recovery code. Its own passphrase is one more
  secret to keep.
- The recovery code is 128 bits instead of 256. It is random, so it can't be guessed in practice.
- Stages M1 and M2 in [release-alpha.md](../release-alpha.md) now wait for kafkade-core's phases.
- Backups use scrypt, not Argon2id. The gain is a public format, not stronger password protection.

**Neutral:**

- ldgr's merge rules, revision log and conflict review carry over as they are.
- The vault v1 code and its vectors will be replaced, not migrated.

## Approval

| Date | Decision |
| --- | --- |
| 2026-12-26 | Approved by the maintainer: "I approve the decisions the shared design overturns for brega, ldgr and rook" |

## References

- kafkade-core: [design](https://github.com/kafkade/kafkade-core/blob/main/docs/design.md),
  [vault format](https://github.com/kafkade/kafkade-core/blob/main/docs/vault-format.md),
  [roadmap](https://github.com/kafkade/kafkade-core/blob/main/docs/roadmap.md),
  [spec 004](https://github.com/kafkade/kafkade-core/blob/main/specs/004-crypt-keys/spec.md),
  [licensing](https://github.com/kafkade/kafkade-core/blob/main/docs/licensing.md)
- ADR-003, ADR-006, ADR-010, ADR-012, ADR-013, ADR-015
- Issues: #357, #373, #376, #377, #378, #379, #380, #388
