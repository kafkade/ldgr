<!-- markdownlint-disable MD033 MD041 -->
<h1 align="center">
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset="brand/assets/ldgr-lockup-horizontal-night.svg">
    <img alt="ldgr" src="brand/assets/ldgr-lockup-horizontal-paper.svg" width="300">
  </picture>
</h1>
<!-- markdownlint-enable MD033 MD041 -->

**Zero-knowledge bookkeeping.**

An open-source, privacy-first personal finance system: double-entry bookkeeping with hledger-compatible import and export, protected by AES-256-GCM envelope encryption. Your financial data is encrypted on your device before it is stored or synced, so sync providers and servers hold only ciphertext; what they can still observe (such as sync timing and sizes) is documented in the [privacy inventory](docs/security/metadata-and-privacy.md). Plaintext leaves ldgr only when you explicitly import or export a file ([ADR-012](docs/adr/012-iphone-mac-first-product-direction.md)): an export is shown a warning first, goes only to the place you pick with the system's save interface (never the share sheet), and leaves no copy in the app ([ADR-015](docs/adr/015-plaintext-export.md)).

## Status

ldgr is being re-baselined to a **personal alpha for iPhone and Mac** — see [ADR-012](docs/adr/012-iphone-mac-first-product-direction.md) and the [alpha scope](docs/release-alpha.md).

| Surface | Status |
| --- | --- |
| iPhone and Mac app (SwiftUI) | **Alpha in progress** |
| Sync through your iCloud (CloudKit private database, end-to-end encrypted) | **Alpha in progress** |
| CLI and TUI | Dormant |
| Self-hosted sync server | Dormant (returns as a supported transport after the alpha) |
| Web app (Next.js + WASM) | Dormant |
| Market-data proxy, Apple Watch, widgets, Siri | Dormant |

Dormant code stays in the repository but is not advanced or released. The sections below describe the existing CLI and server.

> **Changing (ADR-016).** ldgr adopts kafkade-core's shared [vault format](https://github.com/kafkade/kafkade-core/blob/main/docs/vault-format.md) with the Protected key policy ([ADR-016](docs/adr/016-adopt-shared-kafkade-vault-format.md)). The cipher becomes XChaCha20-Poly1305, the recovery key becomes a 30-character recovery code, and an encrypted backup opens only with its own passphrase. The current vault format, recovery key and key hierarchy below get no import or compatibility path. None of that is built yet.

## Features

- **Zero-knowledge encryption** — client-side AES-256-GCM with Argon2id key derivation. The vault key hierarchy ensures data is encrypted before it leaves your device.
- **Double-entry bookkeeping** — proper accounting with hierarchical accounts, balance assertions, and multi-currency support.
- **Recovery key** — 52-character Crockford Base32 emergency key generated at vault creation. Lost password + lost recovery key = unrecoverable (by design).
- **Local-first** — SQLite-backed storage with versioned rows. Works fully offline. Sync is optional.
- **Self-hosted sync server** — optional Axum-based relay server with SRP-6a zero-knowledge authentication. The server stores only encrypted blobs — it never sees plaintext financial data. Docker image included.
- **Multi-platform** — Rust core library with CLI (clap + ratatui), iOS/iPadOS (SwiftUI via UniFFI), and web (Next.js + WASM) frontends.
- **hledger-compatible** — import from and export to hledger journal format. Use `hledger` for reporting if you prefer.
- **Investment tracking** — value holdings at market prices for net worth calculations. Market data from Yahoo Finance, CoinGecko (crypto), and ECB (forex) — all free, no API keys required. See the [Market Data guide](docs/market-data.md) for providers, caching, privacy, and configuration.

> **Note**: ldgr is a **net worth tracker**, not a trading platform. Market data
> is used to value your investment holdings as part of the overall financial
> picture. For investment decisions, use specialized tools (your brokerage
> platform, Bloomberg, etc.).

## Quick Start

> The CLI is dormant during the iPhone + Mac alpha. It still builds from source, but it isn't released.

