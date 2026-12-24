//! `UniFFI` bindings for ldgr-core.
//!
//! Provides a thread-safe `LdgrVault` object that wraps the core library's
//! crypto, storage, and accounting modules for use from Swift/Kotlin via FFI.
//! Store ownership, locking/cancellation and panic safety (release-alpha N-11)
//! are described under "Lifecycle" below; amounts cross the FFI as exact
//! decimal text (N-08, `ldgr_core::accounting::quantity`).

// UniFFI scaffolding uses #[unsafe(no_mangle)] for FFI symbol exports.
#![allow(unsafe_code)]
// UniFFI requires owned String params at the FFI boundary.
#![allow(clippy::needless_pass_by_value)]
// The UniFFI-generated scaffolding embeds its metadata in large `const` arrays
// we don't control, and it must stay at the crate root.
#![allow(clippy::large_const_arrays)]

use std::path::PathBuf;
use std::sync::Mutex;

use ldgr_core::accounting::balancing;
use ldgr_core::accounting::quantity;
use ldgr_core::accounting::tags::{self as tag_rules, Tag};
use ldgr_core::crypto::{
    self, Argon2Params, RecoveryKey, UnlockedVault, derive_db_key, encode_recovery_key,
    header_kdf_params, open_vault, recovery_key_matches, restore_vault_from_session,
    serialize_vault,
};
use ldgr_core::storage::account_tree;
use ldgr_core::storage::accounts::{self, AccountType, ListOptions, NewAccount};
use ldgr_core::storage::commodities;
use ldgr_core::storage::error::StorageError;
use ldgr_core::storage::ledger_export;
use ldgr_core::storage::opening_balances;
use ldgr_core::storage::prices;
use ldgr_core::storage::register;
use ldgr_core::storage::reports as reports_store;
use ldgr_core::storage::schema;
use ldgr_core::storage::sync as sync_storage;
use ldgr_core::storage::transactions::{
    self, NewPosting, NewTransaction, TransactionStatus, TransactionUpdate,
};
use rusqlite::{Connection, OptionalExtension};
use zeroize::Zeroizing;

uniffi::include_scaffolding!("ldgr");

mod bank_import;
mod journal_import;
mod migrate;
#[cfg(feature = "server-sync")]
mod sync;
#[cfg(feature = "server-sync")]
pub use sync::*;

pub use bank_import::*;
pub use journal_import::*;

// ── Error Type ─────────────────────────────────────────────────────────────────

#[derive(Debug, thiserror::Error)]
pub enum LdgrError {
    #[error("vault is locked")]
    VaultLocked,
    #[error("invalid password")]
    InvalidPassword,
    #[error("crypto error: {0}")]
    CryptoError(String),
    #[error("storage error: {0}")]
    StorageError(String),
    #[error("invalid input: {0}")]
    InvalidInput(String),
    #[error("not found: {0}")]
    NotFound(String),
    #[error("conflict: {0}")]
    Conflict(String),
    #[error("I/O error: {0}")]
    IoError(String),
    /// The call stopped because the vault was locked (or is being replaced)
    /// while it ran; nothing it was writing was committed.
    #[error("cancelled because the vault was locked")]
    Cancelled,
    /// An internal error (a caught panic). Carries no details, which could
    /// contain ledger data; the vault was locked as a precaution.
    #[error("internal error; the vault was locked")]
    Internal,
    /// The vault's working store is missing, empty or fails its keyed check
    /// (the key itself was right). Only a reset can recover (R-03).
    #[error("the vault's data is missing or unreadable")]
    StoreUnreadable,
    /// The working store was written by a newer version of ldgr.
    #[error("the vault was created by a newer version of ldgr")]
    StoreTooNew,
}

impl From<crypto::CryptoError> for LdgrError {
    fn from(e: crypto::CryptoError) -> Self {
        match e {
            crypto::CryptoError::UnwrapFailed => Self::InvalidPassword,
            other => Self::CryptoError(other.to_string()),
        }
    }
}

impl From<StorageError> for LdgrError {
    fn from(e: StorageError) -> Self {
        match e {
            StorageError::NotFound(msg) => Self::NotFound(msg),
            StorageError::Conflict(msg) | StorageError::ConstraintViolation(msg) => {
                Self::Conflict(msg)
            }
            StorageError::InvalidInput(msg) => Self::InvalidInput(msg),
            other @ StorageError::Database(_) => Self::StorageError(other.to_string()),
        }
    }
}

impl From<std::io::Error> for LdgrError {
    fn from(e: std::io::Error) -> Self {
        Self::IoError(e.to_string())
    }
}

impl From<rusqlite::Error> for LdgrError {
    fn from(e: rusqlite::Error) -> Self {
        Self::StorageError(format!("database error: {e}"))
    }
}

impl From<ldgr_core::sync::pipeline::PipelineError> for LdgrError {
    fn from(e: ldgr_core::sync::pipeline::PipelineError) -> Self {
        use ldgr_core::sync::pipeline::PipelineError;
        match e {
            PipelineError::Storage(s) => s.into(),
            PipelineError::Crypto(c) => c.into(),
            PipelineError::Format(msg) => {
                Self::InvalidInput(format!("sync blob format error: {msg}"))
            }
            PipelineError::UnsupportedEntity(ent) => {
                Self::InvalidInput(format!("unsupported sync entity: {ent}"))
            }
        }
    }
}

// ── FFI Record Types ───────────────────────────────────────────────────────────

/// The vault's Argon2id salt and parameters, needed to derive `MK_auth` for
/// two-secret (2SKD) sign-in (ADR-008). The salt is the vault header salt; it
/// is not secret. Fields are flattened so the type stays UDL-native.
pub struct FfiKdfParams {
    pub salt: Vec<u8>,
    pub memory_cost_kib: u32,
    pub iterations: u32,
    pub parallelism: u32,
}

pub struct FfiAccount {
    pub id: String,
    pub name: String,
    pub account_type: String,
    pub commodity: Option<String>,
    /// Archived: hidden from pickers, refuses new postings, history kept.
    pub archived: bool,
}

/// One account's opening balance; `amount` is exact decimal text.
pub struct FfiOpeningBalance {
    pub account_id: String,
    pub amount: String,
    pub commodity: Option<String>,
}

/// A posting to write. `id` is set only when editing, to keep the identity
/// (and balance assertion) of the stored posting it replaces.
pub struct FfiNewPosting {
    pub id: Option<String>,
    pub account_id: String,
    pub amount: Option<String>,
    pub commodity: Option<String>,
}

pub struct FfiPosting {
    pub id: String,
    pub account_id: String,
    pub amount: Option<String>,
    pub commodity: Option<String>,
}

pub struct FfiTransaction {
    pub id: String,
    /// Pass back to [`LdgrVault::update_transaction`] as the expected version.
    pub version: u64,
    pub date: String,
    pub description: String,
    pub status: String,
    pub postings: Vec<FfiPosting>,
    /// The note (the stored comment), if any.
    pub note: Option<String>,
    /// Tags in key order.
    pub tags: Vec<FfiTag>,
}

/// A transaction tag (R-05). `value` may be empty.
pub struct FfiTag {
    pub key: String,
    pub value: String,
}

/// A transaction's note and tags, as written by add and update.
pub struct FfiTransactionNotes {
    pub note: Option<String>,
    pub tags: Vec<FfiTag>,
}

/// How the user's locale writes numbers (from the platform's number
/// formatter), for [`normalize_localized_amount`].
pub struct FfiNumberFormat {
    pub decimal_separator: String,
    pub grouping_separator: Option<String>,
    pub primary_group: u8,
    pub secondary_group: u8,
}

/// One posting as [`check_postings`] resolves it: `amount` is `None` when it
/// can't be resolved (for example two amounts left out).
pub struct FfiCheckedPosting {
    pub amount: Option<String>,
    pub commodity: String,
    pub inferred: bool,
}

/// Whether postings balance, by the rules a save uses (R-05).
pub struct FfiPostingsCheck {
    pub balanced: bool,
    pub postings: Vec<FfiCheckedPosting>,
    /// Per commodity, how far the postings are from balancing.
    pub residuals: Vec<FfiAmount>,
    /// Why they can't be saved, in words (never including amounts).
    pub problem: Option<String>,
}

/// An exact amount; `commodity` is `""` when there is none.
pub struct FfiAmount {
    pub amount: String,
    pub commodity: String,
}

/// A register query: see [`LdgrVault::register`].
pub struct FfiRegisterQuery {
    /// Account ids; empty for every account.
    pub account_ids: Vec<String>,
    pub include_subaccounts: bool,
    /// Inclusive civil dates (`YYYY-MM-DD`).
    pub begin_date: Option<String>,
    pub end_date: Option<String>,
    /// Empty for every status.
    pub statuses: Vec<String>,
    pub search: Option<String>,
    pub offset: u32,
    /// 1 to 500.
    pub limit: u32,
}

pub struct FfiRegisterRow {
    pub transaction_id: String,
    pub transaction_version: u64,
    pub date: String,
    pub status: String,
    pub description: String,
    pub posting_id: String,
    pub account_id: String,
    /// `None` when the amount was omitted and can't be inferred.
    pub amount: Option<FfiAmount>,
    pub amount_inferred: bool,
    /// The selected accounts' balance after this row, per commodity.
    pub running_balance: Vec<FfiAmount>,
    /// This row's account's balance after this row, per commodity.
    pub account_balance: Vec<FfiAmount>,
    /// An earlier amount couldn't be resolved and is left out of the balances.
    pub balance_incomplete: bool,
}

pub struct FfiRegisterPage {
    pub rows: Vec<FfiRegisterRow>,
    /// Rows matching the query across all pages.
    pub total: u64,
}

/// A node of the account hierarchy: see [`LdgrVault::account_tree`].
pub struct FfiAccountNode {
    pub name: String,
    pub segment: String,
    pub depth: u32,
    /// `None` for an implicit parent (a name prefix with no account).
    pub account_id: Option<String>,
    pub account_type: String,
    pub archived: bool,
    /// The account's own balance, per commodity.
    pub own: Vec<FfiAmount>,
    /// Own plus every sub-account, per commodity.
    pub total: Vec<FfiAmount>,
    /// Some of the account's own amounts couldn't be resolved or totalled
    /// exactly, so `own` may miss part of them.
    pub own_incomplete: bool,
    /// The same for the whole subtree (`total`).
    pub incomplete: bool,
}

/// A commodity symbol in use or defined. `name`, `decimal_places` and
/// `version` are set only when `defined`.
pub struct FfiCommodity {
    pub symbol: String,
    pub defined: bool,
    pub name: Option<String>,
    pub decimal_places: Option<u32>,
    pub version: Option<u64>,
}

/// A manual price: one unit of `commodity` costs `price` (exact text) of
/// `currency` on `date`.
pub struct FfiPrice {
    pub id: String,
    pub version: u64,
    pub commodity: String,
    pub currency: String,
    pub price: String,
    pub date: String,
}

/// A vault being created: show `recovery_key` once, then pass `attempt` and
/// the re-entered key to [`LdgrVault::confirm_vault_creation`].
pub struct FfiPendingVault {
    pub attempt: u64,
    pub recovery_key: String,
}

/// The verdict on a candidate master password (no password text).
pub struct FfiPassphraseCheck {
    pub length: u32,
    /// zxcvbn score, 0–4.
    pub score: u8,
    pub acceptable: bool,
    pub warning: Option<String>,
    pub suggestions: Vec<String>,
}

/// What's in the vault directory (R-03), read without any key.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FfiStoreState {
    /// Nothing (or only an interrupted creation, which creation cleans up).
    Empty,
    /// A supported vault header with its encrypted store.
    Vault,
    /// A plaintext store from an earlier build (or its migration backup).
    LegacyPlaintext,
    /// A vault header whose store is missing or empty.
    MissingStore,
    /// A store without a vault header.
    OrphanStore,
    /// A vault header this version can't read.
    Unsupported,
}

// ── Report FFI Types (R-10; specs/001-reports/contracts/ffi-reports.md) ─────────

pub struct FfiReportValue {
    pub amounts: Vec<FfiAmount>,
    pub inexact: Vec<String>,
    pub incomplete: Vec<String>,
    pub incomplete_unknown: bool,
    pub converted: Option<String>,
    pub converted_inexact: bool,
    pub not_converted: Vec<FfiAmount>,
    pub partial: bool,
}

pub struct FfiReportLine {
    pub name: String,
    pub segment: String,
    pub depth: u32,
    pub account_id: Option<String>,
    pub account_type: String,
    pub archived: bool,
    pub own: FfiReportValue,
    pub total: FfiReportValue,
}

pub struct FfiReportSection {
    pub kind: String,
    pub lines: Vec<FfiReportLine>,
    pub total: FfiReportValue,
}

pub struct FfiValuation {
    pub commodity: String,
    pub target: String,
    pub price: String,
    pub price_date: String,
}

pub struct FfiBalanceSheet {
    pub date: String,
    pub target: Option<String>,
    pub assets: FfiReportSection,
    pub liabilities: FfiReportSection,
    pub equity: FfiReportSection,
    pub net_income_not_closed: FfiReportValue,
    pub net_worth: FfiReportValue,
    pub valuations: Vec<FfiValuation>,
}

pub struct FfiIncomeStatement {
    pub begin_date: String,
    pub end_date: String,
    pub target: Option<String>,
    pub income: FfiReportSection,
    pub expenses: FfiReportSection,
    pub net_income: FfiReportValue,
    pub valuations: Vec<FfiValuation>,
}

pub struct FfiNetWorthPoint {
    pub date: String,
    pub value: FfiReportValue,
    pub valuations: Vec<FfiValuation>,
}

pub struct FfiNetWorthSeries {
    pub begin_date: String,
    pub end_date: String,
    pub interval: String,
    pub target: Option<String>,
    pub points: Vec<FfiNetWorthPoint>,
}

// ── Export FFI Types ───────────────────────────────────────────────────────────

pub struct FfiExportAccount {
    pub account_id: String,
    pub include_subaccounts: bool,
}

pub struct FfiExportRequest {
    pub format: String,
    pub begin_date: Option<String>,
    pub end_date: Option<String>,
    pub accounts: Vec<FfiExportAccount>,
    pub export_date: String,
}

pub struct FfiReconciliationLine {
    pub account_id: String,
    pub account_name: String,
    pub commodity: Option<String>,
    pub opening: String,
    pub increases: String,
    pub decreases: String,
    pub closing: String,
}

pub struct FfiExportProblem {
    pub kind: String,
    pub transaction_id: Option<String>,
    pub date: Option<String>,
    pub description: Option<String>,
    pub account_id: Option<String>,
    pub account_name: Option<String>,
    pub commodity: Option<String>,
}

pub struct FfiExportNotice {
    pub kind: String,
    pub count: u32,
}

pub struct FfiExport {
    pub content: Option<Vec<u8>>,
    pub problems: Vec<FfiExportProblem>,
    pub notices: Vec<FfiExportNotice>,
    pub reconciliation: Vec<FfiReconciliationLine>,
    pub transactions: u32,
    pub postings: u32,
    pub first_date: Option<String>,
    pub last_date: Option<String>,
    pub counterpart: Option<String>,
}

macro_rules! redacted_ffi_debug {
    ($($t:ty),*) => {$(
        impl std::fmt::Debug for $t {
            fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
                f.debug_struct(stringify!($t)).finish_non_exhaustive()
            }
        }
    )*};
}
redacted_ffi_debug!(
    FfiReportValue,
    FfiReportLine,
    FfiReportSection,
    FfiValuation,
    FfiBalanceSheet,
    FfiIncomeStatement,
    FfiNetWorthPoint,
    FfiNetWorthSeries,
    FfiExportRequest,
    FfiReconciliationLine,
    FfiExportProblem,
    FfiExport
);

// ── Sync FFI Types ─────────────────────────────────────────────────────────────

pub struct FfiSyncEvent {
    pub id: String,
    pub device_id: String,
    pub entity_type: String,
    pub entity_id: String,
    pub operation: String,
    pub lamport_clock: u64,
    pub synced: bool,
}

pub struct FfiSyncConflict {
    pub id: String,
    pub entity_type: String,
    pub entity_id: String,
    pub local_payload: String,
    pub remote_payload: String,
    pub detected_at: String,
}

pub struct FfiSyncStatus {
    pub pending_event_count: u64,
    pub unresolved_conflict_count: u64,
    pub last_sync_at: Option<String>,
    pub device_id: String,
}

#[derive(Debug)]
pub struct FfiExportedBatch {
    pub batch_id: String,
    pub device_id: String,
    pub ciphertext: Vec<u8>,
    pub event_ids: Vec<String>,
}

#[derive(Debug)]
pub struct FfiIngestOutcome {
    pub applied: u32,
    pub conflicts: u32,
    pub skipped: u32,
}

#[derive(Debug)]
pub struct FfiImportSummary {
    pub accounts_created: u32,
    pub transactions_imported: u32,
}

// ── Vault State ────────────────────────────────────────────────────────────────

/// Internal vault state — either locked or holding an open connection.
#[allow(clippy::large_enum_variant)]
enum VaultState {
    Locked,
    Unlocked {
        vault: UnlockedVault,
        conn: Connection,
        /// Generation this session was unlocked under.
        session: u64,
        /// Random identity of this session, unique across handles and unlocks
        /// (generations restart at zero on a new handle). Binds previews to
        /// the session they were made in.
        nonce: [u8; 16],
        /// Shared lease on the vault directory, released after `conn` closes
        /// (fields drop in order), so a reset can't delete an open store.
        _lease: OpenLease,
    },
}

/// A vault being created: keys derived and held in memory (zeroized on drop),
/// nothing written until the recovery key is confirmed (R-01).
struct PendingCreation {
    attempt: u64,
    generation: u64,
    vault: UnlockedVault,
    recovery: RecoveryKey,
}

// ── LdgrVault Object ───────────────────────────────────────────────────────────

/// Open the working-store database and apply the `SQLCipher` key derived from the
/// session vault key, so financial data is encrypted at rest (issue #315).
///
/// Mirrors the CLI's keyed open ([`ldgr_cli::db::open_encrypted`]): a raw-key
/// `PRAGMA key` (so `SQLCipher` uses the derived bytes directly and skips its own
/// PBKDF2 — we already derive from the Argon2id-based key chain), then a forced
/// page read so a wrong key (or an unmigrated plaintext store) fails now with a
/// clear error rather than at the first query. The formatted `PRAGMA` statement,
/// which embeds the key hex, is zeroized after use.
///
/// This is what makes the FFI/iOS path actually encrypt: with plain `SQLite` the
/// `PRAGMA key` is silently ignored and the store would be written in plaintext.
///
/// We deliberately do **not** enable `PRAGMA cipher_memory_security`: issue #295
/// removed it from the CLI because its global `VirtualLock`-on-every-allocation
/// hook exhausts the Windows working-set quota. At-rest confidentiality comes
/// entirely from `PRAGMA key` encrypting the database file on disk.
fn open_encrypted_db(
    path: &std::path::Path,
    session_key: &[u8; 32],
) -> Result<Connection, LdgrError> {
    key_db(Connection::open(path)?, session_key)
}

/// Open the vault's **existing** working store (R-03): never creates the file,
/// and refuses a store that isn't an initialized ledger (missing, empty, or
/// from a newer build) before any schema write, so an unlock can never turn a
/// lost store into an empty vault.
fn open_existing_store(
    path: &std::path::Path,
    session_key: &[u8; 32],
) -> Result<Connection, LdgrError> {
    // Only *confirmed* problems are `StoreUnreadable` (the app then offers a
    // reset); anything else — busy, locked, I/O — stays a retryable error.
    match std::fs::metadata(path) {
        Ok(m) if m.len() == 0 => return Err(LdgrError::StoreUnreadable),
        Ok(_) => {}
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
            return Err(LdgrError::StoreUnreadable);
        }
        Err(e) => return Err(e.into()),
    }
    let flags = rusqlite::OpenFlags::default() - rusqlite::OpenFlags::SQLITE_OPEN_CREATE;
    let conn = Connection::open_with_flags(path, flags)?;
    apply_key(&conn, session_key)?;
    // The key already opened the vault header, so a store that isn't a
    // database under it is damaged or isn't this vault's.
    conn.query_row("SELECT count(*) FROM sqlite_master", [], |r| {
        r.get::<_, i64>(0)
    })
    .map_err(store_read_error)?;
    let version: Option<u32> = conn
        .query_row("SELECT version FROM schema_version LIMIT 1", [], |r| {
            r.get(0)
        })
        .optional()
        .map_err(store_read_error)?;
    match version {
        None | Some(0) => Err(LdgrError::StoreUnreadable),
        Some(v) if v > schema::CURRENT_VERSION => Err(LdgrError::StoreTooNew),
        Some(_) => Ok(conn),
    }
}

/// A keyed read's error: confirmed damage (not a database under this key,
/// corrupt, or no ledger schema) is `StoreUnreadable`; anything else (busy,
/// locked, I/O, …) keeps its retryable type.
fn store_read_error(e: rusqlite::Error) -> LdgrError {
    if let Some(rusqlite::ErrorCode::NotADatabase | rusqlite::ErrorCode::DatabaseCorrupt) =
        e.sqlite_error_code()
    {
        return LdgrError::StoreUnreadable;
    }
    if let rusqlite::Error::SqliteFailure(_, Some(msg)) = &e
        && msg.contains("no such table")
    {
        return LdgrError::StoreUnreadable;
    }
    e.into()
}

/// Key a connection with the store key derived from the session key, and
/// check `SQLCipher` is active and keyed.
fn apply_key(conn: &Connection, session_key: &[u8; 32]) -> Result<(), LdgrError> {
    ensure_sqlcipher(conn)?;
    let db_key = derive_db_key(session_key)?;
    let pragma = db_key.to_pragma_hex();
    let stmt = Zeroizing::new(format!("PRAGMA key = \"{}\";", pragma.as_str()));
    // Fixed message: the raw error could include the statement, i.e. the key.
    conn.execute_batch(&stmt)
        .map_err(|_| LdgrError::StorageError("failed to key the encrypted working store".into()))?;
    ensure_keyed(conn, "main")
}

fn key_db(conn: Connection, session_key: &[u8; 32]) -> Result<Connection, LdgrError> {
    apply_key(&conn, session_key)?;
    // Force a page read so a wrong key (or an unmigrated plaintext store) fails
    // now with a clear error rather than at the first query.
    conn.query_row("SELECT count(*) FROM sqlite_master", [], |r| {
        r.get::<_, i64>(0)
    })?;
    Ok(conn)
}

/// Refuse to continue unless the linked `SQLite` is `SQLCipher`.
///
/// Plain `SQLite` (for example the system `libsqlite3` linked into an app by
/// mistake) answers `PRAGMA cipher_version` with no row and silently ignores
/// `PRAGMA key`, which would write the ledger in plaintext.
fn ensure_sqlcipher(conn: &Connection) -> Result<(), LdgrError> {
    let version: Option<String> = conn
        .query_row("PRAGMA cipher_version", [], |r| r.get(0))
        .optional()
        .map_err(probe_failed)?;
    match version {
        Some(v) if !v.is_empty() => Ok(()),
        _ => Err(sqlcipher_inactive()),
    }
}

fn sqlcipher_inactive() -> LdgrError {
    LdgrError::StorageError(
        "SQLCipher is not active (another SQLite library was linked); \
         refusing to open the working store without encryption"
            .into(),
    )
}

/// Verify a key is in effect for `schema` (`main` or an attached database):
/// `SQLCipher` reports `cipher_status = 1` only when a codec context exists and
/// has no error.
fn ensure_keyed(conn: &Connection, schema: &str) -> Result<(), LdgrError> {
    let status: Option<String> = conn
        .query_row(&format!("PRAGMA {schema}.cipher_status"), [], |r| r.get(0))
        .optional()
        .map_err(probe_failed)?;
    if status.as_deref() == Some("1") {
        Ok(())
    } else {
        Err(not_keyed())
    }
}

/// A probe query itself failed (I/O, corruption…). Reported separately from
/// "inactive"/"not keyed"; the `SQLite` result code is safe to include, the
/// message isn't needed (these statements carry no key material anyway).
fn probe_failed(e: rusqlite::Error) -> LdgrError {
    let code = e
        .sqlite_error_code()
        .map_or_else(|| "unknown".to_string(), |c| format!("{c:?}"));
    LdgrError::StorageError(format!(
        "could not check the working store's encryption ({code})"
    ))
}

fn not_keyed() -> LdgrError {
    LdgrError::StorageError("the encrypted working store is not keyed; refusing to continue".into())
}

/// Remove a store this call created (and its journal files) after a failure.
fn remove_store_files(db_path: &std::path::Path) {
    for suffix in ["", "-wal", "-shm", "-journal"] {
        let mut p = db_path.as_os_str().to_owned();
        p.push(suffix);
        let _ = std::fs::remove_file(std::path::PathBuf::from(p));
    }
}

// ── Lifecycle (release-alpha N-11) ─────────────────────────────────────────────
//
// Threading model. Swift's `LdgrClient` actor is the single owner: it runs
// every store operation one at a time on its own serial executor. Rust still
// serializes access itself (`state` mutex) so the type is safe from any thread.
//
// Locking. A lock request must not wait for in-flight work, so it is split in
// two:
//  - `request_lock()` touches only the small `lifecycle` mutex (never held
//    across work): it advances the generation, marks an unlocked store
//    `Closing`, and interrupts any SQL statement that is running. It returns
//    a ticket.
//  - `finish_lock(ticket)` (run by the owner actor) waits for the in-flight
//    operation to return, then drops the keys and the connection — only if the
//    store is still `Closing` under that ticket, so it never closes a session
//    unlocked after the request.
// The generation is the cancellation state; the SQLite interrupt only wakes a
// statement that is running. Operations check the generation when admitted,
// at phase boundaries and before committing; an operation that committed
// reports success.
//
// Unlocking. `open`, `open_with_session_key`, `migrate*` and `create_vault`
// take the generation the caller read *before* queueing the request
// (`lock_generation()`), so an unlock queued behind a lock is refused. They
// re-check it after key derivation and before installing the store; the
// install happens under both mutexes together with the interrupt handle.
//
// Replacement (restore, #373). `quiesce` stops admission, waits until every
// admitted call has returned (including an unlock still holding an
// unpublished connection), drops the store, and runs the replacement.
//
// Panics. Every exported entry point runs inside `guard`: a panic becomes the
// payload-free `LdgrError::Internal`, the store is closed (fail closed), and
// the process panic hook prints only a fixed line for panics inside ldgr calls.

#[cfg(not(panic = "unwind"))]
compile_error!(
    "ldgr-ffi needs panic = \"unwind\": panics are caught at the FFI boundary and \
     turned into typed errors (release-alpha N-11)"
);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Phase {
    Locked,
    Unlocked { session: u64 },
    Closing { ticket: u64 },
    Replacing,
}

struct Lifecycle {
    generation: u64,
    phase: Phase,
    interrupt: Option<rusqlite::InterruptHandle>,
    /// Admitted calls that haven't returned yet.
    active: usize,
}

/// Registration of one admitted call. Declared first in a call so it drops
/// last, after any connection the call opened.
struct Admission<'a>(&'a LdgrVault);

impl Drop for Admission<'_> {
    fn drop(&mut self) {
        let mut life = self.0.life();
        life.active = life.active.saturating_sub(1);
        if life.active == 0 {
            self.0.quiescent.notify_all();
        }
    }
}

/// An admitted call's view of the unlocked store.
struct Session<'a> {
    owner: &'a LdgrVault,
    vault: &'a UnlockedVault,
    conn: &'a Connection,
    generation: u64,
    nonce: &'a [u8; 16],
}

impl Session<'_> {
    /// `Cancelled` once a lock (or replacement) was requested after admission.
    fn check(&self) -> Result<(), LdgrError> {
        if self.owner.is_current(self.generation) {
            Ok(())
        } else {
            Err(LdgrError::Cancelled)
        }
    }
}

thread_local! {
    /// Depth of ldgr FFI calls on this thread (the panic hook redacts inside).
    static IN_LDGR_CALL: std::cell::Cell<u32> = const { std::cell::Cell::new(0) };
}

/// The only text the panic hook prints for a panic inside an ldgr call.
const REDACTED_PANIC: &str = "ldgr: internal error (details redacted)";

/// Install, once per process, a panic hook that prints [`REDACTED_PANIC`] for
/// panics inside ldgr calls (payloads may hold ledger text or key material)
/// and defers to the previous hook for every other panic.
fn install_redacting_panic_hook() {
    static ONCE: std::sync::Once = std::sync::Once::new();
    ONCE.call_once(|| {
        let previous = std::panic::take_hook();
        std::panic::set_hook(Box::new(move |info| {
            if IN_LDGR_CALL.with(std::cell::Cell::get) > 0 {
                write_panic_line(REDACTED_PANIC);
            } else {
                previous(info);
            }
        }));
    });
}

