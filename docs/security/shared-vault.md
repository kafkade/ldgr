# ldgr's vault: the shared kafkade format

ldgr keeps the ledger in kafkade-core's shared
[vault format](https://github.com/kafkade/kafkade-core/blob/main/docs/vault-format.md), with the **Protected** key
policy ([ADR-016](../adr/016-adopt-shared-kafkade-vault-format.md)). The format, its keys and every check on them
are kafkade-core's; ldgr uses `kafkade-crypt` and `kafkade-store` from a kafkade-core release and doesn't copy or
restate them. This page says only what ldgr adds and where things live. Spec
[003](../../specs/003-shared-vault-pilot/spec.md) is the change that adopted it.

The format is at version 0 until kafkade-core's Phase 4: use only data you can afford to lose.

## What is kafkade-core's

- The vault key, the database key derived from it, and the key header (`KHDR`) with a password slot and a
  recovery slot ([Protected: the key header](https://github.com/kafkade/kafkade-core/blob/main/docs/vault-format.md#protected-the-key-header)).
- Password hashing (ldgr uses kafkade-core's default settings) and which passwords are valid at all.
- The 30-character recovery code and its typo check
  ([the code](https://github.com/kafkade/kafkade-core/blob/main/docs/vault-format.md#the-code)).
- Changing the password or the code, revisions and refusing older headers
  ([changing them, Protected](https://github.com/kafkade/kafkade-core/blob/main/docs/vault-format.md#changing-them-protected)).
- The key check (`KCHK`) and safe opening of the SQLCipher database
  ([local library](https://github.com/kafkade/kafkade-core/blob/main/docs/vault-format.md#local-library)), and the
  schema migration runner.

## What ldgr adds

- **A stronger password rule**: a `zxcvbn` score of at least 3, with the vault's name as a hint, on top of the
  format's rules (ADR-013 §4, provisional).
- **Two-step creation**: nothing is written until the recovery code is typed back.
- **Recovery on this device**: the code opens the vault, and a new master password must be set before the ledger
  shows.
- **Face ID / Touch ID** through a device-only Keychain item that holds the vault key.
- **Lock files** that keep two creations, or a reset and an open library, from meeting.

## Files in the vault directory

| File | What it is |
| --- | --- |
| `library.khdr` | Key header, complete form. Written last when a vault is created |
| `library.khdr.pending` | A changed header before it replaces `library.khdr`. Discarded at the next open |
| `library.khdr.tmp-` + 32 hexadecimal digits | The header's temporary file while a new vault's header is written |
| `library.db` (+ `-journal`, `-wal`, `-shm`) | The SQLCipher database. It appears only once fully created, migrated and given its first rows (the vault's name and the remembered revision) |
| `library.db.kchk` | The key check |
| `library.db.creating-…`, `library.db.kchk.tmp-…` (16 hexadecimal digits) | kafkade-store's temporary files while it creates the database or writes the key check; never a library |
| `library.db.lease` | kafkade-store's lease: held shared while a vault is open, exclusive to create, repair or reset it. Empty; removed with the library. Backup and export skip it |
| `.create.pending` | ldgr's proof of its own creation stopped before `library.khdr` was written; backup and export skip it |
| `vault.ldgr`, `vault.db…` | A vault from an earlier test build ([vault v1](vault-format-spec.md)). Never opened or changed; only reset removes it |

Creating a vault asks kafkade-store whether any of the library's files is already there, and refuses if one is.
Cleaning up an interrupted or failed creation, and reset, remove only the names in this table: ldgr's own names
first (the vault v1 names too, for reset), then kafkade-store's shared removal (`kafkade_store::remove`) takes the
library, with the lease's file, under the lease already held. Reset also removes the folder once it's empty; any other
file in the folder is left alone. A reset stopped part way leaves a library nothing can open, and resetting again
finishes it. A creation's marker goes last, so a cleanup stopped part way is finished by the next creation.
Another window or process holding the vault open makes a reset refuse and a creation at the same path wait, then
report it's busy.

Face ID / Touch ID unlock checks the key header with the stored vault key (`KeyHeader::verify`) before opening, and
raises the remembered revision like a password unlock. A header that doesn't match makes the app forget the stored
key and ask for the password (spec 007).

## Keychain items (device only, never synced)

| Item | Holds | Access |
| --- | --- | --- |
| `vault.<library id>` | The vault key, for Face ID / Touch ID | Face ID, Touch ID or the device passcode (user presence); needs a passcode |
| `header-seen.<library id>` | The highest header revision and commit this device has seen | After first unlock |

kafkade-core's `KafkadeKeychain` names, writes and reads both items, checks whether the vault key is there without a
prompt, and lists ldgr's items so a reset can delete them; ldgr decides what goes in them. The vault folder
gets complete file protection through `KafkadeProtection` on iPhone and stays in device backups.

The password is never stored. Reset deletes both items with the vault.

## Limits

- **Nothing leaves the device yet.** iCloud sync, the recovery-only header in CloudKit, recovery on a new device
  and backups come with kafkade-core's Phases 2 and 3.
- **A new recovery code doesn't change the key.** Someone who saw the old code could still open an older copy.
  Moving to a new library, the format's answer, isn't built yet.
