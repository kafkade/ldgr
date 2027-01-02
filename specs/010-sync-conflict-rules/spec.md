# Feature Specification: Conflict rules for sync, on kafkade-core v0.4.2

**Feature Branch**: `010-sync-conflict-rules`

**Created**: 2027-01-02

**Status**: Accepted

**Input**: User description: "#377 (conflict rules, spec): per-entity causal revisions, conflict detection and
synced resolutions"; amended 2027-01-02: "add the adoption of the new version of kafkade-core v0.4.2 to this spec"

When the owner's iPhone and Mac both change the ledger while apart, ldgr must bring the changes together without
losing any and without picking a silent winner for accounting data (ADR-003, ADR-012 D-08, release-alpha R-16).
This spec defines **the rules**: how ldgr tells that two changes happened without seeing each other, what counts as
a conflict, what the ledger shows until the owner decides, how a decision travels to the other device, and the
special cases (delete against edit, renames, archived accounts, prices).

**Who does what.** kafkade-core's Phase 3 will deliver sealed batches between devices, in an order that respects
what each batch needs first ([design](https://github.com/kafkade/kafkade-core/blob/main/docs/design.md): "Joining a
device, delivering records reliably" is shared; "Merge and conflict rules" stay in each app). What goes inside a
batch is ldgr's: each change carries its own identity, so applying it twice does nothing
([Batches, kind 3](https://github.com/kafkade/kafkade-core/blob/main/docs/vault-format.md#batches-kind-3)).
kafkade-core's roadmap lists this issue as work that keeps going while sync is built
([Phase 3](https://github.com/kafkade/kafkade-core/blob/main/docs/roadmap.md)). This spec doesn't define how
batches are sealed, named, ordered or delivered, and it doesn't restate kafkade-core's format.

**What can be built before Phase 3.** The rules work on ldgr's own changes. They can be built and proven now between
two simulated devices inside the tests, exchanging ldgr's changes directly in every delivery order. When kafkade-core's
sync arrives, it carries the same changes; nothing in these rules depends on how they travel.

**kafkade-core v0.4.2.** This spec also moves ldgr from kafkade-core `v0.4.1` ([spec 009](../009-kafkade-core-v0-4-1/spec.md))
to [`v0.4.2`](https://github.com/kafkade/kafkade-core/releases/tag/v0.4.2), released 2027-01-02 from kafkade-core's
[spec 014](https://github.com/kafkade/kafkade-core/blob/v0.4.2/specs/014-store-create-first-rows/spec.md). It adds
`kafkade_store::create_with`: the store writes an app's first rows in one transaction after the migrations and before
the library appears, so a library at its path always has them. It breaks nothing, fixes no security problem, and
changes no byte of the vault format (still version 0) and no Swift code. kafkade-core's SC-005 asks ldgr to move its
first rows (the vault's name and the remembered revision) into that step when it adopts the release, and to drop what
it kept for the gap; the key header, a file beside the library, stays ldgr's to guard. kafkade-core's
[conventions](https://github.com/kafkade/kafkade-core/blob/v0.4.2/docs/conventions.md) ("From 0.4.2, an app whose
library needs rows from the start…") are the checklist. User Story 6 covers it; it doesn't depend on the conflict
rules and can land first, in its own pull request.

**Where this sits.** The review screens, and the markers in registers, reports and the Dashboard, are #381. Moving
changes between devices is kafkade-core's Phase 3 and ldgr's enrollment work after it. ADR-013 §13 is the starting
point; this spec keeps its rules and drops the parts kafkade-core's delivery now covers (producer streams, sealing
order, delivery prerequisites).

## User Scenarios & Testing *(mandatory)*

Every scenario runs between two simulated devices, **A** (iPhone) and **B** (Mac), that start from the same ledger
and exchange changes in the tests. Unless a scenario says otherwise, it must end the same whichever device's changes
arrive first (**both delivery orders**).

### User Story 1 - Changes to different things merge by themselves (Priority: P1)

The owner adds a coffee on the iPhone and, offline, renames an account and edits last week's rent on the Mac. When
the devices exchange changes, both have all three changes. Nothing asks for review.

**Why this priority**: this is almost every sync. If it doesn't work, nothing else matters, and any conflict flagged
here would be a false alarm that teaches the owner to ignore conflicts.

**Independent Test**: fixtures where A and B change different transactions, accounts, commodities, prices, payee
rules and CSV profiles, delivered in both orders, end with identical ledgers on both devices and no conflict.

**Acceptance Scenarios**:

1. **Given** A adds transaction T1 and B edits transaction T2, **When** they exchange changes in either order,
   **Then** both devices show T1 and the edited T2, and there is no conflict.
2. **Given** A edits T1 twice in a row and then sends, **When** B receives both edits, **Then** B shows the second
   edit and there is no conflict: the second edit saw the first.
3. **Given** B edits T1 after receiving A's edit of T1, **When** A receives B's edit, **Then** A shows B's edit and
   there is no conflict.
4. **Given** the same change arrives twice (a retry, or a second delivery), **When** it is applied, **Then** the
   ledger is as if it arrived once.
5. **Given** A and B make exactly the same change to the same transaction (for example, both mark it cleared and
   nothing else differs), **When** they exchange changes, **Then** there is no conflict.

---

### User Story 2 - Two edits of the same thing become one conflict, the same on both devices (Priority: P1)

Offline, the owner changes the rent's amount on the iPhone and its date on the Mac. When the devices meet, neither
edit wins by itself. Both devices show one conflict for that transaction, holding both versions. Until the owner
decides, both devices show the same one of the two versions in registers, reports and the Dashboard, and every total
that includes it is marked as not final.

**Why this priority**: this is the promise of R-16 and ADR-003: no silent winner for accounting data. Today ldgr can
lose one of two such edits without saying so (see *Current behavior*).

**Independent Test**: fixtures where A and B edit the same transaction, the same account and the same commodity
definition from the same starting version, in both delivery orders, end with the same single conflict on both
devices, listing both versions, and the same provisional version shown.

**Acceptance Scenarios**:

1. **Given** A and B each edit transaction T from the same version, **When** they exchange changes in either order,
   **Then** each device has exactly one open conflict for T, with both versions, and the conflict has the same
   identity on both devices.
2. **Given** that conflict, **When** either device reads T for a register, report or the Dashboard, **Then** it gets
   the same one of the two versions on both devices, chosen by a fixed rule that doesn't depend on device clocks or on
   which change arrived first, and marked as in conflict.
3. **Given** that conflict, **When** a report, register balance or Dashboard figure includes T, **Then** that figure
   is marked as not final, and a figure that doesn't include T isn't.
4. **Given** A and B both edited account X (for example, one renamed it, the other archived it), **When** they
   exchange changes, **Then** there is one conflict for X with both versions.
5. **Given** a third device's edit, or a second edit on A, arrives before the conflict is resolved and was made
   without seeing B's version, **When** it is applied, **Then** the conflict holds every version not yet seen by the
   others, and its identity changes to match.

---

### User Story 3 - The owner's decision travels and settles it everywhere (Priority: P1)

The owner resolves the rent conflict on the Mac by keeping the iPhone's version, or by keeping the Mac's, or by
writing a version that takes the new amount and the new date. The decision is itself a change: it reaches the iPhone,
and the conflict is gone on both devices with the same result.

**Why this priority**: without a resolution that syncs, a conflict would have to be solved on each device, and the two
could disagree.

**Independent Test**: fixtures resolve a conflict on A by keeping each version and by editing; after exchange, both
devices show the chosen version, no open conflict and totals marked final again.

**Acceptance Scenarios**:

1. **Given** an open conflict for T on A and B, **When** the owner keeps one version on A and A's changes reach B,
   **Then** both devices show that version and neither has a conflict for T.
2. **Given** an open conflict, **When** the owner resolves it by writing a new version, **Then** the same holds for
   the new version, and it passes the same checks as any local edit (balanced per commodity, accounts exist and
   accept postings).
3. **Given** an open conflict, **When** the owner resolves it on A by keeping A's version and, before hearing from A,
   on B by keeping B's version, **Then** after exchange both devices show **one new conflict** between the two
   decisions, with a new identity, and neither decision has won silently.
4. **Given** an open conflict, **When** the owner resolves it the same way on both devices (same result), **Then**
   after exchange there is no conflict.
5. **Given** a conflict resolved on A, **When** B made an unrelated edit to another transaction meanwhile, **Then**
   that edit is unaffected.

---

### User Story 4 - Delete against edit, renames, archived accounts and prices follow set rules (Priority: P2)

The special cases that a naive merge would break:

- The owner deletes a transaction on the iPhone and edits it on the Mac.
- Both devices rename different accounts to the same name, or create an account with the same name.
- One device archives an account while the other records a payment to it.
- Both devices enter a price for the same pair and day with different values.
- Both devices define the same commodity with different display precision.

Each has one defined outcome, the same in both delivery orders, and none loses data.

**Why this priority**: each case is rarer than an ordinary edit conflict, but each can corrupt the ledger or lose a
change if it isn't defined. R-16 requires fixtures for them.

**Independent Test**: one fixture per rule below, in both delivery orders, each ending with the same ledger and the
same flags on both devices.

**Acceptance Scenarios**:

1. **Given** A deletes T and B edits T from the same version, **When** they exchange changes, **Then** there is one
   conflict for T between "deleted" and B's version; until it is resolved T still counts in totals as B's version,
   marked as in conflict; the owner resolves it by keeping the deletion or keeping the edit.
2. **Given** A deletes T and B deletes T, **When** they exchange changes, **Then** T is deleted and there is no
   conflict.
3. **Given** A renames account X to "Expenses:Food" and B renames account Y to "Expenses:Food", **When** they
   exchange changes, **Then** both accounts keep all their postings, both are flagged as a **name collision**, and
   the owner resolves it by renaming one of them. Until then, neither device accepts a new account or rename to that
   name.
4. **Given** A and B each create a new account "Assets:Bank:Savings" (different accounts with the same name), **When**
   they exchange changes, **Then** it is the same name collision as scenario 3.
5. **Given** A archives account X and B records a new transaction posting to X, **When** they exchange changes,
   **Then** the transaction is kept with its postings, X is archived, and the transaction is flagged as posting to an
   archived account, so the owner can move it or restore the account.
6. **Given** A and B each enter a price for EUR in USD on the same day with different values, **When** they exchange
   changes, **Then** both prices are kept and flagged as a **price collision**, valuations that use that day's price
   are marked as not final, and the owner resolves it by keeping one. The same two prices with the same value merge
   without a flag.
7. **Given** A and B each define commodity GBP with different display precision, **When** they exchange changes,
   **Then** there is one conflict for GBP's definition; until it is resolved amounts are shown with the provisional
   definition, and stored amounts never change.
8. **Given** A renames "Assets:Bank" to "Assets:Banks" and B creates "Assets:Bank:Savings", **When** they exchange
   changes, **Then** both changes apply without a conflict: each account keeps its own name, and the account tree
   places "Assets:Bank:Savings" under "Assets:Bank" as it does today for any child whose parent name has no account.

---

### User Story 5 - A change that was wrong where it was made is held, never applied or dropped (Priority: P3)

A change that breaks the ledger's rules even on the device that made it (an unbalanced transaction, an amount that
can't be read, a reference to something that device never had) can only come from a bug or a tampered device. ldgr
doesn't apply it, doesn't drop it, stops applying later changes that depend on it, and tells the owner.

**Why this priority**: it protects the double-entry invariants (R-16: "validated before an ingest or resolution
commits") against bugs. It should never happen in normal use.

**Independent Test**: fixtures deliver an unbalanced transaction, an unreadable amount and a posting to an account
the sender never had; each is held, the ledger is unchanged, later independent changes still apply, and the owner is
told.

**Acceptance Scenarios**:

1. **Given** B receives an unbalanced transaction from A, **When** it is checked, **Then** it isn't applied, it is
   kept, the ledger is unchanged, and the owner is told that a change from the other device couldn't be applied.
2. **Given** that held change, **When** later changes from A depend on it, **Then** they wait with it; changes that
   don't depend on it still apply.
3. **Given** a change that was valid where it was made but only clashes with a concurrent change (scenarios in
   User Story 4), **When** it is applied, **Then** it is **not** held: it is applied and flagged as those scenarios
   say.

---

### User Story 6 - ldgr runs on kafkade-core v0.4.2, and a new vault always has its first rows (Priority: P1)

The owner notices nothing. A vault made with the `v0.4.1` build unlocks every way as before. Creating a vault works as
before, and if creation stops at any point, what is left is either nothing, or a library with its name and remembered
revision that the next creation clears, never a library missing them.

**Why this priority**: an update of shared code must never cost the owner a vault, and kafkade-core asks every pilot to
adopt the shared step (its SC-005). It is independent of User Stories 1–5 and can ship before them.

**Independent Test**: make a vault on the current `main` build, update, and unlock it with the password, the recovery
code and Face ID / Touch ID; then run ldgr's creation interruption tests, which stop creation at every point.

**Acceptance Scenarios**:

1. **Given** a vault made with the `v0.4.1` build, **When** the owner updates and unlocks it with the password, the
   recovery code or Face ID / Touch ID, **Then** it opens with every transaction, account and setting as before.
2. **Given** a new vault being created, **When** creation stops at any point up to and including writing the first
   rows, **Then** the vault folder holds none of the library's files, and the next creation starts cleanly.
3. **Given** a new vault being created, **When** creation stops after the library appeared and before its key header
   was written, **Then** the library there has its name and remembered revision, and the next creation clears it as
   an unfinished attempt (see D7).
4. **Given** writing the first rows fails, **When** creation reports it, **Then** the owner sees the same message as
   for any failed creation, and nothing of the vault is left.
5. **Given** the whole app test suite on iPhone and Mac, **When** it runs on this build, **Then** it passes, apart from
   tests of the creation points that no longer exist.

---

### Edge Cases

- **A long offline stretch**: A makes 500 changes offline, B makes 300, 20 of them to the same transactions. Only
  those 20 become conflicts; the rest merge.
- **Many versions at once**: three devices, or two devices editing twice each without meeting, can leave more than
  two versions of one transaction. The conflict lists every version none of the others has seen; a resolution covers
  all of them.
- **A conflict on a transaction whose account is in a name collision**: both flags show; resolving one doesn't
  resolve the other.
- **Editing a conflicted item the ordinary way** (the edit screen, not the review): see D3.
- **Deleting an account**: the app doesn't offer it today (only archive), so there are no rules for it here. If it is
  added later, deleting an account that any posting references stays refused locally.
- **A resolution that is no longer valid** because a concurrent change made it so (for example, it keeps a version
  posting to an account the other device archived meanwhile): it is applied and flagged like any concurrent change,
  not held.
- **Balance assertions** on transactions: a merged change can make an assertion no longer hold (an earlier
  transaction arrives). That isn't a conflict and isn't held; whether the app shows failing assertions is unchanged
  by this spec.
- **Import on both devices**: both import the same bank statement before syncing. See D4.
- **Reset and a new vault**: a reset deletes the revision history with the vault, as it deletes everything else.
- **Opening a vault made before this feature**: every existing transaction, account, commodity, price, payee rule
  and CSV profile gets a first version, so later changes have something to follow from. Nothing is shown differently.
- **Identical resolutions and identical edits** on both devices produce no conflict (User Story 1 scenario 5,
  User Story 3 scenario 4), even when made at different times.
- **The Dashboard and reports over 50,000 transactions** (N-09) with a few open conflicts: see SC-006.
- **An unfinished creation left by the `v0.4.1` build** (a library without its first rows, with `.create.pending`
  and no key header): the next creation on this build still clears it.
- **A lock requested during creation**: cancels it before the key header is written, as today; the library it leaves
  is cleared like any unfinished attempt.

## Requirements *(mandatory)*

### Functional Requirements

#### History of each item

- **FR-001**: Every change to a synced item MUST record a new **version** of that item: its full state, a unique
  identity chosen when the change is made, and the versions it replaced (its **parents**). Synced items are
  transactions (with their postings and tags, as one unit), accounts, commodity definitions, prices, payee rules and
  CSV profiles. Budgets and goals are not produced (dormant).
- **FR-002**: A deletion MUST be recorded as a version that says "deleted", with parents like any other.
- **FR-003**: Whether two changes to the same item happened without seeing each other MUST be decided from their
  parents alone: not from device clocks, not from which device sent first, and not from whether the receiving device
  has unsent changes.
- **FR-004**: An item's **current versions** are those no other known version replaced. One current version: that is
  the item. Two or more: the item is **in conflict**.
- **FR-005**: Two or more current versions with identical content (the same full state, or all deletions) MUST NOT be
  a conflict. When identical versions were made **from the same version** (the same change made on both devices, or
  the same resolution), a later change made after any one of them counts as having seen all of them, so editing again
  on one device before hearing from the other doesn't create a conflict either. Identical content reached from
  different versions gives no such credit: a change and its reverse made on the two devices stay a conflict.
- **FR-006**: Applying a version already known MUST change nothing. A version whose identity is known with different
  content MUST be held (FR-019).
- **FR-007**: The result of applying a set of changes MUST be the same whatever order they arrive in, as long as each
  arrives after the changes it depends on (the order kafkade-core guarantees).
- **FR-008**: Versions MUST be kept for the life of the vault (no pruning in the alpha).

#### Conflicts

- **FR-009**: A conflict MUST have an identity computed from the item and its current versions, so that both devices
  name the same conflict the same way without talking to each other. When the set of current versions changes, the
  identity changes.
- **FR-010**: Until a conflict is resolved, every read of the item (registers, reports, the Dashboard, the transaction
  list, pickers, export) MUST use a **provisional version**: one of the current versions, chosen by a fixed rule that
  gives the same answer on every device and doesn't depend on clocks or arrival order. A deletion is never chosen
  as provisional while another current version isn't a deletion.
- **FR-011**: Reads MUST say which items are in conflict or flagged, and every total that includes one (register
  balances, report figures, valuations, Dashboard figures) MUST say it is **not final**. Totals that include none
  MUST NOT.
- **FR-012**: The owner MUST be able to see, for each open conflict, every current version side by side, and which is
  provisional. (Screens: #381.)

#### Resolutions

- **FR-013**: The owner MUST be able to resolve a conflict by keeping one of its versions or by writing a new one. A
  resolution is a new version whose parents are **all** the current versions it was shown.
- **FR-014**: A resolution that writes a new version, or keeps a non-deleted version, MUST pass the same checks as a
  local edit before it is saved.
- **FR-015**: A resolution MUST sync like any change. Two resolutions of the same conflict made without seeing each
  other, with different results, MUST become a new conflict; with the same result, no conflict (FR-005).
- **FR-016**: A resolution made for one set of current versions MUST be refused if a new version arrived after it was
  shown and before it was saved, so the owner decides again with everything in view.

#### Rules for special cases

- **FR-017**: The cases in User Story 4 MUST behave as its scenarios say:
  - delete against edit is a conflict (scenario 1); delete against delete isn't (scenario 2);
  - two accounts with the same full name (archived ones included, as R-04 counts them), by rename or creation, are a
    **name collision**: both keep their postings, both are flagged, the name is refused for new accounts and renames
    until one is renamed (scenarios 3–4); an account's identity is not its name, so a rename is an edit;
  - a posting to an account that is archived concurrently is kept and flagged (scenario 5); an archive and a posting
    that saw it follow today's rule (the posting is refused locally);
  - two prices for the same pair and day with different values are a **price collision**: both kept, flagged,
    valuations using that day's price are not final, resolved by keeping one (scenario 6);
  - commodity definitions are keyed by symbol, so two definitions of one symbol are versions of one item
    (scenario 7);
  - accounts don't carry their place in the tree: it comes from their names, so renaming a parent never moves or
    breaks a child (scenario 8).
- **FR-018**: A collision or a posting to an archived account MUST clear itself as soon as the state that caused it
  is gone (one account renamed, one price kept, the posting moved or the account restored), on every device, in any
  order.

#### Checks before anything is saved

- **FR-019**: Every incoming change MUST be checked before it is saved, with the same checks as a local edit
  (balanced per commodity with at most one inferred amount per commodity, readable exact amounts, names valid for
  their type, referenced items known). A change that fails them **where it was made** MUST be held: not applied, not
  dropped, kept for inspection, with later changes that depend on it held too, and the owner told. A change that only
  clashes with a concurrent change MUST be applied and flagged (FR-017), never held.
- **FR-020**: A set of incoming changes MUST be saved all together or not at all, together with the record of what
  has been applied, so an interruption never leaves half of a change.
- **FR-021**: Local edits MUST keep today's checks (R-04, R-05, R-11) and MUST also refuse a name that is in a name
  collision (FR-017).

#### Existing vaults

- **FR-022**: Opening a vault made before this feature MUST give every existing synced item a first version, once,
  without changing what any screen shows.

#### kafkade-core v0.4.2

- **FR-023**: Every `kafkade-*` crate and the `KafkadeKit` Swift package MUST move to kafkade-core `v0.4.2` together,
  as spec 009 D3 decided for `v0.4.1`.
- **FR-024**: Creating a vault MUST write its first rows (the vault's name and the remembered revision) inside
  kafkade-store's creation step (`create_with`), so the library appears only with them. ldgr MUST NOT write them after
  the library appears.
- **FR-025**: A failure while writing the first rows MUST reach the owner as the same failed-creation message as
  today, and MUST leave none of the library's files; a refusal by the store (the step changed something the store
  protects) MUST be treated as an internal error, since ldgr's step never does that.
- **FR-026**: ldgr MUST drop what it kept only for a library without its first rows, and keep guarding the key header
  as D7 decides. The creation interruption tests MUST cover every remaining point.
- **FR-027**: AGENTS.md, [ldgr's vault](../../docs/security/shared-vault.md), the vault module's documentation and
  the [pilot report](../003-shared-vault-pilot/pilot-report.md) MUST describe the new creation, and the pilot report
  MUST record kafkade-core's SC-005 for ldgr. Filing the report upstream stays "when asked".

#### From the decisions (2027-01-02)

- **FR-028** (D3): an ordinary edit, archive, rename or deletion of an item in conflict MUST be refused with a message
  that the item changed on another device too and must be resolved first; only a resolution changes it.
- **FR-029** (D4): two transactions written without seeing each other, with the same bank id (the statement row's id),
  posting to the same account in the same commodity, MUST be flagged as a **duplicate import**, resolved by keeping
  one or both; rows matched only by date, payee and amount MUST NOT be flagged.
- **FR-030** (D5): export MUST stay allowed while conflicts are open, and its plaintext warning MUST say how many items
  are in conflict and that their provisional versions will be written.

### Key Entities

- **Item**: a transaction (with its postings and tags), account, commodity definition, price, payee rule or CSV
  profile. Its identity never changes; an account's name, a transaction's date, a price's value can.
- **Version**: one state of an item, with its own identity, its parents, and whether it is a deletion.
- **Current versions**: the versions of an item that no other known version replaced.
- **Conflict**: an item with two or more current versions that differ. Identity from the item and those versions.
- **Resolution**: a version whose parents are all the current versions of a conflict.
- **Flag**: a state that comes from two items together rather than from one item's versions: name collision, price
  collision, posting to an archived account, duplicate import. It clears when the state that caused it is gone.
- **Held change**: an incoming change that failed the checks where it was made, kept but not applied.

## Success Criteria *(mandatory)*

### Measurable Outcomes

- **SC-001**: Every fixture in User Stories 1–5 passes in both delivery orders, and every fixture with three or more
  changes passes in every order that respects dependencies (or in 100 randomly chosen such orders when there are more
  than 100), ending with identical ledgers, conflicts and flags on both simulated devices.
- **SC-002**: Across those fixtures, no change is lost: every change made on either device is either in the final
  ledger, in an open conflict, or replaced by a later change that saw it.
- **SC-003**: Changes to different items never produce a conflict or a flag in the fixtures (zero false conflicts).
- **SC-004**: No fixture ends with a saved transaction that isn't balanced per commodity or a posting to an unknown
  account.
- **SC-005**: Interrupting the applying of a set of changes at any point leaves the ledger either as before or as
  after, never between, in the interruption fixtures.
- **SC-006**: On the N-09 fixture (50,000 transactions) with 10 open conflicts, the reports, the register and the
  Dashboard stay within N-09's time budgets, and saving a local edit takes no more than 20% longer than before this
  feature.
- **SC-007**: A vault made before this feature opens after the update with the same transactions, accounts, balances
  and report figures as before.
- **SC-008**: Across a vault creation stopped at every one of its points, none leaves a library at the path without
  its first rows, and the next creation succeeds after each.
- **SC-009**: Every gating check and both app test suites pass on kafkade-core `v0.4.2`.

## Assumptions

- kafkade-core's Phase 3 delivers every batch after the batches it needs, applies each batch's changes once, and
  gives ldgr a way to hold a batch it refuses (the vault format's "then the app's own rules" step). Until then, the
  tests exchange ldgr's changes directly in the orders kafkade-core allows.
- Two devices (iPhone and Mac) are the alpha's case; the rules hold for more, and fixtures with a third device cover
  versions with more than two parents.
- The checks in FR-019 are the ones local edits use today; this spec adds none beyond name collisions.
- Only one person owns the vault (ADR-012): there are no permissions, and "where it was made" is trusted as the
  owner's own device, as kafkade-core's shared key accepts.
- No real ldgr data exists, but the owner dogfoods a vault now; FR-022 keeps that vault working rather than asking
  for a reset.
- The format of ldgr's changes inside a batch is ldgr's and gets its own version number, fixed with kafkade-core's
  Phase 4 freeze like the rest of sync.

## Traceability *(mandatory)*

- **Release requirements**: R-01 and R-03 (vault creation and store safety, User Story 6); R-16 (conflict review: detection, provisional version, unresolved totals, synced
  resolutions, opposing resolutions, delete-versus-edit, rename and hierarchy-collision rules, validation before
  commit); R-15 (convergence: duplicate delivery applied once, both devices uploading before pulling); N-09 (report
  timing with conflicts); J10.
- **Issue**: #377; kafkade-core `v0.4.2` adoption (no issue; kafkade-core spec 014 SC-005). Follow-up: #381 (review UI and markers). Waits for delivery: kafkade-core Phase 3, #376
  (paused).
- **Related ADRs**: [ADR-003](../../docs/adr/003-sync-conflict-resolution.md),
  [ADR-004](../../docs/adr/004-data-model.md),
  [ADR-012](../../docs/adr/012-iphone-mac-first-product-direction.md) D-08,
  [ADR-013](../../docs/adr/013-alpha-vault-key-custody-and-cloudkit-sync.md) §13 (proposed),
  [ADR-016](../../docs/adr/016-adopt-shared-kafkade-vault-format.md).

## Current behavior and evidence *(mandatory)*

| Surface | Current behavior | Source |
| --- | --- | --- |
| Item versions | Each row has a `version` counter, raised by 1 on each local edit. It guards against a stale editor on one device; it isn't a history. Two devices editing the same version both write `version + 1` | `crates/ldgr-core/src/storage/schema.rs` (`version` columns); #377 comment from #365 |
| Applying a remote change | Applied only if its `version` is greater than the local one; otherwise skipped as stale. Two concurrent edits with equal versions: the later arrival is dropped | `crates/ldgr-core/src/storage/transactions.rs:893-914`; `crates/ldgr-core/src/sync/pipeline.rs` tests `apply_update_supersedes_lower_version`, `apply_stale_event_is_skipped` |
| Detecting a conflict | Only against the receiver's **unsent** outbox events; a batch whose vector clock the receiver dominates is skipped whole | `crates/ldgr-core/src/sync/conflicts.rs:51-94` (`merge_events`, `dominates`) |
| Stored conflicts | `sync_conflicts` holds a local and a remote payload per conflict, resolved by a string (`keep local`, `keep remote`). Exactly two sides | `crates/ldgr-core/src/storage/schema.rs:131`; `crates/ldgr-core/src/storage/sync.rs:169-212` |
| Account names | Unique among active accounts by a database index, so two concurrent renames to one name would fail while being applied | `crates/ldgr-core/src/storage/schema.rs` (`idx_accounts_name_active`); ADR-013 Context |
| Account deletion | Not offered; only archive and restore. Renames don't touch sub-accounts; the tree comes from names | `crates/ldgr-ffi/src/lib.rs:1773-1800`; `crates/ldgr-core/src/storage/accounts.rs:667-700` |
| App surface | Sync is off in alpha builds. `list_conflicts`, `resolve_conflict` and `store_conflicts` exist in the FFI; the Mac toolbar and sync settings show `unresolved_conflict_count`; the conflict views belong to the dormant server sync | `crates/ldgr-ffi/src/ldgr.udl:777-792`; `apps/ios/ldgr/Sources/Views/Sync/`; `apps/ios/DORMANT.md` |
| kafkade-core pins | Every `kafkade-*` crate at `v0.4.1`; `KafkadeKit` at `exactVersion: 0.4.1` | `Cargo.toml:35-38`; `apps/ios/project.yml:17-19` |
| Vault creation | Writes `.create.pending`, creates the library with `kafkade_store::create`, then inserts the name into `vault_metadata` and the remembered revision into `key_header_state` after the library has appeared, then writes `library.khdr` last. A stop between the library appearing and the rows leaves a library without them; `.create.pending` proves it is the attempt's to clear | `crates/ldgr-ffi/src/vault.rs:806-880` (`publish_new_vault`), `vault.rs:780-800` (`creation_lease`), `vault.rs:19` (marker) |
| What kafkade-core v0.4.2 asks | Move first rows into `create_with`'s step; drop what was kept for the rows' gap; the key header stays ldgr's to guard | [kafkade-core spec 014](https://github.com/kafkade/kafkade-core/blob/v0.4.2/specs/014-store-create-first-rows/spec.md) FR-011, SC-005 |
| Delivery | kafkade-core's streams, `seq` and `needs` order batches; "each change inside needs its own identity"; merge rules are each app's | [vault format, Batches](https://github.com/kafkade/kafkade-core/blob/main/docs/vault-format.md#batches-kind-3); [design](https://github.com/kafkade/kafkade-core/blob/main/docs/design.md) |

## Data, security, and recovery *(mandatory)*

- **Persisted data and migrations**: kafkade-core `v0.4.2` changes no byte: the key header, key check and library
  are as before, and a `v0.4.1` vault opens unchanged. The first rows are the same rows, written earlier. New in the
  working store: the versions of every synced item, current versions,
  open conflicts, flags and held changes, added by a new step in the `ldgr` migration set. The step gives every
  existing item a first version (FR-022). The canonical tables stay what screens read, now kept as the result of
  the versions. ldgr's change format inside kafkade-core's batches is new and versioned by ldgr; it is written only
  when sync exists (Phase 3). The old outbox and conflict tables: see D2.
- **Encryption, keys, and secrets**: unchanged. Versions live in the SQLCipher working store with everything else.
  Between devices they travel only inside kafkade-core's sealed batches. No key is added.
- **Interruption and recovery**: creating a vault leaves nothing, or a library with its first rows that the next
  creation clears (SC-008); the key header is still written last. Applying incoming changes is all or nothing (FR-020, SC-005). A local edit writes its
  version in the same step as the row. A held change stays until the sender's fixed change arrives or the owner
  resets; it is never applied half. The migration step runs inside kafkade-store's migration runner, all or nothing.
- **Privacy**: versions hold the same financial data as the rows and stay inside the vault. Nothing new in logs,
  notifications or network requests. Export (spec 002) writes the provisional version of a conflicted item and
  never its other versions; a plaintext export while conflicts are open says so in its warning (see D5).

## Out of scope

- The review screens and the markers in registers, reports and the Dashboard (#381).
- Moving changes between devices, enrollment, seeding a second device and recovery (kafkade-core Phase 3; #376,
  #378, #379, #380 stay paused).
- Merging two accounts into one (ADR-013 defers it); resolving a name collision means renaming.
- Merging two edits field by field (see D1).
- Pruning old versions, or compacting history.
- Automatic resolution of any kind, beyond identical versions (FR-005).
- Budgets and goals (dormant).
- Filing the pilot report upstream (when asked).
- Changing where kafkade-core's creation step runs or what it checks; that is kafkade-core's spec 014.

## Decisions

### D1: What counts as the same change: whole item or field by field

- **Options**: A: any two concurrent edits of one item are a conflict, even of different fields (ADR-012 D-08 as
  written). B: edits of different fields merge (the note on one device, the amount on the other), and only edits of
  the same field conflict. C: B for non-accounting fields only (note, tags, payee rule text); accounting fields
  (date, status, postings, amounts, account names, archive) stay whole-item.
- **Recommendation**: A for the alpha. It is the rule ADR-012 and R-16 state, the simplest to prove in both delivery
  orders, and never produces a transaction that neither device wrote. Its cost is more conflicts when the owner edits
  one transaction on both devices; the 14-day dogfood (#388) measures that, and C can follow.
- **Status**: Decided 2027-01-02 by the maintainer: A.

### D2: The old outbox and conflict model

- **Options**: A: the new versions replace the outbox (`sync_events`), `sync_conflicts`, the vector clocks and the FFI
  `list_conflicts` / `resolve_conflict` / `store_conflicts` in shipped code; the dormant server sync is removed or
  left to break, as ADR-016 drops ldgr's own sync formats. B: shipped code writes versions, and the old tables stay
  for the dormant CLI and server, which keep their own path.
- **Recommendation**: A. ADR-016 replaced ldgr's sync format with kafkade-core's, there is no data to keep, and two
  models of "what changed" in one store would diverge. Removing the dormant server sync is a scope change for you to
  approve; if not, B's cost is keeping the dormant path compiling against tables nothing shipped writes.
- **Status**: Decided 2027-01-02 by the maintainer: A.

### D3: Editing a conflicted item outside the review

- **Options**: A: the ordinary edit and delete of a conflicted item are refused with a message that sends the owner to
  the review. B: an ordinary edit is saved as a resolution of all current versions (after a warning). C: an ordinary
  edit replaces only the provisional version, and the conflict stays with the new version in it.
- **Recommendation**: A. It keeps one place where decisions are made and can't resolve a conflict the owner hasn't
  seen. B is quicker but resolves by accident; C is correct but confusing (the conflict changes under the owner).
- **Status**: Decided 2027-01-02 by the maintainer: A.

### D4: The same statement imported on both devices

- **Options**: A: rows that carry the same bank id for the same account and currency become a **duplicate import**
  flag on the two transactions, resolved by keeping one or both; rows matched only by date, payee and amount aren't
  flagged. B: nothing special; the owner finds and deletes duplicates. C: a transaction imported from a row with a bank
  id takes an identity made from that id, so both imports are one item and merge (FR-005) or conflict.
- **Recommendation**: A. Importing the same statement twice is a likely mistake when sync is new, and the bank id
  makes it certain. C is neater but makes item identity depend on the bank's data, which an edit of the account would
  then have to carry; B silently doubles balances.
- **Status**: Decided 2027-01-02 by the maintainer: A.

### D5: Exporting while conflicts are open

- **Options**: A: export is allowed; the plaintext warning (R-13) also says that N items are in conflict and their
  provisional versions will be written. B: export is refused until every conflict is resolved. C: export is allowed
  with no extra warning.
- **Recommendation**: A. Export is the owner's way out (R-13); blocking it during a conflict would trap data, and a
  silent export would write a version the owner hasn't chosen.
- **Status**: Decided 2027-01-02 by the maintainer: A.

### D6: Where the rules are recorded

- **Options**: A: a new ADR-017 "Conflict rules" that replaces ADR-013 §13, rebased on kafkade-core's delivery
  (dropping producers, authorship bases and sealing order), written with the plan and `Proposed` until you accept it.
  B: amend ADR-013 §13 in place and approve it with #357.
- **Recommendation**: A. ADR-013 is mostly superseded by ADR-016 and its remaining parts wait on #357; a short ADR
  for the rules can be accepted on its own, and the constitution needs an accepted ADR before sync code.
- **Status**: Decided 2027-01-02 by the maintainer: B.

### D7: The creation marker after v0.4.2

- **Options**:
  - **A: Keep `.create.pending`, for the key header's gap only.** The rows move into the store's step; the marker still
    tells a library whose creation stopped before its key header from a vault that lost its header, which must not be
    cleared. Its documentation narrows to that.
  - **B: Write the key header before the library and drop the marker.** A key header without a library would then mean
    an unfinished creation (nothing in it to lose), and a library without a header would always mean damage. It
    reverses R-01's "header last" order and the unlock and reset rules built on it.
- **Recommendation**: **A**. kafkade-core's SC-005 drops only what was kept for the rows, and leaves the key header to
  ldgr. B would change a safety-critical order with nothing visible to gain, and would need new interruption tests for
  every unlock and reset path.
- **Status**: Decided 2027-01-02 by the maintainer: A.

## Approval

| Date | Gate | Decision |
| --- | --- | --- |
| 2027-01-02 | Spec | Accepted by the maintainer, with D1 = A, D2 = A, D3 = A, D4 = A, D5 = A, D6 = B, D7 = A. Planning only; implementation not authorized. |
| 2027-01-02 | Spec amendment | At the maintainer's request (analysis I1, T1): FR-005 narrowed to identical versions made from the same version, as research R5 decided after review; duplicate import added to the Flag entity |