```sh
# Install from source
cargo install --path crates/ldgr-cli

# Create a new vault
ldgr init
# → Prompts for master password
# → Displays recovery key (write it down!)
# → Creates vault at ~/.ldgr/vault.ldgr

# Unlock the vault
ldgr unlock

# Add accounts and transactions
ldgr accounts add Assets:Checking:Chase
ldgr accounts add Expenses:Food
ldgr add --date 2024-01-15 --description "Groceries" \
  --posting "Expenses:Food  42.50 USD" \
  --posting "Assets:Checking:Chase  -42.50 USD"

# View reports
ldgr balance
ldgr register
ldgr incomestatement
ldgr balancesheet

# Import from bank exports
ldgr import statement.csv --profile chase
ldgr import statement.ofx

# Export for hledger
ldgr export --format hledger | hledger balance

# Generate a styled PDF report
ldgr export --format pdf --report balancesheet --output balance-sheet.pdf
ldgr export --format pdf --report incomestatement --output income.pdf date:2024
ldgr export --format pdf --report networth --output net-worth.pdf

# Lock when done
ldgr lock
```

## Commands

| Command | Description |
| --- | --- |
| `ldgr init` | Create a new encrypted vault |
| `ldgr unlock` | Unlock vault with master password |
| `ldgr lock` | Lock vault (clear session) |
| `ldgr status` | Show vault path, version, and lock state |
| `ldgr accounts` | List all accounts |
| `ldgr accounts add <name>` | Create account (auto-detects type from name) |
| `ldgr accounts rename <old> <new>` | Rename an account |
| `ldgr add` | Add a transaction (interactive or with flags) |
| `ldgr delete <id>` | Soft-delete a transaction |
| `ldgr balance [query]` | Hierarchical account balances |
| `ldgr register [query]` | Chronological register with running balance |
| `ldgr incomestatement [query]` | Income statement (Revenue - Expenses) |
| `ldgr balancesheet [query]` | Balance sheet (Assets - Liabilities = Equity) |
| `ldgr import <file>` | Import CSV or OFX/QFX bank exports |
| `ldgr export --format <fmt>` | Export to hledger, CSV, or JSON |
| `ldgr export --format pdf --report <name> --output <file>` | PDF report (balancesheet, incomestatement, networth) |
| `ldgr validate <file>` | Check journal importability |
| `ldgr reconcile <account>` | Interactive reconciliation |
| `ldgr rules` | Manage import auto-categorization rules |

## Self-Hosted Sync Server

> The server is dormant during the iPhone + Mac alpha. Alpha app builds don't include the server client and keep data on each device until iCloud (CloudKit) sync lands. Images published so far keep working, but no new ones are published.

The optional sync server (`crates/ldgr-server/`) is an encrypted blob relay — it
stores and serves encrypted blobs but never decrypts them.

**Self-host in one command** (Immich-style docker-compose bundle at the repo root):

```sh
cp .env.example .env      # review settings (registration policy, admin email)
docker compose up -d      # pulls the published multi-arch GHCR image
```

This gives you a running server with a persistent named volume and a passing
`/health` healthcheck. See the [Self-Hosting guide](docs/self-hosting.md) for the
full end-to-end walkthrough — deploy, TLS (Caddy), upgrades, backup/restore,
**first-run admin onboarding, adding users, and the 1Password-style two-secret
account model** (master password + Account Secret Key + Emergency Kit).
Published images live at `ghcr.io/kafkade/ldgr-server` (multi-arch amd64/arm64,
versioned + `latest`).

**Other ways to run it** (single container or from source):

```sh
# Single container from the published image
docker run -p 8080:8080 -v ldgr-data:/data ghcr.io/kafkade/ldgr-server:latest

# Build the image locally
docker build -t ldgr-server -f crates/ldgr-server/Dockerfile .
docker run -p 8080:8080 -v ldgr-data:/data ldgr-server

# Or run directly from source
cargo run -p ldgr-server
```

**Configuration** (environment variables):

| Variable | Default | Description |
| --- | --- | --- |
| `LDGR_BIND_ADDR` | `127.0.0.1:8080` | Listen address (Docker image overrides to `0.0.0.0:8080`) |
| `LDGR_DB_PATH` | `ldgr-server.db` | SQLite database path (Docker image overrides to `/data/ldgr-server.db`) |
| `LDGR_REGISTRATION` | `invite-only` | Who may register: `open`, `invite-only`, or `admin-only` |
| `LDGR_ADMIN_EMAIL` | (unset) | Seeds the first admin; that account bypasses the registration policy |
| `LDGR_SESSION_TTL_HOURS` | `720` | Session lifetime (30 days) |
| `LDGR_RELAY_TTL_MINUTES` | `10` | Key exchange relay offer TTL |
| `LDGR_MAX_BLOB_BYTES` | `52428800` | Max blob size (50 MB) |
| `LDGR_SRP_HANDSHAKE_TTL_SECS` | `120` | Login handshake lifetime (seconds) |
| `LDGR_DEFAULT_QUOTA_BYTES` | `1073741824` | Default per-user storage quota (1 GiB) |
| `LDGR_SERVER_NAME` | `ldgr-server` | Cosmetic server name advertised by the discovery endpoint |