#[cfg(not(test))]
fn write_panic_line(line: &str) {
    use std::io::Write as _;
    let _ = writeln!(std::io::stderr(), "{line}");
}

#[cfg(test)]
static PANIC_LINES: Mutex<Vec<String>> = Mutex::new(Vec::new());

#[cfg(test)]
fn write_panic_line(line: &str) {
    PANIC_LINES
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
        .push(line.to_string());
}

/// Run `f` as an ldgr FFI call: `None` if it panicked.
fn catch_ldgr_panic<T>(f: impl FnOnce() -> T) -> Option<T> {
    struct Depth;
    impl Drop for Depth {
        fn drop(&mut self) {
            IN_LDGR_CALL.with(|d| d.set(d.get().saturating_sub(1)));
        }
    }
    install_redacting_panic_hook();
    IN_LDGR_CALL.with(|d| d.set(d.get() + 1));
    let _depth = Depth;
    std::panic::catch_unwind(std::panic::AssertUnwindSafe(f)).ok()
}

/// A stateless FFI function: panics become [`LdgrError::Internal`].
fn guard<T>(f: impl FnOnce() -> Result<T, LdgrError>) -> Result<T, LdgrError> {
    catch_ldgr_panic(f).unwrap_or(Err(LdgrError::Internal))
}

/// Normalize an amount to the canonical exact decimal text the vault stores
/// (`-?DIGITS(.DIGITS)?`, at most 28 decimal places, never rounded).
pub fn normalize_amount(amount: String) -> Result<String, LdgrError> {
    guard(|| quantity::normalize(&amount).map_err(amount_error))
}

/// Show an exact amount with a commodity's display precision (R-11), rounding
/// half away from zero. Display only: stored amounts are never rounded.
pub fn format_amount(amount: String, decimal_places: u32) -> Result<String, LdgrError> {
    guard(|| {
        let q = quantity::parse_exact(&amount).map_err(amount_error)?;
        Ok(quantity::display(q, decimal_places))
    })
}

fn single_char(text: &str, what: &str) -> Result<char, LdgrError> {
    let mut chars = text.chars();
    match (chars.next(), chars.next()) {
        (Some(c), None) => Ok(c),
        _ => Err(LdgrError::InvalidInput(format!(
            "{what} must be one character"
        ))),
    }
}

/// Parse an amount typed in the user's locale (`1.234,56`) into the canonical
/// exact text the vault stores (`1234.56`). Strict: anything that could be
/// misread is rejected with the expected format (see
/// `ldgr_core::accounting::quantity::normalize_localized`).
pub fn normalize_localized_amount(
    amount: String,
    format: FfiNumberFormat,
) -> Result<String, LdgrError> {
    guard(|| {
        let separators = quantity::LocaleSeparators {
            decimal: single_char(&format.decimal_separator, "the decimal separator")?,
            grouping: format
                .grouping_separator
                .as_deref()
                .filter(|g| !g.is_empty())
                .map(|g| single_char(g, "the grouping separator"))
                .transpose()?,
            primary_group: format.primary_group,
            secondary_group: format.secondary_group,
        };
        quantity::normalize_localized(&amount, separators)
            .map_err(|e| LdgrError::InvalidInput(format!("invalid amount: {e}")))
    })
}

/// Canonical amount text with the locale's decimal separator, for editing.
pub fn localize_amount(amount: String, decimal_separator: String) -> Result<String, LdgrError> {
    guard(|| {
        let decimal = single_char(&decimal_separator, "the decimal separator")?;
        quantity::localize(&amount, decimal).map_err(amount_error)
    })
}

/// Check postings the way a save does, for showing whether an entry balances
/// while it's typed. Amounts must be canonical text (see [`normalize_amount`]).
pub fn check_postings(postings: Vec<FfiNewPosting>) -> Result<FfiPostingsCheck, LdgrError> {
    guard(|| {
        let amounts = parse_posting_amounts(&postings)?;
        let balance = posting_amounts(&postings, &amounts);
        let evaluation = balancing::evaluate(&balance);
        let checked = match &evaluation.resolved {
            Some(resolved) => resolved
                .iter()
                .map(|r| FfiCheckedPosting {
                    amount: Some(r.quantity.to_string()),
                    commodity: r.commodity.clone(),
                    inferred: r.inferred,
                })
                .collect(),
            None => balance
                .iter()
                .map(|p| FfiCheckedPosting {
                    amount: p.quantity.map(|q| q.to_string()),
                    commodity: p.commodity.to_string(),
                    inferred: false,
                })
                .collect(),
        };
        Ok(FfiPostingsCheck {
            balanced: evaluation.error.is_none(),
            postings: checked,
            residuals: evaluation
                .residuals
                .iter()
                .map(|(commodity, q)| FfiAmount {
                    amount: q.to_string(),
                    commodity: commodity.clone(),
                })
                .collect(),
            problem: evaluation.error.map(|e| e.to_string()),
        })
    })
}

fn parse_posting_amounts(
    postings: &[FfiNewPosting],
) -> Result<Vec<Option<rust_decimal::Decimal>>, LdgrError> {
    postings
        .iter()
        .map(|p| {
            p.amount
                .as_deref()
                .map(|a| quantity::parse_exact(a).map_err(amount_error))
                .transpose()
        })
        .collect()
}

fn posting_amounts<'a>(
    postings: &'a [FfiNewPosting],
    amounts: &[Option<rust_decimal::Decimal>],
) -> Vec<balancing::PostingAmount<'a>> {
    postings
        .iter()
        .zip(amounts)
        .map(|(p, q)| balancing::PostingAmount {
            quantity: *q,
            commodity: p.commodity.as_deref().unwrap_or(""),
        })
        .collect()
}

fn tag_error(e: tag_rules::TagError) -> LdgrError {
    LdgrError::InvalidInput(e.to_string())
}

/// Validate a note and tags for writing. An edit whose note is the stored
/// comment unchanged, with no tags, keeps that comment as it is (earlier
/// comments may not follow the note rules); otherwise the note must read back
/// as a note next to the tags in an hledger comment.
fn notes_input(
    notes: FfiTransactionNotes,
    stored_comment: Option<&str>,
) -> Result<(Option<String>, Vec<Tag>), LdgrError> {
    let tags = tag_rules::normalize_tags(
        notes
            .tags
            .into_iter()
            .map(|t| Tag {
                key: t.key,
                value: t.value,
            })
            .collect(),
    )
    .map_err(tag_error)?;
    let trimmed = |n: Option<&str>| {
        n.map(str::trim)
            .filter(|n| !n.is_empty())
            .map(str::to_string)
    };
    let note = trimmed(notes.note.as_deref());
    if tags.is_empty() && stored_comment.is_some() && note == trimmed(stored_comment) {
        return Ok((stored_comment.map(str::to_string), tags));
    }
    let note = tag_rules::normalize_note(note.as_deref()).map_err(tag_error)?;
    tag_rules::check_separable(note.as_deref(), &tags).map_err(tag_error)?;
    Ok((note, tags))
}

fn amount_error(e: quantity::QuantityError) -> LdgrError {
    LdgrError::InvalidInput(format!("invalid amount: {e}"))
}

pub struct LdgrVault {
    vault_dir: PathBuf,
    vault_path: PathBuf,
    db_path: PathBuf,
    state: Mutex<VaultState>,
    lifecycle: Mutex<Lifecycle>,
    quiescent: std::sync::Condvar,
    pending: Mutex<Option<PendingCreation>>,
    next_attempt: std::sync::atomic::AtomicU64,
    /// Bumped by cancel and lock so a `begin` still deriving keys can't store
    /// its attempt afterwards.
    creation_epoch: std::sync::atomic::AtomicU64,
    /// Bumped by `cancel_export`; a running export that sees it change stops.
    export_epoch: std::sync::atomic::AtomicU64,
    #[cfg(test)]
    hooks: Mutex<std::collections::HashMap<&'static str, TestHook>>,
}

#[cfg(test)]
type TestHook = std::sync::Arc<dyn Fn() + Send + Sync>;

impl LdgrVault {
    /// Create a new vault handle pointing at the given directory.
    ///
    /// Does not open or create anything — call `create_vault` or `open` next.
    pub fn new(path: String) -> Result<Self, LdgrError> {
        guard(|| {
            let vault_dir = PathBuf::from(&path);
            let vault_path = vault_dir.join("vault.ldgr");
            let db_path = vault_dir.join("vault.db");

            Ok(Self {
                vault_dir,
                vault_path,
                db_path,
                state: Mutex::new(VaultState::Locked),
                lifecycle: Mutex::new(Lifecycle {
                    generation: 0,
                    phase: Phase::Locked,
                    interrupt: None,
                    active: 0,
                }),
                quiescent: std::sync::Condvar::new(),
                pending: Mutex::new(None),
                next_attempt: std::sync::atomic::AtomicU64::new(1),
                creation_epoch: std::sync::atomic::AtomicU64::new(0),
                export_epoch: std::sync::atomic::AtomicU64::new(0),
                #[cfg(test)]
                hooks: Mutex::new(std::collections::HashMap::new()),
            })
        })
    }

    // ── Lifecycle plumbing ──────────────────────────────────────────────────

