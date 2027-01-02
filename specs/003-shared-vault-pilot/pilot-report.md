# ldgr's Protected pilot: report for kafkade-core's Phase 1 stop and check

Draft for the maintainer to file in kafkade-core (kafkade/kafkade-core#25) and link from #455. From
spec [003](spec.md), implemented 2026-12-27 against kafkade-core `v0.2.0` (`542b1b2`), moved to `v0.2.1`
(`317929b`) on 2026-12-28, with KafkadeKit and `kafkade-testkit` adopted on 2026-12-29, all moved to `v0.2.2` (`0e481cc`) the same day,
and to `v0.3.0` (`b8be654`) by spec [004](../004-kafkade-core-v0-3-0/spec.md) (see [below](#kafkade-core-v030)).

## Password hashing (spec 004 D2)

Settings: `HashingSettings::DEFAULT` (131,072 KiB, 3 passes, 1 lane), and the same with 4 lanes for comparison.
10 runs each; times are `kafkade-crypt`'s `create_vault` and `unlock_with_password`.

| Device | OS | Build | Create (median / max) | Unlock (median / max) | Peak memory |
| --- | --- | --- | --- | --- | --- |
| Maintainer's Mac (host test) | macOS 26 | release, `cargo test` | 148 / 167 ms (1 lane); 151 / 152 ms (4 lanes) | 148 / 150 ms (1 lane); 151 / 153 ms (4 lanes) | not measured |
| Maintainer's Mac (app), Apple M4 Pro, 48 GB | macOS 27.3 | release XCFramework, `VaultPerformanceUITests`, 2026-12-29 | 203 / 225 ms | 166 / 178 ms | 239 MB (app) |
| Slowest iPhone iOS 26 supports (A13) | | release XCFramework, `VaultPerformanceUITests` | Blocked: no A13 iPhone yet | Blocked | Blocked |

Procedure: [quickstart §5](quickstart.md#5-password-hashing-on-devices-user-story-5).

## Special cases

Each is a place where the pilot needed something `v0.2.0`'s public API doesn't offer. ldgr didn't work around
any of them with its own format code.

| Id | What | Effect in ldgr | Suggestion |
| --- | --- | --- | --- |
| S1 | No public way to check a key header's `mac` with a vault key the app already holds | Face ID / Touch ID unlock proves the key only by opening the database; it never raises the remembered revision | A public `KeyHeader::verify(app, &VaultKey)` |
| S2 | `kafkade-store` has no lock or lease | ldgr keeps its own `.create.lock` and `.open.lock`, so reset can't delete a library another window has open | A shared lease for create, open and remove, since every app with reset needs it |
| S3 | `argon2` is built without its `parallel` feature | 4 lanes take as long as 1 (table above), so lanes above 1 give the app nothing | Decide the lane count with the device timings; enable `parallel` if lanes above 1 are meant to shorten unlocks |
| S4 | The header's hashing settings and salt aren't readable | ldgr's dormant two-secret sign-in can't read them; ldgr's tests read the settings at byte offsets | Read-only accessors for the settings |
| S5 | `RecoveryCode` has no equality | Confirming a typed code compares `display()` strings | `PartialEq` in constant time |
| S6 | `kafkade_store::create` uses its own temporary name | ldgr can only prove which leftover files an interrupted creation owns through its own marker file | Fixed in `v0.3.0`: `LibraryPaths` and `Leftover` name the files and leftovers. ldgr keeps its marker for a library created but not yet given its key header |
| S7 | The provider check is exact, and Cargo can unify an OpenSSL SQLCipher into an Apple build when other crates in the workspace need it | A workspace that builds dormant crates alongside the app had to add a feature to name OpenSSL there | Note it in the conventions for apps with several crates |
| S8 | The NFC-normalized password isn't exposed | ldgr normalizes once more, only to score the password with `zxcvbn` | `NewPassword` exposes the normalized text for scoring |
| S9 | `open` repairs a journal before the app can check its remembered revision | A rolled-back library's journal may be repaired before ldgr refuses it | A read-only step that lets the app check before any repair |
| S10 | `create` syncs the new database through a read-only handle (`create.rs:71`); Windows refuses that (`FlushFileBuffers` needs write access), and kafkade-core's CI has no Windows leg | Every vault creation failed on Windows | Fixed in `v0.2.1` (#36), with a Windows CI job |
| S11 | `KafkadeKeychain`'s Face ID options are `userPresence` or `currentBiometry`; ldgr used the current biometric set *or* the passcode | ldgr uses `userPresence` (keeps R-02's passcode fallback); a new face or finger no longer invalidates the item, which needs the passcode anyway | Document why the combination isn't offered, or offer it |
| S12 | `coverWhenInactive` must be applied to every sheet | ldgr keeps its own cover window above all sheets and uses only `shouldCover(_:)` | A window-level cover that sits above sheets |
| S13 | `KafkadeKeychain` has no prompt-free "is the item there" check (its probe is internal), no way to find the team prefix for the required access group, and no way to list or delete an app's items | ldgr keeps a small attributes-only query to decide whether to offer device unlock, reads the access group from an `Info.plist` key filled at build time, and lists items under its service for reset and cleanup | Public `exists(_:)`; an access-group helper; delete-all-for-service |
| S14 | `KafkadeTestSupport` links its own copy of `KafkadeKeychain` into an app's test bundle | Builds and runs, but two copies of the module exist in app-hosted tests | Consider a dynamic product or document it |
| S15 | An `Interruption`'s secrets are fixed when it's built, but vaults made in each run have random keys | ldgr's runs name only the made-up password as a secret, and each check scans the run's folder for that run's keys before reopening | Let a check add secrets found during the run |
| S16 | The shared checks can't see SQLite's temporary files, and SQLCipher doesn't encrypt them | ldgr's temporary test was replaced once `v0.2.2` made `kafkade-store` keep temporary storage in memory and refuse code that can't (L19, L20) | Fixed in `v0.2.2` |
| S17 | `inspect` needs the database key, and the conventions' launch rule reads as if every app has its key at launch | A Protected app can't inspect before unlock; ldgr inspects only while creating, and its keyless store state checks names through `LibraryPaths` | A keyless report of which names are present (`Present` without the key), or say in the conventions that Protected apps inspect when they hold the key |
| S18 | Showing row L28 for an app's own calls needs a second process | ldgr's tests run the test binary again as a child to see whether the library is busy | A helper in `kafkade-testkit` that opens a library from another process |
| S19 | Apps keep files beside a library (ldgr: `library.khdr`, `library.khdr.pending`, `library.khdr.tmp-…`) under names the store doesn't reserve | Exact-name cleanup works, but nothing stops a future store name from meeting an app's | A documented namespace for app files beside a library |

## kafkade-core v0.3.0

Moved on 2026-12-29 by spec [004](../004-kafkade-core-v0-3-0/spec.md): every `kafkade-*` crate and KafkadeKit at
`v0.3.0` (`b8be654`). What changed in ldgr:

- Creating passes the `ldgr` migration set to `kafkade_store::create`, so the database appears only once migrated;
  a failed attempt is undone from what `CreateError` says it published.
- Before creating, `kafkade_store::inspect` with the new key decides whether the place is empty; leftovers don't
  count.
- Cleanup after an interrupted creation, and reset, remove only exact names: the library's files and leftovers from
  `LibraryPaths`, and ldgr's own. Look-alike names stay (test `creation_leftovers_are_removed_by_exact_name`).
- ldgr's own tests show rows L27 (`refusal_l27_wal_with_a_stray_journal`) and L28
  (`refusal_l28_an_open_library_keeps_its_locks`, with a child process) through ldgr's calls. Both pass.
- The shared checks C1–C4 pass with the same expected points as on `v0.2.2`.
- Writing a new vault (`vault_creation_write_baseline`, release, maintainer's Mac, two runs each): 29.7 and 30.2 ms
  median on `v0.3.0`, 29.1 and 30.2 ms on `v0.2.2`.

New findings: S17 to S19 above; S6 is answered.

## kafkade-core v0.4.0

Moved on 2026-12-31 by spec [007](../007-kafkade-core-v0-4-0/spec.md): every `kafkade-*` crate and KafkadeKit at
`v0.4.0` (`cc5f892`), kafkade-core's specs 011 and 012. Where each finding stands (kafkade-core's SC-006 for both
specs):

| Id | Status | Replaced in ldgr by |
| --- | --- | --- |
| S1 | Fixed in `v0.4.0` | `KeyHeader::verify` at Face ID / Touch ID unlock, which now raises the remembered revision; the "unlock with your master password once" request is gone |
| S2 | Fixed in `v0.4.0` | `Lease` instead of `.create.lock` and `.open.lock`; header changes serialize through the library's write lock |
| S3 | Open | Waits for the A13 timings (#358) |
| S4 | Fixed in `v0.4.0` | `KeyHeader::password_settings` in ldgr's tests instead of reading bytes |
| S5 | Fixed in `v0.4.0` | `RecoveryCode ==` (constant time) instead of comparing `display()` |
| S6 | Fixed in `v0.3.0` | `LibraryPaths` and `Leftover`; ldgr keeps `.create.pending` for its own unfinished creation |
| S7 | Answered in docs | kafkade-core's conventions on providers in a workspace |
| S8 | Fixed in `v0.4.0`, partly used | `NewPassword::as_str` scores an accepted password; a refused one has no `NewPassword`, so its hint keeps ldgr's NFC pass |
| S9 | Fixed in `v0.4.0` | `opened.header.standing` judges the library after any rollback in the same open, instead of ldgr reading its progress |
| S10 | Fixed in `v0.2.1` | — |
| S11 | Answered in docs | ldgr keeps `userPresence` with the passcode fallback |
| S12 | Fixed in `v0.4.0` | `coverScenesWhenInactive` on iPhone instead of ldgr's cover window |
| S13 | Fixed in `v0.4.0` | `KeychainStore.exists` and `list` instead of ldgr's own queries; the legacy-item sweep is removed |
| S14 | Answered in docs | Hosted tests build `KafkadeKeychain` values themselves |
| S15 | Fixed in `v0.4.0` | `Interruption::secrets_from` adds each run's keys to the shared scan, instead of ldgr's own scan |
| S16 | Fixed in `v0.2.2` | — |
| S17 | Fixed in `v0.4.0` | `kafkade_store::present` in `store_state` |
| S18 | Fixed in `v0.4.0` | `kafkade_testkit::child` instead of ldgr's child-process helper |
| S19 | Fixed in `v0.4.0` | `kafkade_store::folder` sorts the vault folder; ldgr names only its own files |

Errors keep their messages: SQLite failures map by category to ldgr's existing errors, and another connection's lock
is busy, including during a migration step.

## kafkade-core v0.4.1

Moved on 2027-01-01 by spec [009](../009-kafkade-core-v0-4-1/spec.md): every `kafkade-*` crate and KafkadeKit at
`v0.4.1` (`352eab8`). The vault's files and formats are unchanged; a vault made on `v0.4.0` opens as before.

- **kafkade-core's SC-005 for ldgr:** reset and creation cleanup remove the library through
  `kafkade_store::remove`, which takes the library's exclusive lease. ldgr's own removal of the store's names
  (`remove_database_files`, `library_files`, `named_leftovers`, `remove_creation_leftovers`) is deleted; ldgr
  removes only its own names (the key header, `.create.pending`, the header's temporary files and vault v1).
- Reset uses `FolderChoice::RemoveIfEmpty`, so the lease's file and the empty vault folder go too; creation cleanup
  uses `Keep`.
- `RemoveError` holds no path; ldgr shows one retry message, and `NotExclusive` (which its callers can't cause) is an
  internal error.
- Found while adopting: removal consumes the lease, so a creation that clears an interrupted attempt takes the lease
  again before writing. Nothing to report upstream.

## kafkade-core v0.4.2

Moved on 2027-01-02 by spec [010](../010-sync-conflict-rules/spec.md) (User Story 6): every `kafkade-*` crate and
KafkadeKit at `v0.4.2` (`1c5ab07`). The vault's files and formats are unchanged; a vault made on `v0.4.1` opens as
before.

- **kafkade-core's SC-005 (its spec 014) for ldgr:** creating a vault uses `kafkade_store::create_with`, and its step
  writes the `vault_metadata` row and the remembered revision, so a library at the path always has them. ldgr no
  longer writes them after the library appears, and its interruption point between the two (`create schema written`)
  is gone; a new point inside the step (`create first rows written`) leaves none of the library's files.
- `.create.pending` stays, for ldgr's own gap only: a library whose creation stopped before `library.khdr` was
  written. kafkade-core leaves files beside the library to the app (spec 010, D7 = A).
- `CreateWithError::FirstRows` returns ldgr's own error; `CreateError::FirstRowsRefused`, which ldgr's step can't
  cause, is an internal error.
- Found while adopting: `rusqlite`'s progress handler needs `&mut Connection`, so the interruption checks can't tick
  inside the step; they still tick when the new vault is first opened. Nothing to report upstream.
