# Contract: vault FFI (`ldgr.udl`) and `LdgrSwift`

The cross-language surface spec 003 changes. Everything not listed here is unchanged. Rust owns every key and
format operation; Swift passes text and bytes in and gets results back (Key Design Constraint 2). Every new or
changed export runs inside the panic guard and checks the lock generation, as today (N-11).

## `ldgr.udl`

### Types

```text
enum FfiStoreState { "Empty", "Vault", "MissingStore", "OrphanStore", "Unsupported" }   // "LegacyPlaintext" removed

dictionary FfiPendingVault   { u64 attempt; string recovery_code; }   // was recovery_key; 30 chars, 6 groups of 5
dictionary FfiPendingCode    { u64 attempt; string recovery_code; }
dictionary FfiRemembered     { u32 revision; bytes commit; }          // commit is 16 bytes
dictionary FfiUnlocked {
    FfiRemembered remembered;      // what Swift saves in the Keychain item (unchanged if nothing moved)
    boolean must_set_password;     // true after a recovery-code unlock
    boolean key_check_repaired;
    boolean journal_repaired;
};
enum FfiUnsupportedReason { "EarlierBuild", "TooNew" };
```

`store_state` stays a plain enum; `unsupported_reason()` (below) tells the two `Unsupported` cases apart.

### `LdgrError` additions

| Variant | When | Rows |
| --- | --- | --- |
| `RecoveryCodeTypo` | One wrong character or two neighbours swapped | C1 |
| `RecoveryCodeCheck` | Wrong length or a `U` | C2 |
| `RecoveryCodeNewerApp` | Code version 1–3 | C3 |
| `RecoveryCodeDoesntOpen` | A valid code that doesn't open this library | C4, C8 |
| `RolledBack` | Header older than remembered, or same revision with another commit | K5 |
| `StoreDamaged` | Database probably damaged (key check matches) | L8 |
| `StoreMismatch` | Database doesn't belong to the proven header | L7 after a proven header |
| `StoreNeedsRepair` | A journal must be repaired first | L12, L14 |
| `StoreBusy` | Another process holds the database | L15 |
| `StoreUnsafe` | Not SQLCipher, too old, wrong provider | L1–L3 |

`InvalidPassword` covers a wrong password, a changed slot or hash, and a bad `mac` with one message (K2–K4), and
settings outside the limits (K1). `StoreTooNew` covers a newer `KHDR` or `KCHK` (K10, L11 is not an error).
`StoreUnreadable` covers L5, L6, L9 and the runner's unmarked or foreign database. Messages carry no key,
password, code or ledger text (FR-023).

### `interface LdgrVault`

| Call | Change | Notes |
| --- | --- | --- |
| `FfiPendingVault begin_vault_creation(string password, string name, u64 generation)` | Same signature | ldgr's policy, then `create_vault` with `HashingSettings::DEFAULT` (R3, R8) |
| `FfiUnlocked confirm_vault_creation(u64 attempt, string recovery_code, u64 generation)` | Returns `FfiUnlocked` | Creates and opens (R3) |
| `void cancel_vault_creation()` | Same | |
| `FfiStoreState store_state()` | `LegacyPlaintext` gone | |
| `FfiUnsupportedReason? unsupported_reason()` | New | |
| `FfiStoreState reset_vault()` | Also removes the v1 files and `library.*` | Exclusive lease, refused while open |
| `FfiUnlocked unlock_with_password(string password, FfiRemembered? remembered, boolean allow_repair, u64 generation)` | Replaces `open` | R4, R5, R7 |
| `FfiUnlocked unlock_with_recovery_code(string code, FfiRemembered? remembered, boolean allow_repair, u64 generation)` | New | Session must set a password (R6) |
| `FfiUnlocked unlock_with_vault_key(bytes key, FfiRemembered? remembered, boolean allow_repair, u64 generation)` | Replaces `open_with_session_key` | Biometric; never raises `remembered` (R4) |
| `bytes export_vault_key()` | Replaces `export_session_key` | For the biometric item only |
| `FfiRemembered set_password_after_recovery(string new_password)` | New | Only when `must_set_password` |
| `FfiRemembered change_password(string current, string new_password)` | New | R6 |
| `FfiPendingCode begin_new_recovery_code(string current_password, u64 generation)` | New | Nothing written |
| `FfiRemembered confirm_new_recovery_code(u64 attempt, string recovery_code, u64 generation)` | New | Writes the header |
| `void cancel_new_recovery_code()` | New | |
| `bytes library_id()` | New | For the Keychain item names; 16 bytes; read from `library.khdr` without a key, so it works while locked (`NotFound` with no vault) |
| `lock_generation`, `request_lock`, `current_session`, `finish_lock`, `close`, `is_unlocked`, `vault_name`, `storage_cipher_provider` | Same | `request_lock` also discards `PendingCodeChange` |
| `open`, `open_with_session_key`, `export_session_key`, `needs_migration`, `migrate`, `migrate_with_session_key` | Removed | R13 |
| `kdf_params`, `export_pending_batch`, `ingest_batch` | Moved behind `server-sync` | Dormant only (R13) |

