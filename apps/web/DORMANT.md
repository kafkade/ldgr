# Dormant: web app

The Next.js + WASM web app (including the admin panel) is **dormant** during the iPhone + Mac alpha ([ADR-012](../../docs/adr/012-iphone-mac-first-product-direction.md), D-01 and D-11).

- **CI:** the non-gating "Dormant: Web (Next.js)" job still runs on changes here; failures don't block merges.
- **Publishing:** the web container image workflow is disabled (`.github/dormant-workflows/`).
- **Dependencies:** Dependabot version updates for `apps/web` are off; security updates arrive grouped with `infra/market-proxy` in one PR (`.github/dependabot.yml`).
- **Changes:** security fixes only.
