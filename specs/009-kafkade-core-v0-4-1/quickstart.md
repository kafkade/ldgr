# Quickstart: validating the move to kafkade-core v0.4.1

## 1. Pins

```sh
grep -n 'v0.4.1' Cargo.toml apps/ios/project.yml
cargo tree -p ldgr-ffi -i kafkade-store | head -3   # kafkade-store v0.4.1
cargo deny --manifest-path crates/ldgr-ffi/Cargo.toml --locked check licenses
```

## 2. Core and FFI

```sh
cargo test -p ldgr-core --all-features && cargo test -p ldgr-ffi -p uniffi-bindgen
cargo test -p ldgr-ffi reset
cargo test -p ldgr-ffi creation
cargo clippy -p ldgr-core --all-features --all-targets -- -D warnings
cargo clippy -p ldgr-ffi -p uniffi-bindgen --all-targets -- -D warnings
cargo fmt -p ldgr-core -p ldgr-ffi -p uniffi-bindgen -- --check
```

Expected:

- **Complete reset**: removes every ldgr and store name, including `library.db.lease`, and the folder when nothing
  else is in it.
- **Stopped reset**: leaves a state that doesn't open, and a second reset finishes it
  ([data-model.md](data-model.md)).
- **Creation cleanup**: interrupted and failed creations are cleared through the shared removal
  ([contract](contracts/reset-and-cleanup.md)).

## 3. Search for leftovers of ldgr's own removal

```sh
grep -n 'remove_file\|remove_dir' crates/ldgr-ffi/src/vault.rs
```

Only ldgr's own names remain (`library.khdr*`, `.create.pending`, vault v1's files).

## 4. Swift and the app

```sh
(cd bindings/swift && ./build-xcframework.sh && swift test)
(cd apps/ios && xcodegen generate) && scripts/check-apple-artifacts.sh project
```

Then run the full app suites on the iOS Simulator and macOS (after the `ps` check, hands off for the Mac), as in
`apps/ios/README.md`.

## 5. Upgrade check (SC-001)

1. On `main`, run the app with `LDGR_FIXTURE=demo` and a fixed `LDGR_DATA_DIR`, and quit.
2. On this branch, run with the same `LDGR_DATA_DIR`.
3. Unlock with the password and the recovery code. The demo ledger is there.

Face ID / Touch ID: on the Mac with Touch ID, or on a real iPhone once #358 allows.
