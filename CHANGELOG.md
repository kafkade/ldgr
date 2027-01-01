# Changelog

All notable changes to this project will be documented in this file.

The format is based on [Keep a Changelog](https://keepachangelog.com/en/1.1.0/),
and this project adheres to [Semantic Versioning](https://semver.org/spec/v2.0.0.html).

## [Unreleased]

### Added

- Export the ledger as an hledger journal or a CSV in the iPhone and Mac app (R-13, spec [002-export](specs/002-export/spec.md)): **Settings › Export…**, or **File › Export…** (⇧⌘E) on the Mac. A warning that the file won't be encrypted comes first, every time, and the file goes only where you pick with Save to Files or the save panel, never to the share sheet. The journal holds the whole ledger — accounts (archived ones marked), commodities with their display precision, prices, and every transaction with its status, bank code, note, tags, exact amounts and balance assertions — and ldgr imports it back unchanged while hledger reads it with the same balances. The CSV has one row per posting with the transaction id, code, note, tags and inferred amounts filled in, and text that a spreadsheet would run as a formula is prefixed with `'`. Choose a date range and accounts (with or without subaccounts) to export part of the books: the file opens with each selected account's starting balance and ends with checks of its closing balance, shown first as a reconciliation (opening, increases, decreases, closing). Anything that can't be written exactly, such as a description containing `;`, stops the export and is listed so you can fix it; nothing is changed or dropped to make it fit. On iPhone the one temporary copy is protected, excluded from backups and deleted when saving ends, on lock and at the next launch
- Reports on iPhone and Mac (R-10, spec [001-reports](specs/001-reports/spec.md)): a **balance sheet** at any date, an **income statement** for this month, last month, the year to date, last year or a custom range, and **net worth over time** by month, quarter or year as a chart with the same figures in a table. Each report puts its equation on the board (Assets − Liabilities = Net worth; Income − Expenses = Net income) with a line saying in words whether it's complete, and its accounts fold open underneath; selecting an account opens its register for the report's dates. Amounts stay in their own commodities, or can be valued in one currency using the latest price you entered on or before the date; an amount without such a price is listed as not converted, never counted as zero, and the total is marked partial. Every total is exact: amounts that can't be read or totalled exactly are flagged instead of failing the report. The balance sheet's equity includes income and expenses not yet closed, so it always balances. Learn links explain each term. Reports replace the Dashboard, Budget and Investments screens, which showed wrong totals; budgets and investments are out of the alpha
- Import bank statements in the iPhone and Mac app (R-07): pick a CSV, OFX or QFX file (**Import Statement…**, ⌘I on the Mac; the hledger journal import moves to ⇧⌘I), choose the account, and preview every row as new, already imported or a possible duplicate before anything is written. Duplicate detection is scoped to the account and currency, matches the bank's transaction id exactly when the file has one, and a possible duplicate must be imported or skipped explicitly. The commit is one transaction and is refused if the ledger changed since the preview; importing the same file again creates nothing. CSV column mappings are suggested from the file (one amount column or money out and in, date format, decimal comma, a bank id column) and can be saved as profiles that the next file from the same bank picks up. Amounts are read exactly in Rust (grouping, currency signs, `(42.50)` and `42.50-` negatives), and unreadable rows are listed by line. The picked file stays in memory; copies the system makes are removed (N-03)
- Payee rules (R-08): a rule maps a payee (contains, starts with or exact) to an account and suggests it in the import preview, where your own choice still wins. The most specific matching rule applies. Create one from a preview row ("Always Use … for This Payee") or manage them under **Settings › Payee Rules**. Rules and CSV profiles are vault data and sync
- Add, edit and delete transactions in the iPhone and Mac app (R-05): enter the amount once and pick **From** and **To**, or split into any number of postings with a live balance line computed by the Rust core (an amount left blank is inferred and shown). On the Mac, selecting a transaction edits it in an inspector beside the list (Save ⌘S, Revert, Delete), and moving to another transaction with unsaved changes asks first. Amount, payee, note and tag fields have autocorrection, spell checking, predictions, completions and smart substitutions turned off (N-03)
- Transaction notes and structured tags (`name: value`), stored in the vault's `tags` table; journal import reads a transaction comment as a note and tags when that loses nothing (see [journal subset](docs/journal-subset.md)). The transaction sync payload carries tags for when sync ships; payloads without tags are unchanged
- Amounts are typed in your locale's format (`1.234,56` in German, `12,34,567.89` in Indian English) and parsed strictly in Rust: ASCII digits only, grouping only in the right places, and an example of the expected format when input doesn't match (R-05)
- [Metadata and privacy inventory](docs/security/metadata-and-privacy.md) covering server records, observable sync activity, logging and retention, alongside a refreshed vault threat model documenting the per-platform local-at-rest protections and their residual boundaries
- `ldgr migrate` command that encrypts an existing plaintext working store in place: it detects a legacy unencrypted `vault.db`, re-materializes it as an encrypted SQLCipher database keyed by your unlocked vault key, verifies the copy preserves the schema version and every table's row count before swapping it in, and keeps the original as a `vault.db.plaintext.bak` backup for backout. `ldgr unlock` now detects a plaintext store and prompts you to run `ldgr migrate` rather than migrating silently, so migrating a large ledger is always an explicit, user-driven step
- At-rest encryption now covers the iOS/iPadOS/macOS app (extending the CLI protection to every native platform, issue #315): the shared Rust FFI opens the working store (`vault.db`) as a SQLCipher database keyed by a subkey derived from your vault key, so account names, transaction descriptions, amounts, and commodities are no longer readable from a locked device's filesystem or an unencrypted backup. Existing plaintext vaults created by earlier builds are upgraded on unlock via an explicit, verified, reversible migration (schema + per-table row-count check, original kept as `vault.db.plaintext.bak`) — password unlock migrates with the password, biometric unlock migrates with the cached session key so you are never forced to re-enter it. The web app was already encrypted at rest by design (sql.js runs only in memory and is sealed into the AES-256-GCM vault container before it is written to IndexedDB) and now has a regression test asserting the persisted blob is ciphertext and that Web Storage holds no vault secrets. watchOS stores no vault and is unaffected. See ADR-010 for the per-platform model
- `ldgr devices` CLI command group for QR/X25519 device onboarding against a self-hosted server: `ldgr devices list` shows the devices registered to your vault, `ldgr devices add` starts a pairing session on an already-set-up device (rendering a scannable QR code plus a copy-paste token and a verification code), `ldgr devices join <token>` completes onboarding on a new device (already configured with `ldgr sync setup`), and `ldgr devices remove <id>` deregisters a device. The vault key is transferred end-to-end encrypted under an ECDH shared secret over the existing server relay — the server never sees it in plaintext — and both devices display the same verification code so the user can detect a man-in-the-middle. iOS QR-scanning onboarding remains a follow-up
- Cloudflare Worker market data proxy (`infra/market-proxy`) at `api.ldgr.dev/market/`: a shared caching proxy in front of Yahoo Finance, CoinGecko, and the ECB that serves many users the same symbols from one cached upstream response (ADR-007). Routes for quotes (`/quote`), crypto (`/crypto`), forex (`/forex`), historical OHLCV (`/historical`), and a `/health` check; symbol lists are normalized and sorted so `AAPL,MSFT` and `MSFT,AAPL` share a cache key; responses are cached in Cloudflare KV with per-type TTLs (quotes/crypto 15 min, historical/forex 24 hr); concurrent misses are de-duplicated to a single upstream fetch and upstream requests are throttled to ~1/sec per provider; CORS headers and an `X-Cache: HIT|MISS` header are returned for the web app. The proxy only ever handles public market data and clients fall back to direct provider requests when it is unavailable
- Native macOS window and sidebar interface: on the Mac the app now presents a `NavigationSplitView` sidebar (Dashboard, Transactions, Accounts, Investments, Budget) with a resizable list/detail layout instead of the iPhone-style tab bar, plus a macOS menu bar with commands and keyboard shortcuts — New Transaction (⌘N), Import… (⌘I), New Window (⇧⌘N), Sync Now (⌘R), and Lock Vault (⌘L) — and multi-window support. The navigation shell is Mac-specific while the underlying views, view models, and encrypted vault are shared with iOS.
- Journal import on macOS: the Import… command (⌘I) now reads a selected hledger journal file and imports it into the vault, creating any referenced accounts (inferring their type from the account name) and adding each transaction, then refreshing the open windows. Unsupported journal syntax is reported with the offending line numbers and nothing is imported. Journal import is also exposed through the `LdgrSwift` bindings (`importJournal`) for reuse by other clients
- macOS unlock with Touch ID, a paired Apple Watch, or password fallback: the native macOS app stores the vault session key in the macOS Keychain (data-protection keychain, device-only) gated by user presence, unlocks biometrically on Touch ID Macs, and falls back to the account password on non-biometric Macs. Session material is cleared on lock and the master password is never persisted, matching the iOS biometric unlock experience
- macOS and watchOS slices in the Swift binding XCFramework (`ldgr_ffiFFI.xcframework`): the UniFFI framework now vends iOS (device), iOS simulator (arm64 + x86_64), macOS (arm64 + x86_64), watchOS (device), and watchOS simulator (arm64) slices, and the `LdgrSwift` package declares macOS and watchOS as supported platforms — so the native macOS app and the watchOS target can link the shared Rust core
- Native macOS app: a `ldgr-macos` application target in the Xcode project that runs the same SwiftUI interface as the iPhone and iPad app on the Mac, reusing the shared views and the encrypted local-first vault. Platform-specific behavior (clipboard, toolbars, backgrounds, Apple Watch connectivity) is adapted per platform so the Mac build stays feature-consistent with iOS while dropping integrations that don't apply on macOS
- Two-secret (2SKD) sign-up / sign-in with an **Emergency Kit** across every client — CLI, web, and iOS/iPadOS (ADR-008). When a server advertises two-secret auth, creating an account generates an **Account Secret Key** and shows a save-once Emergency Kit (boxed text + scannable QR; terminal QR and optional `0600` file export on the CLI, share/print in the apps); adding a **new device** then requires that Secret Key (typed or scanned) alongside the password, while existing devices sign in with the password alone. The vault still opens offline with the master password only — the Secret Key is auth/sync-only. Clients discover the mode via `GET /server/info` and fall back to single-secret (password-only) SRP-6a automatically. The account id and the account-scoped Argon2 key-derivation salt/params needed to reproduce the SRP verifier are generated client-side at sign-up, decoupled from any vault, persisted by the server, returned at `login/init`, and carried in the Emergency Kit — so a brand-new device (with no vault) reproduces the identical verifier from the account secrets alone, while the server database still can't be brute-forced offline. The Secret Key is stored per-platform in secure storage (CLI `sync-credentials.json` `0600`, iOS Keychain, WASM-guarded/vault-encrypted storage) and the master password is never persisted
- Web admin panel (`apps/web` `/admin`) for user and server management against a self-hosted `ldgr-server`: SRP sign-in (reusing the WASM sync client, so the password never leaves the browser and non-admins are rejected), user management (enable/disable, role, per-user quota, delete), invite issuance/revocation with one-time token display, server settings (registration policy, default quota, max blob size), a per-user storage/usage dashboard, and a server info/version view — kept in the Apache-2.0 web app talking to the headless AGPL server over JSON (ADR-008 §7)
- Immich-style docker-compose self-hosting bundle at the repo root (`docker-compose.yml`, `.env.example`, `Caddyfile`): `cp .env.example .env && docker compose up -d` yields a running server with a persistent named volume and a passing `/health` healthcheck; pulls the published GHCR image by default with a commented local-build override, and an optional Caddy `tls` profile for automatic HTTPS
- Multi-arch (amd64/arm64) `ldgr-server` container images published to GHCR (`ghcr.io/kafkade/ldgr-server`) on release tags via a dedicated CI workflow, tagged with the version, `major.minor`, `major`, and `latest`
- Self-hosting guide (`docs/self-hosting.md`) covering one-command deploy, full env-var reference, TLS with Caddy (plus nginx/Traefik notes), upgrades, volume backup/restore, first-run admin onboarding and the web admin panel, registration policy, adding/managing users, and the 1Password-style two-secret account model (master password, vault recovery key, and Account Secret Key + Emergency Kit) with a threat-model recap
- Public, unauthenticated server-discovery endpoints (`GET /api/v1/server/info` and `GET /api/v1/server/ping`) so clients can validate a server URL, read the sync/auth protocol version, the effective registration policy, and capability flags (e.g. two-secret auth) before sign-in; instance label configurable via `LDGR_SERVER_NAME`
- SRP-6a client primitives and transport-agnostic server sync protocol types in `ldgr-core` (registration verifier generation, login proof computation, session key derivation, and serde request/response types for every server endpoint), reused by all platform clients without performing any I/O
- `ServerSyncClient` that orchestrates the auth handshake and encrypted batch/snapshot/device/relay sync over an injected platform HTTP callback
- Self-hosted `ldgr-server` sync transport in the CLI: `ldgr sync setup` now offers the server as a provider (SRP-6a sign-in/registration, vault creation, and device registration), and `ldgr sync push` / `ldgr sync pull` move encrypted batches and snapshots to and from your own server over HTTPS
- Two-secret (2SKD) sign-in support in the sync client (`ServerSyncClient::register_2skd` / `login_2skd`): registering and logging in with both the password-derived auth key and the account Secret Key, advertising the `srp-2skd-v1` scheme while keeping single-secret registration wire-compatible
- Persistent client-side market price cache (SQLite) with per-type TTLs (quotes 15 min, historical 24 hr) so cached prices survive CLI restarts and avoid repeat network requests within TTL
- `ldgr cache status` and `ldgr cache clear` commands to inspect hit rate / entry count and flush cached prices
- Apple Watch companion app: read-only glances for net worth, portfolio, and monthly spending
- Watch complications (WidgetKit): net worth, daily spend, and portfolio widgets for watch faces
- WatchConnectivity sync: iPhone sends pre-computed financial summaries to Watch without exposing vault data
- iOS home screen widgets: net worth (small/medium), monthly spending (medium), and portfolio (medium)
- Siri Shortcuts: query net worth, check monthly spending, and add expense via App Intents
- Widget data cache cleared on vault lock to prevent financial data exposure on the lock screen
- Market data provider registry with metadata, discovery, and community provider support
- Provider development guide with step-by-step implementation walkthrough and TOS guidance
- Example provider crate (`examples/ldgr-provider-example/`) as a template for community providers
- Loan tracking module: fixed and variable rate amortization schedules with month-by-month breakdown
- Payoff projections with extra payments and biweekly payment scenarios
- Refinance comparison with break-even analysis and month-by-month cost simulation
- Payment auto-split into principal and interest portions for ledger posting
- Self-hosted sync server with SRP-6a zero-knowledge authentication and encrypted blob storage
- Server API for vault management, encrypted batch and snapshot sync, device registration, and key exchange relay
- Docker image for self-hosted deployment with configurable bind address, session TTL, and blob size limits
- WASM build pipeline with wasm-bindgen API for vault crypto, journal parsing, and balance/register reports in the browser
- sql.js integration for client-side SQLite storage in the web app
- CI bundle size enforcement: WASM core module must stay under 2 MB compressed
- Next.js web app with vault creation, password unlock, and encrypted local storage via IndexedDB
- Web dashboard with net worth, account stats, recent transactions, and expense breakdown
- Web transaction management: list with search, month grouping, add/delete transactions
- Web account management: grouped by type with balances and add form
- Web investments view: portfolio holdings by commodity with allocation chart
- Web budget view: expense category breakdown with progress bars
- Dark/light theme with system preference detection and manual toggle
- Offline support via service worker caching of WASM and static assets
- Responsive layout: sidebar navigation on desktop, tab bar on mobile
- Vault item replacement and clearing in core crypto API for efficient web persistence
- CLI theming system with five built-in themes (default, light, solarized, nord, dracula) and custom theme support via config
- `ldgr config` subcommand: `set`, `get`, and `list-themes` for managing CLI settings
- Live theme reload in TUI views (watchlist, portfolio, chart) without restarting the application
- Web theme preference with system/light/dark options and live system preference tracking
- Vault format expert specification (`docs/security/vault-format-spec.md`): byte-precise binary format definition for independent re-implementation and security audit
- Published vault format test vectors (`docs/security/test-vectors.md`) with binary fixtures and a CI conformance test, so third-party implementations can verify byte-for-byte compatibility with the v1 vault format
- Account Secret Key (`A1-…` format): a high-entropy key combined with your password during server sign-in, so a stolen password alone cannot authenticate to the sync server
- Account Emergency Kit: a printable/QR-ready artifact bundling your sign-in address, account email, and account Secret Key for fast sign-in on a new device (with optional inclusion of the vault recovery key); core can generate the kit and parse a scanned/typed kit back to onboarding values
- Two-secret key derivation for the sync server's SRP-6a verifier — server authentication now requires both the password and the account Secret Key, while the local vault still opens with the password (or vault recovery key) alone
- Multi-user accounts for the self-hosted sync server: email sign-in identity, admin/user roles, and active/disabled account status
- Server registration policy (`LDGR_REGISTRATION`): `open`, `invite-only` (default), or `admin-only`, with invite-token redemption for invite-only instances
- First-run admin bootstrap for the sync server: seed an admin from `LDGR_ADMIN_EMAIL` (recommended for docker-compose), or the first account to register becomes the admin
- Per-user storage quotas on the sync server, with a configurable server default (`LDGR_DEFAULT_QUOTA_BYTES`, default 1 GiB) and optional per-account override; uploads exceeding the quota are rejected
- Admin API for the sync server (`/api/v1/admin`, admin-only, JSON): list/create/disable/enable/delete users, change roles and storage quotas, and view per-user usage
- Admin invite management: issue, list, and revoke invite tokens for invite-only instances (issued tokens redeem through the normal registration flow)
- Runtime-updatable server settings via the admin API: registration policy, default storage quota, and max blob size are now persisted and editable without a restart, with environment variables providing the initial defaults
- Server stats endpoint for admins reporting account count and per-user / total storage usage
- Last-admin protection: the final active administrator cannot be disabled, demoted, or deleted
- Swift/UniFFI server-sync bindings: an `LdgrSyncClient` that drives SRP-6a sign-in/registration (single-secret and two-secret), vault creation, and encrypted batch/snapshot/device sync from Swift, with all key derivation kept in Rust so no key material crosses the binding boundary
- Platform-provided async HTTP transport seam (`FfiHttpSender`) with a ready-to-use `URLSessionHTTPSender` for iOS, letting the app supply networking while encrypted blobs move opaquely through the bindings
- Multi-device sync batch-blob pipeline in `ldgr-core`: compose pending changes into a single encrypted blob (`export_pending_batch`) and apply a downloaded blob back into the local vault (`ingest_batch`), with full-state transaction-atomic events, version-gated upsert-by-id, soft-delete propagation, idempotent re-ingest, and concurrent edits to the same entity surfaced as conflicts for review rather than silently overwritten
- iOS app now syncs with a self-hosted `ldgr-server`: sign in or create an account from Sync settings, then push and pull encrypted change batches over HTTPS with a persisted incremental cursor, and review concurrent-edit conflicts — replacing the previous in-app placeholder transport
- Swift/UniFFI vault bindings expose the batch-blob pipeline (`exportPendingBatch` / `ingestBatch`) so platform apps can compose and apply encrypted sync batches directly from an unlocked vault
- Web app now syncs with a self-hosted `ldgr-server`: register or sign in via SRP-6a from vault settings, create or select a remote vault, and push/pull encrypted change batches over HTTPS — the server only ever sees encrypted blobs, never plaintext or key material (key derivation and batch sealing stay in WASM)
- Web sync conflict review: concurrent edits to the same account or transaction are surfaced for review (keep local or keep remote) instead of being silently overwritten
- CLI now syncs end-to-end with a self-hosted `ldgr-server`: `ldgr sync push` exports pending changes through the encrypted batch-blob pipeline and `ldgr sync pull` applies downloaded batches into the local vault, materializing accounts and transactions and surfacing concurrent-edit conflicts for review — replacing the previous file-staging placeholder that uploaded nothing and never applied pulled changes
- `ldgr sync resolve` to review and resolve pending sync conflicts (keep local), and `ldgr sync status` now reports the pending-push event count and unresolved conflict count
- `ldgr sync resolve` can now keep the *remote* version of a conflict, not just the local one: the remote change is re-applied to your vault and re-broadcast so every device converges on it (previously choosing "remote" was unsupported)
- Financial goals are now persisted in the vault as a versioned entity (soft-delete + optimistic-concurrency `version`), so goals survive restarts and are ready to sync — previously goals existed only in memory
- Observed price points are now persisted in the vault as a versioned entity (soft-delete + optimistic-concurrency `version`), giving prices a canonical store distinct from the transient market-data HTTP cache so they survive restarts and are ready to sync
- Budget definitions are now persisted in the vault as a versioned entity (soft-delete + optimistic-concurrency `version`), with each budget's category allocations stored in deterministic order, so budgets survive restarts and are ready to sync — previously budgets existed only in memory
- Financial goals now sync across your devices: creating, editing, and deleting a goal propagates through the encrypted batch-blob pipeline like accounts and transactions, with full-state events, version-gated upsert-by-id, soft-delete propagation, and concurrent-edit conflicts surfaced for review instead of silently overwritten
- Budgets now sync across devices through the encrypted batch-blob pipeline: a budget and its ordered category allocations move as a single transaction-atomic event, are reproduced field-for-field (including allocation order) on other devices, and concurrent edits to the same budget surface as conflicts for review instead of being silently overwritten
- Observed price points now sync across your devices through the encrypted batch-blob pipeline (full-state, transaction-atomic events with version-gated upsert-by-id and soft-delete propagation), and concurrent edits to the same price are surfaced as conflicts for review rather than silently overwritten (ADR-003)
- `ldgr watch` and `ldgr portfolio` now fetch market data through the shared caching proxy (`api.ldgr.dev/market/`) first, falling back to direct provider requests when it is unavailable, on top of the existing local price cache (local cache → proxy → direct). Set `LDGR_MARKET_PROXY` to point at your own proxy deployment, or use `LDGR_MARKET_PROXY=none` / the `--no-proxy` flag to bypass the proxy and fetch providers directly. Only symbol names are ever sent to the proxy — never vault, balance, or portfolio data
- PDF report export: `ldgr export --format pdf --report <balancesheet|incomestatement|networth> --output <file>` renders a paginated, styled PDF of the chosen report — title, period (derived from `date:`/`begin:`/`end:` query filters), an indented account hierarchy, and right-aligned totals — with multi-currency amounts grouped per commodity and decimal values rendered exactly. The `export` command also gains an `--output` flag to write CSV/JSON/hledger output to a file instead of stdout
- Advanced financial goal projections via a new `ldgr goals` command: `goals list` shows progress for each goal (pulling the current amount from a linked account when available), `goals project <id>` returns an optimistic/expected/pessimistic projection band with an optional inflation-adjusted (nominal vs real) target, `goals plan <id>` projects a variable contribution schedule (step-ups and one-off lump sums), and `goals allocate --budget <amount>` divides a shared monthly budget across competing goals by priority, deadline, proportional, or equal strategy with per-goal shortfall reporting. Goals are defined in `~/.ldgr/goals.json` and every subcommand supports `--output table|json`. All projection math is deterministic and money is computed without floating point
- Batteries-included web admin panel in the self-hosting bundle: `docker compose up -d` now serves the `/admin` panel out of the box. The existing Caddy container serves a static build of the Apache-2.0 web app and reverse-proxies the API to the server, so the panel is reachable at `http://<host>:8081/admin` with its **Server URL** pre-filled to the same origin — no separate hosting step. The AGPL `ldgr-server` binary still serves no web assets (Caddy only), the optional Caddy `tls` profile fronts both the panel and API on a single HTTPS origin, and the panel's published port is configurable with `LDGR_WEB_PORT`
- `LDGR_ALLOWED_ORIGINS` on `ldgr-server`: a comma-separated allowlist of browser origins permitted to call the admin/sync API cross-origin (methods `GET`/`POST`/`PUT`/`PATCH`/`DELETE`/`OPTIONS`, `authorization`/`content-type` headers, credentials disabled). It is empty by default, so cross-origin browser requests are denied unless you explicitly opt in — needed only when serving the web admin panel from a different origin than the server
- Accounts can be renamed and archived in the iPhone and Mac app's ledger engine (the screens follow in a later build). Renaming keeps the account's history; an archived account keeps its history and balances but is hidden from account lists and pickers and accepts no new postings until it is restored
- Opening balances: starting balances for several accounts are recorded together as one balanced transaction against an equity account (`Equity:Opening Balances` by default, created when missing); if any entry is invalid, nothing is recorded
- Accounts screen in the iPhone and Mac app: accounts shown as a hierarchy (`Assets` › `Bank` › `Checking`) with each account's balance per commodity, parents including their sub-accounts. Create, rename, archive and restore accounts, show archived accounts on request, and record opening balances for several accounts at once
- Account register screen in the iPhone and Mac app: one account's transactions (optionally with its sub-accounts) newest first, with the running balance per commodity after each one. Search by payee, description or amount, filter by status and date range, and page through long histories (more load as you scroll on iPhone; Load More on the Mac, where the register is a table). Running balances always reflect the full history, whatever the filters. Selecting a transaction opens its current version for editing
- Commodities and prices in the iPhone and Mac app (Accounts › Commodities & Prices): every currency, stock or other commodity your amounts use is listed. Define one to set how many decimal places its amounts show; amounts are rounded on screen only and stored exactly as entered. Enter, edit and delete manual prices (1 unit of a commodity in another, on a date), one per pair and day. Commodity definitions and prices are vault data and sync with the rest of the ledger
- Settings in the iPhone and Mac app to lock the vault after a period without use (1, 5 or 15 minutes), in addition to locking when you leave the app
- Preview an hledger journal before importing on iPhone or Mac (R-09): see the transactions, new accounts, commodities and prices it would add, plus warnings for transactions that look already imported. Unbalanced transactions, failed balance assertions and unsupported syntax are reported by line and block the entire import.
- Forgot your master password? On the unlock screen, **Use Recovery Code** opens the vault with your recovery code, and you then choose a new master password. **Settings › Security** can also change the master password or make a new recovery code; each replaces only that one, the other keeps working, and Face ID or Touch ID keeps working (spec [003-shared-vault-pilot](specs/003-shared-vault-pilot/spec.md))

### Changed

- The ldgr mark is redrawn as cut paper, softly lit from above: the app icon on iPhone and Mac (light, dark, tinted and clear), the mark on the lock and vault screens, and the logo, lockups and social preview (#468)
- The vault, Settings and accounts screens now look like the rest of ldgr on iPhone and Mac (spec [005-design-conformance](specs/005-design-conformance/spec.md), N-10). Creating a vault and choosing a new master password after a recovery use the same navy screen as Unlock, with the ldgr glyph and wordmark; password strength is written out ("Too short", "Strong") instead of a green or orange bar, and errors and Lock Vault read in ember instead of system red. Amounts on the accounts screens are navy whatever their sign, with a true minus (−) instead of red with a hyphen, and dates read "Dec 10" instead of 2026-12-10. The register shows where each transaction went ("Utilities ← Checking") and marks inferred amounts with the word "inferred". Accounts groups each account type on its own card. In export, "Choose dates and accounts" is now "Dates and accounts"
- On the Mac, Settings is a two-column sheet where nothing is cut off, and Payee Rules and CSV Profiles open inside it at full size; the password and recovery-code sheets keep their primary action in the bottom bar; forms and the import and export sheets sit on the grey ground; Accounts shows two columns of cards in a wide window; the register drops its Status column and empty stripes
- Sync controls are no longer shown in the alpha while sync is not available: the Settings "Sync" row, the sync indicator, the Mac sidebar's "Sync off" footer and the Vault menu's "Sync Now" (⌘R)
<!-- Maintainer: change the date below to the day this pull request merges, if it isn't 2026-12-26. -->
- **ldgr is now licensed AGPL-3.0-only** (2026-12-26), all of it, following kafkade's [licensing decision](https://github.com/kafkade/kafkade-core/blob/main/docs/licensing.md) and the amended [ADR-006](docs/adr/006-licensing.md): anyone who distributes a changed version, or runs a changed server for others, must offer its source. Before, everything except the sync server was Apache-2.0. The ldgr name, mark and icon are covered by the new [names policy](TRADEMARKS.md). Releases up to v1.2.0 stay available under their earlier licences. Outside code isn't accepted for now, so the DCO sign-off is gone ([CONTRIBUTING](CONTRIBUTING.md)). CI checks that the app's shipped Rust dependencies allow AGPL-3.0 (`deny.toml`).
- The Transactions list shows each transaction's payee, date and where the money went (`Dec 5 · Groceries ← Visa`), with the amount moved, instead of one posting's account and a green or red amount
- Deleting a transaction now asks for confirmation and is versioned: if the transaction changed on another device or window since you opened it, nothing is deleted and you're asked to look again
- The iPhone and Mac app has its ldgr icon (the ember dot and equals sign on navy) in light, dark and tinted Home Screen and Dock appearances, and uses ldgr's navy as its accent colour (light blue in dark mode). The two sides of a sync conflict are labelled with their own symbols as well as colours
- Creating a vault in the iPhone and Mac app now needs a strong master password (at least 12 characters and hard to guess, with live feedback) and asks you to type the recovery key back before anything is saved. The recovery key is shown once, without copy or share buttons; if setup is cancelled or the app is closed first, nothing is written
- Face ID, Touch ID and device unlock now fall back to the device passcode (or the Mac's login password on Macs without Touch ID) and are available whenever the device can authenticate you. Changing your enrolled fingerprints or face turns device unlock off until you next unlock with your master password; it can also be turned off in Settings
- New vaults use stronger key-derivation settings, so creating or unlocking a vault with the master password takes a little longer
- A vault the app can't open — unencrypted data from an earlier build, missing or empty data, or a damaged or unsupported vault — is no longer upgraded automatically or replaced by an empty vault. The app explains what it found and offers an explicit reset that asks you to type DELETE
- The iPhone and Mac app now requires iOS 26 or macOS 26
- The CLI and self-hosted server are dormant while ldgr focuses on the iPhone + Mac alpha: no new CLI or server binaries, crates or container images are published. Previously published releases and images are unaffected
- iPhone and Mac now run as a single ldgr app sharing one bundle identifier, app icon and settings, instead of separate iOS and macOS apps
- Locking the vault in the iPhone and Mac app takes effect immediately, even while an import, report or sync is running: the running work stops without saving anything partial, and an unlock that was still in progress no longer reopens the vault afterwards
- Amounts are stored and shown exactly as entered: they must be plain decimal numbers (`-12.50`, `0.125`), with up to 28 decimal places. Exponents (`1e3`), digit separators (`1,000`), a leading `+` or `.5` are rejected instead of being accepted inconsistently, and nothing is ever rounded
- Editing a transaction in the iPhone and Mac app now changes it in place instead of replacing it with a copy: it keeps its identity, its position among same-day transactions and any imported code, note and balance assertions. If it was changed elsewhere since you opened it, the edit is refused instead of overwriting the other change
- New and edited transactions must balance in every commodity (one amount may be left out and is worked out for you) and must have a real calendar date: a date such as 30 February is rejected
- Transactions on the same day are always listed in the order they were added
- Journal import is all or nothing: if any entry fails, or the vault is locked during the import, nothing is imported, so the import can simply be retried
- New account names in the iPhone and Mac app must start with the root that matches their type (`Assets`, `Liabilities`, `Equity`, `Income` or `Expenses`), can't contain empty parts, double spaces, tabs or `;` (so they export cleanly to hledger), and can't match another account's name ignoring case
- The unlock screen in the iPhone and Mac app is redesigned: a navy screen with the ldgr mark and wordmark, a dark password field and a paper Unlock button, the same in light and dark appearance, and it scrolls instead of cutting text off at large text sizes
- The Transactions toolbar now offers **Bank Statement…** and **hledger Journal…** under **Import**. On the Mac, the existing File menu shortcuts still work.
- **The iPhone and Mac app keeps your vault in kafkade's shared encrypted format** (spec [003-shared-vault-pilot](specs/003-shared-vault-pilot/spec.md), [ADR-016](docs/adr/016-adopt-shared-kafkade-vault-format.md)), the same one every kafkade app is moving to. The recovery key becomes a 30-character **recovery code** in six groups, which tolerates spaces, dashes and small letters and catches typing mistakes. A vault made by an earlier build can't be opened: ldgr shows that it comes from an earlier build, leaves it untouched, and offers only an explicit reset. The format is for test data until kafkade-core fixes it, so keep using only data you can afford to lose
- Face ID and Touch ID keep unlocking the vault after you enroll a new face or fingerprint (the device passcode still works as before), and on iPhone the vault's files always use the strongest file protection. The device unlock key and the record of the vault's key file are kept by kafkade's shared Keychain code; turn device unlock on again once after updating

- The iPhone and Mac app uses kafkade-core `v0.3.0` (spec [004-kafkade-core-v0-3-0](specs/004-kafkade-core-v0-3-0/spec.md)). A new vault's database appears only once it is fully created, so an interrupted creation never leaves a blank ledger behind, and creating checks that nothing of a vault is already there. Cleaning up after an interrupted creation, and reset, remove only the files they name, never another file in the vault folder. With the ledger open, another program can no longer write to it at the same time after the app opens the vault again (a kafkade-core fix). No file format changes: vaults made by earlier builds open as before
- Amounts read in your region's number format on every screen of the iPhone and Mac app (spec [006-grouped-amounts](specs/006-grouped-amounts/spec.md), R-11): digits are grouped (`55,182.63` in US English, `55.182,63` in German, `55 182,63` in French, `12,34,567.89` in Indian English) with your region's decimal separator, the same on Reports, Accounts, registers, the transactions list, import and export previews and the Commodities screen. Display rounding is unchanged and exact; stored amounts, exports and the amount fields you type into are not grouped. A register search finds an amount written the way it's shown (`1.950,00` in German)
- Face ID / Touch ID unlock now checks the vault's key header with the stored key (spec [007-kafkade-core-v0-4-0](specs/007-kafkade-core-v0-4-0/spec.md), R-02, R-03): a changed header makes the app forget the stored key and ask for the password, device unlock works from the first unlock without asking for the master password once, and it keeps the rollback check up to date. The app runs on kafkade-core `v0.4.0`: a second window or process can't create or reset a vault another one has open, and the iPhone's privacy cover over sheets is kafkade-core's. Vault files and their format are unchanged

### Removed

- The FFI `balance()` call and `LdgrClient.balance()` / `LedgerSnapshot.balances`, which keyed balances by account id where callers expected names; use the report calls (`balanceSheet`, `incomeStatement`, `netWorthSeries`) instead
- Unencrypted copies left by earlier builds are removed: the `vault.db.plaintext.bak` backup once the encrypted vault opens, and the widget summaries earlier builds stored outside the vault. Copies in older device backups made by the system aren't affected
- Self-hosted server sync is not included in the iPhone and Mac app while the alpha moves to iCloud sync. Sync settings now show that iCloud sync is coming in a later alpha build, and changes stay on the device until then
- The Apple Watch app, watch complications, home screen widgets and Siri shortcuts are no longer part of the app. The app no longer writes net worth, spending or portfolio summaries outside the encrypted vault for them

### Fixed

- On the Mac in dark mode, the default button of the commodity, export, change-password and report-help sheets, and the selected option of the export and statement-import choices, are navy with a readable white label instead of light blue (#432)
- On the Mac, the unlock screen no longer shows the window title in dark text on the navy, where it was hard to read; the ldgr wordmark names the app (N-10, spec [005-design-conformance](specs/005-design-conformance/spec.md))
- Errors in the account and commodity forms read as plain sentences ("Invalid account name: empty segment …") instead of the technical `InvalidInput(message: …)` text, and "Use Recovery Code" on the unlock screen is easier to tap (spec [005-design-conformance](specs/005-design-conformance/spec.md))
- The first report after unlocking a large ledger no longer waits for every transaction to load (N-09, #443): the app reads transactions only when a screen lists them, and reading them all is about four times faster
- Reports are easier to use with VoiceOver and touch (N-10): the line under each report's figures is read as "Report status: …", the net worth table's "Show all" button has a full-size touch target, and secondary grey text has enough contrast on the report background
- Transaction screens in the iPhone and Mac app are easier to use with VoiceOver, large text and touch. Amount, commodity and posting fields have their own VoiceOver names instead of their placeholder. A tag chip reads as one element with a Remove action. Small buttons on iPhone (change sign, remove tag, remove posting) have 44 pt targets. A posting can be removed on iPhone with a visible button, and never below two postings. At large text sizes, long account names wrap between segments and a posting's commodity moves to its own line. On iPhone, list rows are buttons. Month headers and row dates use the Gregorian dates the vault stores, in your language. Empty, no-search-result and status-filter states use the system's empty-state view. On the Mac, field focus rings no longer crowd the labels beside them
- Locking from one window of the Mac app now locks every window, and an unlock or import still in progress when the vault locks no longer reopens it or writes to it
- The iPhone app-switcher privacy cover now also hides sheets that are open (such as a transaction form or the recovery key)
- Account balances now appear on the accounts and register screens; they were never shown because balances were looked up by account name instead of the account itself
- A balance too large to total exactly no longer hides your accounts and transactions: the rest of the ledger still loads, and on the accounts and register screens the affected balance is shown as incomplete or unavailable instead of a wrong or zero total
- `ldgr-server` router now uses axum 0.8 `{param}` path syntax; the previous `:param` syntax panicked at router construction under axum 0.8
- CLI vault writes (add account, rename account, add/import/delete transaction) now record sync-outbox events, so locally created changes are actually included in the next push instead of being silently skipped
- iOS vault writes (add account, add/delete transaction) now record sync-outbox events, so locally created changes are actually included in the next push instead of being silently skipped
- Web vault writes (add account, add/delete transaction) now record sync-outbox events, so locally created changes are actually included in the next push instead of being silently skipped (the `sync_events`/`sync_state` tables were previously dead scaffolding)
- Resolving a sync conflict as "keep remote" now actually re-applies the remote change (via the Swift/iOS bindings it previously only marked the conflict resolved without materializing the remote version)
- Sync against a self-hosted `ldgr-server` now lists and pulls every encrypted batch and snapshot in large vaults: blob listings were previously capped at a single server page (~1000 entries), so a vault with more than one page of batches or snapshots would silently drop — and never pull — the overflow. The client now follows the server's continuation cursor across all pages
- The `apps/web` admin panel static export builds again: the build now targets the webpack compiler the project's WASM config requires, and Tailwind CSS is aligned to the v3 toolchain its config is written against, so `npm run build` produces the static panel instead of failing
- `ldgr sync pull` no longer reports "Already up to date" while remote batches exist. The CLI built its server transport from the vault id recorded in `sync-config.json` but handed the push/pull engine a freshly recomputed one; when those diverged (after moving or renaming a vault directory) the transport matched neither list prefix and silently returned an empty page. Both now come from a single persisted identifier
- `ldgr sync status` now shows the vault ID for every provider, not just when the config happens to record one
- The Mac app's Sync Now button and ⌘R no longer run when no sync server is connected. Previously they could mark local changes as synced without uploading them, so those changes would never reach another device
- Editing a transaction can no longer leave both the old and the new version in the ledger: the edit is saved in one step
- Balances with amounts too large or too precise to total exactly now show an error instead of crashing the app or showing a rounded total, and a journal amount with more precision than can be stored is reported with its line number instead of being rounded
- A stored amount that can't be read is reported as an error instead of being silently treated as a missing (inferred) amount

### Security

- On the Mac, ldgr no longer saves its windows' state for restoration, which could keep an account's name from a window title on disk, and the price in Add Price no longer lets the keyboard learn or suggest what's typed (N-03, #375)
- The iPhone and Mac app refuses to open your vault if its encrypted store isn't actually encrypted — for example if a build accidentally linked the system SQLite, which ignores the encryption key — instead of silently writing financial data in plaintext. It now uses Apple's built-in cryptography (CommonCrypto) for the encrypted store instead of a bundled copy of OpenSSL; existing encrypted stores open unchanged
- Updated the bundled SQLCipher to 4.20 (SQLite 3.54.1), fixing an SQLite vulnerability (CVE-2026-119375) in the encrypted local store, and updated `ctutils` (non-constant-time comparisons) and `curve25519-dalek` (arithmetic bug) among other dependencies with published security advisories. Existing encrypted stores open unchanged
- The local working store (`vault.db`) is now encrypted at rest with SQLCipher (AES-256): the database is keyed by a subkey derived from your vault key via HKDF, so account names, transaction descriptions, amounts, and commodities are no longer readable from disk without your master password. This applies to both the CLI and the shared Rust core used by the iOS/iPadOS app, so anyone with filesystem access to a locked vault — including another local user or a stolen locked laptop — sees only ciphertext. Existing plaintext CLI vaults are upgraded with `ldgr migrate`
- The unlocked session key is no longer written to a plaintext `session.json`; it is stored in the operating system keystore (macOS Keychain, Linux kernel keyring, or Windows Credential Manager) while `session.json` holds only non-secret metadata. `ldgr lock` now removes the key from the keystore and clears the session, so locking renders the working store unreadable rather than merely dropping a marker
- Vault identifiers are now random, unguessable, and scoped to the account that owns them, so accounts can no longer collide or interfere on a shared server (ADR-011). Previously the CLI derived a vault's identifier as a djb2 hash of its **directory path** and recomputed it on every command, while the iOS and web apps asked the user to **type one in**. Because nearly every vault lives at the default path, nearly every user derived the *same* identifier — and it was a global primary key, so the first account to register it claimed it server-wide. Any other account then got a conflict that `ldgr sync setup` silently swallowed, after which every push and pull failed with a 404: a permanent, unexplained denial of service, and one an attacker could trigger deliberately since the identifiers were trivially guessable. Identifiers are now 128 bits of CSPRNG output, minted once and persisted inside the vault, and a request for an identifier another account already owns is answered with a freshly minted one instead of a conflict — so squatting achieves nothing and no account can be locked out. Existing vaults keep their identifiers (including Dropbox/WebDAV vaults, which store none, by adopting their path-derived value once and freezing it), so nothing already synced is orphaned. A new device now converges by *adopting* your vault — `ldgr sync setup` adopts the vault registered to your account (asking which, if you have several), and `ldgr devices join` identifies the paired vault by trial-decrypting a batch with the key it just received — instead of relying on two devices happening to hash the same path. The typed "Vault ID" field is gone from the iOS and web sync settings
- Explicit cross-tenant authorization tests now cover every vault-scoped endpoint — batches, snapshots, and devices (read, write, list, and delete) — plus relay offers, asserting that a second authenticated account is refused with `404 Not Found` rather than `403 Forbidden` so the identifier namespace cannot be probed for existence. Authorization was already enforced on all of these; the tests fail loudly if a future handler forgets the ownership check
- First-admin bootstrap is now atomic on servers with no `LDGR_ADMIN_EMAIL` configured: the first registered user is elected admin inside a single guarded database transaction, so under concurrent sign-ups at most one admin can ever be created. The previous fallback counted existing users and inserted the new user in separate steps, so two simultaneous registrations could both read zero users and both become admin (and on an unconfigured internet-exposed instance, whoever registered first silently became admin). The env-seeded `LDGR_ADMIN_EMAIL` path is unchanged
- Internal errors in the iPhone and Mac app no longer expose details that could contain ledger data: the app shows a generic error, locks the vault as a precaution, and writes only a fixed, redacted line to the log
- Updated dependencies of the dormant web app and market-data proxy that had published security advisories, including Next.js (critical remote-code-execution and cache-disclosure fixes), sharp, PostCSS, undici, Vite and Vitest. Neither is part of the iPhone and Mac app

## [1.2.0] - 2026-05-30

### Added

- Background sync infrastructure: event outbox, conflict storage, Lamport clock, and device identity
- Sync-aware account and transaction mutations that record outbox events atomically
- Sync status dashboard in iOS app showing pending changes, conflicts, and last sync time
- Conflict resolution UI with side-by-side local vs remote comparison and Keep Local / Keep Remote actions
- Sync status indicator in toolbar (green checkmark, blue pending, orange conflict warning)

## [1.1.0] - 2026-05-30

### Added

- iOS app: tab bar (iPhone) and sidebar (iPad) navigation with Dashboard, Transactions, Accounts, Investments, and Budget tabs
- Dashboard tab with net worth by commodity, recent transactions, and expense breakdown
- Transaction list with search, status filter, swipe-to-delete, and add/correct transaction form
- Accounts tab grouped by type with balances and per-account transaction register
- Investments tab with portfolio holdings and allocation chart
- Budget tab with current-month expense category progress bars
- Pull-to-refresh on all data views to reload from encrypted vault
- Shared vault data store so mutations in one tab update all tabs instantly
- Real-time watchlist TUI: `ldgr watch [symbols...]` with auto-refresh, sparklines, sort, and search
- Interactive charts: line and candlestick views with timeframe selection, zoom, volume bars, and moving averages
- Portfolio view: `ldgr portfolio` showing holdings, market values, gain/loss, and allocation percentages
- Blob store sync transports for Dropbox (OAuth2 PKCE) and WebDAV with retry middleware
- CLI sync commands: `ldgr sync setup`, `ldgr sync push`, `ldgr sync pull`, `ldgr sync status`
- UniFFI bindings with Swift async wrapper for iOS/macOS integration
- XCFramework build pipeline for cross-compiling to iOS and simulator targets
- iOS app with vault creation, password unlock, and account/balance dashboard
- Face ID and Touch ID biometric unlock via Keychain-stored session key
- Auto-lock on app background with configurable timeout (immediate / 1 min / 5 min / 15 min)
- Privacy overlay hides vault content in the app switcher
- Recovery key display with copy and share during vault creation
- Session key export/import in FFI for biometric unlock without password re-derivation

## [1.0.0] - 2026-05-06

### Added

- Budgeting module with envelope (rollover) and zero-based methods
- Budget vs actual comparison with over-budget detection and percentage tracking
- Recurring transaction detection: subscriptions, variable recurring, and income patterns
- Missing recurring transaction alerts
- Financial goals tracking with savings, debt payoff, investment, and emergency fund types
- Goal projections: linear timeline, what-if scenarios, required monthly contribution
- Sync event generation with Lamport clocks, vector clocks, and batch serialization
- Conflict detection for concurrent entity modifications across devices with user-review resolution
- Snapshot compaction for efficient new-device onboarding with configurable retention policy
- Device onboarding via X25519 key exchange with QR payload and MITM-prevention verification code
- CoinGecko market data provider for cryptocurrency prices (no API key required)
- ECB exchange rate provider for EUR-based forex rates (no API key, official government data)
- Client-side market data cache with configurable TTL (15 min quotes, 24 hr historical)
- Provider chain with automatic routing by asset class and fallback on failure

## [0.1.0] — 2026-05-04

### Added

- Cargo workspace with three crates: `ldgr-core` (library), `ldgr-cli` (binary), `ldgr-server` (sync server)
- CLI skeleton with `init`, `unlock`, `lock`, and `status` subcommands (stubs)
- Core library with `crypto` and `storage` module placeholders
- Feature flags for WASM bundle control (`core`, `sync`, `import-export`, `market`, `loans`, `budget`, `goals`)
- Key hierarchy: Argon2id password derivation, HKDF domain-separated key derivation, and AES-256-GCM key wrapping with recovery key support
- Per-item envelope encryption with size-bucket padding (512 B / 2 KB / 8 KB / 32 KB)
- CI pipeline: build, test, clippy, formatting, and WASM smoke test on every PR
- Release pipeline: multi-platform binary builds and GitHub Releases on tag push
- Vault binary file format with `LDGR` magic bytes, versioned header, and encrypted metadata
- Vault operations: create, open (unlock with password), serialize (save), and validate
- Recovery key generation at vault creation with Crockford Base32 human-readable display
- Vault recovery flow: unlock with recovery key and set a new password
- Password change for unlocked vaults (re-wraps vault key, items untouched)
- SQLite storage layer with schema migration mechanism (`sqlite` feature flag)
- Account CRUD with hierarchical names, optimistic concurrency, and soft delete
- Transaction and posting CRUD with atomic writes and version tracking
- CLI commands: `ldgr init`, `ldgr unlock`, `ldgr lock`, `ldgr status`
- `--vault <PATH>` flag to specify a custom vault file path
- Session-based vault unlock with configurable timeout (`--timeout`, default 15 min)
- Recovery key displayed in a bordered box during vault creation
- SQLite database auto-initialized alongside the vault on `ldgr init`
- WASM-optimized Argon2id parameter preset (64 MB, 3 iterations, single-threaded)
- hledger journal parser supporting transactions, postings, amounts, balance assertions, tags, comments, and directives
- Documented hledger syntax subset specification (`docs/journal-subset.md`)
- Account management: `ldgr accounts`, `ldgr accounts add`, `ldgr accounts rename`, `ldgr accounts delete`
- Auto-detect account type from name prefix (e.g., `Assets:*` → Asset) with auto-parent creation
- Transaction entry: `ldgr add` (interactive and non-interactive with `--date`, `--description`, `--posting`)
- Double-entry validation: postings must sum to zero, at most one auto-balance posting
- Transaction deletion: `ldgr delete <id>` with confirmation prompt (`--force` to skip)
- CSV import with configurable column mapping profiles (`ldgr import <file.csv> --profile <name>`)
- Auto-delimiter detection (comma, semicolon, tab) with quoted field and BOM support
- Import rules engine for auto-categorization (`ldgr rules add --pattern "WHOLE FOODS" --account "Expenses:Food"`)
- Rule matching: case-insensitive substring, exact, and starts-with modes with priority ordering
- Balance report: `ldgr balance` with hierarchical account tree, subtotals, and multi-commodity support
- Register report: `ldgr register` with chronological transaction list and running balance
- Query filters for reports: `--begin`, `--end`, and account name substring filtering
- Report output formats: `--output table|json|csv` for balance and register
- Income statement report: `ldgr incomestatement` (alias `is`) showing Revenue - Expenses = Net Income
- Balance sheet report: `ldgr balancesheet` (alias `bs`) showing Assets, Liabilities, and Equity
- Query language for filtering: `acct:`, `desc:`, `date:`, `amt:>`, `amt:<`, `tag:`, `not:` with AND composition
- Journal validation tool: `ldgr validate <file>` checks importability, reports errors with line numbers, shows statistics on success
- OFX/QFX import parser extracting date, amount, payee, memo, and FITID from bank exports
- Import deduplication with three match levels: exact (FITID), strong (date + amount + payee similarity), weak (nearby date + amount)
- Interactive account reconciliation: `ldgr reconcile <account>` with statement balance matching, running totals, and partial save/resume
- Investment lot tracking with buy/sell/partial disposal and unrealized gain/loss
- Cost basis methods: FIFO, LIFO, Average Cost, and Specific Identification for lot disposal
- Short-term vs long-term holding period classification (365-day threshold)
- Pluggable market data provider trait (I/O-free: builds URLs and parses responses)
- Yahoo Finance provider: current quotes and historical OHLCV for stocks, ETFs, crypto, forex
- Net worth tracking with breakdown by liquid assets, investments, and liabilities
- Cash flow report grouped by operating, investing, and financing activities
- Trial balance report with debit/credit totals and balance verification
- Export to hledger journal, CSV, and JSON: `ldgr export --format hledger|csv|json` with query filters
