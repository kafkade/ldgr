# Dormant workflows

These workflows are **disabled** while ldgr focuses on the iPhone + Mac alpha
([ADR-012](../../docs/adr/012-iphone-mac-first-product-direction.md), D-11).
GitHub Actions only runs files in `.github/workflows/`, so keeping them here
turns off every trigger — tag pushes and manual dispatch alike.

| Workflow | What it published |
| --- | --- |
| `release.yml` | CLI and server binaries on `v*` tags; optional crates.io publishing |
| `docker-publish.yml` | `ghcr.io/kafkade/ldgr-server` (and web) container images |

Images and binaries published before the move are untouched; no new ones are
built. To revive a workflow, move it back to `.github/workflows/` in a reviewed
change. Publishing the CLI to crates.io also needs `publish = false` removed
from `crates/ldgr-cli/Cargo.toml`. These are tag/dispatch workflows, not merge
gates; a job can only gate merges from inside `ci.yml`, where the aggregate's
required name `CI` must not change (kafkade/github-infra `repos/ldgr/main.tf`).