> **New to sync?** The default registration policy is `invite-only` — for a personal
> instance you'll usually want `LDGR_REGISTRATION=open`. See the full walkthrough
> below.

**API endpoints**: Register, login (SRP-6a), vault management, encrypted batch
and snapshot CRUD, device registration, and key exchange relay. See the
[architecture doc](docs/ldgr-architecture.md) for details.

**Setting it up across devices?** The
[Cross-Client Sync Setup guide](docs/sync-setup.md) is the authoritative,
step-by-step walkthrough — deploy the server, create an account, register each
device (CLI / iOS / macOS / web), sync a transaction between two clients, review
conflicts, and understand the threat model.

## Architecture

ldgr is a monorepo with a shared Rust core and platform-specific frontends:

```text
crates/ldgr-core/    Shared Rust library (crypto, accounting, storage, sync)
crates/ldgr-cli/     CLI binary (clap + ratatui TUI)
crates/ldgr-server/  Sync server (Axum)
bindings/swift/      UniFFI-generated Swift bindings
apps/ios/            SwiftUI app
apps/web/            Next.js + WASM app
```

**Key design constraint**: `ldgr-core` has **zero I/O dependencies**. No networking, no file system access, no platform APIs. All I/O happens in platform-specific code. This keeps the core testable, deterministic, and compilable to WASM.

### Key Hierarchy

```text
Password → Argon2id → Master Key → HKDF → Master Encryption Key → wraps Vault Key → wraps Item Keys
                                         → Recovery Key (alternate path to Vault Key)
```

All key types implement `Zeroize` and `ZeroizeOnDrop`. Debug implementations redact secret values.

### Vault Format

The vault uses a custom binary format (`LDGR` magic bytes) with:

- Argon2id KDF parameters in the header (upgradeable on password change)
- Vault key wrapped by both the password-derived MEK and the recovery key
- Per-item envelope encryption with size-bucket padding (512 B / 2 KB / 8 KB / 32 KB)
- Domain-separated AAD tags for each wrapping operation

## Building from Source

```sh
# Prerequisites: Rust 1.95+
cargo build --workspace

# Run tests
cargo test --workspace

# Run clippy
cargo clippy --workspace --all-targets

# Check formatting
cargo fmt --check
```

See [CONTRIBUTING.md](CONTRIBUTING.md) for development workflow details.

## Documentation

- [Alpha scope](docs/release-alpha.md) — what the iPhone + Mac alpha includes and how readiness is judged ([ADR-012](docs/adr/012-iphone-mac-first-product-direction.md))
- [How is my data protected?](docs/security/vault-overview.md) — plain-language overview of ldgr's encryption, no technical background needed
- [Market Data](docs/market-data.md) — providers, caching, privacy, proxy configuration, and self-hosting
- [Architecture & Roadmap](docs/ldgr-architecture.md) — full system design, ADRs, data model
- [Roadmap](docs/roadmap.md) — phased development plan
- [Brand files](brand/brand-guidelines.md) — the logo, app icon and lockups, and how they may be used
- [ADRs](docs/adr/) — architecture decision records, including [ADR-008: Self-Hosting + Two-Secret Account Auth](docs/adr/008-self-hosting-and-account-auth.md)

## License

[AGPL-3.0-only](LICENSE), all of ldgr. Anyone who distributes a changed version, or runs a changed server for others, must offer its source. The ldgr name, mark and icon aren't part of the licence; see [TRADEMARKS.md](TRADEMARKS.md). Releases up to v1.2.0 stay available under their earlier licences (Apache-2.0, with the sync server under AGPL-3.0). Material from elsewhere, such as Spec Kit, keeps its own terms; see [THIRD_PARTY.md](THIRD_PARTY.md).

Why: kafkade's [licensing decision](https://github.com/kafkade/kafkade-core/blob/main/docs/licensing.md) and [ADR-006](docs/adr/006-licensing.md), amended on 2026-12-26.

## Contributing

Issues are welcome. Outside code isn't accepted yet ([why](https://github.com/kafkade/kafkade-core/blob/main/docs/licensing.md#what-it-costs)); see [CONTRIBUTING.md](CONTRIBUTING.md).
