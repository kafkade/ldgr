# Research: Conflict rules for sync, on kafkade-core v0.4.2

Each entry: **Decision**, **Rationale**, **Alternatives considered**. Code references are to `main` at `eda7172`.

## R1: What ldgr puts in kafkade-core's batches, and what it leaves to kafkade-core

- **Decision**: ldgr defines a **change set**: the `data` of one kafkade-core batch, with its own `data_version`. A
  change set is an ordered list of **revisions** written by one ldgr author (see R2). kafkade-core seals, names,
  orders and delivers batches; ldgr decides what a revision is, whether it is valid, and how revisions merge. Until
  Phase 3, tests pass change sets between simulated devices directly
  ([contracts/change-format.md](contracts/change-format.md)).
- **Rationale**: kafkade-core's design puts "Merge and conflict rules" in each app and "delivering records reliably" in
  the shared code; its batch format leaves `data` and `data_version` to the app and asks that "each change inside
  needs its own identity" ([vault format, Batches](https://github.com/kafkade/kafkade-core/blob/main/docs/vault-format.md#batches-kind-3)).
  A change set that is already the unit of all-or-nothing ingest (R10) maps onto one batch without change.
- **Alternatives considered**: one batch per revision (too many records, and an import of 300 rows must be one unit);
  waiting for Phase 3 to define the payload (the rules can't be proven without it, and kafkade-core asked for them
  now).

## R2: How ldgr knows what came before what

- **Decision**: every revision carries two things:
  1. its **parents**: the revisions of the same item it replaces (spec FR-001, FR-003);
  2. its **basis**: for each ldgr author, the highest revision number of that author the writer had applied when it
     wrote this one, plus its own author id and number. An **author** is one installation of ldgr on one device,
     with a random 16-byte id made when the library is created or joined (stored in `sync_state`).
  Parents decide an item's current versions. The basis decides questions between items: whether a transaction was
  written after an account was archived (FR-017), and whether a reference was valid where it was made (FR-019).
- **Rationale**: per-item parents alone can't tell "posting written before the archive" from "posting written without
  seeing the archive"; both have no link between the two items. The basis is ADR-013 §13's authorship basis,
  expressed over ldgr's own authors instead of kafkade-core producer streams, so a new kafkade-core stream (after a
  join, restore or reinstall) never changes a revision. With two or three authors it is a few entries per revision.
  At sealing time (Phase 3) the basis gives kafkade-core's `needs`: for each other author, the stream and `seq` that
  delivered that author's highest revision in the basis.
- **Alternatives considered**: a vector clock only (ldgr's current `VectorClock`, `sync/events.rs:147`), deriving
  parents from it: works, but FR-013/FR-016 name the exact versions a resolution replaces, and parents make that
  explicit and checkable. Hybrid logical clocks (fond uses them for dates): a clock can't decide concurrency, which
  FR-003 forbids. kafkade-core stream positions as the basis: they change when a stream restarts (vault format,
  "Changes that weren't sent, or came too late"), which would rename history.

## R3: Revision identity

- **Decision**: 16 random bytes from the operating system's generator (`rand`, already a dependency), shown as 32
  lowercase hex characters. Not UUID v7.
- **Rationale**: the provisional version is the current version with the greatest id (R5); a UUID v7 id starts with
  the writer's clock, so the device with the later clock would always be provisional, which FR-010 forbids. Random ids
  are also what ADR-013 §13 proposed.
- **Alternatives considered**: content hash as identity (two devices making the same edit would then write the same
  id, but FR-006 needs "known id, different content" to be detectable, and a hash id leaks equality of content to
  anyone who sees ids; ids travel only sealed, but random is simpler to reason about); UUID v4 (the same thing with
  version bits set; either is fine, `rand` bytes avoid a feature flag on `uuid`).

## R4: Content, and when two versions are "identical"

- **Decision**: a revision's **content** is a canonical encoding of the item's user-visible state: JSON from dedicated
  content structs in `ldgr-core` (`sync::changes`), with fields in declaration order, no maps, postings in
  `posting_order`, tags sorted by key then value, amounts as exact decimal text (the `quantity` grammar), and none of
  `created_at`, `modified_at` or the local `version` counter. A deletion has no content. Two versions are identical
  when their content bytes are equal.
- **Rationale**: FR-005 must treat "both devices marked it cleared" as no conflict, so timestamps and local counters
  must not be part of content. `serde_json` is already used for sync payloads (`sync/payload.rs`) and is deterministic
  for structs and sequences; a test pins the encoding of each kind so a change is noticed. Postings carry their ids
  (edits keep them, `update_transaction_with_sync_in`), so a posting's origin can be followed across edits (R8), and
  transactions carry the statement import key (R8).
- **Alternatives considered**: reusing today's `TransactionPayload` etc. (they carry `created_at`, `modified_at` and
  `version`); CBOR or postcard (new dependency, no gain at this size); comparing decoded structs (works in Rust, but
  the encoded bytes are what travels and what the conflict identity hashes).