`allow_repair` is false on the first try. When it returns `StoreNeedsRepair`, the app asks the person and calls
again with `true` (`Repair::AllowIfKeyCheckMatches`).

## `LdgrSwift` (`LdgrClient`)

```swift
public struct PendingVault: Sendable { public let attempt: UInt64; public let recoveryCode: String }
public struct PendingCode: Sendable { public let attempt: UInt64; public let recoveryCode: String }
public struct RememberedRevision: Sendable, Equatable { public let revision: UInt32; public let commit: Data }
public struct Unlocked: Sendable {
    public let remembered: RememberedRevision
    public let mustSetPassword: Bool
    public let keyCheckRepaired: Bool
    public let journalRepaired: Bool
}

func beginVaultCreation(password: String, name: String, generation: UInt64) async throws -> PendingVault
func confirmVaultCreation(attempt: UInt64, recoveryCode: String, generation: UInt64) async throws -> Unlocked
func unlock(password: String, remembered: RememberedRevision?, allowRepair: Bool, generation: UInt64) async throws -> Unlocked
func unlock(recoveryCode: String, remembered: RememberedRevision?, allowRepair: Bool, generation: UInt64) async throws -> Unlocked
func unlock(vaultKey: Data, remembered: RememberedRevision?, allowRepair: Bool, generation: UInt64) async throws -> Unlocked
func exportVaultKey() async throws -> Data
func libraryID() async throws -> Data
func setPasswordAfterRecovery(_ newPassword: String) async throws -> RememberedRevision
func changePassword(current: String, new: String) async throws -> RememberedRevision
func beginNewRecoveryCode(currentPassword: String, generation: UInt64) async throws -> PendingCode
func confirmNewRecoveryCode(attempt: UInt64, recoveryCode: String, generation: UInt64) async throws -> RememberedRevision
func cancelNewRecoveryCode() async
func unsupportedReason() async throws -> UnsupportedReason?   // .earlierBuild, .tooNew
```

`unlock(sessionKey:)`, `exportSessionKey()` and the migration calls are removed. `LdgrClientError` gains
`recoveryCodeTypo`, `recoveryCodeCheck`, `recoveryCodeNewerApp`, `recoveryCodeDoesntOpen`, `rolledBack`,
`storeDamaged`, `storeMismatch`, `storeNeedsRepair`, `storeBusy` and `storeUnsafe`, mapped one to one.
`Redaction.swift` redacts the generated records that carry a code or key (`FfiPendingVault`, `FfiPendingCode`) and
`Data` arguments in `description`.

`LdgrClient` stays the single owner on its serial executor; every new call goes through it, with the lock
generation read before queueing (AGENTS.md, UniFFI / Swift).