    fn life(&self) -> std::sync::MutexGuard<'_, Lifecycle> {
        self.lifecycle
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
    }

    /// The store mutex. Poison means a panic escaped a guard mid-operation;
    /// treat the store as untrustworthy and close it.
    fn lock_state(&self) -> std::sync::MutexGuard<'_, VaultState> {
        match self.state.lock() {
            Ok(state) => state,
            Err(poisoned) => {
                let mut state = poisoned.into_inner();
                self.state.clear_poison();
                let old = {
                    let mut life = self.life();
                    life.generation = life.generation.wrapping_add(1);
                    if life.phase != Phase::Replacing {
                        life.phase = Phase::Locked;
                    }
                    life.interrupt = None;
                    std::mem::replace(&mut *state, VaultState::Locked)
                };
                drop(old);
                state
            }
        }
    }

    fn is_current(&self, generation: u64) -> bool {
        let life = self.life();
        life.generation == generation
            && life.phase
                == (Phase::Unlocked {
                    session: generation,
                })
    }

    /// Count a teardown in the drain even while replacing, so `quiesce` waits
    /// until a detached connection is actually closed.
    fn teardown(&self) -> Admission<'_> {
        self.life().active += 1;
        Admission(self)
    }

    fn admit(&self) -> Result<Admission<'_>, LdgrError> {
        let mut life = self.life();
        if life.phase == Phase::Replacing {
            return Err(LdgrError::Conflict("the vault is being replaced".into()));
        }
        life.active += 1;
        Ok(Admission(self))
    }

    /// Admit a call, then run it guarded. The admission outlives panic
    /// recovery, so `quiesce` never sees a call as finished before the store
    /// it may have touched is closed.
    fn admitted<T>(&self, f: impl FnOnce() -> Result<T, LdgrError>) -> Result<T, LdgrError> {
        let _admission = guard(|| self.admit())?;
        self.guarded(f)
    }

    /// Run a vault method: panics become `Internal` and close the store.
    fn guarded<T>(&self, f: impl FnOnce() -> Result<T, LdgrError>) -> Result<T, LdgrError> {
        catch_ldgr_panic(f).unwrap_or_else(|| {
            self.fail_closed();
            Err(LdgrError::Internal)
        })
    }

    /// Close the store after a panic: keys and connection dropped, generation
    /// advanced so nothing in flight can install or commit.
    fn fail_closed(&self) {
        let _teardown = self.teardown();
        let _ = catch_ldgr_panic(|| {
            // One transition in `state → lifecycle` order, so no install can
            // slip in between; the connection is dropped after both are released.
            let old = {
                let mut state = self.lock_state();
                let mut life = self.life();
                life.generation = life.generation.wrapping_add(1);
                if life.phase != Phase::Replacing {
                    life.phase = Phase::Locked;
                }
                if let Some(handle) = life.interrupt.take() {
                    handle.interrupt();
                }
                std::mem::replace(&mut *state, VaultState::Locked)
            };
            self.hook("teardown_detached");
            drop(old);
        });
        // After a contained panic, nothing half-created survives either.
        let _ = catch_ldgr_panic(|| self.discard_pending());
    }

    /// Run `f` against the unlocked store (admitted, generation-checked).
    /// An error raised after a lock request is reported as `Cancelled`.
    fn with_store<T>(
        &self,
        f: impl FnOnce(&Session<'_>) -> Result<T, LdgrError>,
    ) -> Result<T, LdgrError> {
        self.admitted(|| {
            let state = self.lock_state();
            let VaultState::Unlocked {
                vault,
                conn,
                session,
                nonce,
                ..
            } = &*state
            else {
                return Err(LdgrError::VaultLocked);
            };
            if !self.is_current(*session) {
                return Err(LdgrError::VaultLocked);
            }
            let s = Session {
                owner: self,
                vault,
                conn,
                generation: *session,
                nonce,
            };
            f(&s).map_err(|e| {
                if s.check().is_ok() {
                    e
                } else {
                    LdgrError::Cancelled
                }
            })
        })
    }

    /// Run a mutation as one SQL transaction: committed only if no lock was
    /// requested meanwhile; otherwise rolled back and `Cancelled`.
    fn write<T>(
        &self,
        f: impl FnOnce(&rusqlite::Transaction<'_>, &Session<'_>) -> Result<T, LdgrError>,
    ) -> Result<T, LdgrError> {
        self.with_store(|s| {
            let tx = s.conn.unchecked_transaction()?;
            let value = f(&tx, s)?;
            self.hook("before_commit");
            s.check()?;
            tx.commit()?;
            Ok(value)
        })
    }

    /// `Cancelled` unless `generation` is still current and no replacement runs.
    fn check_unlock(&self, generation: u64) -> Result<(), LdgrError> {
        let life = self.life();
        if life.generation == generation && life.phase != Phase::Replacing {
            Ok(())
        } else {
            Err(LdgrError::Cancelled)
        }
    }

    /// Publish an unlocked store, unless a lock or replacement was requested
    /// after `generation` was read. A store still `Closing` is replaced.
    fn install(
        &self,
        generation: u64,
        vault: UnlockedVault,
        conn: Connection,
        lease: OpenLease,
    ) -> Result<(), LdgrError> {
        let old = {
            let mut state = self.lock_state();
            let mut life = self.life();
            if life.generation != generation || life.phase == Phase::Replacing {
                return Err(LdgrError::Cancelled);
            }
            life.interrupt = Some(conn.get_interrupt_handle());
            life.phase = Phase::Unlocked {
                session: generation,
            };
            std::mem::replace(
                &mut *state,
                VaultState::Unlocked {
                    vault,
                    conn,
                    session: generation,
                    nonce: {
                        use rand::Rng as _;
                        let mut nonce = [0u8; 16];
                        rand::rng().fill_bytes(&mut nonce);
                        nonce
                    },
                    _lease: lease,
                },
            )
        };
        drop(old);
        Ok(())
    }

    #[cfg(test)]
    fn hook(&self, name: &str) {
        let hook = self
            .hooks
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .get(name)
            .cloned();
        if let Some(hook) = hook {
            hook();
        }
    }

    #[cfg(not(test))]
    #[allow(clippy::unused_self)]
    #[inline]
    fn hook(&self, _name: &str) {}

    #[cfg(test)]
    fn set_hook(&self, name: &'static str, hook: impl Fn() + Send + Sync + 'static) {
        self.hooks
            .lock()
            .unwrap()
            .insert(name, std::sync::Arc::new(hook));
    }

    // ── Lock ────────────────────────────────────────────────────────────────

    /// The current lock generation. Read it before queueing an unlock and pass
    /// it to `open`/`create_vault`/…, so the unlock is refused if a lock was
    /// requested in between.
    pub fn lock_generation(&self) -> u64 {
        catch_ldgr_panic(|| self.life().generation).unwrap_or(u64::MAX)
    }

    /// Request a lock without waiting: no new operation is admitted against the
    /// open store, running SQL is interrupted, and unlocks that read an older
    /// generation are refused. Returns the ticket for [`Self::finish_lock`].
    pub fn request_lock(&self) -> u64 {
        catch_ldgr_panic(|| {
            let ticket = {
                let mut life = self.life();
                life.generation = life.generation.wrapping_add(1);
                let ticket = life.generation;
                if matches!(life.phase, Phase::Unlocked { .. } | Phase::Closing { .. }) {
                    life.phase = Phase::Closing { ticket };
                }
                if let Some(handle) = &life.interrupt {
                    handle.interrupt();
                }
                ticket
            };
            // A lock discards a vault being created (its keys are zeroized).
            self.discard_pending();
            ticket
        })
        .unwrap_or_else(|| {
            self.fail_closed();
            u64::MAX
        })
    }

    /// Finish the lock requested under `ticket`: wait for the operation in
    /// flight to return, then drop the keys and the connection. A no-op if the
    /// store was unlocked again after the request.
    pub fn finish_lock(&self, ticket: u64) {
        let _teardown = self.teardown();
        let finished = catch_ldgr_panic(|| {
            let old = {
                let mut state = self.lock_state();
                let mut life = self.life();
                if life.phase != (Phase::Closing { ticket }) {
                    return;
                }
                life.phase = Phase::Locked;
                life.interrupt = None;
                std::mem::replace(&mut *state, VaultState::Locked)
            };
            self.hook("teardown_detached");
            drop(old);
        });
        if finished.is_none() {
            self.fail_closed();
        }
    }

    /// Lock now: [`Self::request_lock`] + [`Self::finish_lock`] (waits for the
    /// operation in flight).
    pub fn close(&self) {
        let ticket = self.request_lock();
        self.finish_lock(ticket);
    }

    /// The generation of the usable unlocked session, or `None` when locked
    /// (or a lock was requested). Never waits. Swift binds each call to the
    /// session it was submitted in.
    pub fn current_session(&self) -> Option<u64> {
        catch_ldgr_panic(|| match self.life().phase {
            Phase::Unlocked { session } => Some(session),
            _ => None,
        })
        .flatten()
    }

    /// Whether the store is unlocked and usable (no lock requested). Never
    /// waits for in-flight work.
    pub fn is_unlocked(&self) -> bool {
        catch_ldgr_panic(|| matches!(self.life().phase, Phase::Unlocked { .. })).unwrap_or(false)
    }

    /// Stop admitting calls, wait for every admitted call to return (dropping
    /// any connection it opened), drop the store, and run `replace` with
    /// nothing open. For restore (#373); must not be called from inside an
    /// admitted call.
    #[allow(dead_code)]
    pub(crate) fn quiesce<T>(&self, replace: impl FnOnce() -> T) -> Result<T, LdgrError> {
        struct EndReplacing<'a>(&'a LdgrVault);
        impl Drop for EndReplacing<'_> {
            fn drop(&mut self) {
                // A new generation: unlocks queued during the replacement read
                // the old one and are refused.
                let mut life = self.0.life();
                life.phase = Phase::Locked;
                life.generation = life.generation.wrapping_add(1);
            }
        }
        self.guarded(|| {
            {
                let mut life = self.life();
                if life.phase == Phase::Replacing {
                    return Err(LdgrError::Conflict("the vault is being replaced".into()));
                }
                life.generation = life.generation.wrapping_add(1);
                life.phase = Phase::Replacing;
                if let Some(handle) = &life.interrupt {
                    handle.interrupt();
                }
            }
            let _end = EndReplacing(self);
            // Drain, then detach under `state → lifecycle` with the count
            // rechecked: a teardown that registered after the drain (a panic
            // closing the store) is waited for, not raced.
            let old = loop {
                {
                    let mut life = self.life();
                    while life.active > 0 {
                        life = self
                            .quiescent
                            .wait(life)
                            .unwrap_or_else(std::sync::PoisonError::into_inner);
                    }
                }
                self.hook("quiesce_drained");
                let mut state = self.lock_state();
                let mut life = self.life();
                if life.active > 0 {
                    continue;
                }
                life.interrupt = None;
                break std::mem::replace(&mut *state, VaultState::Locked);
            };
            drop(old);
            Ok(replace())
        })
    }

    // ── Create / unlock ─────────────────────────────────────────────────────

    /// Create a new vault with the given password and name.
    ///
    /// Returns the recovery key as a human-readable string. The caller MUST
    /// present this to the user — it cannot be retrieved later.
    ///
    /// `generation` is [`Self::lock_generation`] read before queueing. Once the
    /// vault header is published the vault exists, so the recovery key is
    /// returned even if a lock arrived meanwhile or reopening the store failed;
    /// the store is then left locked (check `is_unlocked`).
    /// Start creating a vault (R-01): checks the master-password policy,
    /// derives the keys (Argon2id at the alpha floor) and returns the recovery
    /// key to show, with an attempt id. **Nothing is written** until
    /// [`Self::confirm_vault_creation`] gets the key back; a lock, a new
    /// attempt or [`Self::cancel_vault_creation`] discards it.
    pub fn begin_vault_creation(
        &self,
        password: String,
        name: String,
        generation: u64,
    ) -> Result<FfiPendingVault, LdgrError> {
        let password = Zeroizing::new(password);
        self.admitted(|| {
            self.check_unlock(generation)?;
            if !crypto::passphrase::check_passphrase(&password, &name).acceptable {
                return Err(LdgrError::InvalidInput(
                    "the master password doesn't meet the strength policy".to_string(),
                ));
            }
            self.begin_inner(&password, &name, generation)
        })
    }

    fn begin_inner(
        &self,
        password: &str,
        name: &str,
        generation: u64,
    ) -> Result<FfiPendingVault, LdgrError> {
        let epoch = {
            let mut slot = self.pending_slot();
            *slot = None;
            self.creation_epoch
                .fetch_add(1, std::sync::atomic::Ordering::SeqCst)
                .wrapping_add(1)
        };
        if self.classify()? != FfiStoreState::Empty {
            return Err(LdgrError::Conflict(
                "the vault folder isn't empty; reset it first".to_string(),
            ));
        }
        let (vault, recovery) =
            crypto::create_vault(password.as_bytes(), name, &Argon2Params::alpha_floor())?;
        let recovery_key = encode_recovery_key(&recovery);
        self.hook("begin_after_kdf");
        self.check_unlock(generation)?;
        let attempt = self
            .next_attempt
            .fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        let mut pending = self.pending_slot();
        // Checked again under the slot: a lock or cancel clears it after
        // bumping the generation or the creation epoch, so a stale attempt
        // can't be stored afterwards.
        self.check_unlock(generation)?;
        if self
            .creation_epoch
            .load(std::sync::atomic::Ordering::SeqCst)
            != epoch
        {
            return Err(LdgrError::Cancelled);
        }
        *pending = Some(PendingCreation {
            attempt,
            generation,
            vault,
            recovery,
        });
        Ok(FfiPendingVault {
            attempt,
            recovery_key,
        })
    }

    /// Finish creating the vault once the user has re-entered the recovery
    /// key. A wrong key is `InvalidInput` and the attempt stays open to retry;
    /// a stale or discarded attempt is `Cancelled`. On success the vault is
    /// written and unlocked (or, if a lock arrived after it was written, left
    /// complete but locked).
    pub fn confirm_vault_creation(
        &self,
        attempt: u64,
        recovery_key: String,
        generation: u64,
    ) -> Result<(), LdgrError> {
        let entry = Zeroizing::new(recovery_key);
        self.admitted(|| {
            self.check_unlock(generation)?;
            let pending = {
                let mut slot = self.pending_slot();
                match slot.take() {
                    Some(p) if p.attempt == attempt && p.generation == generation => {
                        if !recovery_key_matches(&p.recovery, &entry) {
                            *slot = Some(p);
                            return Err(LdgrError::InvalidInput(
                                "the recovery key doesn't match".to_string(),
                            ));
                        }
                        p
                    }
                    other => {
                        *slot = other;
                        return Err(LdgrError::Cancelled);
                    }
                }
            };
            self.publish_new_vault(pending.vault, generation)
        })
    }

    /// Classify the vault directory without a key (R-03). Advisory: opening
    /// re-checks everything, and only a successful open or an explicit reset
    /// removes anything.
    pub fn store_state(&self) -> Result<FfiStoreState, LdgrError> {
        guard(|| self.classify())
    }

    fn classify(&self) -> Result<FfiStoreState, LdgrError> {
        let db = &self.db_path;
        let backup = has_legacy_backup(&self.vault_dir);
        if !self.vault_path.exists() {
            if !db.exists() {
                // A plaintext backup may be the only copy of an old ledger.
                return Ok(if backup {
                    FfiStoreState::LegacyPlaintext
                } else {
                    FfiStoreState::Empty
                });
            }
            let marker = self.vault_dir.join(".create.pending");
            let staged = self.vault_dir.join("vault.db.creating");
            if marker.exists() && same_file(&staged, db) {
                return Ok(FfiStoreState::Empty);
            }
            return Ok(if migrate::is_plaintext_sqlite(db)? {
                FfiStoreState::LegacyPlaintext
            } else {
                FfiStoreState::OrphanStore
            });
        }
        let header = std::fs::read(&self.vault_path)?;
        if header_kdf_params(&header).is_err() {
            return Ok(FfiStoreState::Unsupported);
        }
        if !db.exists() {
            return Ok(if backup {
                FfiStoreState::LegacyPlaintext
            } else {
                FfiStoreState::MissingStore
            });
        }
        if migrate::is_plaintext_sqlite(db)? {
            return Ok(FfiStoreState::LegacyPlaintext);
        }
        if std::fs::metadata(db)?.len() == 0 {
            return Ok(FfiStoreState::MissingStore);
        }
        Ok(FfiStoreState::Vault)
    }

    /// Delete the vault in this directory, whatever state it is in (R-03's
    /// explicit reset): the header, the store and every leftover from an
    /// interrupted creation or migration, including legacy plaintext copies.
    /// Refused while this or any other handle has the vault open or is
    /// creating it. Returns the state afterwards (`Empty` unless a file
    /// couldn't be deleted).
    pub fn reset_vault(&self) -> Result<FfiStoreState, LdgrError> {
        self.admitted(|| {
            if self.life().phase != Phase::Locked {
                return Err(LdgrError::Conflict(
                    "lock the vault before resetting it".to_string(),
                ));
            }
            self.discard_pending();
            if !self.vault_dir.exists() {
                return Ok(FfiStoreState::Empty);
            }
            let _create = CreationLock::acquire(&self.vault_dir)?;
            let _lease = OpenLease::exclusive_now(&self.vault_dir)?;
            self.hook("reset_locked");
            let mut failed = 0usize;
            for name in RESET_FILES {
                match std::fs::remove_file(self.vault_dir.join(name)) {
                    Ok(()) => {}
                    Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
                    Err(_) => failed += 1,
                }
            }
            if failed > 0 {
                return Err(LdgrError::IoError(format!(
                    "{failed} file(s) in the vault folder couldn't be deleted"
                )));
            }
            self.classify()
        })
    }

    /// Discard a vault being created (nothing was written).
    pub fn cancel_vault_creation(&self) {
        let _ = catch_ldgr_panic(|| self.discard_pending());
    }

    /// Drop the pending attempt and invalidate any still deriving keys.
    fn discard_pending(&self) {
        let mut slot = self.pending_slot();
        *slot = None;
        self.creation_epoch
            .fetch_add(1, std::sync::atomic::Ordering::SeqCst);
    }

    fn pending_slot(&self) -> std::sync::MutexGuard<'_, Option<PendingCreation>> {
        self.pending
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
    }

    fn publish_new_vault(&self, vault: UnlockedVault, generation: u64) -> Result<(), LdgrError> {
        std::fs::create_dir_all(&self.vault_dir)?;

        // Serialize creation across handles and processes. The lock is released
        // when `_lock` drops (also on error).
        let _lock = CreationLock::acquire(&self.vault_dir)?;

        if self.vault_path.exists() {
            return Err(LdgrError::Conflict(
                "vault already exists at this path".to_string(),
            ));
        }

        // Files of an interrupted creation are identified by the pending marker,
        // written before anything else. Without a header nothing can open them
        // (the vault key was never saved), so they're safe to discard. A
        // `vault.db` WITHOUT the marker isn't ours: fail closed, leave it alone.
        let marker = self.vault_dir.join(".create.pending");
        let staged_db = self.vault_dir.join("vault.db.creating");
        if marker.exists() {
            // The staging name stays linked until commit, so the interrupted
            // attempt's `vault.db` (if any) is provably the same file.
            if self.db_path.exists() {
                if !same_file(&staged_db, &self.db_path) {
                    return Err(LdgrError::Conflict(
                        "a working store exists without a vault header; not overwriting it"
                            .to_string(),
                    ));
                }
                remove_store_files(&self.db_path);
            }
            remove_store_files(&staged_db);
        } else if self.db_path.exists() {
            return Err(LdgrError::Conflict(
                "a working store exists without a vault header; not overwriting it".to_string(),
            ));
        }
        if has_legacy_backup(&self.vault_dir) {
            // An old plaintext ledger: a new vault would later delete it.
            return Err(LdgrError::Conflict(
                "the vault folder holds data from an earlier build; reset it first".to_string(),
            ));
        }

        let vault_bytes = serialize_vault(&vault)?;
        let session_key = vault.export_session_key();

        // Last point to cancel with nothing written.
        self.hook("create_after_kdf");
        self.check_unlock(generation)?;

        std::fs::write(&marker, b"")?;
        // Undo only what this attempt provably created: the final name is removed
        // only while it is still the same file as our staging link.
        let abort = |e: LdgrError| {
            if same_file(&staged_db, &self.db_path) {
                remove_store_files(&self.db_path);
            }
            remove_store_files(&staged_db);
            let _ = std::fs::remove_file(&marker);
            e
        };

        // 1. Build and key the store under a staging name, so a build without
        //    SQLCipher (or any failure) never leaves a vault behind.
        remove_store_files(&staged_db);
        open_encrypted_db(&staged_db, &session_key)
            .and_then(|conn| schema::initialize(&conn).map_err(Into::into))
            .map_err(abort)?;
        // 2. Link it into place without replacing anything (the staging name stays
        //    until commit, proving ownership), and reopen it there.
        #[cfg(test)]
        BEFORE_STORE_PUBLISH.with(|hook| {
            if let Some(hook) = hook.borrow().as_ref() {
                hook(&self.db_path);
            }
        });
        let conn = publish_store(&staged_db, &self.db_path)
            .and_then(|()| open_encrypted_db(&self.db_path, &session_key))
            .map_err(abort)?;
        // 3. Publish the header LAST: once it exists, the vault is complete, so an
        //    unlock that sees the header always finds the finished store. A lock
        //    requested before the link (the commit point) cancels the creation.
        if let Err(e) = publish_new_file(&self.vault_path, &vault_bytes, || {
            self.check_unlock(generation)
        }) {
            drop(conn);
            return Err(abort(e));
        }
        // The vault is complete: from here on, always return the recovery key.
        // Nothing below may fail the call: cleanup and the best-effort unlock
        // are contained (including panics); on failure the vault stays locked
        // and can be unlocked normally.
        let _ = catch_ldgr_panic(|| {
            // Drop the staging link with the store closed: Windows can't delete
            // a link to a file SQLite holds open.
            drop(conn);
            let _ = std::fs::remove_file(&staged_db);
            let _ = std::fs::remove_file(&marker);
            self.hook("after_header");
            if let (Ok(conn), Ok(lease)) = (
                open_encrypted_db(&self.db_path, &session_key),
                OpenLease::shared(&self.vault_dir),
            ) {
                let _ = self.install(generation, vault, conn, lease);
            }
        });
        Ok(())
    }

    /// Unlock an existing vault with the given password.
    ///
    /// `generation` is [`Self::lock_generation`] read before queueing; returns
    /// `Cancelled` if a lock was requested since.
    pub fn open(&self, password: String, generation: u64) -> Result<(), LdgrError> {
        self.admitted(|| {
            self.check_unlock(generation)?;
            let data = self.read_header()?;
            check_kdf_ceiling(&header_kdf_params(&data)?)?;
            let vault = open_vault(&data, password.as_bytes())?;
            self.open_store(generation, vault)
        })
    }

    /// Unlock the vault using a previously exported session key.
    ///
    /// Skips Argon2id password derivation — used for biometric unlock
    /// where the session key was stored in the OS keychain.
    pub fn open_with_session_key(&self, key: Vec<u8>, generation: u64) -> Result<(), LdgrError> {
        self.admitted(|| {
            self.check_unlock(generation)?;
            let key_bytes = session_key_bytes(key)?;
            let data = self.read_header()?;
            let vault = restore_vault_from_session(&data, &key_bytes)?;
            self.open_store(generation, vault)
        })
    }

    fn read_header(&self) -> Result<Vec<u8>, LdgrError> {
        if !self.vault_path.exists() {
            return Err(LdgrError::NotFound(format!(
                "vault file not found: {}",
                self.vault_path.display()
            )));
        }
        Ok(std::fs::read(&self.vault_path)?)
    }

    /// Open, check and publish the working store for an unlocked header.
    fn open_store(&self, generation: u64, vault: UnlockedVault) -> Result<(), LdgrError> {
        self.hook("after_kdf");
        self.check_unlock(generation)?;
        let session_key = vault.export_session_key();
        let lease = OpenLease::shared(&self.vault_dir)?;
        let conn = open_existing_store(&self.db_path, &session_key)?;
        // Schema setup is one transaction, committed only if no lock arrived.
        schema::initialize_gated(&conn, &|| {
            self.hook("schema_before_commit");
            self.check_unlock(generation).map_err(|_| {
                StorageError::Conflict("cancelled because the vault was locked".into())
            })
        })
        .map_err(|e| {
            if self.check_unlock(generation).is_err() {
                LdgrError::Cancelled
            } else {
                e.into()
            }
        })?;
        self.hook("before_install");
        self.install(generation, vault, conn, lease)?;
        // The encrypted store just opened with its key, so a plaintext copy
        // left by an earlier build's migration is redundant (R-03).
        remove_legacy_backup(&self.vault_dir);
        Ok(())
    }

    /// Export the session key (vault key bytes) for secure caching.
    ///
    /// Returns 32 bytes. The caller MUST protect these bytes — they grant
    /// full read/write access to all vault data. On iOS, store in the
    /// Keychain with biometric access control.
    pub fn export_session_key(&self) -> Result<Vec<u8>, LdgrError> {
        self.with_store(|s| Ok(s.vault.export_session_key().to_vec()))
    }

    /// The vault's Argon2id salt and parameters (for two-secret sign-in).
    ///
    /// Two-secret (2SKD) auth derives the server auth key `MK_auth` from the
    /// master password using exactly these values (ADR-008). Requires the vault
    /// to be unlocked. The salt is the vault header salt; it is not secret.
    pub fn kdf_params(&self) -> Result<FfiKdfParams, LdgrError> {
        self.with_store(|s| {
            let (salt, params) = s.vault.kdf_params();
            Ok(FfiKdfParams {
                salt: salt.to_vec(),
                memory_cost_kib: params.memory_cost_kib,
                iterations: params.iterations,
                parallelism: params.parallelism,
            })
        })
    }

    /// Whether the working store is a legacy **plaintext** `SQLite` database that
    /// must be migrated to the encrypted (`SQLCipher`) format before it can be
    /// opened (issue #315).
    ///
    /// Only reads the file header — does not require the vault to be unlocked.
    /// The caller should check this before [`open`](Self::open) /
    /// [`open_with_session_key`](Self::open_with_session_key) and, if `true`, run
    /// [`migrate`](Self::migrate) (password path) or
    /// [`migrate_with_session_key`](Self::migrate_with_session_key) (biometric
    /// path) first.
    pub fn needs_migration(&self) -> Result<bool, LdgrError> {
        self.admitted(|| migrate::is_plaintext_sqlite(&self.db_path))
    }

    /// Migrate a legacy plaintext working store to the encrypted format, keyed by
    /// the vault key derived from `password` (issue #315).
    ///
    /// Mirrors the CLI's explicit `ldgr migrate`: opens the vault to obtain the
    /// session key (so a wrong password is rejected before any file is touched),
    /// re-materialises `vault.db` as `SQLCipher`-encrypted, verifies the copy
    /// preserves the schema version and every table's row count, then atomically
    /// swaps it in — keeping the original as `vault.db.plaintext.bak`. A no-op if
    /// the store is already encrypted. Leaves the vault **locked**; call
    /// [`open`](Self::open) afterwards with the same `generation`. A lock
    /// requested before the migration starts cancels it; once started (file
    /// renames), it runs to completion.
    pub fn migrate(&self, password: String, generation: u64) -> Result<(), LdgrError> {
        self.admitted(|| {
            self.check_unlock(generation)?;
            let data = self.read_header()?;
            check_kdf_ceiling(&header_kdf_params(&data)?)?;
            let vault = open_vault(&data, password.as_bytes())?;
            let _create = CreationLock::acquire(&self.vault_dir)?;
            let _lease = OpenLease::exclusive_now(&self.vault_dir)?;
            migrate::migrate_if_plaintext(&self.db_path, &vault.export_session_key(), || {
                self.hook("before_swap");
                self.check_unlock(generation)
            })?;
            Ok(())
        })
    }

    /// Migrate a legacy plaintext working store using a previously exported
    /// session key (biometric-unlock path, issue #315).
    ///
    /// Like [`migrate`](Self::migrate) but keyed from the cached 32-byte session
    /// key instead of the password, so a biometric user upgrading from an
    /// unencrypted build is not forced to re-enter their password. Validates the
    /// key against the vault before migrating. Leaves the vault **locked**; call
    /// [`open_with_session_key`](Self::open_with_session_key) afterwards.
    pub fn migrate_with_session_key(&self, key: Vec<u8>, generation: u64) -> Result<(), LdgrError> {
        self.admitted(|| {
            self.check_unlock(generation)?;
            let key_bytes = session_key_bytes(key)?;
            // Validate the key matches the vault before touching the working store.
            let data = self.read_header()?;
            let vault = restore_vault_from_session(&data, &key_bytes)?;
            let _create = CreationLock::acquire(&self.vault_dir)?;
            let _lease = OpenLease::exclusive_now(&self.vault_dir)?;
            migrate::migrate_if_plaintext(&self.db_path, &vault.export_session_key(), || {
                self.hook("before_swap");
                self.check_unlock(generation)
            })?;
            Ok(())
        })
    }

    // ── Queries and mutations ───────────────────────────────────────────────

    /// Get the vault name. Requires the vault to be unlocked.
    pub fn vault_name(&self) -> Result<String, LdgrError> {
        self.with_store(|s| Ok(s.vault.metadata().name.clone()))
    }

    /// The `SQLCipher` crypto provider of the open working store (for example
    /// `commoncrypto` on Apple). Diagnostic only; lets tests prove which backend
    /// the shipped build uses.
    pub fn storage_cipher_provider(&self) -> Result<String, LdgrError> {
        self.with_store(|s| {
            s.conn
                .query_row("PRAGMA cipher_provider", [], |r| r.get(0))
                .map_err(probe_failed)
        })
    }

    /// Create a new account. Returns the account ID.
    ///
    /// The name must follow the five-root hierarchy for its type
    /// (`Assets:…` for an asset, and so on) and must not collide with another
    /// active account, ignoring case (release-alpha R-04).
    pub fn add_account(
        &self,
        name: String,
        account_type: String,
        commodity: Option<String>,
    ) -> Result<String, LdgrError> {
        self.guarded(|| {
            let input = NewAccount {
                account_type: parse_account_type(&account_type)?,
                name,
                commodity,
                parent_id: None,
                note: None,
            };
            accounts::validate_account_name(&input.name, input.account_type)?;
            self.write(|tx, _| {
                accounts::ensure_account_name_free(tx, &input.name, None)?;
                let ctx = next_sync_context(tx)?;
                Ok(accounts::create_account_with_sync_in(tx, &input, &ctx)?.id)
            })
        })
    }

    /// List accounts. Archived accounts are included only when asked: callers
    /// resolving names for history need them, pickers don't.
    pub fn list_accounts(&self, include_archived: bool) -> Result<Vec<FfiAccount>, LdgrError> {
        self.with_store(|s| {
            let accts = accounts::list_accounts(s.conn, &ListOptions::default())?;
            Ok(accts
                .into_iter()
                .filter(|a| include_archived || !a.archived)
                .map(|a| FfiAccount {
                    id: a.id,
                    name: a.name,
                    account_type: format_account_type(a.account_type),
                    commodity: a.commodity,
                    archived: a.archived,
                })
                .collect())
        })
    }

    /// Rename an account. It keeps its id, type and postings; the new name
    /// follows the same rules as [`Self::add_account`]. Sub-accounts keep their
    /// own names.
    /// The account hierarchy with own and sub-account balances per commodity,
    /// depth first. Never fails on ledger data: unresolvable amounts or
    /// inexact totals set `incomplete`. See `ldgr_core::storage::account_tree`.
    pub fn account_tree(&self, include_archived: bool) -> Result<Vec<FfiAccountNode>, LdgrError> {
        self.with_store(|s| {
            let nodes =
                account_tree::account_tree(s.conn, include_archived, &|| s.check().is_err())?;
            let nodes = nodes
                .into_iter()
                .map(|n| FfiAccountNode {
                    depth: u32::try_from(n.depth).unwrap_or(u32::MAX),
                    account_type: format_account_type(n.account_type),
                    own: ffi_amounts(n.own),
                    total: ffi_amounts(n.total),
                    name: n.name,
                    segment: n.segment,
                    account_id: n.account_id,
                    archived: n.archived,
                    own_incomplete: n.own_incomplete,
                    incomplete: n.incomplete,
                })
                .collect();
            // Nothing read is returned once a lock was requested.
            s.check()?;
            Ok(nodes)
        })
    }

    pub fn rename_account(&self, id: String, new_name: String) -> Result<(), LdgrError> {
        self.guarded(|| {
            self.write(|tx, _| {
                let ctx = next_sync_context(tx)?;
                accounts::rename_account_with_sync_in(tx, &id, &new_name, &ctx)?;
                Ok(())
            })
        })
    }

    /// Archive an account: it keeps its history and name, is left out of
    /// `list_accounts(false)`, and refuses new postings until restored.
    pub fn archive_account(&self, id: String) -> Result<(), LdgrError> {
        self.set_archived(&id, true)
    }

    /// Restore an archived account.
    pub fn unarchive_account(&self, id: String) -> Result<(), LdgrError> {
        self.set_archived(&id, false)
    }

    fn set_archived(&self, id: &str, archived: bool) -> Result<(), LdgrError> {
        self.guarded(|| {
            self.write(|tx, _| {
                let ctx = next_sync_context(tx)?;
                accounts::set_account_archived_with_sync_in(tx, id, archived, &ctx)?;
                Ok(())
            })
        })
    }

    // ── Commodities and prices (R-11) ─────────────────────────────────────────

    /// Every defined commodity plus every symbol used by a posting or price,
    /// sorted ignoring case.
    pub fn list_commodities(&self) -> Result<Vec<FfiCommodity>, LdgrError> {
        self.with_store(|s| {
            commodities::list_commodities(s.conn)?
                .into_iter()
                .map(|c| {
                    let def = c.definition;
                    Ok(FfiCommodity {
                        symbol: c.symbol,
                        defined: def.is_some(),
                        name: def.as_ref().and_then(|d| d.name.clone()),
                        decimal_places: def.as_ref().map(|d| d.decimal_places),
                        version: def.map(|d| ffi_version(d.version)).transpose()?,
                    })
                })
                .collect()
        })
    }

    /// Define `symbol` with a display precision (0 to 28 decimal places) and
    /// an optional name. Returns the definition's version. `Conflict` if it's
    /// already defined.
    pub fn define_commodity(
        &self,
        symbol: String,
        name: Option<String>,
        decimal_places: u32,
    ) -> Result<u64, LdgrError> {
        self.write(|tx, _| {
            let ctx = next_sync_context(tx)?;
            let c = commodities::define_commodity_with_sync_in(
                tx,
                &symbol,
                name.as_deref(),
                decimal_places,
                &ctx,
            )?;
            ffi_version(c.version)
        })
    }

    /// Change a definition's name and precision; `expected_version` must be
    /// the version last read (else `Conflict`). Returns the new version.
    pub fn update_commodity(
        &self,
        symbol: String,
        expected_version: u64,
        name: Option<String>,
        decimal_places: u32,
    ) -> Result<u64, LdgrError> {
        self.write(|tx, _| {
            let ctx = next_sync_context(tx)?;
            let c = commodities::update_commodity_with_sync_in(
                tx,
                &symbol,
                expected_version_of(expected_version)?,
                name.as_deref(),
                decimal_places,
                &ctx,
            )?;
            ffi_version(c.version)
        })
    }

    /// Delete a definition; amounts in the symbol then show as stored.
    pub fn delete_commodity(&self, symbol: String) -> Result<(), LdgrError> {
        self.write(|tx, _| {
            let ctx = next_sync_context(tx)?;
            Ok(commodities::delete_commodity_with_sync_in(
                tx, &symbol, &ctx,
            )?)
        })
    }

    /// Manual prices, optionally for one commodity: by commodity, currency,
    /// then newest date first.
    pub fn list_prices(&self, commodity: Option<String>) -> Result<Vec<FfiPrice>, LdgrError> {
        self.with_store(|s| {
            let mut list = prices::list_prices(s.conn, &prices::ListOptions::default())?;
            list.retain(|p| commodity.as_ref().is_none_or(|c| &p.commodity == c));
            list.sort_by(|a, b| {
                (&a.commodity, &a.currency)
                    .cmp(&(&b.commodity, &b.currency))
                    .then_with(|| (&b.date, &b.id).cmp(&(&a.date, &a.id)))
            });
            list.into_iter().map(to_ffi_price).collect()
        })
    }

    /// Add a manual price. `price` is exact positive decimal text; `date` a
    /// civil `YYYY-MM-DD` date. `Conflict` if the pair already has a price on
    /// that date. Returns the price's id.
    pub fn add_price(
        &self,
        commodity: String,
        currency: String,
        price: String,
        date: String,
    ) -> Result<String, LdgrError> {
        self.guarded(|| {
            let input = prices::NewPrice {
                price: quantity::parse_exact(&price).map_err(amount_error)?,
                commodity,
                currency,
                date: valid_date(date)?,
                source: Some("manual".to_string()),
            };
            self.write(|tx, _| {
                let ctx = next_sync_context(tx)?;
                Ok(prices::create_price_with_sync_in(tx, &input, &ctx)?.id)
            })
        })
    }

    /// Edit a price in place; `expected_version` must be the version last read
    /// (else `Conflict`). Returns the new version.
    pub fn update_price(
        &self,
        id: String,
        expected_version: u64,
        commodity: String,
        currency: String,
        price: String,
        date: String,
    ) -> Result<u64, LdgrError> {
        self.guarded(|| {
            let update = prices::PriceUpdate {
                price: quantity::parse_exact(&price).map_err(amount_error)?,
                commodity,
                currency,
                date: valid_date(date)?,
                source: Some("manual".to_string()),
                expected_version: expected_version_of(expected_version)?,
            };
            self.write(|tx, _| {
                let ctx = next_sync_context(tx)?;
                ffi_version(prices::update_price_with_sync_in(tx, &id, &update, &ctx)?.version)
            })
        })
    }

    /// Delete a price.
    pub fn delete_price(&self, id: String) -> Result<(), LdgrError> {
        self.write(|tx, _| {
            let ctx = next_sync_context(tx)?;
            Ok(prices::soft_delete_price_with_sync_in(tx, &id, &ctx)?)
        })
    }

    /// Record opening balances dated `date` as one balanced transaction, with
    /// one offsetting posting per commodity against `equity_account` (an id or
    /// name of an equity account; default `Equity:Opening Balances`, created if
    /// missing). Returns the transaction ID. All or nothing.
    pub fn add_opening_balances(
        &self,
        date: String,
        balances: Vec<FfiOpeningBalance>,
        equity_account: Option<String>,
    ) -> Result<String, LdgrError> {
        self.guarded(|| {
            validate_date(&date)?;
            let entries = balances
                .iter()
                .map(|b| {
                    Ok(opening_balances::OpeningBalance {
                        account_id: b.account_id.clone(),
                        amount: quantity::parse_exact(&b.amount).map_err(amount_error)?,
                        commodity: b.commodity.clone(),
                    })
                })
                .collect::<Result<Vec<_>, LdgrError>>()?;
            self.write(|tx, _| {
                Ok(opening_balances::record_opening_balances_in(
                    tx,
                    &date,
                    &entries,
                    equity_account.as_deref(),
                )?)
            })
        })
    }

    /// Add a new transaction. Returns the transaction ID.
    ///
    /// The date is a civil `YYYY-MM-DD` date. Postings name accounts by id (or
    /// name; the id is stored) and must balance per commodity, with at most
    /// one amount left out to be inferred. Amounts must be exact decimal text
    /// (`-?DIGITS(.DIGITS)?`, see [`normalize_amount`]) and are stored in
    /// canonical form; nothing is rounded.
    pub fn add_transaction(
        &self,
        date: String,
        description: String,
        status: String,
        postings: Vec<FfiNewPosting>,
        notes: FfiTransactionNotes,
    ) -> Result<String, LdgrError> {
        self.guarded(|| {
            if postings.iter().any(|p| p.id.is_some()) {
                return Err(LdgrError::InvalidInput(
                    "a new transaction's postings can't have ids".to_string(),
                ));
            }
            let mut input = new_transaction_input(date, description, &status, &postings)?;
            (input.comment, input.tags) = notes_input(notes, None)?;
            self.write(|tx, _| insert_transaction(tx, input))
        })
    }

    /// Edit transaction `id` in place (a versioned edit, R-05): it keeps its
    /// id, creation time and code, and its note and tags unless `notes` is
    /// given (then they're replaced), and its version moves on from
    /// `expected_version`, which must be the version last read; otherwise
    /// nothing is written and the error is `Conflict`. Validation is as for
    /// [`Self::add_transaction`]. A posting whose `id` is one of this
    /// transaction's postings keeps that identity and balance assertion.
    /// Postings to an archived account must stay unchanged. Records one sync
    /// `update` event. Returns the new version.
    #[allow(clippy::too_many_arguments)]
    pub fn update_transaction(
        &self,
        id: String,
        expected_version: u64,
        date: String,
        description: String,
        status: String,
        postings: Vec<FfiNewPosting>,
        notes: Option<FfiTransactionNotes>,
    ) -> Result<u64, LdgrError> {
        self.guarded(|| {
            let input = new_transaction_input(date, description, &status, &postings)?;
            let retained_posting_ids = postings.iter().map(|p| p.id.clone()).collect();
            let expected_version = i64::try_from(expected_version).map_err(|_| {
                LdgrError::Conflict(format!("transaction '{id}' has a different version"))
            })?;
            self.write(|tx, _| {
                let current = transactions::get_transaction(tx, &id, &ListOptions::default())?
                    .ok_or_else(|| LdgrError::NotFound(format!("transaction '{id}'")))?;
                let mut postings = input.postings;
                resolve_accounts(tx, &mut postings)?;
                let (comment, tags) = match notes {
                    Some(notes) => notes_input(notes, current.comment.as_deref())?,
                    None => (current.comment, current.tags),
                };
                let ctx = next_sync_context(tx)?;
                let updated = transactions::update_transaction_with_sync_in(
                    tx,
                    &id,
                    &TransactionUpdate {
                        date: input.date,
                        status: input.status,
                        code: current.code,
                        description: input.description,
                        comment,
                        postings,
                        tags,
                        retained_posting_ids,
                        expected_version,
                    },
                    &ctx,
                )?;
                ffi_version(updated.version)
            })
        })
    }

    /// One transaction (not deleted), or `None`.
    pub fn get_transaction(&self, id: String) -> Result<Option<FfiTransaction>, LdgrError> {
        self.with_store(|s| {
            let txn = transactions::get_transaction(s.conn, &id, &ListOptions::default())?
                .map(to_ffi_transaction)
                .transpose()?;
            s.check()?;
            Ok(txn)
        })
    }

    /// List all transactions, newest first in register order (date, then
    /// creation order within a day). Amounts are canonical exact decimal text.
    pub fn list_transactions(&self) -> Result<Vec<FfiTransaction>, LdgrError> {
        self.with_store(|s| {
            let txns = transactions::list_transactions(s.conn, &ListOptions::default())?;
            txns.into_iter().map(to_ffi_transaction).collect()
        })
    }

    /// A page of the register (R-06): one row per posting to the selected
    /// accounts, newest transaction first, with running balances per
    /// commodity. Balances are historical, whatever the date, status and
    /// search filters; the search matches the description or, for a number,
    /// the amount ignoring sign. See `ldgr_core::storage::register`.
    pub fn register(&self, query: FfiRegisterQuery) -> Result<FfiRegisterPage, LdgrError> {
        self.guarded(|| {
            let query = register_query(query)?;
            self.with_store(|s| {
                let page = register::register(s.conn, &query, &|| s.check().is_err())?;
                let page = FfiRegisterPage {
                    total: page.total as u64,
                    rows: page
                        .rows
                        .into_iter()
                        .map(to_ffi_register_row)
                        .collect::<Result<_, _>>()?,
                };
                // Nothing read is returned once a lock was requested.
                s.check()?;
                Ok(page)
            })
        })
    }

    /// Delete transaction `id` (a soft delete recorded for sync), if it's
    /// still at `expected_version`, the version last read (R-05); otherwise
    /// nothing is written and the error is `Conflict`. A transaction that no
    /// longer exists is `NotFound`.
    pub fn delete_transaction(&self, id: String, expected_version: u64) -> Result<(), LdgrError> {
        self.guarded(|| {
            let expected_version = i64::try_from(expected_version).map_err(|_| {
                LdgrError::Conflict(format!("transaction '{id}' has a different version"))
            })?;
            self.write(|tx, _| {
                let ctx = next_sync_context(tx)?;
                transactions::soft_delete_transaction_with_sync_in(
                    tx,
                    &id,
                    Some(expected_version),
                    &ctx,
                )?;
                Ok(())
            })
        })
    }

    /// The balance sheet at `date` (inclusive), optionally valued in `target`
    /// (R-10). Never fails on ledger data: problems are flags. See
    /// `ldgr_core::storage::reports`.
    pub fn balance_sheet(
        &self,
        date: String,
        target: Option<String>,
    ) -> Result<FfiBalanceSheet, LdgrError> {
        self.with_store(|s| {
            self.hook("report_loaded");
            let r = reports_store::balance_sheet(s.conn, &date, target.as_deref(), &|| {
                s.check().is_err()
            })?;
            let out = FfiBalanceSheet {
                date: r.date,
                target: r.target,
                assets: ffi_section(r.assets),
                liabilities: ffi_section(r.liabilities),
                equity: ffi_section(r.equity),
                net_income_not_closed: ffi_value(r.net_income_not_closed),
                net_worth: ffi_value(r.net_worth),
                valuations: ffi_valuations(r.valuations),
            };
            self.hook("report_mapped");
            // Nothing read is returned once a lock was requested.
            s.check()?;
            Ok(out)
        })
    }

    /// The income statement for `begin_date..=end_date`, optionally valued in
    /// `target` at `end_date` (R-10).
    pub fn income_statement(
        &self,
        begin_date: String,
        end_date: String,
        target: Option<String>,
    ) -> Result<FfiIncomeStatement, LdgrError> {
        self.with_store(|s| {
            self.hook("report_loaded");
            let r = reports_store::income_statement(
                s.conn,
                &begin_date,
                &end_date,
                target.as_deref(),
                &|| s.check().is_err(),
            )?;
            let out = FfiIncomeStatement {
                begin_date: r.begin,
                end_date: r.end,
                target: r.target,
                income: ffi_section(r.income),
                expenses: ffi_section(r.expenses),
                net_income: ffi_value(r.net_income),
                valuations: ffi_valuations(r.valuations),
            };
            self.hook("report_mapped");
            s.check()?;
            Ok(out)
        })
    }

    /// Net worth at each `interval` end (`month`, `quarter`, `year`) within
    /// `begin_date..=end_date`, and at `end_date` (R-10).
    pub fn net_worth_series(
        &self,
        begin_date: String,
        end_date: String,
        interval: String,
        target: Option<String>,
    ) -> Result<FfiNetWorthSeries, LdgrError> {
        self.with_store(|s| {
            let interval = reports_store::Interval::parse(&interval)?;
            self.hook("report_loaded");
            let r = reports_store::net_worth_series(
                s.conn,
                &begin_date,
                &end_date,
                interval,
                target.as_deref(),
                &|| s.check().is_err(),
            )?;
            let out = FfiNetWorthSeries {
                begin_date: r.begin,
                end_date: r.end,
                interval: r.interval.as_str().to_string(),
                target: r.target,
                points: r
                    .points
                    .into_iter()
                    .map(|p| FfiNetWorthPoint {
                        date: p.date,
                        value: ffi_value(p.value),
                        valuations: ffi_valuations(p.valuations),
                    })
                    .collect(),
            };
            self.hook("report_mapped");
            s.check()?;
            Ok(out)
        })
    }

    /// The earliest transaction's date, for "All time" ranges.
    pub fn first_transaction_date(&self) -> Result<Option<String>, LdgrError> {
        self.with_store(|s| {
            let date = reports_store::first_transaction_date(s.conn)?;
            self.hook("report_mapped");
            s.check()?;
            Ok(date)
        })
    }

    /// Build a plaintext export (R-13) from one snapshot of the ledger: the
    /// file's bytes, or the problems that stop it, with the reconciliation of a
    /// selection. Writes nothing; the app saves the bytes.
    pub fn export_ledger(&self, request: FfiExportRequest) -> Result<FfiExport, LdgrError> {
        use std::sync::atomic::Ordering;
        self.with_store(|s| {
            let epoch = self.export_epoch.load(Ordering::SeqCst);
            let req = ledger_export::ExportRequest {
                format: ledger_export::ExportFormat::parse(&request.format)?,
                begin_date: request.begin_date,
                end_date: request.end_date,
                accounts: request
                    .accounts
                    .into_iter()
                    .map(|a| ledger_export::ExportAccount {
                        account_id: a.account_id,
                        include_subaccounts: a.include_subaccounts,
                    })
                    .collect(),
                export_date: request.export_date,
            };
            self.hook("export_started");
            let stopped =
                || s.check().is_err() || self.export_epoch.load(Ordering::SeqCst) != epoch;
            let result = ledger_export::export_ledger(s.conn, &req, &stopped);
            if self.export_epoch.load(Ordering::SeqCst) != epoch {
                return Err(LdgrError::Cancelled);
            }
            let r = result?;
            let out = FfiExport {
                content: r.content,
                problems: r
                    .problems
                    .into_iter()
                    .map(|p| FfiExportProblem {
                        kind: p.kind.as_str().into(),
                        transaction_id: p.transaction_id,
                        date: p.date,
                        description: p.description,
                        account_id: p.account_id,
                        account_name: p.account_name,
                        commodity: p.commodity,
                    })
                    .collect(),
                notices: r
                    .notices
                    .into_iter()
                    .map(|n| FfiExportNotice {
                        kind: n.kind.as_str().into(),
                        count: n.count,
                    })
                    .collect(),
                reconciliation: r
                    .reconciliation
                    .into_iter()
                    .map(|l| FfiReconciliationLine {
                        account_id: l.account_id,
                        account_name: l.account_name,
                        commodity: l.commodity,
                        opening: l.opening.to_string(),
                        increases: l.increases.to_string(),
                        decreases: l.decreases.to_string(),
                        closing: l.closing.to_string(),
                    })
                    .collect(),
                transactions: r.transactions,
                postings: r.postings,
                first_date: r.first_date,
                last_date: r.last_date,
                counterpart: r.counterpart,
            };
            self.hook("export_mapped");
            // Nothing is returned once a lock or a cancel was requested.
            s.check()?;
            if self.export_epoch.load(Ordering::SeqCst) != epoch {
                return Err(LdgrError::Cancelled);
            }
            Ok(out)
        })
    }

    /// Cancel a running [`Self::export_ledger`] without waiting; it returns
    /// `Cancelled`. A no-op when no export is running.
    pub fn cancel_export(&self) {
        let _ = catch_ldgr_panic(|| {
            self.export_epoch
                .fetch_add(1, std::sync::atomic::Ordering::SeqCst);
        });
    }

    // ── Sync Methods ───────────────────────────────────────────────────────────

    /// Get the current sync status (pending events, conflicts, last sync time).
    pub fn sync_status(&self) -> Result<FfiSyncStatus, LdgrError> {
        self.with_store(|s| {
            Ok(FfiSyncStatus {
                pending_event_count: u64::from(sync_storage::pending_event_count(s.conn)?),
                unresolved_conflict_count: u64::from(sync_storage::unresolved_conflict_count(
                    s.conn,
                )?),
                last_sync_at: sync_storage::get_state(s.conn, "last_sync_at")?,
                device_id: sync_storage::device_id(s.conn)?,
            })
        })
    }

    /// Get all pending (un-synced) sync events.
    pub fn pending_sync_events(&self) -> Result<Vec<FfiSyncEvent>, LdgrError> {
        self.with_store(|s| {
            let events = sync_storage::pending_events(s.conn)?;
            Ok(events.into_iter().map(to_ffi_sync_event).collect())
        })
    }

    /// Mark sync events as synced after successful push to remote.
    pub fn mark_events_synced(&self, event_ids: Vec<String>) -> Result<(), LdgrError> {
        self.write(|tx, _| {
            sync_storage::mark_events_synced(tx, &event_ids)?;
            sync_storage::set_state(tx, "last_sync_at", &chrono::Utc::now().to_rfc3339())?;
            Ok(())
        })
    }

    /// Get all unresolved sync conflicts requiring user review.
    pub fn list_conflicts(&self) -> Result<Vec<FfiSyncConflict>, LdgrError> {
        self.with_store(|s| {
            let conflicts = sync_storage::list_unresolved_conflicts(s.conn)?;
            Ok(conflicts
                .into_iter()
                .map(|c| FfiSyncConflict {
                    id: c.id,
                    entity_type: c.entity_type,
                    entity_id: c.entity_id,
                    local_payload: String::from_utf8_lossy(&c.local_payload).into_owned(),
                    remote_payload: String::from_utf8_lossy(&c.remote_payload).into_owned(),
                    detected_at: c.detected_at,
                })
                .collect())
        })
    }

    /// Resolve a sync conflict by choosing a resolution strategy.
    ///
    /// Resolution must be one of: `keep_local`, `keep_remote`.
    pub fn resolve_conflict(
        &self,
        conflict_id: String,
        resolution: String,
    ) -> Result<(), LdgrError> {
        self.guarded(|| {
            if resolution != "keep_local" && resolution != "keep_remote" {
                return Err(LdgrError::InvalidInput(format!(
                    "invalid resolution: {resolution} (expected: keep_local, keep_remote)"
                )));
            }
            // The core pipeline runs its own SQL transaction.
            self.with_store(|s| {
                if resolution == "keep_remote" {
                    let device_id = sync_storage::device_id(s.conn)?;
                    ldgr_core::sync::pipeline::resolve_conflict_keep_remote_gated(
                        s.conn,
                        &device_id,
                        &conflict_id,
                        &|| commit_gate(s),
                    )?;
                } else {
                    // A single statement: atomic; admitted only if not locked.
                    s.check()?;
                    sync_storage::resolve_conflict(s.conn, &conflict_id, &resolution)?;
                }
                Ok(())
            })
        })
    }

    /// Store sync conflicts detected during merge for later user review.
    pub fn store_conflicts(&self, conflicts: Vec<FfiSyncConflict>) -> Result<(), LdgrError> {
        self.guarded(|| {
            let stored: Vec<sync_storage::StoredConflict> = conflicts
                .into_iter()
                .map(|c| sync_storage::StoredConflict {
                    id: c.id,
                    entity_type: c.entity_type,
                    entity_id: c.entity_id,
                    local_event_id: String::new(),
                    remote_event_id: String::new(),
                    local_payload: c.local_payload.into_bytes(),
                    remote_payload: c.remote_payload.into_bytes(),
                    remote_operation: String::new(),
                    remote_version: 0,
                    detected_at: c.detected_at,
                    resolved: false,
                    resolution: None,
                })
                .collect();
            self.write(|tx, _| {
                sync_storage::store_conflicts(tx, &stored)?;
                Ok(())
            })
        })
    }

    /// Compose all currently-pending sync events into one encrypted batch blob
    /// ready for upload. Returns `null` if there are no pending events.
    ///
    /// Does **not** mark events synced — the caller uploads the ciphertext and
    /// then calls [`Self::mark_events_synced`] with the returned `event_ids`.
    pub fn export_pending_batch(&self) -> Result<Option<FfiExportedBatch>, LdgrError> {
        self.with_store(|s| {
            let session_key = s.vault.export_session_key();
            let device_id = sync_storage::device_id(s.conn)?;
            let exported = ldgr_core::sync::pipeline::export_pending_batch_with_session_key(
                s.conn,
                &device_id,
                &session_key,
            )?;
            Ok(exported.map(|b| FfiExportedBatch {
                batch_id: b.batch_id,
                device_id: b.device_id,
                ciphertext: b.ciphertext,
                event_ids: b.event_ids,
            }))
        })
    }

    /// Apply a downloaded encrypted batch blob against local state.
    ///
    /// Decrypts, three-way merges, applies cleanly-merged events to the
    /// canonical tables, and persists any conflicts for later user review
    /// (retrievable via [`Self::list_conflicts`]). Returns the applied /
    /// conflict / skipped counts. Idempotent: re-ingesting a seen blob is a
    /// no-op. The core pipeline applies the batch in one SQL transaction.
    pub fn ingest_batch(&self, ciphertext: Vec<u8>) -> Result<FfiIngestOutcome, LdgrError> {
        self.with_store(|s| {
            let session_key = s.vault.export_session_key();
            let device_id = sync_storage::device_id(s.conn)?;
            let outcome = ldgr_core::sync::pipeline::ingest_batch_with_session_key_gated(
                s.conn,
                &device_id,
                &session_key,
                &ciphertext,
                &|| commit_gate(s),
            )?;
            Ok(FfiIngestOutcome {
                applied: outcome.applied,
                conflicts: outcome.conflicts,
                skipped: outcome.skipped,
            })
        })
    }
}

