# Contract: FFI and `LdgrSwift` changes

Changes to `crates/ldgr-ffi/src/ldgr.udl` and the `LdgrSwift` wrapper (`bindings/swift/Sources/LdgrSwift`). Every new
export runs inside the panic guard, as AGENTS.md requires. `LdgrClient` exposes each as an `async` method on its
serial executor, as today. Names in UDL style; Swift names follow UniFFI's camel case.

## Removed (D2 = A, research R13)

| Export | Line today | Swift callers removed |
| --- | --- | --- |
| `FfiSyncStatus sync_status()` | `ldgr.udl:777` | `SyncManager`, `SyncStatusIndicator`, `MacRootView` sync section, `SyncSettingsView` count |
| `sequence<FfiSyncEvent> pending_sync_events()` | `:780` | `SyncManager` |
| `void mark_events_synced(sequence<string>)` | `:783` | `SyncManager` |
| `sequence<FfiSyncConflict> list_conflicts()` | `:786` | `ConflictListView` |
| `void resolve_conflict(string, string)` | `:789` | `ConflictDetailView` |
| `void store_conflicts(sequence<FfiSyncConflict>)` | `:792` | none |
| `FfiSyncEvent`, `FfiSyncConflict`, `FfiSyncStatus` | `:388-412` | as above |
| Everything behind `server-sync` / `LDGR_SERVER_SYNC` | `ldgr-ffi/src/sync.rs`, `lib.rs:45-49` | `ServerConfig.swift`, `EmergencyKitView.swift`, server parts of `SyncSettingsView` / `SyncManager` |

If `SyncSettingsView` needs the device id it read from `sync_status`, a `string device_name()` is not added: the
alpha's Settings shows only that iCloud sync comes later.

## Added: errors

```idl
[Error]
enum LdgrError {
  // … existing variants …
  "Conflicted",   // the item is in conflict (D3 = A), or a resolution's conflict is no longer current (FR-016)
};
```

Swift shows: "This changed on another device too. Resolve the conflict first." until #381 adds the review to go to.

## Added: reading conflicts and flags

```idl
enum FfiItemKind { "Transaction", "Account", "Commodity", "Price", "ImportRule", "ImportProfile" };

dictionary FfiConflictVersion {
  string revision_id;
  boolean deleted;
  boolean provisional;
  FfiTransaction? transaction;   // exactly one of these is set for a non-deleted version,
  FfiAccount? account;           // by kind; all are null for a deletion
  FfiCommodity? commodity;
  FfiPrice? price;
  FfiImportRule? import_rule;
  FfiImportProfile? import_profile;
};

dictionary FfiConflict {
  string id;                     // conflict identity, 64 hex
  FfiItemKind kind;
  string item_id;
  sequence<FfiConflictVersion> versions;   // one per current version id, by id; versions with identical
                                           // content but different parents are separate entries (research R5)
};

enum FfiFlag { "NameCollision", "PriceCollision", "ArchivedAccountPosting", "DuplicateImport" };

dictionary FfiFlaggedItem {
  FfiItemKind kind;
  string item_id;
  sequence<FfiFlag> flags;
  sequence<string> related_ids;  // the other items involved
};

dictionary FfiSyncHealth {
  u64 open_conflicts;
  u64 flagged_items;
  u64 held_change_sets;
};

interface LdgrVault {
  // …
  [Throws=LdgrError] sequence<FfiConflict> list_conflicts();
  [Throws=LdgrError] sequence<FfiFlaggedItem> list_flagged_items();
  [Throws=LdgrError] FfiSyncHealth sync_health();
};
```

`list_conflicts` keeps the name of the removed export with a new shape; nothing in the app calls the old one after
D2's removal.

## Added: resolving

```idl
interface LdgrVault {
  // Keep one version (any kind). `conflict_id` is the identity the owner was shown.
  [Throws=LdgrError] void resolve_keep(string conflict_id, string revision_id);

  // Write a new version, for every kind, with the same arguments and checks as that kind's edit (research R11).
  [Throws=LdgrError] void resolve_transaction(string conflict_id, string date, string description, string status,
                                             sequence<FfiNewPosting> postings, FfiTransactionNotes? notes);
  [Throws=LdgrError] void resolve_account(string conflict_id, string name, boolean archived);
  [Throws=LdgrError] void resolve_commodity(string conflict_id, string? name, u32 decimal_places);
  [Throws=LdgrError] void resolve_price(string conflict_id, string commodity, string currency, string price,
                                       string date);
  [Throws=LdgrError] void resolve_import_rule(string conflict_id, FfiImportRule rule);
  [Throws=LdgrError] void resolve_import_profile(string conflict_id, FfiImportProfile profile);
};
```

Errors: `Conflicted` if `conflict_id` isn't the item's current conflict; `NotFound` for an unknown conflict or revision;
the edit's own errors (unbalanced, invalid name, name taken, archived account, price taken) for a kept or written
version. Keeping a deletion always passes. Argument lists follow each kind's existing edit export when implemented;
the shapes above are indicative.

## Changed: quality flags on existing records

New fields default to `false` / empty and are set as research R12 says.

| Record | New fields |
| --- | --- |
| `FfiReportValue` | `boolean unresolved` (also set for postings to a conflicted or name-collided account) |
| `FfiRegisterRow` | `boolean unresolved`, `boolean balance_unresolved` |
| `FfiAccountNode` | `boolean own_unresolved`, `boolean unresolved` |
| `FfiDashboard` (net worth, change), `FfiDashboardMonth`, `FfiDashboardTile` | `boolean unresolved` |
| `FfiTransaction` | `boolean conflicted`, `sequence<FfiFlag> flags` |
| `FfiAccount` | `boolean conflicted`, `sequence<FfiFlag> flags` |
| `FfiCommodity`, `FfiPrice` | `boolean conflicted`, `sequence<FfiFlag> flags` (price) |

## Changed: writes

Every existing write export (`add_*`, `update_*`, `delete_*`, `rename_account`, `archive_account`,
`unarchive_account`, `commit_statement`, `commit_journal`, `add_opening_balances`, rule and profile writes) may now
throw `Conflicted` when it would change an item in conflict. Their signatures don't change.

## Export (D5 = A)

No new export. The export flow reads `sync_health().open_conflicts` before its plaintext warning and, when it isn't
zero, adds one sentence: "N items changed on two devices and aren't resolved; the file will hold the version shown in
ldgr." (final wording in #381's copy pass; this spec adds the sentence).

## Not exported before Phase 3

Change-set export and ingest stay in Rust (`ldgr-core`), used by tests and a Debug-only UI test hook
(`UITestHooks`, `LDGR_FIXTURE=conflicts`, behind `#if DEBUG` as `scripts/check-apple-artifacts.sh` requires). The
sync transport exports arrive with Phase 3.
