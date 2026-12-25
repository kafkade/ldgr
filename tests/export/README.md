# Export fixtures (spec 002)

Journals for the export tests in `crates/ldgr-core/src/storage/ledger_export/tests.rs`
([spec](../../specs/002-export/spec.md), [formats](../../specs/002-export/contracts/export-formats.md)).
Each is in the [journal subset](../../docs/journal-subset.md) and imports cleanly.

- `whole.journal`: the whole-ledger round trip. Notes and tags, a bank code, cleared and pending
  transactions, omitted amounts (one with an assertion), holding balance assertions, `USD`, `EUR`,
  `FUND`, `$` and amounts without a commodity, prices, and a declared account the harness
  archives (`Assets:Old Savings`).
- `selection.journal`: two years for selections and reconciliation. A parent with subaccounts
  (`Assets:Bank`), a credit card, `USD` and `EUR`, prices before, inside and after 2026, postings
  on 2026-01-01 and 2026-12-31, and an assertion on the card in a transaction that touches the
  bank (written as a comment when only the bank is selected).

States the journal importer refuses are seeded with SQL by the harness instead of being written
here: an unreadable amount, an unbalanced or uninferable transaction, a description containing
`;` or a line break, a code containing `)`, a soft-deleted account whose name differs from an
active one only by case, a type that disagrees with the name's root, two prices for one pair on
one day, and an assertion broken by a later edit.

Expected values are hand-computed in the tests. The hledger cross-check (`hledger_cross_check`,
`#[ignore]`) uses hledger 1.52.
