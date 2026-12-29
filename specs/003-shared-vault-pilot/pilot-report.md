# ldgr's Protected pilot: report for kafkade-core's Phase 1 stop and check

Draft for the maintainer to file in kafkade-core (kafkade/kafkade-core#25) and link from #455. From
spec [003](spec.md), implemented 2026-12-27 against kafkade-core `v0.2.0` (`542b1b2`), moved to `v0.2.1`
(`317929b`) on 2026-12-28, with KafkadeKit and `kafkade-testkit` adopted on 2026-12-29, all moved to `v0.2.2` (`0e481cc`) the same day.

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
| S6 | `kafkade_store::create` uses its own temporary name | ldgr can only prove which leftover files an interrupted creation owns through its own marker file | Document the temporary name, or report it from `create` |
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
