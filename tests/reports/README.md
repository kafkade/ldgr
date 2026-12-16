# Report fixtures

Journals (in the [journal subset](../../docs/journal-subset.md)) used by the report engine
tests in `crates/ldgr-core/src/storage/reports/tests.rs` (spec
[001-reports](../../specs/001-reports/spec.md), FR-013). The tests import each journal into
an in-memory store and compare every line and total with **hand-computed** values written in
the tests. States the importer refuses (uninferable or unreadable amounts, same-day prices,
names that disagree with their stored type) are seeded directly in the store by the tests.

Each journal's header records whether it was cross-checked with hledger, the commands used,
and any expected difference (for example D1's direct-price-only rule). hledger is not a CI
dependency.