/// Validate a transaction's fields, normalize its amounts exactly and check
/// that it balances.
fn new_transaction_input(
    date: String,
    description: String,
    status: &str,
    postings: &[FfiNewPosting],
) -> Result<NewTransaction, LdgrError> {
    validate_date(&date)?;
    let status = parse_transaction_status(status)?;
    let amounts = parse_posting_amounts(postings)?;
    let balance = posting_amounts(postings, &amounts);
    balancing::check_balanced(&balance).map_err(|e| LdgrError::InvalidInput(e.to_string()))?;
    let postings = postings
        .iter()
        .zip(amounts)
        .map(|(p, q)| NewPosting {
            account_id: p.account_id.clone(),
            amount_quantity: q.map(|q| q.to_string()),
            amount_commodity: p.commodity.clone(),
            balance_assertion_quantity: None,
            balance_assertion_commodity: None,
        })
        .collect();
    Ok(NewTransaction {
        date,
        status,
        code: None,
        description,
        comment: None,
        postings,
        tags: Vec::new(),
    })
}

/// Insert a transaction (resolving its accounts to ids) with its outbox
/// event, inside the caller's SQL transaction.
fn insert_transaction(
    tx: &rusqlite::Transaction<'_>,
    mut input: NewTransaction,
) -> Result<String, LdgrError> {
    resolve_accounts(tx, &mut input.postings)?;
    let ctx = next_sync_context(tx)?;
    Ok(transactions::create_transaction_with_sync_in(tx, &input, &ctx)?.id)
}

/// Replace each posting's account reference (an id, or else a name) with the
/// account's id, so postings always store ids.
fn resolve_accounts(conn: &Connection, postings: &mut [NewPosting]) -> Result<(), LdgrError> {
    for p in postings {
        let account = match accounts::get_account(conn, &p.account_id, &ListOptions::default())? {
            Some(a) => a,
            None => accounts::get_account_by_name(conn, &p.account_id)?.ok_or_else(|| {
                LdgrError::NotFound("a posting's account doesn't exist".to_string())
            })?,
        };
        p.account_id = account.id;
    }
    Ok(())
}

fn ffi_version(version: i64) -> Result<u64, LdgrError> {
    u64::try_from(version)
        .map_err(|_| LdgrError::StorageError("stored version is negative".to_string()))
}

fn register_query(q: FfiRegisterQuery) -> Result<register::RegisterQuery, LdgrError> {
    for date in [&q.begin_date, &q.end_date].into_iter().flatten() {
        validate_date(date)?;
    }
    if let (Some(b), Some(e)) = (&q.begin_date, &q.end_date)
        && b > e
    {
        return Err(LdgrError::InvalidInput(
            "the begin date is after the end date".to_string(),
        ));
    }
    Ok(register::RegisterQuery {
        account_ids: q.account_ids,
        include_subaccounts: q.include_subaccounts,
        begin: q.begin_date,
        end: q.end_date,
        statuses: q
            .statuses
            .iter()
            .map(|s| parse_transaction_status(s))
            .collect::<Result<_, _>>()?,
        search: q.search,
        offset: q.offset as usize,
        limit: q.limit as usize,
    })
}

fn expected_version_of(v: u64) -> Result<i64, LdgrError> {
    i64::try_from(v).map_err(|_| LdgrError::Conflict("the item was changed elsewhere".to_string()))
}

fn valid_date(date: String) -> Result<String, LdgrError> {
    validate_date(&date)?;
    Ok(date)
}

fn to_ffi_price(p: prices::StoredPrice) -> Result<FfiPrice, LdgrError> {
    Ok(FfiPrice {
        version: ffi_version(p.version)?,
        id: p.id,
        commodity: p.commodity,
        currency: p.currency,
        price: p.price.to_string(),
        date: p.date,
    })
}

fn ffi_value(v: reports_store::ReportValue) -> FfiReportValue {
    FfiReportValue {
        amounts: ffi_amounts(v.amounts),
        inexact: v.inexact,
        incomplete: v.incomplete,
        incomplete_unknown: v.incomplete_unknown,
        converted: v.converted.map(|q| q.to_string()),
        converted_inexact: v.converted_inexact,
        not_converted: ffi_amounts(v.not_converted),
        partial: v.partial,
    }
}

fn ffi_section(s: reports_store::ReportSection) -> FfiReportSection {
    FfiReportSection {
        kind: s.kind.as_str().to_string(),
        lines: s
            .lines
            .into_iter()
            .map(|l| FfiReportLine {
                depth: u32::try_from(l.depth).unwrap_or(u32::MAX),
                account_type: format_account_type(l.account_type),
                own: ffi_value(l.own),
                total: ffi_value(l.total),
                name: l.name,
                segment: l.segment,
                account_id: l.account_id,
                archived: l.archived,
            })
            .collect(),
        total: ffi_value(s.total),
    }
}

fn ffi_valuations(v: Vec<reports_store::Valuation>) -> Vec<FfiValuation> {
    v.into_iter()
        .map(|v| FfiValuation {
            price: v.price.to_string(),
            commodity: v.commodity,
            target: v.target,
            price_date: v.price_date,
        })
        .collect()
}

fn ffi_amounts(v: Vec<(String, rust_decimal::Decimal)>) -> Vec<FfiAmount> {
    v.into_iter()
        .map(|(commodity, q)| FfiAmount {
            amount: q.to_string(),
            commodity,
        })
        .collect()
}

fn to_ffi_register_row(r: register::RegisterRow) -> Result<FfiRegisterRow, LdgrError> {
    Ok(FfiRegisterRow {
        transaction_version: ffi_version(r.transaction_version)?,
        transaction_id: r.transaction_id,
        date: r.date,
        status: format_transaction_status(r.status),
        description: r.description,
        posting_id: r.posting_id,
        account_id: r.account_id,
        amount_inferred: r.amount.as_ref().is_some_and(|a| a.inferred),
        amount: r.amount.map(|a| FfiAmount {
            amount: a.quantity.to_string(),
            commodity: a.commodity,
        }),
        running_balance: ffi_amounts(r.running_balance),
        account_balance: ffi_amounts(r.account_balance),
        balance_incomplete: r.balance_incomplete,
    })
}

/// Commit admission for core-owned transactions: refuse to commit once a lock
/// was requested (the caller then reports `Cancelled`).
fn commit_gate(s: &Session<'_>) -> Result<(), StorageError> {
    s.owner.hook("before_commit");
    s.check()
        .map_err(|_| StorageError::Conflict("cancelled because the vault was locked".into()))
}

fn session_key_bytes(key: Vec<u8>) -> Result<[u8; 32], LdgrError> {
    // Zeroized on every path, including a wrong length.
    let key = Zeroizing::new(key);
    <[u8; 32]>::try_from(key.as_slice()).map_err(|_| {
        LdgrError::InvalidInput(format!(
            "session key must be exactly 32 bytes, got {}",
            key.len()
        ))
    })
}

// ── Helpers ────────────────────────────────────────────────────────────────────

/// Build a [`SyncContext`] for the next local mutation: the vault's device id
/// plus a freshly-ticked Lamport clock. Used by the `_with_sync` storage
/// variants so every write atomically records an outbox event for sync.
fn next_sync_context(conn: &Connection) -> Result<sync_storage::SyncContext, LdgrError> {
    let device_id = sync_storage::device_id(conn)?;
    let lamport_clock = sync_storage::tick_lamport(conn)?;
    Ok(sync_storage::SyncContext {
        device_id,
        lamport_clock,
    })
}

fn parse_account_type(s: &str) -> Result<AccountType, LdgrError> {
    match s.to_lowercase().as_str() {
        "asset" | "assets" => Ok(AccountType::Asset),
        "liability" | "liabilities" => Ok(AccountType::Liability),
        "income" | "revenue" => Ok(AccountType::Income),
        "expense" | "expenses" => Ok(AccountType::Expense),
        "equity" => Ok(AccountType::Equity),
        _ => Err(LdgrError::InvalidInput(format!(
            "invalid account type: {s} (expected: asset, liability, income, expense, equity)"
        ))),
    }
}

fn format_account_type(t: AccountType) -> String {
    match t {
        AccountType::Asset => "asset",
        AccountType::Liability => "liability",
        AccountType::Income => "income",
        AccountType::Expense => "expense",
        AccountType::Equity => "equity",
    }
    .to_string()
}

fn parse_transaction_status(s: &str) -> Result<TransactionStatus, LdgrError> {
    match s.to_lowercase().as_str() {
        "unmarked" | "" => Ok(TransactionStatus::Unmarked),
        "pending" | "!" => Ok(TransactionStatus::Pending),
        "cleared" | "*" => Ok(TransactionStatus::Cleared),
        _ => Err(LdgrError::InvalidInput(format!(
            "invalid transaction status: {s} (expected: unmarked, pending, cleared)"
        ))),
    }
}

fn format_transaction_status(s: TransactionStatus) -> String {
    match s {
        TransactionStatus::Unmarked => "unmarked",
        TransactionStatus::Pending => "pending",
        TransactionStatus::Cleared => "cleared",
    }
    .to_string()
}

/// A civil date: `YYYY-MM-DD` naming a real calendar day, with no time or
/// time zone, so it never shifts between devices.
fn validate_date(date: &str) -> Result<(), LdgrError> {
    let shaped = date.len() == 10
        && date.bytes().enumerate().all(|(i, b)| match i {
            4 | 7 => b == b'-',
            _ => b.is_ascii_digit(),
        });
    if !shaped || chrono::NaiveDate::parse_from_str(date, "%Y-%m-%d").is_err() {
        return Err(LdgrError::InvalidInput(format!(
            "invalid date: {date} (expected a calendar date as YYYY-MM-DD)"
        )));
    }
    Ok(())
}

fn to_ffi_transaction(txn: transactions::Transaction) -> Result<FfiTransaction, LdgrError> {
    let postings = txn
        .postings
        .into_iter()
        .map(|p| {
            Ok(FfiPosting {
                amount: stored_quantity(&p)?.map(|q| q.to_string()),
                id: p.id,
                account_id: p.account_id,
                commodity: p.amount_commodity,
            })
        })
        .collect::<Result<_, LdgrError>>()?;
    Ok(FfiTransaction {
        version: ffi_version(txn.version)?,
        id: txn.id,
        date: txn.date,
        description: txn.description,
        status: format_transaction_status(txn.status),
        postings,
        note: txn.comment,
        tags: txn
            .tags
            .into_iter()
            .map(|t| FfiTag {
                key: t.key,
                value: t.value,
            })
            .collect(),
    })
}

/// A posting's stored amount, parsed exactly. A stored value that isn't exact
/// decimal text is an error naming the posting, never silently dropped (which
/// would turn it into an inferred amount).
fn stored_quantity(p: &transactions::Posting) -> Result<Option<rust_decimal::Decimal>, LdgrError> {
    p.amount_quantity
        .as_deref()
        .map(|q| {
            quantity::parse_exact(q).map_err(|e| {
                LdgrError::StorageError(format!("posting {} has an invalid amount: {e}", p.id))
            })
        })
        .transpose()
}

/// Write data atomically via temp file + rename.
/// Write `data` to `path` atomically, failing if `path` already exists.
///
/// Writes a uniquely named, synced temp file, then hard-links it into place
/// (which, unlike `rename`, never replaces an existing file) and removes the temp
/// name. Readers see either no file or the complete one.
fn publish_new_file(
    path: &std::path::Path,
    data: &[u8],
    before_link: impl FnOnce() -> Result<(), LdgrError>,
) -> Result<(), LdgrError> {
    use std::io::Write;
    let tmp = path.with_extension(format!("tmp-{}", uuid::Uuid::now_v7().simple()));
    let result = (|| -> Result<(), LdgrError> {
        let mut file = std::fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&tmp)?;
        file.write_all(data)?;
        file.sync_all()?;
        before_link()?;
        match std::fs::hard_link(&tmp, path) {
            Ok(()) => Ok(()),
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => Err(LdgrError::Conflict(
                "vault already exists at this path".to_string(),
            )),
            Err(e) => Err(e.into()),
        }
    })();
    let _ = std::fs::remove_file(&tmp);
    result
}

/// Link a closed, staged store to `dest` without replacing an existing file.
fn publish_store(staged: &std::path::Path, dest: &std::path::Path) -> Result<(), LdgrError> {
    match std::fs::hard_link(staged, dest) {
        Ok(()) => {}
        Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => {
            return Err(LdgrError::Conflict(
                "a working store already exists at this path".to_string(),
            ));
        }
        Err(e) => return Err(e.into()),
    }
    Ok(())
}

/// Whether `a` and `b` both exist and are the same file (OS file identity, not
/// contents). Fails closed: any error means "not provably the same".
fn same_file(a: &std::path::Path, b: &std::path::Path) -> bool {
    same_file::is_same_file(a, b).unwrap_or(false)
}

#[cfg(test)]
type PublishHook = Box<dyn Fn(&std::path::Path)>;

#[cfg(test)]
thread_local! {
    /// Test hook run just before the store is linked into place.
    static BEFORE_STORE_PUBLISH: std::cell::RefCell<Option<PublishHook>> =
        const { std::cell::RefCell::new(None) };
}

/// A lease on the vault directory (`.open.lock`): shared while a store is
/// open; exclusive (taken without waiting) for reset and migration, which
/// delete or replace store files. Released on drop.
struct OpenLease(std::fs::File);

impl OpenLease {
    fn file(dir: &std::path::Path) -> Result<std::fs::File, LdgrError> {
        Ok(std::fs::OpenOptions::new()
            .create(true)
            .truncate(false)
            .write(true)
            .open(dir.join(".open.lock"))?)
    }

    fn shared(dir: &std::path::Path) -> Result<Self, LdgrError> {
        let file = Self::file(dir)?;
        file.lock_shared()?;
        Ok(Self(file))
    }

    fn exclusive_now(dir: &std::path::Path) -> Result<Self, LdgrError> {
        let file = Self::file(dir)?;
        match file.try_lock() {
            Ok(()) => Ok(Self(file)),
            Err(std::fs::TryLockError::WouldBlock) => Err(LdgrError::Conflict(
                "the vault is open elsewhere; lock it everywhere first".to_string(),
            )),
            Err(std::fs::TryLockError::Error(e)) => Err(e.into()),
        }
    }
}

impl Drop for OpenLease {
    fn drop(&mut self) {
        let _ = self.0.unlock();
    }
}

/// Files a reset may delete: the vault and everything an earlier build or an
/// interrupted creation or migration could leave. Never the lock files.
const RESET_FILES: &[&str] = &[
    "vault.ldgr",
    "vault.db",
    "vault.db-wal",
    "vault.db-shm",
    "vault.db-journal",
    "vault.db.creating",
    "vault.db.creating-wal",
    "vault.db.creating-shm",
    "vault.db.creating-journal",
    ".create.pending",
    "vault.db.migrating",
    "vault.db.migrating-wal",
    "vault.db.migrating-shm",
    "vault.db.migrating-journal",
    "vault.db.plaintext.bak",
    "vault.db.plaintext.bak-wal",
    "vault.db.plaintext.bak-shm",
    "vault.db.plaintext.bak-journal",
];

fn legacy_backup_files() -> impl Iterator<Item = &'static str> {
    RESET_FILES
        .iter()
        .copied()
        .filter(|n| n.starts_with("vault.db.plaintext.bak"))
}

/// Whether any part of an earlier build's plaintext backup is left.
fn has_legacy_backup(dir: &std::path::Path) -> bool {
    legacy_backup_files().any(|n| dir.join(n).exists())
}

/// Remove the plaintext copy an earlier build's migration kept (R-03).
fn remove_legacy_backup(dir: &std::path::Path) {
    for name in legacy_backup_files() {
        let _ = std::fs::remove_file(dir.join(name));
    }
}

/// Refuse Argon2 parameters above what this device should attempt before the
/// header is authenticated (ADR-013 §4, provisional).
fn check_kdf_ceiling(params: &Argon2Params) -> Result<(), LdgrError> {
    let max_memory_kib = if cfg!(target_os = "ios") {
        256 * 1024
    } else {
        1024 * 1024
    };
    if params.memory_cost_kib > max_memory_kib || params.iterations > 10 || params.parallelism > 8 {
        return Err(LdgrError::CryptoError(
            "the vault's key-derivation settings are beyond what this device allows".to_string(),
        ));
    }
    Ok(())
}

/// Check a candidate master password against the policy (R-01; ADR-013 §4,
/// provisional): at least 12 characters and a zxcvbn score of 3 or more, with
/// the vault name counting against it.
pub fn check_passphrase(password: String, vault_name: String) -> FfiPassphraseCheck {
    let password = Zeroizing::new(password);
    catch_ldgr_panic(|| {
        let c = crypto::passphrase::check_passphrase(&password, &vault_name);
        FfiPassphraseCheck {
            length: u32::try_from(c.length).unwrap_or(u32::MAX),
            score: c.score,
            acceptable: c.acceptable,
            warning: c.warning,
            suggestions: c.suggestions,
        }
    })
    .unwrap_or(FfiPassphraseCheck {
        length: 0,
        score: 0,
        acceptable: false,
        warning: None,
        suggestions: Vec::new(),
    })
}

/// Exclusive, cross-process lock on vault creation in one directory.
struct CreationLock(std::fs::File);

impl CreationLock {
    fn acquire(dir: &std::path::Path) -> Result<Self, LdgrError> {
        let file = std::fs::OpenOptions::new()
            .create(true)
            .truncate(false)
            .write(true)
            .open(dir.join(".create.lock"))?;
        file.lock()?;
        Ok(Self(file))
    }
}

impl Drop for CreationLock {
    fn drop(&mut self) {
        let _ = self.0.unlock();
    }
}

// ── Storage → Accounting Type Conversion ───────────────────────────────────────

fn to_ffi_sync_event(e: sync_storage::StoredSyncEvent) -> FfiSyncEvent {
    FfiSyncEvent {
        id: e.id,
        device_id: e.device_id,
        entity_type: e.entity_type,
        entity_id: e.entity_id,
        operation: e.operation,
        lamport_clock: e.lamport_clock,
        synced: e.synced,
    }
}

/// Test conveniences: unlock-type calls with the current generation.
#[cfg(test)]
impl LdgrVault {
    /// Both creation steps, without the password policy (tests use short
    /// passwords). Returns the recovery key.
    fn create_vault_now(&self, password: String, name: String) -> Result<String, LdgrError> {
        let generation = self.lock_generation();
        let pending = self.admitted(|| {
            self.check_unlock(generation)?;
            self.begin_inner(&password, &name, generation)
        })?;
        self.confirm_vault_creation(pending.attempt, pending.recovery_key.clone(), generation)?;
        Ok(pending.recovery_key)
    }
    fn open_now(&self, password: String) -> Result<(), LdgrError> {
        self.open(password, self.lock_generation())
    }
    /// Stand-in for second-device adoption (#380): explicitly create this
    /// device's empty store for the copied header, then open it. Opening never
    /// creates a store on its own.
    fn open_as_second_device_now(&self, key: Vec<u8>) -> Result<(), LdgrError> {
        if !self.db_path.exists() {
            let bytes = session_key_bytes(key.clone())?;
            let conn = open_encrypted_db(&self.db_path, &bytes)?;
            schema::initialize(&conn)?;
        }
        self.open_with_session_key_now(key)
    }
    fn open_with_session_key_now(&self, key: Vec<u8>) -> Result<(), LdgrError> {
        self.open_with_session_key(key, self.lock_generation())
    }
    fn migrate_now(&self, password: String) -> Result<(), LdgrError> {
        self.migrate(password, self.lock_generation())
    }
    #[allow(dead_code)]
    fn migrate_with_session_key_now(&self, key: Vec<u8>) -> Result<(), LdgrError> {
        self.migrate_with_session_key(key, self.lock_generation())
    }
}

#[cfg(test)]
mod tests {
    fn no_notes() -> super::FfiTransactionNotes {
        super::FfiTransactionNotes {
            note: None,
            tags: Vec::new(),
        }
    }

    use super::*;

