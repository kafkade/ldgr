# ADR-015: Plaintext Export — Exact, Re-importable, Save-only

**Status**: Accepted (2026-12-22)
**Date**: 2026-12-22
**Decision makers**: @kafkade
**Implements**: [release-alpha.md](../release-alpha.md) R-13, N-03, N-05;
spec [002-export](../../specs/002-export/spec.md) D1–D4
**Issue**: #374

## Context

The alpha promises a warned, user-initiated plaintext export (J12, R-13; ADR-012 D-03, OD-5) as
the owner's guarantee that their books aren't locked in. ldgr's journal subset has no escaping:
`;` always starts a comment, `)` always ends a transaction code, and two spaces end an account
name. Stored descriptions and bank transaction codes aren't validated against these. The
existing writers (`export::hledger`, `export::csv`) work on the journal parser's types, write no
declarations or prices, and are fed by a dormant CLI conversion that loses data. Exports can be
partial (a date range and accounts, spec D3), and a partial journal is only meaningful in
hledger if it carries starting balances. The app keeps plaintext out of its container except at
explicit boundaries (N-03).

## Decision

1. **Exports are computed in Rust from stored rows**, in one read snapshot, by
   `storage::ledger_export` and rendered by `export::ledger`, sharing the register's inference
   and exact totals. The CLI's writers stay for the dormant CLI only.
2. **A file is exact or it isn't delivered.** Every transaction is rendered and parsed back with
   ldgr's parser; anything that doesn't come back identical — and any unreadable, unbalanced or
   uninferable amount, colliding account names, or a type that disagrees with its root — is a
   problem shown to the owner, and no file is produced. ldgr never escapes, replaces or drops a
   value to make it fit.
3. **Stored balance assertions that no longer hold**, and in a partial export assertions on
   accounts outside the selection, are written as comments and reported as notices, so the file
   stays valid for hledger and ldgr's import.
4. **A partial journal starts and ends with checks**: an opening transaction on the first day
   sets each selected account's starting balance against `Equity:Opening Balances` (another
   counterpart if that account is selected), and a closing transaction on the last day asserts
   each selected account's closing balance with zero-amount postings. The same figures are shown
   as a reconciliation before saving.
5. **Files leave only through the system save interface**: Save to Files on iPhone, the save
   panel on the Mac; never the share sheet. On iPhone the one staging file lives in
   `Library/Caches/ExportStaging/` with complete file protection and backup exclusion, and is
   deleted when saving ends, on lock and at launch; the Mac writes straight to the chosen file.
6. **An export can be cancelled** by the owner (`cancel_export`, nonblocking) or by a lock, and
   nothing is returned after either.

## Consequences

- The owner can rely on a journal re-importing into a new vault, and on hledger agreeing with
  ldgr's balances; the cost is that a legacy description with `;` or a bank code with `)` blocks
  export until edited.
- Re-importing a file loses what the journal can't hold (archived flags, commodity names, rules,
  profiles, ids, history) and turns the opening and closing transactions of a partial export
  into ordinary transactions; the file's header says so.
- Stale assertions survive only as comments; ldgr's import doesn't read posting comments.
- Adding the share sheet later needs a new decision on third-party copies (spec D1).
- Reviving the CLI should move `ldgr export` to the new renderer.

## Alternatives considered

- Fixing the existing writers: they'd need new input types and the CLI conversion is lossy.
- Replacing unsafe characters on export: silent repair, against spec FR-008.
- Stopping on a stale assertion: the app has no way to edit assertions, so the owner would be
  stuck.
- Inclusive assertions (`=*`) or assertions on the last posting: rejected by ldgr's parser or
  unable to check an account with no postings in the range.
- SwiftUI `fileExporter`: the system's own temporary copies couldn't be verified or cleaned.