## R5: Current versions, the provisional version and the conflict identity

- **Decision**:
  - **Equivalent revisions**: two revisions of one item are equivalent when they have the same content (or are both
    deletions) **and the same set of parents**. Equivalence is what "the same change made on both devices" means:
    both devices marked it cleared from the same version, or both resolved the same conflict the same way.
  - **Ancestry**: a revision's ancestors are its parents, everything equivalent to a parent, and their ancestors,
    closed under those two steps. Seeing one of a set of equivalent revisions counts as seeing all of them (FR-005's
    second sentence).
  - **Current versions** of an item: its revisions that are not an ancestor of another of its revisions. Current
    versions that are equivalent to each other count as one; current versions with equal content but different
    parents are shown once but still listed by id. If the current versions have one distinct content, the item is
    settled; otherwise it is **in conflict**.
  - **Provisional version**: among current versions that aren't deletions (or among all, if all are), the one with
    the greatest id in byte order.
  - **Conflict identity**: SHA-256 of `"ldgr/v1/conflict" ‖ kind ‖ item id ‖ sorted current version ids`, shown as
    64 hex characters.
  - An item with no revisions has one current version, its root (R6), or none if it didn't exist at migration.
- **Rationale**: each is a pure function of the item's revisions, so the result doesn't depend on arrival order
  (FR-007). The equivalence needs equal parents, not only equal content: with content alone, A writing X then Y while
  B writes Y then X would let each side "see" the other and drop both, and A writing X then Y while B writes Z then X
  would hide B's last choice. With equal parents, equivalent revisions are siblings, so adding them to ancestry can't
  create a cycle (a revision can't become its own ancestor). Preferring a non-deletion keeps a deleted-and-edited
  transaction counting in totals until the owner decides (spec User Story 4 scenario 1). SHA-256 is already a
  dependency (`sha2`). Tests pin: identical edits; identical edits then a further edit on one side; identical
  resolutions; X→Y against Y→X (conflict); X→Y against Z→X (conflict); a revert to the original against an edit
  (conflict).
- **Alternatives considered**: equivalence by content alone (the counterexamples above); provisional = latest by clock
  (forbidden by FR-010); provisional = the local device's version (different on each device); field-level merge
  (D1 = A rejects it).

## R6: First versions of existing items (FR-022)

- **Decision**:
  - Step 2 records a **baseline**: the kind and id of every item that exists (not deleted) when the store migrates,
    in SQL (`INSERT … SELECT`), with no content. Placeholder commodity rows (`ensure_symbol_row` writes them deleted,
    `commodities.rs:151-157`) and other deleted rows are not in it.
  - A baseline item's **root** revision has the id `SHA-256("ldgr/v1/root" ‖ kind ‖ item id)[..16]`, no author and
    no parents. While the item has no other revision, its root is its current version and its state is its row.
  - The first change to a baseline item first **materializes** its root: writes the root revision with the row's
    content, encoded in Rust, in the same transaction as the change, which names the root as its parent. The root's
    content then never changes, so later checks can see the item as it was (R9).
  - An item not in the baseline has no root: its first revision has no parents.
  - Seeding (Phase 3) must carry the baseline and every materialized root, so a joining device validates against the
    same starting state.
- **Rationale**: `kafkade-store` steps are SQL only and the canonical content is encoded in Rust (R4), so the step can
  record which items exist but not their content. Materializing at the first change keeps the starting state exactly
  when it is about to be overwritten, without serializing every item at unlock. Only the seeding device has existing
  data (R-14 refuses to join a populated vault), so no two devices hold different baselines.
- **Alternatives considered**: implicit roots with no saved content (a concurrent posting to an account archived after
  migration couldn't be checked against the active account its writer saw); back-fill in SQL with `json_object`
  (content bytes differ from Rust's); back-fill in Rust at first unlock (serializes 50,000 transactions once, outside
  the migration runner's all-or-nothing step).

## R7: The canonical tables become a projection

- **Decision**: the tables screens read (`transactions`, `postings`, `tags`, `accounts`, `commodities`, `prices`,
  `import_rules`, `import_profiles`) keep their schema and hold, for each item, its settled or provisional version.
  After any change to an item's revisions (local write, ingest, resolution), that item is re-projected in the same
  SQLite transaction. Then the flags of every item that shares a key with it **before or after** the change are
  recomputed (R8). A table `item_state` records, per item, its current version ids, whether it is in conflict, its
  conflict identity and its flags.
- **Rationale**: every read surface queries the tables directly (`register.rs:151-160`, `account_tree.rs:170-175`,
  `dashboard.rs:397`, `transactions.rs:219-228`, report scans, export); keeping them as the projection means no read
  query changes except to learn which items are flagged (R12). Recomputing only touched items and their old and new
  neighbours keeps ingest cost proportional to what changed, and clears a collision on the account that didn't move.
- **Alternatives considered**: projecting on read (every report would walk revision history); keeping conflicted
  versions as extra rows in the tables (every query would need a filter, and a missed filter double-counts).

## R8: Flags from two items together

- **Decision**:
  - **"Saw"**: revision r saw revision s when `s.number ≤ r.basis[s.author]`, reading `r.number − 1` for r's own
    author, and a root is seen by every revision. Bases are contiguous prefixes (R9, R10), so this is exact. Two
    revisions are **concurrent** when neither saw the other.
  - **Name collision**: two or more non-deleted accounts whose provisional names are equal ignoring case. Derived from
    the projection. `idx_accounts_name_active` becomes a plain index; `ensure_account_name_free` keeps refusing local
    duplicates (case-insensitive, archived included). Recomputed for the old and the new name of a renamed account.
  - **Price collision**: two or more non-deleted prices for the same commodity, currency and date with different
    values. Derived from the projection. Valuation picks among same-day prices by price id in byte order, not by
    `modified_at` (today, `reports.rs:819-826`), so every device values holdings the same way.
  - **Posting to an archived account**, per posting:
    - postings keep their ids in revision content (edits already keep posting ids); a posting's **origin** is the
      earliest revision in the transaction's provisional lineage where that posting id has its current account,
      amount and commodity;
    - an account's **archive start** is a revision in its provisional version's ancestry where `archived` is true and
      no parent has it true (a root with `archived` false counts as false). A rename while archived isn't a start;
      unarchiving ends the period; archiving again makes a new start;
    - the posting is flagged when the account's provisional version is archived and the posting's origin didn't see
      any archive start in that ancestry. Editing the transaction's description later doesn't change the origin, so
      the flag stays until the posting moves or the account is restored.
  - **Duplicate import** (D4 = A): two non-deleted transactions with the same non-empty **import key** written
    concurrently. The import key is new: statement import sets it to account id, commodity and the row's bank id; it
    is part of the transaction's content, never edited by the owner, and absent for hand-entered and journal-imported
    transactions. Transactions imported before step 2 have none and are never flagged.
  - Every flag is a pure function of the projection, the provisional lineages and the bases, so it is the same in any
    order, and it clears when its cause is gone (FR-018).
- **Rationale**: local writes refuse each of these states, so any instance came from concurrency; history decides the
  two where a legitimate earlier state looks the same (archive, import). `code` alone can't identify an import: two
  hand-entered transactions with one cheque number would look like one.
- **Alternatives considered**: storing a collision bit that ingest sets and resolution clears (ADR-013's "partial
  unique index over unflagged rows"): more state for the same answer; flagging a transaction by its latest revision
  (a later description edit would clear a real problem); `code` as the import identity (above).

## R9: Checking incoming revisions "where they were made"

- **Decision**: the revisions of a change set are checked **in order**, each against its writer's view: the state
  made of every revision it saw (R8), including earlier revisions of the same set and materialized roots. For a
  referenced item, the writer's view is the provisional version (R5) of that item's revisions the writer saw, found
  through an index on (`kind`, `item_id`) and cached for the set. Three outcomes for the set:
  - **Waiting**: a revision's basis names a revision this device hasn't applied, its author's previous number isn't
    applied, or the format is newer (R17). Nothing applied; offered again later.
  - **Held**: any revision fails a check that doesn't depend on concurrency:
    - content that doesn't decode, a parent that isn't a known revision (or root) of the same item, a known id with
      different content (FR-006);
    - the edit's own checks: balanced per commodity (`check_balanced`), amounts in the `quantity` grammar, names
      valid for their type (`validate_account_name`);
    - a reference to an item that doesn't exist in the writer's view; a **new or changed** posting to an account
      archived in the writer's view (a posting unchanged from a parent is exempt, as local edits allow today);
    - a resolution whose parents aren't exactly the current versions in the writer's view.
  - **Applied** (and flagged if R8 says so): everything else. A resolution that was current for its writer is applied
    even if the receiver has a version the writer hadn't seen; the result is a new conflict (FR-015).
  The whole set is held if any revision is held, and later sets from that author wait. A held set is kept in
  `held_changes` with a reason code, never its content in logs.
- **Rationale**: these are the checks local edits make (R-04, R-05, R-11), so a failure where it was made means a bug
  or a tampered device. Checking against the writer's view, not the receiver's, is what lets a posting written
  offline before its writer heard of an archive be applied and flagged instead of held (User Story 5 scenario 3), and
  what keeps a later description edit of that transaction valid.
- **Alternatives considered**: checking against the receiver's current state (holds legitimate concurrent changes);
  checking every revision against stored state before inserting any (a set that creates an account and then posts to
  it would wait on itself).

## R10: Ingest is all or nothing

- **Decision**: `ingest(change_set)` runs in one `BEGIN IMMEDIATE` transaction on the library: check and insert each
  revision in order (R9), advance the author's `applied` number, re-project touched items, recompute flags (R7),
  commit. Applying the same change set again finds every revision known with equal content and changes nothing
  (FR-006). kafkade-testkit interruption points sit before and after each phase.
- **Rationale**: FR-020 and SC-005. kafkade-core's Phase 3 records its own progress too; ldgr's applied numbers commit
  with the ledger, so a batch delivered twice is harmless.
- **Alternatives considered**: applying revision by revision (an interruption would leave half an import).

## R11: Local writes, resolutions and stale screens

- **Decision**:
  - Every `*_with_sync_in` writer (transactions, accounts, commodities, prices, import rules, CSV profiles) writes a
    revision in the same transaction instead of an outbox event, materializing a root first when needed (R6).
    Parents: the item's current versions (settled, so one content, possibly under several ids; or the root).
    Basis: this store's `applied` numbers.
  - A write to an item in conflict is refused with the new error `Conflicted` (D3 = A, FR-028), before any other
    check. A flagged item that isn't in conflict is edited normally (renaming one of two colliding accounts is how a
    collision is resolved).
  - Resolutions take the conflict identity the owner was shown and are refused with `Conflicted` if it is no longer
    current (FR-016):
    - **keep** (any kind): a revision with the kept version's content, or a deletion; it passes the same checks as an
      edit (FR-014), except that keeping a deletion always passes;
    - **write** (every kind): a new version with the same arguments and checks as that kind's edit, so a conflict can
      always be resolved with a valid version even when no existing version passes (two prices moved onto days that
      are now taken).
  - The local `version` counter stays as today's stale-editor check and is raised on every projection change.
  - The unsynced legacy writers (`transactions.rs:134,262,336`, `accounts.rs:104,209,286`, `prices.rs:99,200,262`)
    are checked for shipped callers; any that remain go through the revision path or move under `#[cfg(test)]`.
- **Rationale**: one place records history, so nothing reaches the tables without a revision. Keep plus write for
  every kind means no conflict can be left without a valid way out.
- **Alternatives considered**: write-resolutions for transactions and accounts only (a price conflict could have no
  valid choice); dropping the `version` counter (Swift's editors use it, `ldgr.udl:695`).

## R12: Telling reads which totals are not final

- **Decision**: each read loads, once, the set of item ids that are in conflict or flagged (normally empty) from
  `item_state`, and marks what it returns:
  - reports: a new `unresolved` flag on `ReportValue`, set when a contributing posting belongs to a conflicted or
    flagged transaction, **or posts to a conflicted or name-collided account** (its provisional name and type decide
    where the amount is grouped), or a valuation used a price in conflict or in a price collision; it propagates to
    lines, sections and totals as `partial` does (`reports.rs:585-613`);
  - register: `unresolved` on each row and on the running balance from the first unresolved row on; a register of a
    conflicted or name-collided account is unresolved throughout;
  - account tree: `own_unresolved` and subtree `unresolved`, as `own_incomplete` / `incomplete`;
  - Dashboard: `unresolved` on net worth, change, the month line and each tile;
  - transactions, accounts, commodities and prices: `conflicted` and a list of flags.
- **Rationale**: no shared read helper exists (the reads query tables directly); an id set loaded once per read costs
  one indexed query and a hash lookup per posting. The pattern matches the existing quality flags, so #381 adds
  markers the way it shows "incomplete".
- **Alternatives considered**: a SQL join to `item_state` in every query (more edits to hot queries for the same
  answer); one global "ledger has conflicts" flag (FR-011 requires figures that don't include a conflicted item to
  stay final).

## R13: Removing the old model (D2 = A)

- **Decision**:
  - Shipped: the migration step drops `sync_events` and `sync_conflicts`; the FFI loses `sync_status`,
    `pending_sync_events`, `mark_events_synced`, `list_conflicts`, `resolve_conflict` and `store_conflicts`
    (`ldgr.udl:777-792`) and gains the contract in [contracts/ffi.md](contracts/ffi.md). `ldgr-ffi`'s `server-sync`
    feature and its `sync` module (`lib.rs:45-49`, `src/sync.rs`) are deleted. In Swift, `LdgrClient`'s old sync calls
    (`LdgrClient.swift:1979-2022`), `SyncManager`, the conflict list and detail views and the sync status indicator
    go; Settings keeps its "iCloud sync is coming in a later alpha build" text. Everything behind `LDGR_SERVER_SYNC`
    goes, with `apps/ios/DORMANT.md`'s row.
  - Dormant: `ldgr-cli`'s sync commands and bridge (`crates/ldgr-cli/src/sync/`, `commands/sync.rs`) and
    `ldgr-wasm`'s sync exports (`crates/ldgr-wasm/src/sync.rs`) are removed, with their tests and the server
    end-to-end tests that enable `ldgr-ffi/server-sync`, so the **Dormant** CI job keeps building. `ldgr-core`'s
    `sync::{events, conflicts, pipeline, snapshot, transport, onboarding, pairing, payload, framing}` go where nothing
    left uses them; `sync::server` protocol types and `vault_id` stay while `ldgr-server` uses them.
  - This is one pull request of its own (Part E), after the conflict rules, so the rules land without a mass deletion
    in the same review.
- **Rationale**: two models of "what changed" in one store would diverge; ADR-016 already replaced ldgr's sync
  format; the maintainer approved removing the dormant server sync with D2 = A. The dormant CI job is non-gating,
  but AGENTS.md asks that shared crates keep building.
- **Alternatives considered**: keeping the old tables for dormant crates (D2 = B, not chosen); leaving dormant crates
  broken (AGENTS.md).

## R14: Proving order independence (SC-001)

- **Decision**: a test harness in `crates/ldgr-core/tests/` (`sync_devices.rs`) with two or three simulated devices,
  each an in-memory store on the `ldgr` migration set with its own author id. Each fixture scripts local edits per
  device, exports each device's unsent revisions as change sets, and delivers them in every order that respects the
  bases (all orders up to 100, otherwise 100 random ones with `proptest`, already a workspace dev-dependency). It then
  compares the projections, `item_state` and flags across devices byte for byte. The interruption tests use
  `kafkade-testkit`'s points, as the vault tests do.
- **Rationale**: this is the regression suite R-15 and R-16 ask for, built before any transport, and reusable when
  kafkade-core's fake transport arrives.
- **Alternatives considered**: tests through the FFI (slower, and the FFI has no ingest until Phase 3).

## R15: Measuring SC-006

- **Decision**: the N-09 UI performance test (`ReportsPerformanceUITests`, `LDGR_FIXTURE=n09`) runs on a variant of
  the fixture with 10 conflicts made by a Debug-only hook that ingests prepared change sets; a `cargo bench`-free
  timing test in `ldgr-core` measures a local edit before and after on the same machine (median of 200 edits).
- **Rationale**: N-09's budgets are measured in the app today; the edit timing needs only Rust.
- **Alternatives considered**: criterion benches (new dev-dependency for one number).

## R16: kafkade-core v0.4.2 (User Story 6)

- **Decision**:
  - Pins: `kafkade-crypt`, `kafkade-store`, `kafkade-testkit` at tag `v0.4.2` in `Cargo.toml:35-38`; `KafkadeKit`
    `exactVersion: 0.4.2` in `apps/ios/project.yml:19`; `Cargo.lock` and the Swift package resolution updated.
  - `publish_new_vault` (`crates/ldgr-ffi/src/vault.rs:806-880`) calls `kafkade_store::create_with` and writes the
    `vault_metadata` row and the remembered revision (`write_remembered`) in its step, on the store's transaction.
    `CreateWithError::Store(e)` maps as `create_error(e)` does today, with `published()` unchanged;
    `CreateWithError::FirstRows(e)` returns ldgr's own error; `CreateError::FirstRowsRefused(_)` maps to
    `LdgrError::Internal` (FR-025).
  - The interruption point `Step::CreateSchema` ("create schema written", `vault.rs:194,208,866`,
    `vault/tests.rs:857`) goes: no state exists between the library appearing and its rows. A failure injected inside
    the step replaces it, and its test checks that nothing of the library is left.
  - `.create.pending` stays, documented as covering only "library without its key header" (D7 = A).
  - The pilot report gets a `## kafkade-core v0.4.2` section recording SC-005; AGENTS.md's "kafkade-core `v0.4.0`
    since spec 007" and the vault creation invariant are updated.
- **Rationale**: kafkade-core's conventions ("From 0.4.2…") and its spec 014 SC-005.
- **Alternatives considered**: see spec D7.

## R17: Where ldgr's change format is versioned

- **Decision**: `CHANGE_FORMAT_VERSION = 1` in `ldgr-core::sync::changes`, sent as kafkade-core's `data_version`. A
  change set with a higher version is **waiting** (R9), never held: a newer build on the other device made it, and
  R-18 (version safety) decides what the app says. Fixed with kafkade-core's Phase 4 freeze.
- **Rationale**: the AGENTS.md release policy keeps persisted formats versioned independently of the app.
- **Alternatives considered**: reusing the working-store schema step (the change format can outlive a schema step).
