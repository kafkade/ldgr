# Dormant: ldgr-wasm

The WASM bindings for the web app are **dormant** during the iPhone + Mac alpha ([ADR-012](../../docs/adr/012-iphone-mac-first-product-direction.md), D-11).

- **Not built by default:** outside the workspace `default-members`. Build with `cargo build -p ldgr-wasm` or `wasm-pack build crates/ldgr-wasm --target web`.
- **CI:** the non-gating "Dormant: WASM bundle size" job builds the bundle and checks the 2 MB compressed budget. A separate **gating** check still compiles `ldgr-core` for `wasm32`, so the core stays portable.
- **Changes:** security fixes and keeping it building only.