    #[test]
    fn parse_account_types() {
        assert!(parse_account_type("asset").is_ok());
        assert!(parse_account_type("Asset").is_ok());
        assert!(parse_account_type("ASSETS").is_ok());
        assert!(parse_account_type("liability").is_ok());
        assert!(parse_account_type("income").is_ok());
        assert!(parse_account_type("expense").is_ok());
        assert!(parse_account_type("equity").is_ok());
        assert!(parse_account_type("invalid").is_err());
    }

    #[test]
    fn parse_transaction_statuses() {
        assert!(parse_transaction_status("unmarked").is_ok());
        assert!(parse_transaction_status("pending").is_ok());
        assert!(parse_transaction_status("cleared").is_ok());
        assert!(parse_transaction_status("*").is_ok());
        assert!(parse_transaction_status("!").is_ok());
        assert!(parse_transaction_status("").is_ok());
        assert!(parse_transaction_status("invalid").is_err());
    }

    #[test]
    fn validate_dates() {
        assert!(validate_date("2024-01-15").is_ok());
        assert!(validate_date("2024-12-31").is_ok());
        assert!(validate_date("not-a-date").is_err());
        assert!(validate_date("2024/01/15").is_err());
        assert!(validate_date("24-01-15").is_err());
    }

    #[test]
    fn smoke_test_vault_lifecycle() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().to_string_lossy().to_string();

        let vault = LdgrVault::new(path).unwrap();
        assert!(!vault.is_unlocked());

        // Create vault
        let recovery_key = vault
            .create_vault_now("test-pw".to_string(), "Test Vault".to_string())
            .unwrap();
        assert!(
            !recovery_key.is_empty(),
            "expected `recovery_key` to be non-empty"
        );
        assert!(vault.is_unlocked());
        assert_eq!(vault.vault_name().unwrap(), "Test Vault");

        // Add account
        let acct_id = vault
            .add_account(
                "Assets:Checking".to_string(),
                "asset".to_string(),
                Some("USD".to_string()),
            )
            .unwrap();
        assert!(!acct_id.is_empty(), "expected `acct_id` to be non-empty");

        let acct_id2 = vault
            .add_account(
                "Expenses:Food".to_string(),
                "expense".to_string(),
                Some("USD".to_string()),
            )
            .unwrap();

        // List accounts
        let accts = vault.list_accounts(true).unwrap();
        assert_eq!(accts.len(), 2);

        // Add transaction
        let tx_id = vault
            .add_transaction(
                "2024-06-15".to_string(),
                "Grocery store".to_string(),
                "cleared".to_string(),
                vec![
                    FfiNewPosting {
                        id: None,
                        account_id: acct_id.clone(),
                        amount: Some("-50.00".to_string()),
                        commodity: Some("USD".to_string()),
                    },
                    FfiNewPosting {
                        id: None,
                        account_id: acct_id2.clone(),
                        amount: Some("50.00".to_string()),
                        commodity: Some("USD".to_string()),
                    },
                ],
                no_notes(),
            )
            .unwrap();
        assert!(!tx_id.is_empty(), "expected `tx_id` to be non-empty");

        // List transactions
        let txns = vault.list_transactions().unwrap();
        assert_eq!(txns.len(), 1);
        assert_eq!(txns[0].description, "Grocery store");

        // Query the balance sheet
        let sheet = vault.balance_sheet("2099-12-31".into(), None).unwrap();
        assert!(!sheet.net_worth.amounts.is_empty());

        // Close and reopen
        vault.close();
        assert!(!vault.is_unlocked());
        assert!(vault.vault_name().is_err());

        vault.open_now("test-pw".to_string()).unwrap();
        assert!(vault.is_unlocked());
        assert_eq!(vault.vault_name().unwrap(), "Test Vault");

