# Dormant: market-data proxy

The Cloudflare Worker market-data proxy is **dormant**: the iPhone + Mac alpha uses manually entered prices and makes no network requests except to CloudKit ([ADR-012](../../docs/adr/012-iphone-mac-first-product-direction.md), D-10 and D-11). ADR-007 still describes its design.

- **CI:** the non-gating "Dormant: Market proxy (Worker)" job still runs on changes here.
- **Deployment:** no deployments are planned during the alpha.
- **Changes:** security fixes only.
- **Dependencies:** Dependabot version updates are off; security updates arrive grouped with `apps/web` in one PR (`.github/dependabot.yml`).
