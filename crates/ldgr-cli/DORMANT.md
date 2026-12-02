# Dormant: ldgr CLI

The `ldgr` command-line tool (including the TUI) is **dormant** while ldgr focuses on the iPhone + Mac alpha ([ADR-012](../../docs/adr/012-iphone-mac-first-product-direction.md), D-01 and D-11).

- **Not built by default:** it is outside the workspace `default-members`. Build it with `cargo build -p ldgr-cli`.
- **Not released:** `publish = false`, and the release workflow is disabled (`.github/dormant-workflows/`).
- **CI:** checked in the non-gating "Dormant: CLI, server, WASM bindings" job; failures there don't block merges.
- **Changes:** security fixes and changes needed to keep shared crates building only — no new features.

Revival is a product decision recorded in an ADR.