        // Data persisted
        let txns = vault.list_transactions().unwrap();
        assert_eq!(txns.len(), 1);
    }

    #[test]
    fn import_journal_creates_accounts_and_transactions() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().to_string_lossy().to_string();

        let vault = LdgrVault::new(path).unwrap();
        vault
            .create_vault_now("pw".to_string(), "Import".to_string())
            .unwrap();

        let source = "2024-01-01 Opening\n    Assets:Checking   $100.00\n    Equity:Opening\n\n\
                      2024-01-02 * Coffee\n    Expenses:Food    $4.50\n    Assets:Checking\n";
        let summary = vault.import_journal(source.to_string()).unwrap();

        assert_eq!(summary.transactions_imported, 2);
        assert_eq!(summary.accounts_created, 3);
        assert_eq!(vault.list_accounts(true).unwrap().len(), 3);
        assert_eq!(vault.list_transactions().unwrap().len(), 2);
    }

    #[test]
    fn import_journal_rejects_invalid_source() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().to_string_lossy().to_string();

        let vault = LdgrVault::new(path).unwrap();
        vault
            .create_vault_now("pw".to_string(), "Import".to_string())
            .unwrap();

        // `include` is an unsupported directive → parse error, nothing imported.
        let err = vault
            .import_journal("include other.journal\n".to_string())
            .unwrap_err();
        assert!(matches!(err, LdgrError::InvalidInput(_)));
        assert_eq!(vault.list_transactions().unwrap().len(), 0);
        assert_eq!(vault.list_accounts(true).unwrap().len(), 0);
    }

    #[test]
    fn import_journal_requires_unlocked_vault() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().to_string_lossy().to_string();

        let vault = LdgrVault::new(path).unwrap();
        let err = vault
            .import_journal("2024-01-01 x\n    A  1\n    B\n".to_string())
            .unwrap_err();
        assert!(matches!(err, LdgrError::VaultLocked));
    }

    #[test]
    fn wrong_password_returns_invalid_password() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().to_string_lossy().to_string();

        let vault = LdgrVault::new(path.clone()).unwrap();
        vault
            .create_vault_now("correct".to_string(), "Test".to_string())
            .unwrap();
        vault.close();

        let vault2 = LdgrVault::new(path).unwrap();
        let err = vault2.open_now("wrong".to_string()).unwrap_err();
        assert!(matches!(err, LdgrError::InvalidPassword));
    }

    #[test]
    fn operations_on_locked_vault_fail() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().to_string_lossy().to_string();

        let vault = LdgrVault::new(path).unwrap();
        assert!(vault.list_accounts(true).is_err());
        assert!(vault.vault_name().is_err());
    }

    #[test]
    fn export_session_key_requires_unlocked() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().to_string_lossy().to_string();

        let vault = LdgrVault::new(path).unwrap();
        let err = vault.export_session_key().unwrap_err();
        assert!(matches!(err, LdgrError::VaultLocked));
    }

    #[test]
    fn session_key_roundtrip() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().to_string_lossy().to_string();

        let vault = LdgrVault::new(path.clone()).unwrap();
        vault
            .create_vault_now("test-pw".to_string(), "Session Test".to_string())
            .unwrap();

        // Export session key while unlocked
        let key = vault.export_session_key().unwrap();
        assert_eq!(key.len(), 32);

        // Add an account so we can verify data survives
        vault
            .add_account(
                "Assets:Cash".to_string(),
                "asset".to_string(),
                Some("USD".to_string()),
            )
            .unwrap();

        // Close and reopen with session key
        vault.close();
        assert!(!vault.is_unlocked());

        vault.open_with_session_key_now(key).unwrap();
        assert!(vault.is_unlocked());
        assert_eq!(vault.vault_name().unwrap(), "Session Test");

        // Data persisted
        let accts = vault.list_accounts(true).unwrap();
        assert_eq!(accts.len(), 1);
        assert_eq!(accts[0].name, "Assets:Cash");
    }

    #[test]
    fn session_key_wrong_length_rejected() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().to_string_lossy().to_string();

        let vault = LdgrVault::new(path).unwrap();
        vault
            .create_vault_now("pw".to_string(), "Test".to_string())
            .unwrap();
        vault.close();

        let err = vault.open_with_session_key_now(vec![0u8; 16]).unwrap_err();
        assert!(matches!(err, LdgrError::InvalidInput(_)));
    }

    #[test]
    fn session_key_wrong_key_fails() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().to_string_lossy().to_string();

        let vault = LdgrVault::new(path).unwrap();
        vault
            .create_vault_now("pw".to_string(), "Test".to_string())
            .unwrap();
        vault.close();

        let err = vault.open_with_session_key_now(vec![0xAB; 32]).unwrap_err();
        // Wrong key produces either CryptoError (decryption failed) or
        // InvalidPassword (unwrap failed) depending on how the core surfaces it.
        assert!(
            matches!(err, LdgrError::CryptoError(_) | LdgrError::InvalidPassword),
            "expected CryptoError or InvalidPassword, got: {err:?}"
        );
    }

    /// Helper: build a vault, add two accounts + one transaction, and return
    /// the handle plus the directory (kept alive by the caller).
    fn vault_with_one_txn(dir: &std::path::Path) -> LdgrVault {
        let path = dir.to_string_lossy().to_string();
        let vault = LdgrVault::new(path).unwrap();
        vault
            .create_vault_now("test-pw".to_string(), "Device A".to_string())
            .unwrap();

        let checking = vault
            .add_account(
                "Assets:Checking".to_string(),
                "asset".to_string(),
                Some("USD".to_string()),
            )
            .unwrap();
        let food = vault
            .add_account(
                "Expenses:Food".to_string(),
                "expense".to_string(),
                Some("USD".to_string()),
            )
            .unwrap();
        vault
            .add_transaction(
                "2024-06-15".to_string(),
                "Grocery store".to_string(),
                "cleared".to_string(),
                vec![
                    FfiNewPosting {
                        id: None,
                        account_id: checking,
                        amount: Some("-50.00".to_string()),
                        commodity: Some("USD".to_string()),
                    },
                    FfiNewPosting {
                        id: None,
                        account_id: food,
                        amount: Some("50.00".to_string()),
                        commodity: Some("USD".to_string()),
                    },
                ],
                no_notes(),
            )
            .unwrap();
        vault
    }

    #[test]
    fn export_batch_then_ingest_into_second_device() {
        // Device A: a fully-populated vault with pending sync events.
        let dir_a = tempfile::tempdir().unwrap();
        let vault_a = vault_with_one_txn(dir_a.path());

        // Device B: a *second* device of the SAME vault. It shares A's vault
        // key (same `vault.ldgr`) but has its own fresh, empty database — so it
        // gets a distinct device id and starts with no data, exactly like a
        // newly-enrolled device that has not yet synced.
        let session_key = vault_a.export_session_key().unwrap();
        let dir_b = tempfile::tempdir().unwrap();
        std::fs::copy(
            dir_a.path().join("vault.ldgr"),
            dir_b.path().join("vault.ldgr"),
        )
        .unwrap();
        let vault_b = LdgrVault::new(dir_b.path().to_string_lossy().to_string()).unwrap();
        vault_b.open_as_second_device_now(session_key).unwrap();

        // Sanity: B starts empty and the two devices differ.
        assert!(vault_b.list_transactions().unwrap().is_empty());
        assert!(vault_b.list_accounts(true).unwrap().is_empty());
        assert_ne!(
            vault_a.sync_status().unwrap().device_id,
            vault_b.sync_status().unwrap().device_id,
            "the two devices must have distinct device ids"
        );

        // A composes its pending events into an encrypted blob.
        let batch = vault_a
            .export_pending_batch()
            .unwrap()
            .expect("device A has pending events to export");
        assert!(
            !batch.ciphertext.is_empty(),
            "expected `batch.ciphertext` to be non-empty"
        );
        assert!(
            !batch.event_ids.is_empty(),
            "expected `batch.event_ids` to be non-empty"
        );
        assert_eq!(batch.device_id, vault_a.sync_status().unwrap().device_id);

        // B ingests the blob and applies the events.
        let outcome = vault_b.ingest_batch(batch.ciphertext.clone()).unwrap();
        assert!(outcome.applied > 0, "expected applied > 0, got {outcome:?}");
        assert_eq!(outcome.conflicts, 0);

        // The transaction and accounts now exist on device B.
        let txns = vault_b.list_transactions().unwrap();
        assert_eq!(txns.len(), 1, "transaction should be present on device B");
        assert_eq!(txns[0].description, "Grocery store");
        let accts = vault_b.list_accounts(true).unwrap();
        assert_eq!(
            accts.len(),
            2,
            "both accounts should be present on device B"
        );

        // Re-ingesting the same blob is a no-op (idempotent).
        let again = vault_b.ingest_batch(batch.ciphertext).unwrap();
        assert_eq!(again.applied, 0);
        assert_eq!(again.conflicts, 0);
        assert_eq!(vault_b.list_transactions().unwrap().len(), 1);
    }

    #[test]
    fn export_pending_batch_empty_when_no_pending_events() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().to_string_lossy().to_string();
        let vault = LdgrVault::new(path).unwrap();
        vault
            .create_vault_now("pw".to_string(), "Empty".to_string())
            .unwrap();

        // Mark everything synced so the outbox is empty.
        let pending = vault.pending_sync_events().unwrap();
        let ids: Vec<String> = pending.into_iter().map(|e| e.id).collect();
        if !ids.is_empty() {
            vault.mark_events_synced(ids).unwrap();
        }

        assert!(vault.export_pending_batch().unwrap().is_none());
    }

    #[test]
    fn export_and_ingest_require_unlocked() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().to_string_lossy().to_string();
        let vault = LdgrVault::new(path).unwrap();

        assert!(matches!(
            vault.export_pending_batch().unwrap_err(),
            LdgrError::VaultLocked
        ));
        assert!(matches!(
            vault.ingest_batch(vec![1, 2, 3]).unwrap_err(),
            LdgrError::VaultLocked
        ));
    }

    // ---- Issue #315: at-rest encryption + migration ----

    const SQLITE_MAGIC: &[u8; 16] = b"SQLite format 3\0";

    fn bytes_contain(haystack: &[u8], needle: &[u8]) -> bool {
        haystack.windows(needle.len()).any(|w| w == needle)
    }

    #[test]
    fn sqlcipher_is_linked_and_keyed() {
        let dir = tempfile::tempdir().unwrap();
        let conn = open_encrypted_db(&dir.path().join("vault.db"), &[7u8; 32]).unwrap();
        ensure_sqlcipher(&conn).unwrap();
        ensure_keyed(&conn, "main").unwrap();
        let provider: String = conn
            .query_row("PRAGMA cipher_provider", [], |r| r.get(0))
            .unwrap();
        // Shipped Apple builds (`-p ldgr-ffi`) use CommonCrypto; elsewhere, or in
        // whole-workspace builds unified with ldgr-cli, vendored OpenSSL.
        if cfg!(target_vendor = "apple") {
            assert!(
                provider == "commoncrypto" || provider == "openssl",
                "unexpected provider {provider}"
            );
        } else {
            assert_eq!(provider, "openssl");
        }
    }

    #[test]
    fn unkeyed_connection_is_rejected() {
        let dir = tempfile::tempdir().unwrap();
        let conn = Connection::open(dir.path().join("plain.db")).unwrap();
        ensure_sqlcipher(&conn).unwrap();
        assert!(matches!(
            ensure_keyed(&conn, "main"),
            Err(LdgrError::StorageError(_))
        ));
    }

    #[test]
    fn failed_store_creation_leaves_no_vault_header() {
        let dir = tempfile::tempdir().unwrap();
        // A directory at the staging path makes the store build fail.
        std::fs::create_dir(dir.path().join("vault.db.creating")).unwrap();
        let vault = LdgrVault::new(dir.path().to_string_lossy().to_string()).unwrap();
        assert!(
            vault
                .create_vault_now("pw".to_string(), "Ledger".to_string())
                .is_err()
        );
        assert!(!dir.path().join("vault.ldgr").exists());
        assert!(!dir.path().join("vault.db").exists());

        // Once the obstacle is gone, a retry succeeds.
        std::fs::remove_dir(dir.path().join("vault.db.creating")).unwrap();
        vault
            .create_vault_now("pw".to_string(), "Ledger".to_string())
            .unwrap();
        assert!(dir.path().join("vault.ldgr").exists());
        assert!(!dir.path().join("vault.db.creating").exists());
        assert!(!dir.path().join(".create.pending").exists());
        // The vault stays usable through the reopened connection.
        vault
            .add_account("Assets:Cash".to_string(), "asset".to_string(), None)
            .unwrap();
    }

    #[test]
    fn marker_with_a_different_store_is_not_overwritten() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(dir.path().join(".create.pending"), b"").unwrap();
        std::fs::write(dir.path().join("vault.db.creating"), b"ours").unwrap();
        std::fs::write(dir.path().join("vault.db"), b"theirs").unwrap();
        let vault = LdgrVault::new(dir.path().to_string_lossy().to_string()).unwrap();
        let err = vault
            .create_vault_now("pw".to_string(), "Ledger".to_string())
            .unwrap_err();
        assert!(matches!(err, LdgrError::Conflict(_)), "{err:?}");
        assert_eq!(
            std::fs::read(dir.path().join("vault.db")).unwrap(),
            b"theirs"
        );
    }

    #[test]
    fn byte_identical_copy_is_not_treated_as_ours() {
        let dir = tempfile::tempdir().unwrap();
        // A marker plus an independent copy with identical bytes is not proof of
        // ownership; only the same file (a hard link) is.
        std::fs::write(dir.path().join(".create.pending"), b"").unwrap();
        std::fs::write(dir.path().join("vault.db.creating"), b"same bytes").unwrap();
        std::fs::write(dir.path().join("vault.db"), b"same bytes").unwrap();
        let vault = LdgrVault::new(dir.path().to_string_lossy().to_string()).unwrap();
        let err = vault
            .create_vault_now("pw".to_string(), "Ledger".to_string())
            .unwrap_err();
        assert!(matches!(err, LdgrError::Conflict(_)), "{err:?}");
        assert_eq!(
            std::fs::read(dir.path().join("vault.db")).unwrap(),
            b"same bytes"
        );
    }

    #[test]
    fn store_without_header_is_not_overwritten() {
        let dir = tempfile::tempdir().unwrap();
        let foreign = dir.path().join("vault.db");
        std::fs::write(&foreign, b"someone else's data").unwrap();
        let vault = LdgrVault::new(dir.path().to_string_lossy().to_string()).unwrap();
        let err = vault
            .create_vault_now("pw".to_string(), "Ledger".to_string())
            .unwrap_err();
        assert!(matches!(err, LdgrError::Conflict(_)), "{err:?}");
        assert_eq!(std::fs::read(&foreign).unwrap(), b"someone else's data");
        assert!(!dir.path().join("vault.ldgr").exists());
    }

    #[test]
    fn interrupted_creation_is_recovered_on_retry() {
        let dir = tempfile::tempdir().unwrap();
        // Simulate a crash after the store was published but before the header:
        // marker + store present, no header.
        std::fs::write(dir.path().join(".create.pending"), b"").unwrap();
        std::fs::write(dir.path().join("vault.db.creating"), b"unopenable leftover").unwrap();
        std::fs::hard_link(
            dir.path().join("vault.db.creating"),
            dir.path().join("vault.db"),
        )
        .unwrap();
        let vault = LdgrVault::new(dir.path().to_string_lossy().to_string()).unwrap();
        vault
            .create_vault_now("pw".to_string(), "Ledger".to_string())
            .unwrap();
        vault.close();
        assert!(!dir.path().join(".create.pending").exists());
        assert!(!dir.path().join("vault.db.creating").exists());
        vault.open_now("pw".to_string()).unwrap();
        assert_eq!(vault.vault_name().unwrap(), "Ledger");
    }

    #[test]
    fn foreign_store_appearing_before_publication_survives() {
        let dir = tempfile::tempdir().unwrap();
        BEFORE_STORE_PUBLISH.with(|hook| {
            *hook.borrow_mut() = Some(Box::new(|db: &std::path::Path| {
                std::fs::write(db, b"someone else's data").unwrap();
            }));
        });
        let vault = LdgrVault::new(dir.path().to_string_lossy().to_string()).unwrap();
        let result = vault.create_vault_now("pw".to_string(), "Ledger".to_string());
        BEFORE_STORE_PUBLISH.with(|hook| *hook.borrow_mut() = None);
        assert!(matches!(result, Err(LdgrError::Conflict(_))), "{result:?}");
        assert_eq!(
            std::fs::read(dir.path().join("vault.db")).unwrap(),
            b"someone else's data"
        );
        assert!(!dir.path().join("vault.ldgr").exists());
        assert!(!dir.path().join("vault.db.creating").exists());
        assert!(!dir.path().join(".create.pending").exists());
    }

    #[test]
    fn unlock_racing_creation_sees_the_finished_store() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().to_string_lossy().to_string();
        let opener = {
            let path = path.clone();
            std::thread::spawn(move || {
                let vault = LdgrVault::new(path).unwrap();
                // Poll until the header appears; before that, unlock must fail
                // without creating a store of its own.
                loop {
                    match vault.open_now("pw".to_string()) {
                        Ok(()) => return vault,
                        Err(LdgrError::NotFound(_)) => std::thread::yield_now(),
                        Err(e) => panic!("unexpected error while racing creation: {e:?}"),
                    }
                }
            })
        };
        let creator = LdgrVault::new(path).unwrap();
        creator
            .create_vault_now("pw".to_string(), "Ledger".to_string())
            .unwrap();
        let opened = opener.join().unwrap();
        // Both handles use the same store: a write through one is visible to the other.
        opened
            .add_account(
                "Assets:Cash".to_string(),
                "asset".to_string(),
                Some("USD".to_string()),
            )
            .unwrap();
        let names: Vec<_> = creator
            .list_accounts(true)
            .unwrap()
            .into_iter()
            .map(|a| a.name)
            .collect();
        assert!(names.contains(&"Assets:Cash".to_string()), "{names:?}");
    }

    #[test]
    fn concurrent_creation_yields_one_openable_vault() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().to_string_lossy().to_string();
        let results: Vec<_> = (0..4)
            .map(|i| {
                let path = path.clone();
                std::thread::spawn(move || {
                    let vault = LdgrVault::new(path).unwrap();
                    vault
                        .create_vault_now(format!("pw-{i}"), "Ledger".to_string())
                        .map(|_| i)
                })
            })
            .collect::<Vec<_>>()
            .into_iter()
            .map(|h| h.join().unwrap())
            .collect();
        let winners: Vec<_> = results.iter().filter_map(|r| r.as_ref().ok()).collect();
        assert_eq!(winners.len(), 1, "{results:?}");
        for r in &results {
            if let Err(e) = r {
                assert!(matches!(e, LdgrError::Conflict(_)), "{e:?}");
            }
        }
        // The published header and store belong together.
        let vault = LdgrVault::new(path).unwrap();
        vault.open_now(format!("pw-{}", winners[0])).unwrap();
        assert_eq!(vault.vault_name().unwrap(), "Ledger");
    }

    #[test]
    fn working_store_is_encrypted_at_rest() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().to_string_lossy().to_string();

        let vault = LdgrVault::new(path).unwrap();
        vault
            .create_vault_now("pw".to_string(), "Secret Ledger".to_string())
            .unwrap();
        vault
            .add_account(
                "Assets:SecretBank".to_string(),
                "asset".to_string(),
                Some("USD".to_string()),
            )
            .unwrap();
        vault.close();

        // The on-disk working store must be SQLCipher-encrypted: no plaintext
        // SQLite header, and no ledger identifiers visible in the clear.
        let on_disk = std::fs::read(dir.path().join("vault.db")).unwrap();
        assert_ne!(&on_disk[..16], SQLITE_MAGIC, "vault.db must be encrypted");
        assert!(!bytes_contain(&on_disk, b"Assets:SecretBank"));
        assert!(!bytes_contain(&on_disk, b"sqlite_master"));

        // A freshly created (already encrypted) vault does not need migration.
        assert!(!vault.needs_migration().unwrap());
    }

    #[test]
    fn migrate_plaintext_store_to_encrypted() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().to_string_lossy().to_string();
        let db_path = dir.path().join("vault.db");

        // Create a real (encrypted) vault, then simulate a legacy build by
        // replacing vault.db with a plaintext SQLite database.
        let vault = LdgrVault::new(path).unwrap();
        vault
            .create_vault_now("pw".to_string(), "Legacy".to_string())
            .unwrap();
        vault.close();
        std::fs::remove_file(&db_path).unwrap();
        {
            let conn = rusqlite::Connection::open(&db_path).unwrap();
            schema::initialize(&conn).unwrap();
            conn.execute_batch(
                "CREATE TABLE t_probe (id INTEGER); INSERT INTO t_probe VALUES (1),(2);",
            )
            .unwrap();
        }
        // Confirm it is plaintext before migrating.
        assert_eq!(&std::fs::read(&db_path).unwrap()[..16], SQLITE_MAGIC);
        assert!(vault.needs_migration().unwrap());

        // Explicit migration (mirrors CLI `ldgr migrate`), then open.
        vault.migrate_now("pw".to_string()).unwrap();
        assert!(!vault.needs_migration().unwrap());
        assert!(dir.path().join("vault.db.plaintext.bak").exists());
        assert!(!dir.path().join("vault.db.migrating").exists());

        // Store is now encrypted and the seeded data survived.
        let on_disk = std::fs::read(&db_path).unwrap();
        assert_ne!(&on_disk[..16], SQLITE_MAGIC);
        assert!(!bytes_contain(&on_disk, b"t_probe"));

        vault.open_now("pw".to_string()).unwrap();
        assert!(vault.is_unlocked());
        vault.close();
    }

    #[test]
    fn migrate_rejects_wrong_password() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().to_string_lossy().to_string();
        let db_path = dir.path().join("vault.db");

        let vault = LdgrVault::new(path).unwrap();
        vault
            .create_vault_now("correct".to_string(), "Legacy".to_string())
            .unwrap();
        vault.close();
        std::fs::remove_file(&db_path).unwrap();
        {
            let conn = rusqlite::Connection::open(&db_path).unwrap();
            schema::initialize(&conn).unwrap();
        }

        // A wrong password must fail before any file is swapped; the plaintext
        // store is left intact (still needs migration).
        assert!(vault.migrate_now("wrong".to_string()).is_err());
        assert!(vault.needs_migration().unwrap());
        assert!(!dir.path().join("vault.db.plaintext.bak").exists());
    }

    // ── #362: lifecycle, cancellation, panic safety, exact amounts ─────────────

    use std::sync::{Arc, mpsc};
    use std::time::Duration;

    const WAIT: Duration = Duration::from_secs(60);

    fn unlocked_vault() -> (tempfile::TempDir, Arc<LdgrVault>) {
        let dir = tempfile::tempdir().unwrap();
        let vault = Arc::new(LdgrVault::new(dir.path().to_string_lossy().into()).unwrap());
        vault
            .create_vault_now("pw".into(), "Ledger".into())
            .unwrap();
        assert!(vault.is_unlocked());
        (dir, vault)
    }

    /// Pause the thread that reaches hook `name`: it signals `reached`, then
    /// waits for `resume`.
    fn pause_at(vault: &LdgrVault, name: &'static str) -> (mpsc::Receiver<()>, mpsc::Sender<()>) {
        let (reached_tx, reached_rx) = mpsc::channel();
        let (resume_tx, resume_rx) = mpsc::channel::<()>();
        let resume_rx = Mutex::new(resume_rx);
        vault.set_hook(name, move || {
            let _ = reached_tx.send(());
            let _ = resume_rx.lock().unwrap().recv_timeout(WAIT);
        });
        (reached_rx, resume_tx)
    }

    fn with_conn<T>(vault: &LdgrVault, f: impl FnOnce(&Connection) -> T) -> T {
        let state = vault.lock_state();
        let VaultState::Unlocked { conn, .. } = &*state else {
            panic!("vault is locked");
        };
        f(conn)
    }

    /// An account's own balance on the balance sheet at the end of time, as
    /// displayed (`"<amount> <commodity>"`, first commodity).
    fn own_balance(vault: &LdgrVault, account_id: &str) -> Option<String> {
        let sheet = vault.balance_sheet("9999-12-31".into(), None).unwrap();
        [sheet.assets, sheet.liabilities, sheet.equity]
            .into_iter()
            .flat_map(|s| s.lines)
            .find(|l| l.account_id.as_deref() == Some(account_id))
            .and_then(|l| l.own.amounts.into_iter().next())
            .map(|a| format!("{} {}", a.amount, a.commodity))
    }

    fn two_accounts(vault: &LdgrVault) -> (String, String) {
        let a = vault
            .add_account("Assets:Cash".into(), "asset".into(), Some("USD".into()))
            .unwrap();
        let e = vault
            .add_account("Equity:Opening".into(), "equity".into(), Some("USD".into()))
            .unwrap();
        (a, e)
    }

    fn posting(account: &str, amount: &str) -> FfiNewPosting {
        FfiNewPosting {
            id: None,
            account_id: account.into(),
            amount: Some(amount.into()),
            commodity: Some("USD".into()),
        }
    }

    #[test]
    fn unlock_queued_behind_a_lock_is_refused() {
        let (_dir, vault) = unlocked_vault();
        vault.close();
        let queued_at = vault.lock_generation();
        let ticket = vault.request_lock();
        vault.finish_lock(ticket);
        assert!(matches!(
            vault.open("pw".into(), queued_at),
            Err(LdgrError::Cancelled)
        ));
        assert!(!vault.is_unlocked());
        vault.open_now("pw".into()).unwrap();
        assert!(vault.is_unlocked());
    }

    #[test]
    fn lock_during_unlock_wins() {
        let (_dir, vault) = unlocked_vault();
        vault.close();
        let (reached, resume) = pause_at(&vault, "after_kdf");
        let v = Arc::clone(&vault);
        let unlock = std::thread::spawn(move || v.open_now("pw".into()));
        reached.recv_timeout(WAIT).unwrap();
        let ticket = vault.request_lock();
        resume.send(()).unwrap();
        assert!(matches!(unlock.join().unwrap(), Err(LdgrError::Cancelled)));
        vault.finish_lock(ticket);
        assert!(!vault.is_unlocked());
        assert!(matches!(
            vault.list_accounts(true),
            Err(LdgrError::VaultLocked)
        ));
    }

    #[test]
    fn lock_request_does_not_wait_and_cancels_between_statements() {
        let (_dir, vault) = unlocked_vault();
        let (reached, resume) = pause_at(&vault, "report_loaded");
        let v = Arc::clone(&vault);
        let report =
            std::thread::spawn(move || v.balance_sheet("2099-12-31".into(), None).map(|_| ()));
        reached.recv_timeout(WAIT).unwrap();
        // The report holds the store; requesting the lock must not wait.
        let ticket = vault.request_lock();
        assert!(!vault.is_unlocked());
        resume.send(()).unwrap();
        assert!(matches!(report.join().unwrap(), Err(LdgrError::Cancelled)));
        vault.finish_lock(ticket);
        assert!(matches!(vault.vault_name(), Err(LdgrError::VaultLocked)));
    }

    #[test]
    fn finishing_a_lock_spares_a_newer_session() {
        let (_dir, vault) = unlocked_vault();
        let ticket = vault.request_lock();
        vault.open_now("pw".into()).unwrap();
        vault.finish_lock(ticket);
        assert!(vault.is_unlocked());
        assert_eq!(vault.vault_name().unwrap(), "Ledger");
    }

    #[test]
    fn lock_interrupts_running_sql_and_import_rolls_back() {
        let (_dir, vault) = unlocked_vault();
        let (a, e) = two_accounts(&vault);
        vault
            .add_transaction(
                "2024-01-01".into(),
                "Opening".into(),
                "cleared".into(),
                vec![posting(&a, "10"), posting(&e, "-10")],
                no_notes(),
            )
            .unwrap();
        let lamport =
            |v: &LdgrVault| with_conn(v, |c| sync_storage::get_state(c, "lamport_clock").unwrap());
        let before = (
            vault.list_transactions().unwrap().len(),
            vault.pending_sync_events().unwrap().len(),
            vault.list_accounts(true).unwrap().len(),
            lamport(&vault),
        );

        // Once the import has staged two transactions, a trigger signals from
        // inside SQLite and then runs a statement that never finishes on its
        // own: the import only returns if the lock interrupts active SQL.
        let (running_tx, running) = mpsc::channel();
        with_conn(&vault, |c| {
            c.create_scalar_function(
                "ldgr_test_running",
                0,
                rusqlite::functions::FunctionFlags::SQLITE_UTF8,
                move |_| {
                    let _ = running_tx.send(());
                    Ok(1)
                },
            )
            .unwrap();
            c.execute_batch(
                "CREATE TEMP TABLE big(x);
                 WITH RECURSIVE n(i) AS (SELECT 1 UNION ALL SELECT i + 1 FROM n WHERE i < 3000)
                 INSERT INTO big SELECT i FROM n;
                 CREATE TEMP TRIGGER stall AFTER INSERT ON main.transactions
                 WHEN (SELECT count(*) FROM main.transactions) >= 3
                 BEGIN
                     SELECT ldgr_test_running();
                     SELECT count(*) FROM big a, big b, big c;
                 END;",
            )
            .unwrap();
        });

        let journal = "2024-02-01 One\n    Expenses:A  1.00 USD\n    Assets:Cash\n\n\
                       2024-02-02 Two\n    Expenses:B  2.00 USD\n    Assets:Cash\n\n\
                       2024-02-03 Three\n    Expenses:C  3.00 USD\n    Assets:Cash\n";
        let v = Arc::clone(&vault);
        let (done_tx, done) = mpsc::channel();
        std::thread::spawn(move || {
            let _ = done_tx.send(v.import_journal(journal.into()));
        });
        running
            .recv_timeout(WAIT)
            .expect("the trigger ran inside the import");
        let ticket = vault.request_lock();
        let result = done
            .recv_timeout(WAIT)
            .expect("the lock interrupted the running SQL");
        assert!(matches!(result, Err(LdgrError::Cancelled)), "{result:?}");
        vault.finish_lock(ticket);

        vault.open_now("pw".into()).unwrap();
        let after = (
            vault.list_transactions().unwrap().len(),
            vault.pending_sync_events().unwrap().len(),
            vault.list_accounts(true).unwrap().len(),
            lamport(&vault),
        );
        assert_eq!(
            after, before,
            "rows, outbox, accounts and Lamport clock unchanged"
        );
    }

    #[test]
    fn quiesce_waits_for_an_unpublished_connection_and_blocks_unlocks() {
        let (_dir, vault) = unlocked_vault();
        vault.close();
        let (reached, resume) = pause_at(&vault, "before_install");
        let v = Arc::clone(&vault);
        let unlock = std::thread::spawn(move || v.open_now("pw".into()));
        // The unlock now holds an opened, not yet published connection.
        reached.recv_timeout(WAIT).unwrap();

        let (ran_tx, ran) = mpsc::channel();
        let v = Arc::clone(&vault);
        let replace = std::thread::spawn(move || {
            let inner = Arc::clone(&v);
            v.quiesce(move || {
                let active = inner.life().active;
                let reopen = inner.open_now("pw".into());
                let _ = ran_tx.send(());
                (active, reopen)
            })
        });
        assert!(
            ran.recv_timeout(Duration::from_millis(300)).is_err(),
            "replacement must wait for the in-flight unlock"
        );
        resume.send(()).unwrap();
        assert!(matches!(unlock.join().unwrap(), Err(LdgrError::Cancelled)));
        let (active, reopen) = replace.join().unwrap().unwrap();
        assert_eq!(active, 0);
        assert!(matches!(reopen, Err(LdgrError::Conflict(_))));
        assert!(!vault.is_unlocked());
        vault.set_hook("before_install", || {});
        vault.open_now("pw".into()).unwrap();
    }

    #[test]
    fn panic_is_contained_redacted_and_locks_the_vault() {
        let (_dir, vault) = unlocked_vault();
        vault.set_hook("report_loaded", || {
            panic!("SECRET-PAYLOAD Assets:Hidden 123.45");
        });
        let err = vault
            .balance_sheet("2099-12-31".into(), None)
            .expect_err("the report fails");
        assert!(matches!(err, LdgrError::Internal));
        assert!(!err.to_string().contains("SECRET"));
        assert!(!vault.is_unlocked());
        assert!(matches!(
            vault.list_accounts(true),
            Err(LdgrError::VaultLocked)
        ));
        let lines = PANIC_LINES.lock().unwrap().clone();
        assert!(lines.iter().any(|l| l == REDACTED_PANIC), "{lines:?}");
        assert!(lines.iter().all(|l| !l.contains("SECRET")), "{lines:?}");

        vault.set_hook("report_loaded", || {});
        vault.open_now("pw".into()).unwrap();
        let sheet = vault.balance_sheet("2099-12-31".into(), None).unwrap();
        assert!(sheet.assets.lines.is_empty());
    }

    #[test]
    fn overflowing_balance_is_flagged_not_an_error() {
        let (_dir, vault) = unlocked_vault();
        let (a, e) = two_accounts(&vault);
        let max = "79228162514264337593543950335";
        for date in ["2024-01-01", "2024-01-02"] {
            vault
                .add_transaction(
                    date.into(),
                    "Huge".into(),
                    "cleared".into(),
                    vec![posting(&a, max), posting(&e, &format!("-{max}"))],
                    no_notes(),
                )
                .unwrap();
        }
        // An inexact total is flagged for its commodity; the report still opens
        // (R-10, specs/001-reports FR-006).
        let sheet = vault.balance_sheet("2099-12-31".into(), None).unwrap();
        assert_eq!(sheet.assets.total.inexact, ["USD"]);
        assert!(sheet.assets.total.amounts.is_empty());
        assert!(vault.is_unlocked());
    }

    #[test]
    fn amounts_cross_the_ffi_exactly_and_canonically() {
        let (_dir, vault) = unlocked_vault();
        let (a, e) = two_accounts(&vault);
        for amount in ["0.1", "0.2", "007.50"] {
            vault
                .add_transaction(
                    "2024-01-01".into(),
                    "x".into(),
                    "cleared".into(),
                    vec![posting(&a, amount), posting(&e, &format!("-{amount}"))],
                    no_notes(),
                )
                .unwrap();
        }
        let mut amounts: Vec<_> = vault
            .list_transactions()
            .unwrap()
            .into_iter()
            .map(|t| t.postings[0].amount.clone().unwrap())
            .collect();
        amounts.sort();
        assert_eq!(amounts, ["0.1", "0.2", "7.50"]);
        assert_eq!(own_balance(&vault, &a).as_deref(), Some("7.80 USD"));

        for bad in [
            "1e3",
            "+5",
            ".5",
            "5.",
            "1_000",
            "1,000",
            " 5",
            "0.12345678901234567890123456789",
        ] {
            let err = vault
                .add_transaction(
                    "2024-01-01".into(),
                    "x".into(),
                    "cleared".into(),
                    vec![posting(&a, bad), posting(&e, "-1")],
                    no_notes(),
                )
                .unwrap_err();
            assert!(
                matches!(err, LdgrError::InvalidInput(_)),
                "{bad:?}: {err:?}"
            );
        }
        assert_eq!(vault.list_transactions().unwrap().len(), 3);
        assert_eq!(normalize_amount("007.50".into()).unwrap(), "7.50");
        assert!(normalize_amount("1e3".into()).is_err());
    }

    #[test]
    fn an_invalid_stored_amount_is_an_error_not_an_inferred_amount() {
        let (_dir, vault) = unlocked_vault();
        let (a, e) = two_accounts(&vault);
        vault
            .add_transaction(
                "2024-01-01".into(),
                "x".into(),
                "cleared".into(),
                vec![posting(&a, "5"), posting(&e, "-5")],
                no_notes(),
            )
            .unwrap();
        with_conn(&vault, |c| {
            c.execute(
                "UPDATE postings SET amount_quantity = '5e0' WHERE amount_quantity = '5'",
                [],
            )
            .unwrap()
        });
        assert!(matches!(
            vault.list_transactions(),
            Err(LdgrError::StorageError(_))
        ));
        // Reports never fail on ledger data: the unreadable amount is flagged.
        let sheet = vault.balance_sheet("2099-12-31".into(), None).unwrap();
        assert_eq!(sheet.assets.total.incomplete, ["USD"]);
    }

    #[test]
    fn over_precise_journal_amount_imports_nothing() {
        let (_dir, vault) = unlocked_vault();
        let journal = "2024-01-01 x\n    Assets:A  0.12345678901234567890123456789 1\n    Equity\n";
        let err = vault.import_journal(journal.into()).unwrap_err();
        assert!(
            matches!(&err, LdgrError::InvalidInput(m) if m.contains("line 2")),
            "{err:?}"
        );
        assert!(vault.list_transactions().unwrap().is_empty());
        assert!(vault.list_accounts(true).unwrap().is_empty());
    }

    #[test]
    fn lock_before_the_header_cancels_creation_cleanly() {
        let dir = tempfile::tempdir().unwrap();
        let vault = Arc::new(LdgrVault::new(dir.path().to_string_lossy().into()).unwrap());
        let (reached, resume) = pause_at(&vault, "create_after_kdf");
        let v = Arc::clone(&vault);
        let create = std::thread::spawn(move || v.create_vault_now("pw".into(), "L".into()));
        reached.recv_timeout(WAIT).unwrap();
        vault.close();
        resume.send(()).unwrap();
        assert!(matches!(create.join().unwrap(), Err(LdgrError::Cancelled)));
        for leftover in [
            "vault.ldgr",
            "vault.db",
            ".create.pending",
            "vault.db.creating",
        ] {
            assert!(!dir.path().join(leftover).exists(), "{leftover}");
        }
    }

    #[test]
    fn lock_after_the_header_still_returns_the_recovery_key() {
        let dir = tempfile::tempdir().unwrap();
        let vault = Arc::new(LdgrVault::new(dir.path().to_string_lossy().into()).unwrap());
        let (reached, resume) = pause_at(&vault, "after_header");
        let v = Arc::clone(&vault);
        let create = std::thread::spawn(move || v.create_vault_now("pw".into(), "L".into()));
        reached.recv_timeout(WAIT).unwrap();
        vault.close();
        resume.send(()).unwrap();
        let key = create.join().unwrap().unwrap();
        assert_ne!(key.len(), 0, "a recovery key is returned");
        assert!(!vault.is_unlocked(), "the lock still wins");
        vault.open_now("pw".into()).unwrap();
        assert_eq!(vault.vault_name().unwrap(), "L");
    }

    // ── #362 review round 1 ────────────────────────────────────────────────────

    #[test]
    fn a_panic_after_publication_still_returns_a_working_recovery_key() {
        let dir = tempfile::tempdir().unwrap();
        let vault = LdgrVault::new(dir.path().to_string_lossy().into()).unwrap();
        vault.set_hook("after_header", || panic!("post-publication failure"));
        let key = vault.create_vault_now("pw".into(), "L".into()).unwrap();
        assert!(!vault.is_unlocked(), "the best-effort unlock was abandoned");
        vault.set_hook("after_header", || {});
        vault.open_now("pw".into()).unwrap();
        let unlocked = open_vault(&std::fs::read(&vault.vault_path).unwrap(), b"pw").unwrap();
        let recovery = ldgr_core::crypto::decode_recovery_key(&key).unwrap();
        ldgr_core::crypto::verify_recovery_key(&unlocked, &recovery).unwrap();
    }

    #[test]
    fn quiesce_waits_for_panic_recovery() {
        let (_dir, vault) = unlocked_vault();
        let (reached, resume) = pause_at(&vault, "report_loaded");
        vault.set_hook("report_loaded", {
            let pause = vault.hooks.lock().unwrap()["report_loaded"].clone();
            move || {
                pause();
                panic!("boom");
            }
        });
        let v = Arc::clone(&vault);
        let call = std::thread::spawn(move || v.balance_sheet("2099-12-31".into(), None).err());
        reached.recv_timeout(WAIT).unwrap();
        let v = Arc::clone(&vault);
        let replace = std::thread::spawn(move || {
            let inner = Arc::clone(&v);
            v.quiesce(move || {
                let state_locked = matches!(*inner.lock_state(), VaultState::Locked);
                (inner.life().active, state_locked)
            })
        });
        std::thread::sleep(Duration::from_millis(100));
        resume.send(()).unwrap();
        assert!(matches!(call.join().unwrap(), Some(LdgrError::Internal)));
        assert_eq!(replace.join().unwrap().unwrap(), (0, true));
        assert!(!vault.is_unlocked());
    }

    #[test]
    fn unlock_queued_during_a_replacement_is_refused_afterwards() {
        let (_dir, vault) = unlocked_vault();
        let queued = Mutex::new(None);
        vault
            .quiesce(|| *queued.lock().unwrap() = Some(vault.lock_generation()))
            .unwrap();
        let generation = queued.lock().unwrap().unwrap();
        assert!(matches!(
            vault.open("pw".into(), generation),
            Err(LdgrError::Cancelled)
        ));
        vault.open_now("pw".into()).unwrap();
    }

    #[test]
    fn lock_before_the_migration_swap_leaves_the_original() {
        let dir = tempfile::tempdir().unwrap();
        let db_path = dir.path().join("vault.db");
        let vault = Arc::new(LdgrVault::new(dir.path().to_string_lossy().into()).unwrap());
        vault
            .create_vault_now("pw".into(), "Legacy".into())
            .unwrap();
        vault.close();
        std::fs::remove_file(&db_path).unwrap();
        schema::initialize(&rusqlite::Connection::open(&db_path).unwrap()).unwrap();
        let (reached, resume) = pause_at(&vault, "before_swap");
        let v = Arc::clone(&vault);
        let migrate = std::thread::spawn(move || v.migrate_now("pw".into()));
        reached.recv_timeout(WAIT).unwrap();
        vault.close();
        resume.send(()).unwrap();
        assert!(matches!(migrate.join().unwrap(), Err(LdgrError::Cancelled)));
        assert!(vault.needs_migration().unwrap(), "original store untouched");
        assert!(!dir.path().join("vault.db.plaintext.bak").exists());
        assert!(!dir.path().join("vault.db.migrating").exists());
    }

    #[test]
    fn lock_before_an_ingest_commits_applies_nothing() {
        let dir_a = tempfile::tempdir().unwrap();
        let vault_a = vault_with_one_txn(dir_a.path());
        let batch = vault_a.export_pending_batch().unwrap().unwrap();
        let dir_b = tempfile::tempdir().unwrap();
        std::fs::copy(
            dir_a.path().join("vault.ldgr"),
            dir_b.path().join("vault.ldgr"),
        )
        .unwrap();
        let vault_b = Arc::new(LdgrVault::new(dir_b.path().to_string_lossy().into()).unwrap());
        let key = vault_a.export_session_key().unwrap();
        vault_b.open_as_second_device_now(key.clone()).unwrap();

        let (reached, resume) = pause_at(&vault_b, "before_commit");
        let v = Arc::clone(&vault_b);
        let ct = batch.ciphertext.clone();
        let ingest = std::thread::spawn(move || v.ingest_batch(ct).err());
        reached.recv_timeout(WAIT).unwrap();
        let ticket = vault_b.request_lock();
        resume.send(()).unwrap();
        assert!(matches!(ingest.join().unwrap(), Some(LdgrError::Cancelled)));
        vault_b.finish_lock(ticket);

        vault_b.set_hook("before_commit", || {});
        vault_b.open_as_second_device_now(key).unwrap();
        assert!(vault_b.list_transactions().unwrap().is_empty());
        assert!(vault_b.ingest_batch(batch.ciphertext).unwrap().applied > 0);
        assert_eq!(vault_b.list_transactions().unwrap().len(), 1);
    }

    fn tags(pairs: &[(&str, &str)]) -> Vec<super::FfiTag> {
        pairs
            .iter()
            .map(|(k, v)| super::FfiTag {
                key: (*k).into(),
                value: (*v).into(),
            })
            .collect()
    }

    fn notes(note: Option<&str>, pairs: &[(&str, &str)]) -> super::FfiTransactionNotes {
        super::FfiTransactionNotes {
            note: note.map(Into::into),
            tags: tags(pairs),
        }
    }

    #[test]
    fn notes_and_tags_are_written_kept_and_replaced() {
        let (_dir, vault) = unlocked_vault();
        let (a, e) = two_accounts(&vault);
        let id = vault
            .add_transaction(
                "2024-01-01".into(),
                "Shop".into(),
                "cleared".into(),
                vec![posting(&a, "1"), posting(&e, "-1")],
                notes(
                    Some(" weekly shop "),
                    &[("trip", "paris"), ("reimbursable", "")],
                ),
            )
            .unwrap();
        let t = vault.get_transaction(id.clone()).unwrap().unwrap();
        assert_eq!(t.note.as_deref(), Some("weekly shop"));
        let keys: Vec<_> = t
            .tags
            .iter()
            .map(|t| (t.key.as_str(), t.value.as_str()))
            .collect();
        assert_eq!(keys, [("reimbursable", ""), ("trip", "paris")]);

        let update = |version, n| {
            vault.update_transaction(
                id.clone(),
                version,
                "2024-01-01".into(),
                "Shop".into(),
                "cleared".into(),
                vec![posting(&a, "1"), posting(&e, "-1")],
                n,
            )
        };
        // No notes: kept as they were.
        assert_eq!(update(1, None).unwrap(), 2);
        let t = vault.get_transaction(id.clone()).unwrap().unwrap();
        assert_eq!((t.note.as_deref(), t.tags.len()), (Some("weekly shop"), 2));
        // Notes: replaced (here cleared).
        assert_eq!(update(2, Some(notes(None, &[]))).unwrap(), 3);
        let t = vault.get_transaction(id.clone()).unwrap().unwrap();
        assert_eq!((t.note, t.tags.len()), (None, 0));
        // A note that would read back as a tag is refused with guidance.
        let err = update(3, Some(notes(Some("paid, ref: 42"), &[]))).unwrap_err();
        assert!(
            matches!(&err, LdgrError::InvalidInput(m) if m.contains("reads as a tag")),
            "{err:?}"
        );
        let err = update(3, Some(notes(None, &[("bad key", "")]))).unwrap_err();
        assert!(matches!(err, LdgrError::InvalidInput(_)));
        // Next to tags, a note must read back as itself.
        let err = update(3, Some(notes(Some("Lunch,, coffee"), &[("trip", "x")]))).unwrap_err();
        assert!(
            matches!(&err, LdgrError::InvalidInput(m) if m.contains("empty part")),
            "{err:?}"
        );
        assert_eq!(vault.get_transaction(id).unwrap().unwrap().version, 3);
    }

    #[test]
    fn a_comment_kept_whole_can_be_edited_but_not_tagged_until_rewritten() {
        let (_dir, vault) = unlocked_vault();
        vault
            .import_journal(
                "2024-01-01 Lossy  ; a:1, a:2\n    Expenses:Food    1 USD\n    Assets:Cash\n"
                    .into(),
            )
            .unwrap();
        let t = vault.list_transactions().unwrap().remove(0);
        assert_eq!(t.note.as_deref(), Some("a:1, a:2"));
        let postings = || -> Vec<FfiNewPosting> {
            t.postings
                .iter()
                .map(|p| FfiNewPosting {
                    id: Some(p.id.clone()),
                    account_id: p.account_id.clone(),
                    amount: p.amount.clone(),
                    commodity: p.commodity.clone(),
                })
                .collect()
        };
        let update = |version, n| {
            vault.update_transaction(
                t.id.clone(),
                version,
                "2024-01-01".into(),
                "Lossy".into(),
                "pending".into(),
                postings(),
                n,
            )
        };
        // The note sent back unchanged, without tags: kept as it is.
        assert_eq!(update(1, Some(notes(Some("a:1, a:2"), &[]))).unwrap(), 2);
        assert_eq!(
            vault
                .get_transaction(t.id.clone())
                .unwrap()
                .unwrap()
                .note
                .as_deref(),
            Some("a:1, a:2")
        );
        // Adding a tag next to it would change what it means: refused.
        assert!(update(2, Some(notes(Some("a:1, a:2"), &[("trip", "x")]))).is_err());
        // Rewritten, it takes tags.
        assert_eq!(
            update(2, Some(notes(Some("two values"), &[("a", "2")]))).unwrap(),
            3
        );
    }

    #[test]
    fn delete_is_versioned() {
        let (_dir, vault) = unlocked_vault();
        let (a, e) = two_accounts(&vault);
        let id = vault
            .add_transaction(
                "2024-01-01".into(),
                "x".into(),
                "cleared".into(),
                vec![posting(&a, "1"), posting(&e, "-1")],
                no_notes(),
            )
            .unwrap();
        let events = vault.sync_status().unwrap().pending_event_count;
        let err = vault.delete_transaction(id.clone(), 2).unwrap_err();
        assert!(matches!(err, LdgrError::Conflict(_)), "{err:?}");
        assert_eq!(vault.sync_status().unwrap().pending_event_count, events);
        vault.delete_transaction(id.clone(), 1).unwrap();
        assert!(vault.get_transaction(id.clone()).unwrap().is_none());
        assert!(matches!(
            vault.delete_transaction(id, 2).unwrap_err(),
            LdgrError::NotFound(_)
        ));
    }

    #[test]
    fn localized_amounts_and_postings_check() {
        let de = super::FfiNumberFormat {
            decimal_separator: ",".into(),
            grouping_separator: Some(".".into()),
            primary_group: 3,
            secondary_group: 0,
        };
        assert_eq!(
            super::normalize_localized_amount("1.234,50".into(), de).unwrap(),
            "1234.50"
        );
        let us = || super::FfiNumberFormat {
            decimal_separator: ".".into(),
            grouping_separator: Some(",".into()),
            primary_group: 3,
            secondary_group: 0,
        };
        let err = super::normalize_localized_amount("12,5".into(), us()).unwrap_err();
        assert!(
            matches!(&err, LdgrError::InvalidInput(m) if m.contains("-1,234.56") && !m.contains("12,5"))
        );
        let bad = super::FfiNumberFormat {
            decimal_separator: "..".into(),
            ..us()
        };
        assert!(super::normalize_localized_amount("1".into(), bad).is_err());
        assert_eq!(
            super::localize_amount("-1234.50".into(), ",".into()).unwrap(),
            "-1234,50"
        );

        let p = |amount: Option<&str>, commodity: &str| FfiNewPosting {
            id: None,
            account_id: "a".into(),
            amount: amount.map(Into::into),
            commodity: Some(commodity.into()),
        };
        let check = super::check_postings(vec![p(Some("86.42"), "USD"), p(None, "")]).unwrap();
        assert!(check.balanced && check.problem.is_none());
        assert_eq!(check.postings[1].amount.as_deref(), Some("-86.42"));
        assert!(check.postings[1].inferred);
        let check =
            super::check_postings(vec![p(Some("86.42"), "USD"), p(Some("-80"), "USD")]).unwrap();
        assert!(!check.balanced);
        assert_eq!(check.residuals[0].amount, "6.42");
        assert!(check.problem.is_some());
        let check = super::check_postings(vec![p(Some("1"), "USD")]).unwrap();
        assert!(!check.balanced);
        assert!(super::check_postings(vec![p(Some("1,5"), "USD")]).is_err());
    }

    #[test]
    fn editing_a_transaction_is_atomic_and_versioned() {
        let (_dir, vault) = unlocked_vault();
        let (a, e) = two_accounts(&vault);
        let id = vault
            .add_transaction(
                "2024-01-01".into(),
                "old".into(),
                "cleared".into(),
                vec![posting(&a, "1"), posting(&e, "-1")],
                no_notes(),
            )
            .unwrap();
        let pending = || vault.sync_status().unwrap().pending_event_count;
        let events = pending();
        // A lock right before commit cancels the whole edit.
        let (reached, resume) = pause_at(&vault, "before_commit");
        let v = Arc::clone(&vault);
        let (a2, e2, id2) = (a.clone(), e.clone(), id.clone());
        let edit = std::thread::spawn(move || {
            v.update_transaction(
                id2,
                1,
                "2024-01-02".into(),
                "new".into(),
                "cleared".into(),
                vec![posting(&a2, "2"), posting(&e2, "-2")],
                None,
            )
            .err()
        });
        reached.recv_timeout(WAIT).unwrap();
        let ticket = vault.request_lock();
        resume.send(()).unwrap();
        assert!(matches!(edit.join().unwrap(), Some(LdgrError::Cancelled)));
        vault.finish_lock(ticket);
        vault.set_hook("before_commit", || {});
        vault.open_now("pw".into()).unwrap();
        let before = vault.get_transaction(id.clone()).unwrap().unwrap();
        assert_eq!((before.version, before.description.as_str()), (1, "old"));
        assert_eq!(pending(), events);

        let edit = |version, description: &str| {
            vault.update_transaction(
                id.clone(),
                version,
                "2024-01-02".into(),
                description.into(),
                "pending".into(),
                vec![
                    FfiNewPosting {
                        id: Some(before.postings[0].id.clone()),
                        ..posting(&a, "2")
                    },
                    posting(&e, "-2"),
                ],
                None,
            )
        };
        assert_eq!(edit(1, "new").unwrap(), 2);
        // A stale version writes nothing.
        assert!(matches!(edit(1, "stale"), Err(LdgrError::Conflict(_))));
        let txns = vault.list_transactions().unwrap();
        assert_eq!(txns.len(), 1);
        let t = &txns[0];
        assert_eq!((t.id.as_str(), t.version), (id.as_str(), 2));
        assert_eq!(
            (t.description.as_str(), t.date.as_str()),
            ("new", "2024-01-02")
        );
        assert_eq!(t.postings[0].id, before.postings[0].id);
        assert_eq!(t.postings[0].amount.as_deref(), Some("2"));
        assert_eq!(pending(), events + 1);
        assert!(vault.get_transaction("nope".into()).unwrap().is_none());
    }

    #[test]
    fn edits_preserve_imported_metadata_and_sync_to_another_device() {
        let (dir, vault) = unlocked_vault();
        vault
            .import_journal(
                "2024-01-01 * (42) Shop ; note\n    Assets:Cash  -5 USD = -5 USD\n    Expenses:Food\n"
                    .into(),
            )
            .unwrap();
        let t = vault.list_transactions().unwrap().remove(0);
        let postings = t
            .postings
            .iter()
            .map(|p| FfiNewPosting {
                id: Some(p.id.clone()),
                account_id: p.account_id.clone(),
                amount: p.amount.clone(),
                commodity: p.commodity.clone(),
            })
            .collect();
        vault
            .update_transaction(
                t.id.clone(),
                t.version,
                t.date.clone(),
                "Shop renamed".into(),
                t.status.clone(),
                postings,
                None,
            )
            .unwrap();
        let stored = with_conn(&vault, |c| {
            transactions::get_transaction(c, &t.id, &ListOptions::default())
                .unwrap()
                .unwrap()
        });
        assert_eq!(stored.code.as_deref(), Some("42"));
        assert_eq!(stored.comment.as_deref(), Some("note"));
        let asserted = &stored.postings[0];
        assert_eq!(asserted.balance_assertion_quantity.as_deref(), Some("-5"));

        drop(dir);
    }

    #[test]
    fn an_edit_syncs_to_another_device_as_the_same_transaction() {
        let dir_a = tempfile::tempdir().unwrap();
        let vault_a = vault_with_one_txn(dir_a.path());
        let dir_b = tempfile::tempdir().unwrap();
        std::fs::copy(
            dir_a.path().join("vault.ldgr"),
            dir_b.path().join("vault.ldgr"),
        )
        .unwrap();
        let vault_b = LdgrVault::new(dir_b.path().to_string_lossy().to_string()).unwrap();
        vault_b
            .open_as_second_device_now(vault_a.export_session_key().unwrap())
            .unwrap();
        let sync = |from: &LdgrVault, to: &LdgrVault| {
            let batch = from.export_pending_batch().unwrap().unwrap();
            to.ingest_batch(batch.ciphertext).unwrap();
            from.mark_events_synced(batch.event_ids).unwrap();
        };
        sync(&vault_a, &vault_b);

        let t = vault_a.list_transactions().unwrap().remove(0);
        let postings = t
            .postings
            .iter()
            .map(|p| FfiNewPosting {
                id: Some(p.id.clone()),
                account_id: p.account_id.clone(),
                amount: p.amount.clone(),
                commodity: p.commodity.clone(),
            })
            .collect();
        vault_a
            .update_transaction(
                t.id.clone(),
                t.version,
                t.date,
                "Edited".into(),
                t.status,
                postings,
                None,
            )
            .unwrap();
        sync(&vault_a, &vault_b);
        let on_b = vault_b.list_transactions().unwrap();
        assert_eq!(on_b.len(), 1);
        assert_eq!(
            (
                on_b[0].id.as_str(),
                on_b[0].version,
                on_b[0].description.as_str()
            ),
            (t.id.as_str(), 2, "Edited")
        );
    }

    #[test]
    fn writes_are_balanced_civil_dated_and_store_account_ids() {
        let (_dir, vault) = unlocked_vault();
        let (a, e) = two_accounts(&vault);
        let add = |date: &str, postings| {
            vault.add_transaction(date.into(), "x".into(), String::new(), postings, no_notes())
        };
        let invalid = |r: Result<String, LdgrError>| matches!(r, Err(LdgrError::InvalidInput(_)));
        assert!(invalid(add(
            "2024-01-01",
            vec![posting(&a, "5"), posting(&e, "-4")]
        )));
        assert!(invalid(add("2024-01-01", vec![posting(&a, "5")])));
        for date in [
            "2024-02-30",
            "2023-02-29",
            "2024-1-05",
            "2024/01/05",
            "２０２４-01-05",
        ] {
            assert!(
                invalid(add(date, vec![posting(&a, "1"), posting(&e, "-1")])),
                "{date}"
            );
        }
        assert!(invalid(add(
            "2024-01-01",
            vec![
                FfiNewPosting {
                    id: Some("p".into()),
                    ..posting(&a, "1")
                },
                posting(&e, "-1"),
            ]
        )));
        assert!(vault.list_transactions().unwrap().is_empty());

        // A name is accepted but the id is stored; one amount may be omitted.
        let elided = FfiNewPosting {
            amount: None,
            commodity: None,
            ..posting(&e, "0")
        };
        add("2024-02-29", vec![posting("Assets:Cash", "7"), elided]).unwrap();
        let t = vault.list_transactions().unwrap().remove(0);
        assert_eq!(t.postings[0].account_id, a);
        assert_eq!(t.postings[1].amount, None);

        let query = |statuses: Vec<String>| FfiRegisterQuery {
            account_ids: vec![e.clone()],
            include_subaccounts: false,
            begin_date: Some("2024-01-01".into()),
            end_date: None,
            statuses,
            search: Some("7".into()),
            offset: 0,
            limit: 10,
        };
        let page = vault.register(query(vec!["unmarked".into()])).unwrap();
        assert_eq!(page.total, 1);
        let row = &page.rows[0];
        let amount = row.amount.as_ref().unwrap();
        assert_eq!(
            (amount.amount.as_str(), amount.commodity.as_str()),
            ("-7", "USD")
        );
        assert!(row.amount_inferred);
        assert_eq!(row.running_balance[0].amount, "-7");
        assert_eq!(
            (row.transaction_id.as_str(), row.transaction_version),
            (t.id.as_str(), 1)
        );
        assert!(
            vault
                .register(query(vec!["cleared".into()]))
                .unwrap()
                .rows
                .is_empty()
        );
        assert!(matches!(
            vault.register(query(vec!["bogus".into()])),
            Err(LdgrError::InvalidInput(_))
        ));
        let mut bad = query(vec![]);
        bad.end_date = Some("2023-12-31".into());
        assert!(matches!(
            vault.register(bad),
            Err(LdgrError::InvalidInput(_))
        ));
        let mut bad = query(vec![]);
        bad.begin_date = Some("2024-13-01".into());
        assert!(matches!(
            vault.register(bad),
            Err(LdgrError::InvalidInput(_))
        ));
    }

    /// N-09 baseline (run with `--release --ignored --nocapture`): register
    /// pages over 10 years of data (50,000 transactions, 150,000 postings).
    #[test]
    #[ignore = "performance measurement"]
    fn register_performance_baseline() {
        use std::fmt::Write as _;
        let (_dir, vault) = unlocked_vault();
        let mut journal = String::new();
        for i in 0..50_000u32 {
            let day = 1 + i % 28;
            let month = 1 + (i / 28) % 12;
            let year = 2016 + i / 5000;
            let _ = write!(
                journal,
                "{year}-{month:02}-{day:02} Payee {i}\n    Expenses:Food  {}.{:02} USD\n    Expenses:Misc  1 USD\n    Assets:Checking\n\n",
                i % 200,
                i % 100
            );
        }
        vault.import_journal(journal).unwrap();
        let checking = vault
            .list_accounts(true)
            .unwrap()
            .into_iter()
            .find(|a| a.name == "Assets:Checking")
            .unwrap()
            .id;
        let time = |label: &str, accounts: Vec<String>, offset: u32, search: Option<&str>| {
            let start = std::time::Instant::now();
            let page = vault
                .register(FfiRegisterQuery {
                    account_ids: accounts,
                    include_subaccounts: false,
                    begin_date: None,
                    end_date: None,
                    statuses: vec![],
                    search: search.map(Into::into),
                    offset,
                    limit: 100,
                })
                .unwrap();
            println!(
                "{label}: {:?} ({} of {})",
                start.elapsed(),
                page.rows.len(),
                page.total
            );
        };
        time("account, first page", vec![checking.clone()], 0, None);
        time("account, deep page", vec![checking.clone()], 49_900, None);
        time(
            "account, search",
            vec![checking.clone()],
            0,
            Some("payee 4999"),
        );
        time("all accounts, first page", vec![], 0, None);
        let start = std::time::Instant::now();
        let nodes = vault.account_tree(false).unwrap();
        println!(
            "account tree: {:?} ({} nodes)",
            start.elapsed(),
            nodes.len()
        );
        let start = std::time::Instant::now();
        let all = vault.list_transactions().unwrap();
        println!(
            "all transactions: {:?} ({} transactions)",
            start.elapsed(),
            all.len()
        );
    }

    // ── Export (spec 002) ──────────────────────────────────────────────────────

    const EXPORT_JOURNAL: &str = include_str!("../../../tests/export/selection.journal");

    fn export_request(format: &str) -> FfiExportRequest {
        FfiExportRequest {
            format: format.into(),
            begin_date: None,
            end_date: None,
            accounts: Vec::new(),
            export_date: "2026-12-22".into(),
        }
    }

    fn export_vault() -> (tempfile::TempDir, Arc<LdgrVault>) {
        let (dir, vault) = unlocked_vault();
        vault.import_journal(EXPORT_JOURNAL.into()).unwrap();
        (dir, vault)
    }

    fn account_named(vault: &LdgrVault, name: &str) -> String {
        vault
            .list_accounts(true)
            .unwrap()
            .into_iter()
            .find(|a| a.name == name)
            .unwrap()
            .id
    }

    #[test]
    fn export_whole_journal_crosses_the_ffi() {
        let (_dir, vault) = export_vault();
        let out = vault.export_ledger(export_request("journal")).unwrap();
        let text = String::from_utf8(out.content.unwrap()).unwrap();
        assert!(text.starts_with("; Exported from ldgr"));
        assert!(text.contains("2026-01-01 * Card payment"));
        assert_eq!((out.transactions, out.postings), (10, 22));
        assert_eq!(out.first_date.as_deref(), Some("2025-01-01"));
        assert_eq!(out.last_date.as_deref(), Some("2027-01-03"));
        assert!(out.problems.is_empty() && out.notices.is_empty());
        assert!(out.reconciliation.is_empty() && out.counterpart.is_none());
        // It imports into a new vault.
        let (_other, fresh) = unlocked_vault();
        assert_eq!(
            fresh.import_journal(text).unwrap().transactions_imported,
            10
        );
    }

    #[test]
    fn export_csv_crosses_the_ffi() {
        let (_dir, vault) = export_vault();
        let out = vault.export_ledger(export_request("csv")).unwrap();
        let bytes = out.content.unwrap();
        assert!(bytes.starts_with(b"\xef\xbb\xbftype,transaction_id,"));
        assert_eq!(
            String::from_utf8(bytes).unwrap().matches("\r\n").count(),
            23
        );
    }

    #[test]
    fn export_selection_crosses_the_ffi() {
        let (_dir, vault) = export_vault();
        let bank = account_named(&vault, "Assets:Bank");
        let out = vault
            .export_ledger(FfiExportRequest {
                begin_date: Some("2026-01-01".into()),
                end_date: Some("2026-12-31".into()),
                accounts: vec![FfiExportAccount {
                    account_id: bank,
                    include_subaccounts: true,
                }],
                ..export_request("journal")
            })
            .unwrap();
        let checking = out
            .reconciliation
            .iter()
            .find(|l| l.account_name == "Assets:Bank:Checking")
            .unwrap();
        assert_eq!(
            (
                checking.commodity.as_deref(),
                checking.opening.as_str(),
                checking.increases.as_str(),
                checking.decreases.as_str(),
                checking.closing.as_str()
            ),
            (Some("USD"), "3000.00", "2600.00", "80.25", "5519.75")
        );
        assert_eq!(out.counterpart.as_deref(), Some("Equity:Opening Balances"));
        assert_eq!(out.notices.len(), 1);
        assert_eq!(out.notices[0].kind, "assertion-outside-selection");
        assert_eq!(out.notices[0].count, 1);
    }

    #[test]
    fn export_problems_have_no_content() {
        let (_dir, vault) = export_vault();
        let food = account_named(&vault, "Expenses:Food");
        let checking = account_named(&vault, "Assets:Bank:Checking");
        let id = vault
            .add_transaction(
                "2026-12-28".into(),
                "ACME; REF 4471".into(),
                "unmarked".into(),
                vec![posting(&food, "1.00"), posting(&checking, "-1.00")],
                super::FfiTransactionNotes {
                    note: None,
                    tags: Vec::new(),
                },
            )
            .unwrap();
        let out = vault.export_ledger(export_request("journal")).unwrap();
        assert!(out.content.is_none());
        assert_eq!(out.problems.len(), 1);
        let p = &out.problems[0];
        assert_eq!(p.kind, "description");
        assert_eq!(p.transaction_id.as_deref(), Some(id.as_str()));
        assert_eq!(p.description.as_deref(), Some("ACME; REF 4471"));
        // The CSV holds it.
        assert!(
            vault
                .export_ledger(export_request("csv"))
                .unwrap()
                .content
                .is_some()
        );
    }

    #[test]
    fn export_refuses_invalid_input() {
        let (_dir, vault) = export_vault();
        for request in [
            export_request("pdf"),
            FfiExportRequest {
                begin_date: Some("2026-13-01".into()),
                ..export_request("journal")
            },
            FfiExportRequest {
                begin_date: Some("2026-12-31".into()),
                end_date: Some("2026-01-01".into()),
                ..export_request("journal")
            },
            FfiExportRequest {
                accounts: vec![FfiExportAccount {
                    account_id: "nope".into(),
                    include_subaccounts: false,
                }],
                ..export_request("journal")
            },
        ] {
            assert!(matches!(
                vault.export_ledger(request),
                Err(LdgrError::InvalidInput(_))
            ));
        }
    }

    #[test]
    fn export_errors_carry_no_ledger_text() {
        let (_dir, vault) = export_vault();
        let errors = [
            vault.export_ledger(FfiExportRequest {
                accounts: vec![FfiExportAccount {
                    account_id: "Assets:Bank".into(),
                    include_subaccounts: false,
                }],
                ..export_request("journal")
            }),
            vault.export_ledger(FfiExportRequest {
                begin_date: Some("2026-12-31".into()),
                end_date: Some("2026-01-01".into()),
                ..export_request("journal")
            }),
        ];
        for e in errors {
            let Err(LdgrError::InvalidInput(m)) = e else {
                panic!("expected InvalidInput")
            };
            for secret in ["Bank", "Card", "Salary", "USD"] {
                assert!(!m.contains(secret), "{m}");
            }
        }
    }

    #[test]
    fn export_cancelled_on_lock() {
        let (_dir, vault) = export_vault();
        let (reached, resume) = pause_at(&vault, "export_started");
        let v = Arc::clone(&vault);
        let export = std::thread::spawn(move || v.export_ledger(export_request("journal")));
        reached.recv_timeout(WAIT).unwrap();
        let ticket = vault.request_lock();
        resume.send(()).unwrap();
        assert!(matches!(export.join().unwrap(), Err(LdgrError::Cancelled)));
        vault.finish_lock(ticket);
    }

    #[test]
    fn cancel_export_stops_a_running_export() {
        let (_dir, vault) = export_vault();
        let (reached, resume) = pause_at(&vault, "export_started");
        let v = Arc::clone(&vault);
        let export = std::thread::spawn(move || v.export_ledger(export_request("journal")));
        reached.recv_timeout(WAIT).unwrap();
        vault.cancel_export();
        resume.send(()).unwrap();
        assert!(matches!(export.join().unwrap(), Err(LdgrError::Cancelled)));
        // The vault stays open, and the next export runs.
        assert!(vault.is_unlocked());
        assert!(
            vault
                .export_ledger(export_request("csv"))
                .unwrap()
                .content
                .is_some()
        );
        // A cancel with nothing running changes nothing.
        vault.cancel_export();
        assert!(vault.export_ledger(export_request("csv")).is_ok());
    }

    #[test]
    fn export_after_a_lock_request_returns_nothing() {
        let (_dir, vault) = export_vault();
        let (reached, resume) = pause_at(&vault, "export_mapped");
        let v = Arc::clone(&vault);
        let export = std::thread::spawn(move || v.export_ledger(export_request("journal")));
        reached.recv_timeout(WAIT).unwrap();
        let ticket = vault.request_lock();
        resume.send(()).unwrap();
        assert!(matches!(export.join().unwrap(), Err(LdgrError::Cancelled)));
        vault.finish_lock(ticket);
    }

    /// N-09 export baseline (run with `--release --ignored --nocapture`):
    /// 50,000 transactions, 150,000 postings, as a journal, as CSV, and one
    /// account over one year.
    #[test]
    #[ignore = "performance measurement"]
    fn export_performance_baseline() {
        use std::fmt::Write as _;
        let (_dir, vault) = unlocked_vault();
        let mut journal = String::new();
        for year in 2016..2026 {
            for month in 1..=12 {
                let _ = writeln!(journal, "P {year}-{month:02}-01 EUR 1.{month:02} USD");
            }
        }
        journal.push('\n');
        for i in 0..50_000u32 {
            let day = 1 + i % 28;
            let month = 1 + (i / 28) % 12;
            let year = 2016 + i / 5000;
            let (account, commodity) = match i % 2 {
                0 => ("Assets:Checking", "USD"),
                _ => ("Assets:Euro", "EUR"),
            };
            let _ = write!(
                journal,
                "{year}-{month:02}-{day:02} * Payee {i}  ; note {i}, trip:t{}\n    Expenses:Food  {}.{:02} {commodity}\n    Expenses:Misc  1 {commodity}\n    {account}\n\n",
                i % 7,
                i % 200,
                i % 100
            );
        }
        vault.import_journal(journal).unwrap();
        let checking = account_named(&vault, "Assets:Checking");
        let time = |label: &str, request: FfiExportRequest| {
            let start = std::time::Instant::now();
            let out = vault.export_ledger(request).unwrap();
            let size = out.content.as_ref().map_or(0, Vec::len);
            println!(
                "{label}: {:?} ({} transactions, {} postings, {size} bytes)",
                start.elapsed(),
                out.transactions,
                out.postings
            );
        };
        time("journal", export_request("journal"));
        time("csv", export_request("csv"));
        time(
            "one account, one year",
            FfiExportRequest {
                begin_date: Some("2025-01-01".into()),
                end_date: Some("2025-12-31".into()),
                accounts: vec![FfiExportAccount {
                    account_id: checking,
                    include_subaccounts: false,
                }],
                ..export_request("journal")
            },
        );
    }

    const REPORT_JOURNAL: &str = include_str!("../../../tests/reports/valuation.journal");

    fn render_ffi(v: &FfiReportValue) -> String {
        let amounts = |a: &[FfiAmount]| {
            a.iter()
                .map(|a| format!("{} {}", a.amount, a.commodity))
                .collect::<Vec<_>>()
                .join(", ")
        };
        format!(
            "{} | {:?} | {} | {:?} {:?} {} {} {}",
            amounts(&v.amounts),
            v.converted,
            amounts(&v.not_converted),
            v.inexact,
            v.incomplete,
            v.incomplete_unknown,
            v.converted_inexact,
            v.partial
        )
    }

    fn render_core(v: &reports_store::ReportValue) -> String {
        let amounts = |a: &[(String, rust_decimal::Decimal)]| {
            a.iter()
                .map(|(c, q)| format!("{q} {c}"))
                .collect::<Vec<_>>()
                .join(", ")
        };
        format!(
            "{} | {:?} | {} | {:?} {:?} {} {} {}",
            amounts(&v.amounts),
            v.converted.map(|c| c.to_string()),
            amounts(&v.not_converted),
            v.inexact,
            v.incomplete,
            v.incomplete_unknown,
            v.converted_inexact,
            v.partial
        )
    }

    #[test]
    fn reports_cross_the_ffi_unchanged() {
        let (_dir, vault) = unlocked_vault();
        vault.import_journal(REPORT_JOURNAL.into()).unwrap();
        let never = || false;

        let ffi = vault
            .balance_sheet("2026-02-15".into(), Some("USD".into()))
            .unwrap();
        let core = with_conn(&vault, |c| {
            reports_store::balance_sheet(c, "2026-02-15", Some("USD"), &never).unwrap()
        });
        for (f, c) in [
            (&ffi.assets, &core.assets),
            (&ffi.liabilities, &core.liabilities),
            (&ffi.equity, &core.equity),
        ] {
            assert_eq!(f.kind, c.kind.as_str());
            assert_eq!(render_ffi(&f.total), render_core(&c.total));
            assert_eq!(f.lines.len(), c.lines.len());
            for (fl, cl) in f.lines.iter().zip(&c.lines) {
                assert_eq!(fl.name, cl.name);
                assert_eq!(fl.account_id, cl.account_id);
                assert_eq!(render_ffi(&fl.own), render_core(&cl.own));
                assert_eq!(render_ffi(&fl.total), render_core(&cl.total));
            }
        }
        assert_eq!(render_ffi(&ffi.net_worth), render_core(&core.net_worth));
        assert_eq!(
            render_ffi(&ffi.net_income_not_closed),
            render_core(&core.net_income_not_closed)
        );
        let eur = ffi
            .valuations
            .iter()
            .find(|v| v.commodity == "EUR")
            .unwrap();
        assert_eq!(
            (eur.price.as_str(), eur.price_date.as_str()),
            ("1.08", "2026-02-01")
        );

        let ffi = vault
            .income_statement("2026-02-01".into(), "2026-02-28".into(), Some("USD".into()))
            .unwrap();
        let core = with_conn(&vault, |c| {
            reports_store::income_statement(c, "2026-02-01", "2026-02-28", Some("USD"), &never)
                .unwrap()
        });
        assert_eq!(render_ffi(&ffi.net_income), render_core(&core.net_income));
        assert_eq!(
            render_ffi(&ffi.expenses.total),
            render_core(&core.expenses.total)
        );

        let ffi = vault
            .net_worth_series(
                "2026-01-01".into(),
                "2026-03-15".into(),
                "month".into(),
                Some("USD".into()),
            )
            .unwrap();
        let core = with_conn(&vault, |c| {
            reports_store::net_worth_series(
                c,
                "2026-01-01",
                "2026-03-15",
                reports_store::Interval::Month,
                Some("USD"),
                &never,
            )
            .unwrap()
        });
        assert_eq!(ffi.interval, "month");
        assert_eq!(ffi.points.len(), core.points.len());
        for (f, c) in ffi.points.iter().zip(&core.points) {
            assert_eq!(f.date, c.date);
            assert_eq!(render_ffi(&f.value), render_core(&c.value));
        }
        assert_eq!(
            vault.first_transaction_date().unwrap().as_deref(),
            Some("2026-01-01")
        );
    }

    #[test]
    fn reports_refuse_invalid_input() {
        let (_dir, vault) = unlocked_vault();
        let invalid = |r: Result<(), LdgrError>| matches!(r, Err(LdgrError::InvalidInput(_)));
        assert!(invalid(
            vault.balance_sheet("2026-02-30".into(), None).map(|_| ())
        ));
        assert!(invalid(
            vault
                .balance_sheet("2026-02-01".into(), Some("1 USD".into()))
                .map(|_| ())
        ));
        assert!(invalid(
            vault
                .income_statement("2026-03-31".into(), "2026-03-01".into(), None)
                .map(|_| ())
        ));
        assert!(invalid(
            vault
                .net_worth_series(
                    "2026-01-01".into(),
                    "2026-12-31".into(),
                    "week".into(),
                    None
                )
                .map(|_| ())
        ));
        assert!(invalid(
            vault
                .net_worth_series(
                    "1900-01-01".into(),
                    "2026-12-31".into(),
                    "month".into(),
                    None
                )
                .map(|_| ())
        ));
        assert!(vault.is_unlocked());
    }

    #[test]
    fn reports_cancelled_on_lock() {
        type Call = Box<dyn FnOnce(&LdgrVault) -> Result<(), LdgrError> + Send>;
        let calls: Vec<Call> = vec![
            Box::new(|v| v.balance_sheet("2099-12-31".into(), None).map(|_| ())),
            Box::new(|v| {
                v.income_statement("2026-01-01".into(), "2026-12-31".into(), None)
                    .map(|_| ())
            }),
            Box::new(|v| {
                v.net_worth_series(
                    "2026-01-01".into(),
                    "2026-12-31".into(),
                    "month".into(),
                    Some("USD".into()),
                )
                .map(|_| ())
            }),
        ];
        for call in calls {
            let (_dir, vault) = unlocked_vault();
            vault.import_journal(REPORT_JOURNAL.into()).unwrap();
            let (reached, resume) = pause_at(&vault, "report_loaded");
            let v = Arc::clone(&vault);
            let report = std::thread::spawn(move || call(&v));
            reached.recv_timeout(WAIT).unwrap();
            let ticket = vault.request_lock();
            resume.send(()).unwrap();
            assert!(matches!(report.join().unwrap(), Err(LdgrError::Cancelled)));
            vault.finish_lock(ticket);
        }
    }

    #[test]
    fn reports_read_before_a_lock_are_never_returned() {
        type Call = Box<dyn FnOnce(&LdgrVault) -> Result<(), LdgrError> + Send>;
        let calls: Vec<Call> = vec![
            Box::new(|v| v.balance_sheet("2099-12-31".into(), None).map(|_| ())),
            Box::new(|v| {
                v.income_statement("2026-01-01".into(), "2026-12-31".into(), None)
                    .map(|_| ())
            }),
            Box::new(|v| {
                v.net_worth_series(
                    "2026-01-01".into(),
                    "2026-12-31".into(),
                    "month".into(),
                    None,
                )
                .map(|_| ())
            }),
            Box::new(|v| v.first_transaction_date().map(|_| ())),
        ];
        for call in calls {
            let (_dir, vault) = unlocked_vault();
            vault.import_journal(REPORT_JOURNAL.into()).unwrap();
            let (reached, resume) = pause_at(&vault, "report_mapped");
            let v = Arc::clone(&vault);
            let report = std::thread::spawn(move || call(&v));
            reached.recv_timeout(WAIT).unwrap();
            let ticket = vault.request_lock();
            resume.send(()).unwrap();
            assert!(matches!(report.join().unwrap(), Err(LdgrError::Cancelled)));
            vault.finish_lock(ticket);
        }
    }

    /// N-09 host baseline for reports (run with `--release --ignored
    /// --nocapture`; a regression reference, not a gate): 10 years, 50,000
    /// transactions and 150,000 postings in three commodities with monthly
    /// prices (specs/001-reports research R11).
    #[test]
    #[ignore = "performance measurement"]
    fn report_performance_baseline() {
        use std::fmt::Write as _;
        let (_dir, vault) = unlocked_vault();
        let mut journal = String::new();
        for year in 2016..2026 {
            for month in 1..=12 {
                let _ = writeln!(journal, "P {year}-{month:02}-01 EUR 1.{month:02} USD");
                let _ = writeln!(
                    journal,
                    "P {year}-{month:02}-01 FUND {}.50 USD",
                    100 + month
                );
            }
        }
        journal.push('\n');
        for i in 0..50_000u32 {
            let day = 1 + i % 28;
            let month = 1 + (i / 28) % 12;
            let year = 2016 + i / 5000;
            let (account, commodity) = match i % 3 {
                0 => ("Assets:Checking", "USD"),
                1 => ("Assets:Euro", "EUR"),
                _ => ("Assets:Broker", "FUND"),
            };
            let _ = write!(
                journal,
                "{year}-{month:02}-{day:02} Payee {i}\n    Expenses:Food  {}.{:02} {commodity}\n    Expenses:Misc  1 {commodity}\n    {account}\n\n",
                i % 200,
                i % 100
            );
        }
        vault.import_journal(journal).unwrap();
        let time = |label: &str, f: &dyn Fn()| {
            let start = std::time::Instant::now();
            f();
            println!("{label}: {:?}", start.elapsed());
        };
        for target in [None, Some("USD".to_string())] {
            let t = target.clone();
            time(&format!("balance sheet ({target:?})"), &|| {
                vault.balance_sheet("2025-12-31".into(), t.clone()).unwrap();
            });
            time(&format!("income statement, one year ({target:?})"), &|| {
                vault
                    .income_statement("2025-01-01".into(), "2025-12-31".into(), t.clone())
                    .unwrap();
            });
            time(
                &format!("net worth, 10 years monthly ({target:?})"),
                &|| {
                    let s = vault
                        .net_worth_series(
                            "2016-01-01".into(),
                            "2025-12-31".into(),
                            "month".into(),
                            t.clone(),
                        )
                        .unwrap();
                    assert_eq!(s.points.len(), 120);
                },
            );
        }
    }

    #[test]
    fn account_tree_crosses_the_ffi_and_survives_overflow() {
        let (_dir, vault) = unlocked_vault();
        let (a, e) = two_accounts(&vault);
        let max = "79228162514264337593543950335";
        for date in ["2024-01-01", "2024-01-02"] {
            vault
                .add_transaction(
                    date.into(),
                    "Huge".into(),
                    "cleared".into(),
                    vec![posting(&a, max), posting(&e, &format!("-{max}"))],
                    no_notes(),
                )
                .unwrap();
        }
        let tree = vault.account_tree(false).unwrap();
        let names: Vec<_> = tree.iter().map(|n| n.name.as_str()).collect();
        assert_eq!(names, ["Assets", "Assets:Cash", "Equity", "Equity:Opening"]);
        let cash = &tree[1];
        assert_eq!(cash.account_id.as_deref(), Some(a.as_str()));
        assert_eq!((cash.depth, cash.account_type.as_str()), (1, "asset"));
        assert!(cash.incomplete && cash.total.is_empty());
        assert!(tree[0].account_id.is_none() && tree[0].incomplete);
    }

    #[test]
    fn commodities_and_prices_round_trip_and_sync() {
        let (_dir, vault) = unlocked_vault();
        let (a, e) = two_accounts(&vault);
        vault
            .add_transaction(
                "2024-01-01".into(),
                "x".into(),
                "cleared".into(),
                vec![posting(&a, "1.005"), posting(&e, "-1.005")],
                no_notes(),
            )
            .unwrap();
        let events = || vault.sync_status().unwrap().pending_event_count;
        let before = events();

        let v = vault
            .define_commodity("USD".into(), Some("US dollar".into()), 2)
            .unwrap();
        assert_eq!(v, 1);
        assert!(matches!(
            vault.define_commodity("USD".into(), None, 2),
            Err(LdgrError::Conflict(_))
        ));
        assert_eq!(vault.update_commodity("USD".into(), 1, None, 3).unwrap(), 2);
        assert!(matches!(
            vault.update_commodity("USD".into(), 1, None, 3),
            Err(LdgrError::Conflict(_))
        ));

        let id = vault
            .add_price(
                "EUR".into(),
                "USD".into(),
                "1.0850".into(),
                "2024-02-29".into(),
            )
            .unwrap();
        for (price, date) in [
            ("1e3", "2024-03-01"),
            ("1", "2024-02-30"),
            ("0", "2024-03-01"),
        ] {
            assert!(matches!(
                vault.add_price("EUR".into(), "USD".into(), price.into(), date.into()),
                Err(LdgrError::InvalidInput(_))
            ));
        }
        assert!(matches!(
            vault.add_price("EUR".into(), "USD".into(), "1".into(), "2024-02-29".into()),
            Err(LdgrError::Conflict(_))
        ));
        assert_eq!(
            vault
                .update_price(
                    id.clone(),
                    1,
                    "EUR".into(),
                    "USD".into(),
                    "1.09".into(),
                    "2024-03-01".into()
                )
                .unwrap(),
            2
        );
        let prices = vault.list_prices(Some("EUR".into())).unwrap();
        assert_eq!(prices.len(), 1);
        assert_eq!(
            (prices[0].price.as_str(), prices[0].date.as_str()),
            ("1.09", "2024-03-01")
        );
        assert!(vault.list_prices(Some("USD".into())).unwrap().is_empty());

        let list = vault.list_commodities().unwrap();
        let summary: Vec<_> = list
            .iter()
            .map(|c| (c.symbol.as_str(), c.defined, c.decimal_places))
            .collect();
        assert_eq!(summary, [("EUR", false, None), ("USD", true, Some(3))]);

        vault.delete_price(id.clone()).unwrap();
        assert!(matches!(
            vault.delete_price(id),
            Err(LdgrError::NotFound(_))
        ));
        vault.delete_commodity("USD".into()).unwrap();
        // define, update, add price, update price, delete price, delete definition.
        assert_eq!(events(), before + 6);

        // Stored amounts are untouched by display precision.
        assert_eq!(format_amount("1.005".into(), 2).unwrap(), "1.01");
        assert_eq!(format_amount("1.005".into(), 0).unwrap(), "1");
        assert!(format_amount("1e3".into(), 2).is_err());
        let t = vault.list_transactions().unwrap().remove(0);
        assert_eq!(t.postings[0].amount.as_deref(), Some("1.005"));
    }

    #[test]
    fn commodity_definitions_and_prices_sync_to_another_device() {
        let dir_a = tempfile::tempdir().unwrap();
        let vault_a = vault_with_one_txn(dir_a.path());
        let dir_b = tempfile::tempdir().unwrap();
        std::fs::copy(
            dir_a.path().join("vault.ldgr"),
            dir_b.path().join("vault.ldgr"),
        )
        .unwrap();
        let vault_b = LdgrVault::new(dir_b.path().to_string_lossy().to_string()).unwrap();
        vault_b
            .open_as_second_device_now(vault_a.export_session_key().unwrap())
            .unwrap();
        // B defines GBP independently: the same entity id on both devices, so
        // the concurrent definitions meet as a conflict for review (ADR-003)
        // rather than as two rows for one symbol.
        vault_b.define_commodity("GBP".into(), None, 4).unwrap();
        vault_a.define_commodity("GBP".into(), None, 2).unwrap();
        vault_a.define_commodity("USD".into(), None, 2).unwrap();
        vault_a
            .update_commodity("USD".into(), 1, Some("Dollar".into()), 2)
            .unwrap();
        vault_a
            .add_price(
                "EUR".into(),
                "USD".into(),
                "1.10".into(),
                "2024-01-02".into(),
            )
            .unwrap();
        let batch = vault_a.export_pending_batch().unwrap().unwrap();
        let outcome = vault_b.ingest_batch(batch.ciphertext).unwrap();
        assert_eq!(outcome.conflicts, 1);
        assert_eq!(
            vault_b.list_conflicts().unwrap()[0].entity_type,
            "commodity"
        );

        let usd = vault_b
            .list_commodities()
            .unwrap()
            .into_iter()
            .find(|c| c.symbol == "USD")
            .unwrap();
        assert_eq!(
            (usd.decimal_places, usd.name.as_deref()),
            (Some(2), Some("Dollar"))
        );
        let prices = vault_b.list_prices(None).unwrap();
        assert_eq!(prices.len(), 1);
        assert_eq!(prices[0].price, "1.10");
    }

    // ── #363 vault lifecycle and store safety ─────────────────────────────────

    const STRONG: &str = "correct horse battery staple wobbly";

    fn files(dir: &std::path::Path) -> Vec<String> {
        let mut names: Vec<String> = std::fs::read_dir(dir)
            .map(|d| {
                d.filter_map(Result::ok)
                    .map(|e| e.file_name().to_string_lossy().into_owned())
                    .collect()
            })
            .unwrap_or_default();
        names.sort();
        names
    }

    #[test]
    fn creation_writes_nothing_until_the_recovery_key_is_confirmed() {
        let dir = tempfile::tempdir().unwrap();
        let vault = LdgrVault::new(dir.path().to_string_lossy().into()).unwrap();
        let g = vault.lock_generation();
        assert!(matches!(
            vault.begin_vault_creation("short".into(), "Home".into(), g),
            Err(LdgrError::InvalidInput(_))
        ));
        let pending = vault
            .begin_vault_creation(STRONG.into(), "Home".into(), g)
            .unwrap();
        assert!(files(dir.path()).is_empty(), "nothing written yet");
        assert_eq!(vault.store_state().unwrap(), FfiStoreState::Empty);

        // A wrong key is retryable; a sloppy but correct one is accepted.
        assert!(matches!(
            vault.confirm_vault_creation(pending.attempt, "0000".into(), g),
            Err(LdgrError::InvalidInput(_))
        ));
        assert!(matches!(
            vault.confirm_vault_creation(pending.attempt + 1, pending.recovery_key.clone(), g),
            Err(LdgrError::Cancelled)
        ));
        let sloppy = pending.recovery_key.to_lowercase().replace('-', " ");
        vault
            .confirm_vault_creation(pending.attempt, sloppy, g)
            .unwrap();
        assert!(vault.is_unlocked());
        assert_eq!(vault.store_state().unwrap(), FfiStoreState::Vault);
        // The attempt is used up.
        assert!(matches!(
            vault.confirm_vault_creation(pending.attempt, pending.recovery_key, g),
            Err(LdgrError::Cancelled)
        ));
        // New vaults use the alpha floor (ADR-013 §4, provisional).
        let params =
            header_kdf_params(&std::fs::read(dir.path().join("vault.ldgr")).unwrap()).unwrap();
        assert_eq!(params, Argon2Params::alpha_floor());
    }

    #[test]
    fn a_lock_or_cancel_discards_a_vault_being_created() {
        let dir = tempfile::tempdir().unwrap();
        let vault = LdgrVault::new(dir.path().to_string_lossy().into()).unwrap();
        let g = vault.lock_generation();
        let p = vault
            .begin_vault_creation(STRONG.into(), "Home".into(), g)
            .unwrap();
        vault.close();
        assert!(matches!(
            vault.confirm_vault_creation(p.attempt, p.recovery_key.clone(), g),
            Err(LdgrError::Cancelled)
        ));
        let g = vault.lock_generation();
        assert!(matches!(
            vault.confirm_vault_creation(p.attempt, p.recovery_key, g),
            Err(LdgrError::Cancelled)
        ));
        let p = vault
            .begin_vault_creation(STRONG.into(), "Home".into(), g)
            .unwrap();
        vault.cancel_vault_creation();
        assert!(matches!(
            vault.confirm_vault_creation(p.attempt, p.recovery_key, g),
            Err(LdgrError::Cancelled)
        ));
        // A lock during key derivation cancels the attempt too.
        let vault = Arc::new(vault);
        let (reached, resume) = pause_at(&vault, "begin_after_kdf");
        let v = Arc::clone(&vault);
        let g = vault.lock_generation();
        let begin =
            std::thread::spawn(move || v.begin_vault_creation(STRONG.into(), "Home".into(), g));
        reached.recv_timeout(WAIT).unwrap();
        vault.close();
        resume.send(()).unwrap();
        assert!(matches!(begin.join().unwrap(), Err(LdgrError::Cancelled)));
        assert_eq!(files(dir.path()), Vec::<String>::new());
    }

    #[test]
    fn cancelling_while_keys_are_derived_stores_nothing() {
        let dir = tempfile::tempdir().unwrap();
        let vault = Arc::new(LdgrVault::new(dir.path().to_string_lossy().into()).unwrap());
        let (reached, resume) = pause_at(&vault, "begin_after_kdf");
        let v = Arc::clone(&vault);
        let g = vault.lock_generation();
        let begin =
            std::thread::spawn(move || v.begin_vault_creation(STRONG.into(), "Home".into(), g));
        reached.recv_timeout(WAIT).unwrap();
        vault.cancel_vault_creation();
        resume.send(()).unwrap();
        assert!(matches!(begin.join().unwrap(), Err(LdgrError::Cancelled)));
        assert!(vault.pending_slot().is_none());
    }

    #[test]
    fn an_old_plaintext_backup_blocks_creation_until_reset() {
        let dir = tempfile::tempdir().unwrap();
        Connection::open(dir.path().join("vault.db.plaintext.bak"))
            .unwrap()
            .execute_batch("CREATE TABLE t (x);")
            .unwrap();
        let vault = LdgrVault::new(dir.path().to_string_lossy().into()).unwrap();
        assert_eq!(vault.store_state().unwrap(), FfiStoreState::LegacyPlaintext);
        let g = vault.lock_generation();
        assert!(matches!(
            vault.begin_vault_creation(STRONG.into(), "Home".into(), g),
            Err(LdgrError::Conflict(_))
        ));
        assert_eq!(vault.reset_vault().unwrap(), FfiStoreState::Empty);
        vault.create_vault_now("pw".into(), "L".into()).unwrap();
    }

    #[test]
    fn a_store_from_a_newer_build_is_refused_without_changes() {
        let dir = tempfile::tempdir().unwrap();
        let vault = LdgrVault::new(dir.path().to_string_lossy().into()).unwrap();
        vault.create_vault_now("pw".into(), "L".into()).unwrap();
        with_conn(&vault, |c| {
            c.execute("UPDATE schema_version SET version = 999", [])
                .unwrap()
        });
        vault.close();
        assert!(matches!(
            vault.open_now("pw".into()),
            Err(LdgrError::StoreTooNew)
        ));
        assert!(!vault.is_unlocked());
    }

    #[test]
    fn store_states_are_classified_without_a_key() {
        let state = |setup: &dyn Fn(&std::path::Path)| {
            let dir = tempfile::tempdir().unwrap();
            setup(dir.path());
            LdgrVault::new(dir.path().to_string_lossy().into())
                .unwrap()
                .store_state()
                .unwrap()
        };
        let plaintext = |p: &std::path::Path| {
            let c = Connection::open(p).unwrap();
            c.execute_batch("CREATE TABLE t (x); INSERT INTO t VALUES (1);")
                .unwrap();
        };
        let with_vault = |dir: &std::path::Path| {
            let v = LdgrVault::new(dir.to_string_lossy().into()).unwrap();
            v.create_vault_now("pw".into(), "L".into()).unwrap();
            v.close();
        };
        assert_eq!(state(&|_| {}), FfiStoreState::Empty);
        assert_eq!(
            state(&|d| std::fs::write(d.join("vault.db.plaintext.bak"), b"x").unwrap()),
            FfiStoreState::LegacyPlaintext,
            "a backup alone may be the only copy"
        );
        assert_eq!(
            state(&|d| std::fs::write(d.join("vault.db.plaintext.bak-wal"), b"x").unwrap()),
            FfiStoreState::LegacyPlaintext,
            "so may a leftover sidecar"
        );
        assert_eq!(state(&with_vault), FfiStoreState::Vault);
        assert_eq!(
            state(&|d| plaintext(&d.join("vault.db"))),
            FfiStoreState::LegacyPlaintext
        );
        assert_eq!(
            state(&|d| {
                with_vault(d);
                std::fs::remove_file(d.join("vault.db")).unwrap();
                plaintext(&d.join("vault.db"));
            }),
            FfiStoreState::LegacyPlaintext
        );
        assert_eq!(
            state(&|d| {
                with_vault(d);
                std::fs::remove_file(d.join("vault.db")).unwrap();
            }),
            FfiStoreState::MissingStore
        );
        assert_eq!(
            state(&|d| {
                with_vault(d);
                std::fs::write(d.join("vault.db"), b"").unwrap();
            }),
            FfiStoreState::MissingStore
        );
        assert_eq!(
            state(&|d| {
                with_vault(d);
                std::fs::remove_file(d.join("vault.db")).unwrap();
                plaintext(&d.join("vault.db.plaintext.bak"));
            }),
            FfiStoreState::LegacyPlaintext,
            "an interrupted migration's backup may be the only copy"
        );
        assert_eq!(
            state(&|d| std::fs::write(d.join("vault.db"), [7u8; 4096]).unwrap()),
            FfiStoreState::OrphanStore
        );
        assert_eq!(
            state(&|d| std::fs::write(d.join("vault.ldgr"), b"LDGR\x09\x00junk").unwrap()),
            FfiStoreState::Unsupported
        );
    }

    #[test]
    fn opening_never_creates_or_empties_a_store() {
        let dir = tempfile::tempdir().unwrap();
        let vault = LdgrVault::new(dir.path().to_string_lossy().into()).unwrap();
        vault.create_vault_now("pw".into(), "L".into()).unwrap();
        vault.close();
        let db = dir.path().join("vault.db");
        std::fs::remove_file(&db).unwrap();
        assert!(matches!(
            vault.open_now("pw".into()),
            Err(LdgrError::StoreUnreadable)
        ));
        assert!(!db.exists(), "no empty store was created");
        std::fs::write(&db, b"").unwrap();
        assert!(matches!(
            vault.open_now("pw".into()),
            Err(LdgrError::StoreUnreadable)
        ));
        assert_eq!(std::fs::metadata(&db).unwrap().len(), 0, "left untouched");
        assert!(!vault.is_unlocked());
    }

    #[test]
    fn a_legacy_backup_goes_only_after_the_encrypted_store_opens() {
        let dir = tempfile::tempdir().unwrap();
        let vault = LdgrVault::new(dir.path().to_string_lossy().into()).unwrap();
        vault.create_vault_now("pw".into(), "L".into()).unwrap();
        vault.close();
        let backup = dir.path().join("vault.db.plaintext.bak");
        Connection::open(&backup)
            .unwrap()
            .execute_batch("CREATE TABLE t (x);")
            .unwrap();
        // An unreadable encrypted store: the backup stays.
        let db = dir.path().join("vault.db");
        let good = std::fs::read(&db).unwrap();
        std::fs::write(&db, [9u8; 8192]).unwrap();
        assert!(vault.open_now("pw".into()).is_err());
        assert!(backup.exists());
        // A store that opens with its key: the backup goes.
        std::fs::write(&db, good).unwrap();
        vault.open_now("pw".into()).unwrap();
        assert!(!backup.exists());
    }

    #[test]
    fn reset_is_explicit_and_refused_while_the_vault_is_open() {
        let dir = tempfile::tempdir().unwrap();
        let path: String = dir.path().to_string_lossy().into();
        let vault = LdgrVault::new(path.clone()).unwrap();
        let key = vault.create_vault_now("pw".into(), "L".into()).unwrap();
        assert_ne!(key, "");
        assert!(matches!(vault.reset_vault(), Err(LdgrError::Conflict(_))));
        // Another handle can't reset while this one has it open.
        let other = LdgrVault::new(path).unwrap();
        assert!(matches!(other.reset_vault(), Err(LdgrError::Conflict(_))));
        vault.close();
        std::fs::write(dir.path().join("vault.db.plaintext.bak"), b"old").unwrap();
        assert_eq!(other.reset_vault().unwrap(), FfiStoreState::Empty);
        assert_eq!(files(dir.path()), [".create.lock", ".open.lock"]);
        assert!(vault.open_now("pw".into()).is_err());
    }

    #[test]
    fn excessive_kdf_settings_are_refused_before_deriving() {
        let dir = tempfile::tempdir().unwrap();
        let vault = LdgrVault::new(dir.path().to_string_lossy().into()).unwrap();
        vault.create_vault_now("pw".into(), "L".into()).unwrap();
        vault.close();
        let path = dir.path().join("vault.ldgr");
        let mut header = std::fs::read(&path).unwrap();
        // memory_cost_kib follows magic, version, kdf version and the salt.
        let at = 4 + 2 + 1 + 32;
        header[at..at + 4].copy_from_slice(&(2u32 * 1024 * 1024).to_le_bytes());
        std::fs::write(&path, header).unwrap();
        let started = std::time::Instant::now();
        let err = vault.open_now("pw".into()).unwrap_err();
        assert!(
            matches!(&err, LdgrError::CryptoError(m) if m.contains("beyond")),
            "{err:?}"
        );
        assert!(started.elapsed() < Duration::from_secs(2));
    }

    #[test]
    fn passphrase_checks_cross_the_ffi_without_the_password() {
        let weak = check_passphrase("password1234".into(), "Home".into());
        assert!(!weak.acceptable);
        let strong = check_passphrase(STRONG.into(), "Home".into());
        assert!(strong.acceptable && strong.score >= 3);
        assert!(!format!("{:?} {:?}", weak.warning, weak.suggestions).contains("password1234"));
    }

    #[test]
    fn only_confirmed_damage_routes_to_reset() {
        use rusqlite::ffi::{
            SQLITE_BUSY, SQLITE_CORRUPT, SQLITE_ERROR, SQLITE_IOERR, SQLITE_LOCKED, SQLITE_NOTADB,
        };
        let failure = |code: i32, msg: Option<&str>| {
            store_read_error(rusqlite::Error::SqliteFailure(
                rusqlite::ffi::Error::new(code),
                msg.map(str::to_string),
            ))
        };
        assert!(matches!(
            failure(SQLITE_NOTADB, None),
            LdgrError::StoreUnreadable
        ));
        assert!(matches!(
            failure(SQLITE_CORRUPT, None),
            LdgrError::StoreUnreadable
        ));
        assert!(matches!(
            failure(SQLITE_ERROR, Some("no such table: schema_version")),
            LdgrError::StoreUnreadable
        ));
        for retryable in [SQLITE_BUSY, SQLITE_LOCKED, SQLITE_IOERR] {
            assert!(matches!(
                failure(retryable, None),
                LdgrError::StorageError(_)
            ));
        }
    }

    // ── #362 review round 2 ────────────────────────────────────────────────────

    #[test]
    fn quiesce_waits_for_a_detached_connection_to_close() {
        let (_dir, vault) = unlocked_vault();
        let (reached, resume) = pause_at(&vault, "teardown_detached");
        let v = Arc::clone(&vault);
        let lock = std::thread::spawn(move || v.close());
        reached.recv_timeout(WAIT).unwrap();
        let (ran_tx, ran) = mpsc::channel();
        let v = Arc::clone(&vault);
        let replace = std::thread::spawn(move || v.quiesce(move || ran_tx.send(()).unwrap()));
        assert!(
            ran.recv_timeout(Duration::from_millis(300)).is_err(),
            "replacement must wait for the connection to close"
        );
        resume.send(()).unwrap();
        lock.join().unwrap();
        replace.join().unwrap().unwrap();
        ran.recv_timeout(WAIT).unwrap();
    }

    #[test]
    fn lock_during_schema_setup_cancels_the_unlock() {
        let (_dir, vault) = unlocked_vault();
        vault.close();
        let (reached, resume) = pause_at(&vault, "schema_before_commit");
        let v = Arc::clone(&vault);
        let unlock = std::thread::spawn(move || v.open_now("pw".into()));
        reached.recv_timeout(WAIT).unwrap();
        vault.close();
        resume.send(()).unwrap();
        assert!(matches!(unlock.join().unwrap(), Err(LdgrError::Cancelled)));
        assert!(!vault.is_unlocked());
        vault.set_hook("schema_before_commit", || {});
        vault.open_now("pw".into()).unwrap();
    }

    #[test]
    fn quiesce_waits_for_a_teardown_that_starts_after_the_drain() {
        let (_dir, vault) = unlocked_vault();
        // The panic teardown pauses with the connection detached but open.
        let (detached, resume) = pause_at(&vault, "teardown_detached");
        let detached = Mutex::new(detached);
        let teardown = Mutex::new(None);
        let fired = std::sync::atomic::AtomicBool::new(false);
        let weak = Arc::downgrade(&vault);
        vault.set_hook("quiesce_drained", move || {
            if fired.swap(true, std::sync::atomic::Ordering::SeqCst) {
                return;
            }
            // Right after the drain saw zero active calls, a teardown starts.
            let v = weak.upgrade().unwrap();
            *teardown.lock().unwrap() = Some(std::thread::spawn(move || v.fail_closed()));
            detached.lock().unwrap().recv_timeout(WAIT).unwrap();
        });
        let (ran_tx, ran) = mpsc::channel();
        let v = Arc::clone(&vault);
        let replace = std::thread::spawn(move || v.quiesce(move || ran_tx.send(()).unwrap()));
        assert!(
            ran.recv_timeout(Duration::from_millis(300)).is_err(),
            "replacement must wait for the late teardown"
        );
        resume.send(()).unwrap();
        replace.join().unwrap().unwrap();
        ran.recv_timeout(WAIT).unwrap();
        assert!(!vault.is_unlocked());
    }

    // ── #364: account lifecycle and opening balances (R-04) ────────────────────

    #[test]
    fn account_names_follow_the_hierarchy_rules() {
        let (_dir, vault) = unlocked_vault();
        for (name, kind) in [
            ("Bank", "asset"),
            ("Assets:Cash", "expense"),
            ("Assets::Cash", "asset"),
            ("Assets:My  Cash", "asset"),
        ] {
            let err = vault
                .add_account(name.into(), kind.into(), None)
                .unwrap_err();
            assert!(matches!(err, LdgrError::InvalidInput(_)), "{name}: {err:?}");
        }
        vault
            .add_account("Assets:Cash".into(), "asset".into(), None)
            .unwrap();
        let err = vault
            .add_account("Assets:CASH".into(), "asset".into(), None)
            .unwrap_err();
        assert!(matches!(err, LdgrError::Conflict(_)), "{err:?}");
        assert_eq!(vault.list_accounts(true).unwrap().len(), 1);
    }

    #[test]
    fn rename_keeps_identity_and_history() {
        let (_dir, vault) = unlocked_vault();
        let (a, e) = two_accounts(&vault);
        vault
            .add_transaction(
                "2024-01-01".into(),
                "x".into(),
                "cleared".into(),
                vec![posting(&a, "5"), posting(&e, "-5")],
                no_notes(),
            )
            .unwrap();
        vault
            .rename_account(a.clone(), "Assets:Wallet".into())
            .unwrap();
        let renamed = vault
            .list_accounts(false)
            .unwrap()
            .into_iter()
            .find(|x| x.id == a)
            .unwrap();
        assert_eq!(renamed.name, "Assets:Wallet");
        let txns = vault.list_transactions().unwrap();
        assert!(txns[0].postings.iter().any(|p| p.account_id == a));
        assert!(
            vault
                .rename_account(a.clone(), "Equity:Opening".into())
                .is_err()
        );
        assert!(matches!(
            vault.rename_account("missing".into(), "Assets:X".into()),
            Err(LdgrError::NotFound(_))
        ));
    }

    #[test]
    fn archive_hides_refuses_postings_and_keeps_history() {
        let (_dir, vault) = unlocked_vault();
        let (a, e) = two_accounts(&vault);
        vault
            .add_transaction(
                "2024-01-01".into(),
                "x".into(),
                "cleared".into(),
                vec![posting(&a, "5"), posting(&e, "-5")],
                no_notes(),
            )
            .unwrap();
        vault.archive_account(a.clone()).unwrap();
        assert!(
            vault
                .list_accounts(false)
                .unwrap()
                .iter()
                .all(|x| x.id != a)
        );
        assert!(
            vault
                .list_accounts(true)
                .unwrap()
                .iter()
                .any(|x| x.id == a && x.archived)
        );
        let err = vault
            .add_transaction(
                "2024-01-02".into(),
                "y".into(),
                "cleared".into(),
                vec![posting(&a, "1"), posting(&e, "-1")],
                no_notes(),
            )
            .unwrap_err();
        assert!(
            matches!(&err, LdgrError::InvalidInput(m) if m.contains("archived")),
            "{err:?}"
        );
        // History and balances are kept.
        assert_eq!(vault.list_transactions().unwrap().len(), 1);
        assert_eq!(own_balance(&vault, &a).as_deref(), Some("5 USD"));

        vault.unarchive_account(a.clone()).unwrap();
        vault
            .add_transaction(
                "2024-01-02".into(),
                "y".into(),
                "cleared".into(),
                vec![posting(&a, "1"), posting(&e, "-1")],
                no_notes(),
            )
            .unwrap();
    }

    #[test]
    fn opening_balances_post_one_balanced_transaction() {
        let (_dir, vault) = unlocked_vault();
        let cash = vault
            .add_account("Assets:Cash".into(), "asset".into(), Some("USD".into()))
            .unwrap();
        let card = vault
            .add_account(
                "Liabilities:Card".into(),
                "liability".into(),
                Some("USD".into()),
            )
            .unwrap();
        let entry = |id: &str, amount: &str| FfiOpeningBalance {
            account_id: id.into(),
            amount: amount.into(),
            commodity: Some("USD".into()),
        };
        let id = vault
            .add_opening_balances(
                "2024-01-01".into(),
                vec![entry(&cash, "1000.00"), entry(&card, "-250.25")],
                None,
            )
            .unwrap();
        let txn = vault
            .list_transactions()
            .unwrap()
            .into_iter()
            .find(|t| t.id == id)
            .unwrap();
        assert_eq!(txn.postings.len(), 3);
        let equity = vault
            .list_accounts(false)
            .unwrap()
            .into_iter()
            .find(|a| a.name == "Equity:Opening Balances")
            .unwrap();
        assert_eq!(equity.account_type, "equity");
        let of = |acct: &str| own_balance(&vault, acct).unwrap();
        // Equity is shown with its normal balance positive (ledger −749.75).
        assert_eq!(of(&equity.id), "749.75 USD");

        // Invalid input writes nothing (not even the equity account).
        let (_dir2, other) = unlocked_vault();
        let x = other
            .add_account("Assets:X".into(), "asset".into(), None)
            .unwrap();
        for bad in [
            vec![],
            vec![entry(&x, "1e3")],
            vec![entry(&x, "0")],
            vec![entry(&x, "1"), entry(&x, "2")],
        ] {
            assert!(
                other
                    .add_opening_balances("2024-01-01".into(), bad, None)
                    .is_err()
            );
        }
        assert!(
            other
                .add_opening_balances("not-a-date".into(), vec![entry(&x, "1")], None)
                .is_err()
        );
        assert!(
            other
                .add_opening_balances("2024-01-01".into(), vec![entry(&x, "1")], Some(x.clone()))
                .is_err()
        );
        assert!(other.list_transactions().unwrap().is_empty());
        assert_eq!(other.list_accounts(true).unwrap().len(), 1);
    }
}
