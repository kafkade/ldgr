<!-- markdownlint-disable-file first-line-heading -->
## Description

<!-- What does this PR do? Provide a brief summary of the changes. -->

## Related Issues

<!-- Link related issues: "Closes #123" or "Relates to #456" -->

## Type of Change

- [ ] Bug fix (non-breaking change that fixes an issue)
- [ ] New feature (non-breaking change that adds functionality)
- [ ] Documentation update
- [ ] Refactoring (no functional changes)
- [ ] CI / infrastructure
- [ ] Other (describe below)

## Component

<!-- Which part of the monorepo does this touch? -->

- [ ] `crates/ldgr-core/` — Core library (crypto, accounting, storage)
- [ ] `crates/ldgr-ffi/` — UniFFI bindings
- [ ] `bindings/swift/` — UniFFI Swift bindings
- [ ] `apps/ios/` — iPhone + Mac app (watchOS, widgets and Siri are dormant)
- [ ] `crates/ldgr-cli/` — CLI tool (dormant)
- [ ] `crates/ldgr-server/` — Sync server (dormant)
- [ ] `apps/web/` — Web app (Next.js + WASM) (dormant)
- [ ] `docs/` — Documentation

## Privacy Checklist

<!-- All changes must uphold zero-knowledge principles -->

- [ ] No plaintext financial data is sent to or stored on the server
- [ ] No new metadata exposure introduced (or documented if unavoidable)
- [ ] Any new external service interaction is documented in the trust boundary model
- [ ] Crypto changes use audited RustCrypto crates — no custom primitives
- [ ] Key material is never exposed in error messages, logs, or Debug output

## Checklist

- [ ] I have read [CONTRIBUTING.md](../CONTRIBUTING.md)
- [ ] Tests pass (`cargo test -p ldgr-core --all-features && cargo test -p ldgr-ffi -p uniffi-bindgen`)
- [ ] Clippy passes (`cargo clippy -p ldgr-core --all-features --all-targets -- -D warnings` and `cargo clippy -p ldgr-ffi -p uniffi-bindgen --all-targets -- -D warnings`)
- [ ] Formatting passes (`cargo fmt -p ldgr-core -p ldgr-ffi -p uniffi-bindgen -- --check`)

<!-- These are the gating CI checks in AGENTS.md ("Build & Test"). `cargo test --workspace` also builds the dormant
crates, which turn on ldgr-ffi's dormant `server-sync` feature (#464). -->
- [ ] I have updated documentation (if applicable)
