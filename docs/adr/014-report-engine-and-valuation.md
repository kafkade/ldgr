# ADR-014: Report Engine on Stored Rows and Price Valuation

**Status**: Accepted (2026-12-15)
**Date**: 2026-12-14
**Decision makers**: @kafkade
**Implements**: [release-alpha.md](../release-alpha.md) R-10, N-08, N-09;
spec [001-reports](../../specs/001-reports/spec.md) D1, D4, D8
**Issue**: #372

## Context

The alpha needs a balance sheet, an income statement and net worth over time (J7, R-10). The
existing `ldgr_core::accounting::reports` computes reports from parsed journal text: it
classifies accounts by name prefix, counts omitted amounts as zero, sums with rounding `Decimal`
addition and has no price conversion. The dormant CLI depends on it. The account tree and
register (`storage::account_tree`, `storage::register`) already read stored rows, classify by
stored account type, infer omitted amounts and total exactly per commodity without failing.

## Decision

1. **Reports for the app are computed by a new `ldgr_core::storage::reports` module** over
   stored rows, sharing the account tree's hierarchy and the register's inference and exact
   totals. `accounting::reports` remains for the dormant CLI and is not used by the app.
   Reviving the CLI should move it to the new engine rather than keep two.
2. **Valuation uses the latest direct price on or before the valuation date**: the report date
   (balance sheet), the period end (income statement) or each point's date (net worth). Ties on
   a date go to the most recently modified row, then the greatest id. Reverse prices are not
   inverted and prices are not chained. An amount without a usable price is reported as not
   converted, never as zero; a conversion that isn't exact is flagged, never rounded.
3. **Reports return display-signed amounts** (normal balance positive) computed in Rust; the
   balance sheet's equity includes a computed "Net income, not closed" line so the sheet
   balances without closing entries.

## Consequences

- Report figures equal the account tree's and register's for the same account and dates by
  construction.
- Two report engines exist until the CLI is revived or removed.
- Valuation is deterministic and close to hledger's `-V`, but values that need a reverse or
  chained price show as not converted; adding either later is a new decision, since inversion is
  usually inexact.
- No persisted data changes; no format versions change.
