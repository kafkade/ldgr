# Data Model: Plaintext export

Phase 1 for [plan.md](plan.md). Nothing here is persisted: the export reads the working store
and returns values in memory. No schema, vault, backup or sync change.

## ExportRequest (input)

| Field | Type | Rules |
| --- | --- | --- |
| `format` | `journal` \| `csv` | Required. |
| `begin_date` | civil date or none | `YYYY-MM-DD`, a real day. |
| `end_date` | civil date or none | As above; `begin_date <= end_date` when both are set (else `InvalidInput`). |
| `accounts` | list of `ExportAccount` | Empty means every account. Each id must exist and not be soft-deleted (else `InvalidInput`). |
| `export_date` | civil date | The app's "today"; written in the header only. |

A request is a **selection** when it has a range or accounts (FR-017); otherwise it is the whole
ledger (FR-004). With only one of `begin_date` and `end_date`, the missing end is open: no
`begin_date` starts at the first transaction (opening balances are zero), no `end_date` ends at
the last transaction's date.

### ExportAccount

| Field | Type | Rules |
| --- | --- | --- |
| `account_id` | id | An active or archived account. |
| `include_subaccounts` | bool | Adds every account named `<name>:…` (as the register does). |

The **selected scope** is the union of the selected accounts and, where asked, their
subaccounts; each account in it is a *selected account* with its own reconciliation lines.

## ExportResult (output)

| Field | Type | Meaning |
| --- | --- | --- |
| `content` | bytes or none | The file (UTF-8; CSV with a byte-order mark). None when `problems` isn't empty. |
| `problems` | list of `ExportProblem` | Anything that can't be written exactly (FR-008). Non-empty → no file. |
| `notices` | list of `ExportNotice` | Written, but worth knowing (stale assertions, assertions outside the selection). |
| `reconciliation` | list of `ReconciliationLine` | Selection only; empty for the whole ledger. |
| `transactions` | count | Transactions written (not counting the opening transaction and closing check). |
| `postings` | count | Postings written in those transactions. |
| `first_date`, `last_date` | civil date or none | The dates the file covers. |
| `counterpart` | account name or none | The opening counterpart used (R4), for the review screen. |

## ReconciliationLine

| Field | Type | Meaning |
| --- | --- | --- |
| `account_id`, `account_name` | id, name | A selected account. |
| `commodity` | symbol or none | None for an account with no balance and no activity. |
| `opening` | exact decimal text | Balance at the end of the day before the range (ledger sign). |
| `increases` | exact decimal text | Sum of positive amounts within the range. |
| `decreases` | exact decimal text | Absolute sum of negative amounts within the range. |
| `closing` | exact decimal text | Balance at the end of the range's last day. |

Invariant: `opening + increases − decreases = closing`, exactly, and `closing` equals the
register's running balance for that account and commodity on the last day (SC-008). Lines are
ordered by account name, then commodity.

## ExportProblem

| Field | Type | Meaning |
| --- | --- | --- |
| `kind` | `description` \| `code` \| `amount` \| `account-name` \| `total` \| `price` | See [research R2](research.md#r2-what-the-journal-can-hold-and-what-stops-an-export). |
| `transaction_id`, `date`, `description` | optional | The affected transaction, shown so the owner can find and fix it. |
| `account_id`, `account_name` | optional | The affected account (`account-name`, `total`). |
| `commodity` | optional | For `total` and `price`. |

Problems carry ledger text only as data for the review screen; it is never put into error
messages or logs (FR-013). They are ordered by date, then transaction id, then account name.

## ExportNotice

| Field | Type | Meaning |
| --- | --- | --- |
| `kind` | `stale-assertion` \| `assertion-outside-selection` | See [research R3](research.md#r3-stored-balance-assertions). |
| `count` | count | How many assertions were written as comments. |

## Export flow state (app)

```text
closed ──Export…──▶ warning ──Continue──▶ options ──Prepare──▶ preparing
   ▲                   │                     │                    │ result
   │                Cancel                 Cancel             Cancel → cancel_export()
   │                   ▼                     ▼                    ▼
   └──────────────── closed ◀──────────── closed ◀──── review (problems | summary)
                                                              │ Save…
                                                              ▼
                                                     saving (picker / save panel)
                                                              │ saved | cancelled | failed
                                                              ▼
                                                     closed (staging deleted)
```

- Every state is bound to the session it started in. A lock in any state closes the sheet,
  cancels a running export, drops the bytes held in memory and empties the staging folder
  (FR-011).
- `review` with problems has no Save; the owner can go back to options or close.
- Changing options after `review` returns to `options`; the bytes are dropped.

## Staging folder (iPhone)

| Property | Value |
| --- | --- |
| Location | `Library/Caches/ExportStaging/` in the app container |
| Contents | At most one file, named as the suggested file name, present only during `saving` |
| Protection | `FileProtectionType.complete`; `isExcludedFromBackup = true` |
| Emptied | When `saving` ends (any outcome), on lock, at launch before the client is created |

The Mac writes straight to the chosen file and has no staging folder.
