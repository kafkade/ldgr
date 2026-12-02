# Dormant: ldgr-server (self-hosted sync)

The self-hosted sync server is **dormant** during the iPhone + Mac alpha, which will sync through the user's CloudKit private database instead (#379; until then alpha builds keep data on each device) ([ADR-012](../../docs/adr/012-iphone-mac-first-product-direction.md), D-06 and D-11). It is planned to return as a supported transport after the alpha; ADR-008 and ADR-011 remain its design.

- **Not built by default:** outside the workspace `default-members`. Build with `cargo build -p ldgr-server`.
- **Not published:** `publish = false`; the container image workflow is disabled (`.github/dormant-workflows/`). Images published earlier are untouched.
- **Client side:** the server client in `ldgr-ffi` is behind the non-default `server-sync` feature, and the Swift layer behind `LDGR_SERVER_SYNC`, so the alpha app doesn't contain it.
- **CI:** non-gating "Dormant: CLI, server, WASM bindings" job (includes the FFI e2e tests, which enable `server-sync`).
- **Changes:** security fixes and keeping it building only.
