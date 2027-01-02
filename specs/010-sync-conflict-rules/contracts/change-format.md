# Contract: ldgr's change format, version 1

ldgr's content of one kafkade-core batch (`data`, with `data_version` = 1). Before kafkade-core's Phase 3 it is what
the tests pass between simulated devices. Defined in `ldgr-core` `sync::changes`; no I/O.

## Change set

```text
ChangeSet {
  format: 1,
  author: hex16,                 // the writer (research R2)
  roots: [Root, …],              // roots the revisions name as parents, materialized by the writer (research R6)
  revisions: [Revision, …]       // numbers consecutive, ascending, at least one
}

Root {
  id: hex16, kind: string, item: string,
  deleted: bool, content: object | null   // the item as it was at the baseline
}

Revision {
  id: hex16,
  kind: "transaction" | "account" | "commodity" | "price" | "import_rule" | "import_profile",
  item: string,                  // item id
  number: u64,                   // the author's counter
  parents: [hex16, …],           // sorted; may be empty for a new item
  basis: [[hex16, u64], …],      // other authors, sorted by author
  resolves: hex32 | null,        // conflict identity, for a resolution
  deleted: bool,
  content: object | null         // the kind's content (below); null when deleted
}
```

Encoded as JSON with fields in the order above. `content` is embedded as the exact canonical bytes (research R4); a
receiver compares those bytes, not a re-encoding.

## Content per kind

Only user-visible state: no `created_at`, `modified_at` or local `version`.

| Kind | Fields, in order |
| --- | --- |
| `transaction` | `date` (`YYYY-MM-DD`), `status`, `code`, `description`, `comment`, `import_key`, `postings` (by `posting_order`: `id`, `account_id`, `quantity`, `commodity`, `assertion_quantity`, `assertion_commodity`, `tags`), `tags` (sorted by key, then value) |
| `account` | `name`, `type`, `commodity`, `note`, `archived` |
| `commodity` | `symbol`, `name`, `decimal_places`, `format` |
| `price` | `commodity`, `currency`, `price`, `date`, `source` |
| `import_rule` | the rule's match type, pattern, account id, as stored today |
| `import_profile` | the profile's name, account id and mapping, as stored today |

Amounts are exact decimal text in the `quantity` grammar (`-?DIGITS(.DIGITS)?`). Absent optional values are `null`,
never omitted. A pinned encoding test per kind (`sync::changes` tests) fails if any of this changes.

## Receiver's outcomes

| Outcome | When | Effect |
| --- | --- | --- |
| Applied | Every revision passes (research R9) | All revisions stored, items re-projected, flags recomputed, the author's `applied` raised, one transaction |
| Already applied | Every revision id is known with equal content | Nothing changes |
| Waiting | A basis entry, a parent in the basis, or the author's previous number isn't applied yet; or `format` > 1 | Nothing changes; the set is offered again later |
| Held | Any revision fails a check that doesn't depend on concurrency, checked in order against its writer's view (research R9) | Nothing applied; the set is kept in `held_changes`; later sets from this author wait |

A root the receiver already has must have the same content, or the set is held (`reused_id`). Roots travel with the
first change set that needs them; Phase 3's seed carries the baseline and every root already materialized.

## Versioning

`format` changes only with a new contract version here and an entry in the release notes. Fixed with kafkade-core's
Phase 4 freeze.
