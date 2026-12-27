# Product

<!-- impeccable:product-schema 1 -->

## Platform

ios

One multiplatform SwiftUI app for iPhone and Mac (ADR-012); `docs/release-alpha.md`
governs alpha scope. CLI, server, web, and watch are dormant.

## Users

The owner first: someone who wants full, private control of their finances, from
daily transactions to long-term wealth, without handing their data to an
aggregator or cloud service.

## Product Purpose

ldgr is zero-knowledge, local-first personal finance. Its foundation is
double-entry bookkeeping with hledger-compatible import and export, inside an
AES-256-GCM encrypted vault. On top, it brings the everyday features of apps like
Monarch Money (budgets, spending, net worth) and the long-range planning of
ProjectionLab (assets, wealth projections). No server, sync transport, or third
party ever sees plaintext financial data. The vault moves to kafkade-core's shared
vault format with the Protected key policy (ADR-016, not built yet), which uses
XChaCha20-Poly1305 instead of AES-256-GCM and keeps encryption at rest always on.

## Positioning

Privacy-first double-entry bookkeeping with hledger-compatible interchange, plus
budgeting and wealth projection, where the encrypted vault is the authority and
plaintext exists only at explicit import and export boundaries.

## Operating Context

Recording and reviewing on iPhone; reconciling, importing, and planning on the
Mac; Face ID / Touch ID unlock; sync through the user's own iCloud private
database carrying only ciphertext.

## Capabilities and Constraints

See `AGENTS.md` and `docs/release-alpha.md` (journeys J1–J12, R-xx/N-xx).
Decimal arithmetic everywhere; transactions are atomic; conflicts need user
review.

## Brand Commitments

- Name is always lowercase: **ldgr** (ledger, without the vowels).
- Mark: the ember dot followed by an equals sign (debits equal credits) on navy
  `#163B66`, the dot in bright ember `#D14D41`; see `brand/brand-guidelines.md`.
- ldgr is a kafkade app and shares the kafkade app system with brega, toku, and
  fond (each repo's `brand/brand-guidelines.md`): Flexoki palette, flat bold mark
  of one or two shapes on the superellipse tile, the ember dot (`#AF3029` light /
  `#D14D41` dark) as the family signature doing a real job in the mark, a
  96-unit stroke on the 1024 grid, Space Grotesk SemiBold lowercase wordmark,
  IBM Plex for text. The dot never sits directly on a mid-tone tile; paper or an
  inset ring separates them.
- Each app owns one colour: brega signal yellow `#D0A215`, toku deep teal
  `#1C6C66`, fond deep olive `#536907`, ldgr navy `#163B66`.
- Lessons from earlier rounds: marks must be simple, not busy or diagrammatic,
  and must not read as something else at 16 px. Avoid finance clichés (dollar
  signs, coins, piggy banks, rising charts).

## Evidence on Hand

- No user counts, testimonials, or ratings exist; do not fabricate them.
- Security is pre-audit; never claim "bank-grade" or "audited".

## Product Principles

1. The encrypted vault is the authority; plaintext only at explicit boundaries.
2. The books always balance: double-entry, exact decimals, atomic transactions.
3. Your data is portable: hledger-compatible in and out.
4. Everyday clarity and long-range planning in one place.
