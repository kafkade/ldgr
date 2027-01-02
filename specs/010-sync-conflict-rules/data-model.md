# Data model: Conflict rules for sync, on kafkade-core v0.4.2

The working store gains one migration step, **step 2** of the `ldgr` set (`storage::schema`). The step is SQL only,
runs inside `kafkade-store`'s migration runner as one all-or-nothing transaction, and moves the store's
`user_version` from 1 to 2. A build with this feature opens a step-1 store by migrating it; an older build refuses a
step-2 store as "made by a newer build" (the runner's `Ahead`), as for any step. Step 1 never changes
(`released_steps_never_change`).

Ids below are lowercase hex text, as every other id in the store. "Kind" is one of `transaction`, `account`,
`commodity`, `price`, `import_rule`, `import_profile` (the outbox's names, `sync/payload.rs`).

## Tables added by step 2

### `authors`

One row per ldgr installation this store has heard of, including itself.

| Column | Type | Meaning |
| --- | --- | --- |
| `id` | TEXT PK | 32 hex characters, random (research R2) |
| `applied` | INTEGER NOT NULL | Highest revision number of this author applied here, with no gaps; 0 for none |
| `is_self` | INTEGER NOT NULL DEFAULT 0 | 1 for this installation; exactly one row |
| `published` | INTEGER NOT NULL DEFAULT 0 | For `is_self`: highest own number handed to sync (Phase 3); before that, only the tests' harness moves it |

Step 2 inserts the own row with `lower(hex(randomblob(16)))`, so every store on step 2 has exactly one, made by
SQLite's own random source: a new library gets it while kafkade-store migrates it before it appears, and the owner's
vault gets it when it migrates. A restored backup (Phase 2) will need a new own author; that is Phase 2's to do.

### `revisions`

Every version of every synced item. Never pruned in the alpha (FR-008).

| Column | Type | Meaning |
| --- | --- | --- |
| `id` | TEXT PK | 32 hex characters (research R3) |
| `kind` | TEXT NOT NULL | Item kind |
| `item_id` | TEXT NOT NULL | The item's id (for a commodity, `commodity_id(symbol)`) |
| `author` | TEXT REFERENCES `authors(id)` | Who wrote it; NULL for a root (research R6) |
| `number` | INTEGER | The author's counter, from 1, no gaps; NULL for a root; UNIQUE (`author`, `number`) |
| `deleted` | INTEGER NOT NULL | 1 for a deletion |
| `content` | BLOB | Canonical content (research R4); NULL for a deletion |
| `content_hash` | BLOB NOT NULL | SHA-256 of `content` (32 bytes), or of the empty string for a deletion |
| `resolves` | TEXT | The conflict identity a resolution was made for; NULL otherwise |

Indexes: (`kind`, `item_id`); UNIQUE (`author`, `number`).

A **root** row (research R6) is written the first time a baseline item changes, with the item's row as content, no
author, number or parents, and the root id. It is never changed afterwards.

### `baseline`

The items that existed when the store migrated to step 2 (research R6). Written once by step 2's SQL; never changed.

| Column | Type | Meaning |
| --- | --- | --- |
| `kind`, `item_id` | TEXT, PK together | A non-deleted item at migration; placeholder commodity rows are excluded |

### `revision_parents`

| Column | Type | Meaning |
| --- | --- | --- |
| `revision` | TEXT NOT NULL REFERENCES `revisions(id)` | The child |
| `parent` | TEXT NOT NULL | A revision of the same item, or its root (materialized before the child is written) |

PK (`revision`, `parent`). Index on `parent`.

### `revision_basis`

What the writer had applied, per other author (research R2). The writer's own earlier revisions are implied by
(`author`, `number` − 1).

| Column | Type | Meaning |
| --- | --- | --- |
| `revision` | TEXT NOT NULL REFERENCES `revisions(id)` | |
| `author` | TEXT NOT NULL | Another author |
| `number` | INTEGER NOT NULL | That author's highest revision the writer had applied |

PK (`revision`, `author`).

### `item_state`

Derived, per item with at least one revision: rebuilt for an item whenever its revisions change (research R7).

| Column | Type | Meaning |
| --- | --- | --- |
| `kind`, `item_id` | TEXT, PK together | |
| `current` | TEXT NOT NULL | Current version ids, sorted, comma-separated (research R5) |
| `provisional` | TEXT NOT NULL | The version the tables hold |
| `conflict_id` | TEXT | 64 hex characters when in conflict; NULL when settled |
| `flags` | INTEGER NOT NULL DEFAULT 0 | Bit set: 1 name collision, 2 price collision, 4 posting to an archived account, 8 duplicate import |

Partial index on (`conflict_id`) WHERE `conflict_id IS NOT NULL`; partial index on (`flags`) WHERE `flags <> 0`. Both
serve the "load the flagged ids once per read" query (research R12).

### `held_changes`

Incoming change sets that failed a check where they were made (research R9).

| Column | Type | Meaning |
| --- | --- | --- |
| `id` | TEXT PK | Random |
| `author` | TEXT NOT NULL | Whose set it is; their later sets wait |
| `first_number`, `last_number` | INTEGER NOT NULL | The author's revision numbers it holds |
| `reason` | TEXT NOT NULL | A code: `unbalanced`, `bad_amount`, `bad_name`, `bad_content`, `unknown_parent`, `reused_id`, `unknown_reference`, `archived_reference`, `bad_resolution` |
| `data` | BLOB NOT NULL | The change set as received (inside the encrypted store) |
| `received_at` | TEXT NOT NULL | |

## Changed by step 2

- `sync_events`, `sync_conflicts`: dropped (D2 = A, research R13).
- `idx_accounts_name_active`: dropped and recreated as a non-unique index on (`name`) WHERE `deleted = 0`; local writes
  keep refusing duplicates in code (research R8).
- `transactions`: new column `import_key TEXT` (account id, commodity and bank id of the statement row), set only by
  statement import, part of the transaction's content; NULL for every existing row (research R8).
- `sync_state`: kept (it holds the vault and device ids the app reads); its Lamport clock keys become unused.
- Canonical tables (`transactions`, `postings`, `tags`, `accounts`, `commodities`, `prices`, `import_rules`,
  `import_profiles`): schema unchanged; their rows are now the projection (research R7).

## Entities and rules

### Revision

- Identity: random; never reused. A known id with different content is held (`reused_id`).
- Parents: revisions of the same item, or its root. An item created after step 2 has a first revision with no
  parents; the first change to a baseline item materializes its root and names it as parent.
- Equivalent to another revision of the item when both have the same content (or are both deletions) and the same
  parents (research R5).
- Basis: per other author, the highest number applied when written.
- Valid where made: see research R9; the same checks as local edits.

### Item

- Current versions, settled or in conflict, provisional version, conflict identity: research R5.
- With no revisions, its current version is its root if it is in the baseline, and its state is its row.

### Conflict

- Exists while an item's current versions have two or more distinct contents.
- Identity changes with the set of current versions (FR-009); the old identity is no longer open.
- Resolved by a revision whose parents are all current versions with `resolves` = the identity shown. A resolution for
  an identity that is no longer current is refused (FR-016).

```text
settled ──(concurrent revision with different content arrives)──► in conflict (id₁)
in conflict (id₁) ──(another concurrent revision arrives)──► in conflict (id₂)
in conflict (idₙ) ──(resolution for idₙ)──► settled
in conflict (idₙ) ──(two different resolutions for idₙ meet)──► in conflict (idₙ₊₁)
in conflict (idₙ) ──(two identical resolutions for idₙ meet)──► settled
```

### Flags

Derived from the projection and the bases (research R8), per item; each clears when its cause is gone:

| Flag | On | Cause |
| --- | --- | --- |
| Name collision | Each account involved | Another non-deleted account has the same name ignoring case |
| Price collision | Each price involved | Another non-deleted price for the same commodity, currency and day has a different value |
| Posting to an archived account | The transaction (per posting) | The posting's origin didn't see the start of the account's current archive period (research R8) |
| Duplicate import | Each transaction involved | Another non-deleted transaction with the same import key was written concurrently |

### Held change set

- Kept with its reason until the same author's corrected change arrives (it then replaces nothing: the held set stays
  for inspection) or the vault is reset. Later sets from that author wait; other authors' sets apply.

### Author

- One per installation. A library created or joined on this device gets a new own author; a restore (Phase 2) gets a
  new one too, so numbers never repeat.

## What the migration does to the owner's vault

- A step-1 vault migrates to step 2 at the next unlock: the new tables are empty, the outbox and old conflict tables
  go (nothing reads them in shipped code), the baseline lists every existing item, and each one's current version is
  its root (research R6). No row of the ledger changes, so every figure is the same (spec SC-007).
- The own author row is made by the same step.
