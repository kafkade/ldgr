# Validation: Apple XCFramework and SQLCipher (CommonCrypto)

**Status**: Validated on macOS, the iOS 26.5 simulator and an unsigned iOS device build; a signed
on-device run is pending #358 / #360
**Date**: 2026-12-01
**Issue**: [#359](https://github.com/kafkade/ldgr/issues/359)
**Requirements**: release-alpha N-02 (encryption at rest), N-07 (CI);
[ADR-013](../adr/013-alpha-vault-key-custody-and-cloudkit-sync.md) §8 (SQLCipher guard)
**Affects**: `crates/ldgr-ffi`, `bindings/swift`, `apps/ios/project.yml`, the CI *Swift (Apple
platforms)* job

## Summary

| Question | Result |
| --- | --- |
| Does `ldgr-ffi` build as an XCFramework for iOS device, iOS Simulator and macOS at the iOS 26 / macOS 26 floor? | ✅ Yes — three slices, arm64 + x86_64 for the simulator and macOS. watchOS slices dropped (dormant). |
| Which SQLCipher crypto backend on Apple? | **CommonCrypto** (Apple's Security framework). Other targets keep vendored OpenSSL. |
| Does an encrypted store work and hold no plaintext on disk? | ✅ Yes — `LdgrSwiftTests` passes on macOS and the iOS 26.5 simulator, including the byte-level ciphertext test and a check that the store's provider is `commoncrypto`. A wrong SQLCipher key is rejected (Rust guard tests and the backend probe below). |
| Can a build silently fall back to plain SQLite? | It could; now it **fails closed**. `ldgr-ffi` refuses to open the store unless SQLCipher is active and the key is in effect, and CI rejects system-SQLite linkage in manifests and in the built apps. |
| Do stores written with the OpenSSL backend open with CommonCrypto? | ✅ Yes (same SQLCipher 4 defaults). |

## Environment

Xcode 27.2 locally (iOS/macOS 26 deployment target), iOS 26.5 simulator, Rust 1.100.1,
`rusqlite` 0.42 / `libsqlite3-sys` 0.40 / `sqlcipher-src` 420 (SQLCipher 4.20, SQLite 3.54.1),
Apple silicon host. CI runs on `macos-latest` (the macOS 26 image) and fails fast if its SDKs are older than 26.

## Backend comparison

`libsqlite3-sys` with `bundled-sqlcipher` uses CommonCrypto (`-DSQLCIPHER_CRYPTO_CC`, links
`Security` + `CoreFoundation`) when host and target are both Apple and no OpenSSL location is
configured (`OPENSSL_DIR`, `OPENSSL_LIB_DIR` + `OPENSSL_INCLUDE_DIR`, or their target-prefixed
forms). `bundled-sqlcipher-vendored-openssl` builds OpenSSL from source and always wins when
enabled.

Clean release build of `-p ldgr-ffi` for `aarch64-apple-ios`:

| | CommonCrypto (`bundled-sqlcipher`) | Vendored OpenSSL |
| --- | --- | --- |
| Build time | 22 s | 39 s |
| `libldgr_ffi.a` size | 26 MB | 36 MB |
| Provider symbol | `_sqlcipher_cc_setup` | `_sqlcipher_openssl_setup` + ~900 `_EVP_*` |
| Dependency to maintain and audit | none (OS-provided) | OpenSSL release cadence and advisories |
| Export compliance | OS-provided encryption | bundled third-party encryption |

**Decision:** Apple targets use CommonCrypto (`crates/ldgr-ffi/Cargo.toml`,
`cfg(target_vendor = "apple")`); other targets keep vendored OpenSSL for the Linux and Windows
CI tests. This matches the sibling project (kafkade/toku
`docs/validations/apple-xcframework-sqlcipher.md`).

Caveats:

- Building the **whole workspace** on a Mac unifies `ldgr-ffi`'s `rusqlite` with `ldgr-cli`'s
  vendored-OpenSSL one, so those dev builds use OpenSSL. The shipped XCFramework and the gating
  FFI tests build `-p ldgr-ffi` and use CommonCrypto.
- `build-xcframework.sh` unsets `OPENSSL_*`, `LIBSQLITE3_SYS_*`, `LIBSQLITE3_FLAGS` and
  `SQLCIPHER_*` so a developer's environment can't switch the shipped backend or unbundle SQLite.

## Finding: plain SQLite silently disables encryption

With plain SQLite, `PRAGMA key` is a no-op and the store is written in plaintext. Reproduced by
adding `.linkedLibrary("sqlite3")` to the `LdgrFFI` target: the test bundle then loaded
`/usr/lib/libsqlite3.dylib`, so `sqlite3_*` calls resolved to the system library.

**Fixes:**

1. **Runtime guard** (`crates/ldgr-ffi/src/lib.rs`): before keying, `PRAGMA cipher_version` must
   return a version; after `PRAGMA key`, `PRAGMA main.cipher_status` must be `1`; then a forced
   page read. Failures use fixed messages (no SQL or key material). The migration path checks the
   plaintext source connection and the attached encrypted copy the same way.
2. **No stranded vault:** `create_vault` holds an exclusive lock (`.create.lock`) for the
   directory and writes a `.create.pending` marker. It builds and keys the store under a staging
   name, hard-links it to `vault.db` without replacing anything, reopens it, and publishes
   `vault.ldgr` **last** (also without replacing). The staging link is kept until then, so
   `vault.db` is provably this attempt's file (OS file identity via the `same-file` crate, not
   contents). So an unlock that sees the header always finds the finished store; a failure removes
   only files that are provably its own; a crash leaves the marker, and the next creation discards
   that attempt's files only if they are the same file (nothing can open them without a header);
   and any other `vault.db` is never overwritten. Covered by the
   `failed_store_creation_leaves_no_vault_header`, `interrupted_creation_is_recovered_on_retry`,
   `marker_with_a_different_store_is_not_overwritten`, `byte_identical_copy_is_not_treated_as_ours`,
   `foreign_store_appearing_before_publication_survives`, `store_without_header_is_not_overwritten`,
   `concurrent_creation_yields_one_openable_vault` and
   `unlock_racing_creation_sees_the_finished_store` tests.
3. With the system SQLite linked (the test bundle loads `/usr/lib/libsqlite3.dylib`), the
   `LdgrSwiftTests` fail with *"SQLCipher is not active (another SQLite library was linked);
   refusing to open the working store without encryption"* instead of writing plaintext. A
   temporary test in that configuration confirmed `createVault` fails with that error and leaves
   only the empty `.create.lock` behind — no `vault.ldgr`, `vault.db`, `vault.db.creating` or
   `.create.pending`.
4. **CI** (`scripts/check-apple-artifacts.sh`):
   - `manifests` — `Package.swift`, `project.yml` and the generated project don't link the
     system SQLite.
   - `xcframework` — exactly the three expected slices; in every architecture,
     `_sqlcipher_cc_setup` is defined, OpenSSL symbols are absent, and the dormant server-sync
     client is absent.
   - `app` — the built macOS and iOS Simulator apps (arm64 and x86_64) and the iOS device app
     don't load `libsqlite3` in any architecture (`otool -arch all -L`) and contain SQLCipher (CommonCrypto) in every architecture of their
     own images. A package test can pass while the app's own link step picks another SQLite, so
     the apps are checked separately.

## Backend switch compatibility

A store keyed and written by `rusqlite` 0.42 with vendored OpenSSL (`cipher_provider` =
`openssl`) opened with the CommonCrypto build (`commoncrypto`): the row was intact, and a wrong
key was rejected. Both use SQLCipher 4 defaults; only the crypto provider differs.

## Reproduce

```sh
(cd bindings/swift && ./build-xcframework.sh && swift test)
scripts/check-apple-artifacts.sh manifests
scripts/check-apple-artifacts.sh xcframework
# iOS 26 simulator: pick an available iPhone's UDID from `xcrun simctl list devices available`
(cd bindings/swift && xcodebuild test -scheme LdgrSwift -destination "id=<UDID>")
(cd apps/ios && xcodegen generate && xcodebuild build -scheme ldgr \
  -destination 'generic/platform=iOS' -derivedDataPath /tmp/dd CODE_SIGNING_ALLOWED=NO)
scripts/check-apple-artifacts.sh app /tmp/dd/Build/Products/Debug-iphoneos/ldgr.app
cargo test -p ldgr-ffi   # includes the guard tests
```

Vault directories now contain `.create.lock` (and, during creation, `.create.pending` and
`vault.db.creating`). Nothing enumerates the vault directory today; future backup and export work
(#373, #374) must exclude these files.

## Pending

- A signed, sandboxed run on the owner's iPhone and Mac, with a byte scan of the on-device store —
  needs the Apple Developer setup (#358) and the single app target (#360).
- Intel (x86_64) slices and app builds are linked and checked for symbols, but not run on Intel
  hardware.
