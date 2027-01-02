# Data Model: Adopt kafkade-core v0.4.1

No stored data changes: the vault format stays version 0, and no schema step is added. This lists the names in the
vault's folder, who removes each, and the states a reset or a creation cleanup can stop in.

## Names in the vault folder

| Name | Owner | Removed by (after this feature) |
| --- | --- | --- |
| `library.db`, `library.db-wal`, `library.db-shm`, `library.db-journal`, `library.db.kchk` | kafkade-store (library files) | `kafkade_store::remove` |
| `library.db.creating-…`, `library.db.creating-…-journal`, `library.db.kchk.tmp-…` | kafkade-store (leftovers) | `kafkade_store::remove` |
| `library.db.lease` | kafkade-store (the lease's file) | `kafkade_store::remove`, last of the store's names |
| `library.khdr` | ldgr (key header) | reset only, first |
| `library.khdr.pending`, `library.khdr.tmp-…` | ldgr (leftovers) | reset and creation cleanup, first |
| `.create.pending` | ldgr (creation marker) | reset first; a failed creation after the store's removal, only if it holds that attempt's number; an interrupted one is rewritten by the next attempt |
| `vault.ldgr`, `vault.db`, … (`V1_FILES`) | ldgr (vault v1) | reset only, first |
| The folder itself | ldgr | reset, when empty after the store's removal (D2 = B) |
| Anything else | not ldgr's | never |

## States a reset can stop in

`store_state` classifies each by today's rules, unchanged:

| Stopped after | What's left | `store_state` | What the owner sees |
| --- | --- | --- | --- |
| ldgr's files | library files (no header) | `OrphanStore` | Store-problem screen, reset offered |
| some of the store's names | the rest of the library files, or only leftovers or the lease's file | `OrphanStore`, or `Empty` with no library file | Store-problem screen, or vault setup |
| the lease's file | the empty folder, or other names | `Empty` | Vault setup |
| everything | nothing | `Empty` | Vault setup |

In every row nothing opens as a vault, and creation is refused while any library file remains (kafkade-core L41).
