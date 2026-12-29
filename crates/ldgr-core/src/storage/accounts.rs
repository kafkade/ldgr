//! Account CRUD operations.
//!
//! Accounts use a hierarchical naming convention (e.g. `"Assets:Checking:Chase"`).
//! Names are unique among active (non-deleted) accounts. Soft-deleted accounts
//! free their name for reuse.

use rusqlite::Connection;
use uuid::Uuid;

use super::error::StorageError;
use super::sync::SyncContext;

// ── Types ──────────────────────────────────────────────────────────────────────

/// Account type in the double-entry system.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AccountType {
    Asset,
    Liability,
    Income,
    Expense,
    Equity,
}

impl AccountType {
    fn as_str(self) -> &'static str {
        match self {
            Self::Asset => "asset",
            Self::Liability => "liability",
            Self::Income => "income",
            Self::Expense => "expense",
            Self::Equity => "equity",
        }
    }

    fn from_str(s: &str) -> Result<Self, StorageError> {
        match s {
            "asset" => Ok(Self::Asset),
            "liability" => Ok(Self::Liability),
            "income" => Ok(Self::Income),
            "expense" => Ok(Self::Expense),
            "equity" => Ok(Self::Equity),
            _ => Err(StorageError::InvalidInput(format!(
                "unknown account type: {s}"
            ))),
        }
    }
}

/// A persisted account row.
#[derive(Debug, Clone)]
pub struct Account {
    pub id: String,
    pub name: String,
    pub account_type: AccountType,
    pub commodity: Option<String>,
    pub parent_id: Option<String>,
    pub note: Option<String>,
    pub created_at: String,
    pub modified_at: String,
    pub version: i64,
    pub deleted: bool,
    /// Archived (R-04): hidden and refuses new postings; history is kept.
    pub archived: bool,
}

/// Input for creating a new account.
#[derive(Debug, Clone)]
pub struct NewAccount {
    pub name: String,
    pub account_type: AccountType,
    pub commodity: Option<String>,
    pub parent_id: Option<String>,
    pub note: Option<String>,
}

/// Input for updating an existing account (full replacement of mutable fields).
#[derive(Debug, Clone)]
pub struct AccountUpdate {
    pub name: String,
    pub account_type: AccountType,
    pub commodity: Option<String>,
    pub parent_id: Option<String>,
    pub note: Option<String>,
    /// Must match the current version or the update is rejected.
    pub expected_version: i64,
}

#[derive(Debug, Clone, Default)]
pub struct ListOptions {
    pub include_deleted: bool,
}

// ── CRUD operations ────────────────────────────────────────────────────────────

/// Create a new account.
///
/// Generates a `UUIDv7` for the account ID and sets timestamps to now.
///
/// # Errors
///
/// Returns [`StorageError::ConstraintViolation`] if the name already exists
/// among active accounts.
pub fn create_account(conn: &Connection, input: &NewAccount) -> Result<Account, StorageError> {
    let id = Uuid::now_v7().to_string();
    let now = now_iso8601();

    conn.execute(
        "INSERT INTO accounts (id, name, type, commodity, parent_id, note, created_at, modified_at)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)",
        rusqlite::params![
            id,
            input.name,
            input.account_type.as_str(),
            input.commodity,
            input.parent_id,
            input.note,
            now,
            now,
        ],
    )
    .map_err(|e| match e {
        rusqlite::Error::SqliteFailure(err, _)
            if err.code == rusqlite::ffi::ErrorCode::ConstraintViolation =>
        {
            StorageError::ConstraintViolation(format!(
                "account name '{}' already exists",
                input.name
            ))
        }
        other => StorageError::Database(other),
    })?;

    Ok(Account {
        id,
        name: input.name.clone(),
        account_type: input.account_type,
        commodity: input.commodity.clone(),
        parent_id: input.parent_id.clone(),
        note: input.note.clone(),
        created_at: now.clone(),
        modified_at: now,
        version: 1,
        deleted: false,
        archived: false,
    })
}

/// Get an account by ID.
///
/// Returns `None` if not found. Respects `include_deleted` in options.
pub fn get_account(
    conn: &Connection,
    id: &str,
    opts: &ListOptions,
) -> Result<Option<Account>, StorageError> {
    let sql = if opts.include_deleted {
        "SELECT id, name, type, commodity, parent_id, note, created_at, modified_at, version, deleted, archived
         FROM accounts WHERE id = ?1"
    } else {
        "SELECT id, name, type, commodity, parent_id, note, created_at, modified_at, version, deleted, archived
         FROM accounts WHERE id = ?1 AND deleted = 0"
    };

    let mut stmt = conn.prepare(sql)?;
    let result = stmt.query_row([id], row_to_account).optional()?;
    Ok(result)
}

/// Get an account by its hierarchical name (e.g. `"Assets:Checking:Chase"`).
///
/// Only searches active (non-deleted) accounts.
pub fn get_account_by_name(conn: &Connection, name: &str) -> Result<Option<Account>, StorageError> {
    let mut stmt = conn.prepare(
        "SELECT id, name, type, commodity, parent_id, note, created_at, modified_at, version, deleted, archived
         FROM accounts WHERE name = ?1 AND deleted = 0",
    )?;
    let result = stmt.query_row([name], row_to_account).optional()?;
    Ok(result)
}

/// List all accounts.
pub fn list_accounts(conn: &Connection, opts: &ListOptions) -> Result<Vec<Account>, StorageError> {
    let sql = if opts.include_deleted {
        "SELECT id, name, type, commodity, parent_id, note, created_at, modified_at, version, deleted, archived
         FROM accounts ORDER BY name"
    } else {
        "SELECT id, name, type, commodity, parent_id, note, created_at, modified_at, version, deleted, archived
         FROM accounts WHERE deleted = 0 ORDER BY name"
    };

    let mut stmt = conn.prepare(sql)?;
    let rows = stmt
        .query_map([], row_to_account)?
        .collect::<Result<Vec<_>, _>>()?;
    Ok(rows)
}

/// Update an account's mutable fields.
///
/// Uses optimistic concurrency: the update only succeeds if the current
/// version matches `expected_version`. The version is bumped and
/// `modified_at` is set to now.
///
/// # Errors
///
/// Returns [`StorageError::Conflict`] if the version doesn't match
/// (concurrent modification or account was deleted).
pub fn update_account(
    conn: &Connection,
    id: &str,
    update: &AccountUpdate,
) -> Result<Account, StorageError> {
    let now = now_iso8601();
    let new_version = update.expected_version + 1;

    // Updates keep the archived flag; archiving has its own operation.
    let archived = conn
        .query_row("SELECT archived FROM accounts WHERE id = ?1", [id], |row| {
            row.get::<_, i64>(0)
        })
        .optional()?
        .is_some_and(|v| v != 0);

    let rows = conn
        .execute(
            "UPDATE accounts
         SET name = ?1, type = ?2, commodity = ?3, parent_id = ?4, note = ?5,
             modified_at = ?6, version = ?7
         WHERE id = ?8 AND version = ?9 AND deleted = 0",
            rusqlite::params![
                update.name,
                update.account_type.as_str(),
                update.commodity,
                update.parent_id,
                update.note,
                now,
                new_version,
                id,
                update.expected_version,
            ],
        )
        .map_err(|e| match e {
            rusqlite::Error::SqliteFailure(err, _)
                if err.code == rusqlite::ffi::ErrorCode::ConstraintViolation =>
            {
                StorageError::ConstraintViolation(format!(
                    "account name '{}' already exists",
                    update.name
                ))
            }
            other => StorageError::Database(other),
        })?;

    if rows == 0 {
        return Err(StorageError::Conflict(format!(
            "account '{id}' was modified or deleted (expected version {})",
            update.expected_version
        )));
    }

    Ok(Account {
        id: id.to_string(),
        name: update.name.clone(),
        account_type: update.account_type,
        commodity: update.commodity.clone(),
        parent_id: update.parent_id.clone(),
        note: update.note.clone(),
        created_at: String::new(), // caller should use the returned value from get
        modified_at: now,
        version: new_version,
        deleted: false,
        archived,
    })
}

/// Soft-delete an account by setting `deleted = 1`.
///
/// The row is preserved for audit history. The account name becomes
/// available for reuse by new accounts.
///
/// # Errors
///
/// Returns [`StorageError::NotFound`] if the account doesn't exist or
/// is already deleted.
pub fn soft_delete_account(conn: &Connection, id: &str) -> Result<(), StorageError> {
    let rows = conn.execute(
        "UPDATE accounts SET deleted = 1, version = version + 1, modified_at = ?1
         WHERE id = ?2 AND deleted = 0",
        rusqlite::params![now_iso8601(), id],
    )?;

    if rows == 0 {
        return Err(StorageError::NotFound(format!("account '{id}'")));
    }
    Ok(())
}

// ── Sync-aware variants ────────────────────────────────────────────────────────

/// Create a new account with atomic sync event recording.
pub fn create_account_with_sync(
    conn: &Connection,
    input: &NewAccount,
    ctx: &SyncContext,
) -> Result<Account, StorageError> {
    let db_tx = conn.unchecked_transaction()?;
    let result = create_account_with_sync_in(&db_tx, input, ctx)?;
    db_tx.commit()?;
    Ok(result)
}

/// Like [`create_account_with_sync`], inside a transaction the caller owns and commits.
pub fn create_account_with_sync_in(
    db_tx: &rusqlite::Transaction<'_>,
    input: &NewAccount,
    ctx: &SyncContext,
) -> Result<Account, StorageError> {
    let id = Uuid::now_v7().to_string();
    let now = now_iso8601();

    db_tx
        .execute(
            "INSERT INTO accounts (id, name, type, commodity, parent_id, note, created_at, modified_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)",
            rusqlite::params![
                id,
                input.name,
                input.account_type.as_str(),
                input.commodity,
                input.parent_id,
                input.note,
                now,
                now,
            ],
        )
        .map_err(|e| match e {
            rusqlite::Error::SqliteFailure(err, _)
                if err.code == rusqlite::ffi::ErrorCode::ConstraintViolation =>
            {
                StorageError::ConstraintViolation(format!(
                    "account name '{}' already exists",
                    input.name
                ))
            }
            other => StorageError::Database(other),
        })?;

    let payload = crate::sync::payload::to_bytes(&crate::sync::payload::AccountPayload {
        id: id.clone(),
        name: input.name.clone(),
        account_type: input.account_type.as_str().to_string(),
        commodity: input.commodity.clone(),
        parent_id: input.parent_id.clone(),
        note: input.note.clone(),
        created_at: now.clone(),
        modified_at: now.clone(),
        archived: false,
    })
    .map_err(|e| StorageError::InvalidInput(format!("failed to serialize account payload: {e}")))?;

    super::sync::record_event(
        db_tx,
        &ctx.device_id,
        "account",
        &id,
        "create",
        &payload,
        ctx.lamport_clock,
        1,
    )?;

    Ok(Account {
        id,
        name: input.name.clone(),
        account_type: input.account_type,
        commodity: input.commodity.clone(),
        parent_id: input.parent_id.clone(),
        note: input.note.clone(),
        created_at: now.clone(),
        modified_at: now,
        version: 1,
        deleted: false,
        archived: false,
    })
}

/// Soft-delete an account with atomic sync event recording.
pub fn soft_delete_account_with_sync(
    conn: &Connection,
    id: &str,
    ctx: &SyncContext,
) -> Result<(), StorageError> {
    let db_tx = conn.unchecked_transaction()?;

    // Read the current version so the emitted event carries the resulting
    // (post-delete) entity version, keeping event.version meaningful for the
    // remote apply path's staleness check.
    let current_version: i64 = db_tx
        .query_row(
            "SELECT version FROM accounts WHERE id = ?1 AND deleted = 0",
            [id],
            |row| row.get(0),
        )
        .map_err(|e| match e {
            rusqlite::Error::QueryReturnedNoRows => {
                StorageError::NotFound(format!("account '{id}'"))
            }
            other => StorageError::Database(other),
        })?;
    let new_version = current_version + 1;

    db_tx.execute(
        "UPDATE accounts SET deleted = 1, version = ?1, modified_at = ?2
         WHERE id = ?3 AND deleted = 0",
        rusqlite::params![new_version, now_iso8601(), id],
    )?;

    let payload =
        crate::sync::payload::to_bytes(&crate::sync::payload::DeletePayload { id: id.to_string() })
            .map_err(|e| {
                StorageError::InvalidInput(format!("failed to serialize delete payload: {e}"))
            })?;

    #[allow(clippy::cast_sign_loss, clippy::cast_possible_truncation)]
    let version_u32 = new_version as u32;

    super::sync::record_event(
        &db_tx,
        &ctx.device_id,
        "account",
        id,
        "delete",
        &payload,
        ctx.lamport_clock,
        version_u32,
    )?;

    db_tx.commit()?;
    Ok(())
}

/// Update an existing account with atomic sync event recording.
///
/// Mirrors [`update_account`] but, within the same `SQLite` transaction, also
/// records an `update` outbox event carrying the full post-update
/// [`AccountPayload`] so the change propagates on the next `sync push`. The
/// remote apply path already handles `Operation::Update` (it upserts via
/// [`apply_remote_account`]), so no read-side change is required.
pub fn update_account_with_sync(
    conn: &Connection,
    id: &str,
    update: &AccountUpdate,
    ctx: &SyncContext,
) -> Result<Account, StorageError> {
    let db_tx = conn.unchecked_transaction()?;

    let now = now_iso8601();
    let new_version = update.expected_version + 1;

    // Preserve the original creation timestamp so the emitted payload (and any
    // remote upsert it drives) keeps `created_at` stable across the update.
    let (created_at, archived): (String, bool) = db_tx
        .query_row(
            "SELECT created_at, archived FROM accounts WHERE id = ?1 AND deleted = 0",
            [id],
            |row| Ok((row.get(0)?, row.get::<_, i64>(1)? != 0)),
        )
        .map_err(|e| match e {
            rusqlite::Error::QueryReturnedNoRows => {
                StorageError::NotFound(format!("account '{id}'"))
            }
            other => StorageError::Database(other),
        })?;

    let rows = db_tx
        .execute(
            "UPDATE accounts
             SET name = ?1, type = ?2, commodity = ?3, parent_id = ?4, note = ?5,
                 modified_at = ?6, version = ?7
             WHERE id = ?8 AND version = ?9 AND deleted = 0",
            rusqlite::params![
                update.name,
                update.account_type.as_str(),
                update.commodity,
                update.parent_id,
                update.note,
                now,
                new_version,
                id,
                update.expected_version,
            ],
        )
        .map_err(|e| match e {
            rusqlite::Error::SqliteFailure(err, _)
                if err.code == rusqlite::ffi::ErrorCode::ConstraintViolation =>
            {
                StorageError::ConstraintViolation(format!(
                    "account name '{}' already exists",
                    update.name
                ))
            }
            other => StorageError::Database(other),
        })?;

    if rows == 0 {
        return Err(StorageError::Conflict(format!(
            "account '{id}' was modified or deleted (expected version {})",
            update.expected_version
        )));
    }

    let payload = crate::sync::payload::to_bytes(&crate::sync::payload::AccountPayload {
        id: id.to_string(),
        name: update.name.clone(),
        account_type: update.account_type.as_str().to_string(),
        commodity: update.commodity.clone(),
        parent_id: update.parent_id.clone(),
        note: update.note.clone(),
        created_at: created_at.clone(),
        modified_at: now.clone(),
        archived,
    })
    .map_err(|e| StorageError::InvalidInput(format!("failed to serialize account payload: {e}")))?;

    #[allow(clippy::cast_sign_loss, clippy::cast_possible_truncation)]
    let version_u32 = new_version as u32;

    super::sync::record_event(
        &db_tx,
        &ctx.device_id,
        "account",
        id,
        "update",
        &payload,
        ctx.lamport_clock,
        version_u32,
    )?;

    db_tx.commit()?;

    Ok(Account {
        id: id.to_string(),
        name: update.name.clone(),
        account_type: update.account_type,
        commodity: update.commodity.clone(),
        parent_id: update.parent_id.clone(),
        note: update.note.clone(),
        created_at,
        modified_at: now,
        version: new_version,
        deleted: false,
        archived,
    })
}

// ── Account lifecycle rules (release-alpha R-04) ─────────────────────────────

/// The five root accounts, each tied to one account type.
pub const ROOT_ACCOUNTS: [(&str, AccountType); 5] = [
    ("Assets", AccountType::Asset),
    ("Liabilities", AccountType::Liability),
    ("Equity", AccountType::Equity),
    ("Income", AccountType::Income),
    ("Expenses", AccountType::Expense),
];

/// Check a full account name for the alpha hierarchy (R-04):
///
/// - colon-separated segments, none empty, none with leading or trailing
///   whitespace, a tab, two consecutive spaces (hledger's account/amount
///   separator) or `;` (a journal comment), so the name survives export;
/// - the first segment is one of [`ROOT_ACCOUNTS`] and matches `account_type`.
///
/// # Errors
///
/// [`StorageError::InvalidInput`] naming the rule that failed.
pub fn validate_account_name(name: &str, account_type: AccountType) -> Result<(), StorageError> {
    let invalid = |why: &str| StorageError::InvalidInput(format!("invalid account name: {why}"));
    for segment in name.split(':') {
        if segment.is_empty() {
            return Err(invalid(
                "empty segment (check for a leading, trailing or doubled ':')",
            ));
        }
        if segment.trim() != segment {
            return Err(invalid("a segment starts or ends with whitespace"));
        }
        if segment.contains("  ") || segment.contains('\t') || segment.contains(';') {
            return Err(invalid("contains a tab, two consecutive spaces or ';'"));
        }
        if segment.chars().any(char::is_control) {
            return Err(invalid("contains a control character"));
        }
    }
    let root = name.split(':').next().unwrap_or_default();
    match ROOT_ACCOUNTS.iter().find(|(r, _)| *r == root) {
        None => Err(invalid(
            "it must start with Assets, Liabilities, Equity, Income or Expenses",
        )),
        Some((_, t)) if *t != account_type => Err(invalid(&format!(
            "'{root}' accounts must have type {}",
            t.as_str()
        ))),
        Some(_) => Ok(()),
    }
}

/// Reject a name that collides with another active account (archived ones
/// included), ignoring case so `Assets:Bank` and `assets:bank` can't coexist.
///
/// # Errors
///
/// [`StorageError::ConstraintViolation`] naming the existing account.
pub fn ensure_account_name_free(
    conn: &Connection,
    name: &str,
    except_id: Option<&str>,
) -> Result<(), StorageError> {
    let existing: Option<String> = conn
        .query_row(
            "SELECT id FROM accounts
             WHERE deleted = 0 AND lower(name) = lower(?1) AND id IS NOT ?2
             LIMIT 1",
            rusqlite::params![name, except_id],
            |row| row.get(0),
        )
        .optional()?;
    match existing {
        // The message leaves the name out (N-12); the user just typed it.
        Some(_) => Err(StorageError::ConstraintViolation(
            "another account already has this name (ignoring case)".into(),
        )),
        None => Ok(()),
    }
}

/// Whether the active account with this id (or, for legacy callers, this
/// exact name) is archived. `None` if there is no such active account.
///
/// # Errors
///
/// [`StorageError::Database`] on a query failure.
pub fn account_archived(conn: &Connection, id_or_name: &str) -> Result<Option<bool>, StorageError> {
    Ok(conn
        .query_row(
            "SELECT archived FROM accounts
             WHERE deleted = 0 AND (id = ?1 OR name = ?1)
             ORDER BY id = ?1 DESC LIMIT 1",
            [id_or_name],
            |row| row.get::<_, i64>(0),
        )
        .optional()?
        .map(|v| v != 0))
}

/// Rename an account inside the caller's transaction, keeping its id, type
/// and every posting (R-04). The new name follows [`validate_account_name`]
/// for the account's type and must not collide with another active account.
/// Sub-accounts are separate accounts and keep their names. Records an
/// `update` outbox event.
///
/// # Errors
///
/// `NotFound` for an unknown or deleted account, `InvalidInput` for a name
/// that breaks the rules, `ConstraintViolation` for a collision.
pub fn rename_account_with_sync_in(
    db_tx: &rusqlite::Transaction<'_>,
    id: &str,
    new_name: &str,
    ctx: &SyncContext,
) -> Result<Account, StorageError> {
    let current = get_account(db_tx, id, &ListOptions::default())?
        .ok_or_else(|| StorageError::NotFound(format!("account '{id}'")))?;
    validate_account_name(new_name, current.account_type)?;
    ensure_account_name_free(db_tx, new_name, Some(id))?;
    write_account_change(db_tx, &current, new_name, current.archived, ctx)
}

/// Archive (`true`) or restore (`false`) an account inside the caller's
/// transaction. An archived account keeps its name, postings and balance
/// history, is hidden from pickers, and refuses new postings (R-04). Records an
/// `update` outbox event. A no-op change still succeeds.
///
/// # Errors
///
/// `NotFound` for an unknown or deleted account.
pub fn set_account_archived_with_sync_in(
    db_tx: &rusqlite::Transaction<'_>,
    id: &str,
    archived: bool,
    ctx: &SyncContext,
) -> Result<Account, StorageError> {
    let current = get_account(db_tx, id, &ListOptions::default())?
        .ok_or_else(|| StorageError::NotFound(format!("account '{id}'")))?;
    if current.archived == archived {
        return Ok(current);
    }
    write_account_change(db_tx, &current, &current.name.clone(), archived, ctx)
}

/// Write a new name and archived flag for `current`, bump its version and
/// record the full post-change payload as an `update` event.
fn write_account_change(
    db_tx: &rusqlite::Transaction<'_>,
    current: &Account,
    name: &str,
    archived: bool,
    ctx: &SyncContext,
) -> Result<Account, StorageError> {
    let now = now_iso8601();
    let version = current.version + 1;
    db_tx
        .execute(
            "UPDATE accounts SET name = ?1, archived = ?2, modified_at = ?3, version = ?4
             WHERE id = ?5 AND version = ?6 AND deleted = 0",
            rusqlite::params![name, archived, now, version, current.id, current.version],
        )
        .map_err(|e| match e {
            rusqlite::Error::SqliteFailure(err, _)
                if err.code == rusqlite::ffi::ErrorCode::ConstraintViolation =>
            {
                StorageError::ConstraintViolation(format!("account name '{name}' already exists"))
            }
            other => StorageError::Database(other),
        })?;

    let updated = Account {
        name: name.to_string(),
        archived,
        modified_at: now,
        version,
        ..current.clone()
    };
    let payload = crate::sync::payload::to_bytes(&crate::sync::payload::AccountPayload {
        id: updated.id.clone(),
        name: updated.name.clone(),
        account_type: updated.account_type.as_str().to_string(),
        commodity: updated.commodity.clone(),
        parent_id: updated.parent_id.clone(),
        note: updated.note.clone(),
        created_at: updated.created_at.clone(),
        modified_at: updated.modified_at.clone(),
        archived,
    })
    .map_err(|e| StorageError::InvalidInput(format!("failed to serialize account payload: {e}")))?;
    #[allow(clippy::cast_sign_loss, clippy::cast_possible_truncation)]
    let version_u32 = version as u32;
    super::sync::record_event(
        db_tx,
        &ctx.device_id,
        "account",
        &updated.id,
        "update",
        &payload,
        ctx.lamport_clock,
        version_u32,
    )?;
    Ok(updated)
}

// ── Remote apply (sync ingest) ───────────────────────────────────────────────

/// Apply a remote `Create`/`Update` account event to the canonical table.
///
/// Upserts the account by its **explicit** `payload.id` (unlike
/// [`create_account`], which mints a fresh id). This is the apply half of the
/// sync pipeline: it writes only the canonical table and **never** records a
/// `sync_events` outbox row, so applied remote events do not echo back into our
/// own outbox.
///
/// Staleness rule: the event is applied iff the account does not exist locally
/// **or** the incoming `version` is strictly greater than the local row's
/// version. An equal-or-older version is treated as already-seen and skipped.
///
/// Returns `true` if the row was written, `false` if the event was stale.
pub fn apply_remote_account(
    conn: &Connection,
    payload: &crate::sync::payload::AccountPayload,
    version: i64,
) -> Result<bool, StorageError> {
    // Validate the account-type string before touching the table.
    let account_type = AccountType::from_str(&payload.account_type)?;

    if let Some(local_version) = current_account_version(conn, &payload.id)?
        && local_version >= version
    {
        return Ok(false);
    }

    conn.execute(
        "INSERT INTO accounts
             (id, name, type, commodity, parent_id, note, created_at, modified_at, version, deleted,
              archived)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, 0, ?10)
         ON CONFLICT(id) DO UPDATE SET
             name = excluded.name,
             type = excluded.type,
             commodity = excluded.commodity,
             parent_id = excluded.parent_id,
             note = excluded.note,
             created_at = excluded.created_at,
             modified_at = excluded.modified_at,
             version = excluded.version,
             deleted = 0,
             archived = excluded.archived",
        rusqlite::params![
            payload.id,
            payload.name,
            account_type.as_str(),
            payload.commodity,
            payload.parent_id,
            payload.note,
            payload.created_at,
            payload.modified_at,
            version,
            payload.archived,
        ],
    )
    .map_err(|e| match e {
        rusqlite::Error::SqliteFailure(err, _)
            if err.code == rusqlite::ffi::ErrorCode::ConstraintViolation =>
        {
            StorageError::ConstraintViolation(format!(
                "remote account name '{}' collides with a local active account",
                payload.name
            ))
        }
        other => StorageError::Database(other),
    })?;

    Ok(true)
}

/// Apply a remote `Delete` account event (soft delete by explicit id).
///
/// No-op (returns `false`) if the account is unknown locally or the incoming
/// `version` is not strictly greater than the local row's version. The
/// unknown-id no-op, combined with batch-level vector-clock dominance in the
/// merge step, prevents a stale create from resurrecting a deleted account.
pub fn apply_remote_account_delete(
    conn: &Connection,
    id: &str,
    version: i64,
) -> Result<bool, StorageError> {
    match current_account_version(conn, id)? {
        Some(local_version) if local_version < version => {
            conn.execute(
                "UPDATE accounts SET deleted = 1, version = ?1, modified_at = ?2 WHERE id = ?3",
                rusqlite::params![version, now_iso8601(), id],
            )?;
            Ok(true)
        }
        _ => Ok(false),
    }
}

/// Current version of an account row (including soft-deleted rows), if it exists.
pub(crate) fn current_account_version(
    conn: &Connection,
    id: &str,
) -> Result<Option<i64>, StorageError> {
    let mut stmt = conn.prepare("SELECT version FROM accounts WHERE id = ?1")?;
    let result = stmt
        .query_row([id], |row| row.get::<_, i64>(0))
        .optional()?;
    Ok(result)
}

// ── Helpers ────────────────────────────────────────────────────────────────────

fn now_iso8601() -> String {
    chrono::Utc::now().to_rfc3339()
}

fn row_to_account(row: &rusqlite::Row<'_>) -> rusqlite::Result<Account> {
    let type_str: String = row.get(2)?;
    let account_type =
        AccountType::from_str(&type_str).map_err(|_| rusqlite::Error::InvalidQuery)?;

    Ok(Account {
        id: row.get(0)?,
        name: row.get(1)?,
        account_type,
        commodity: row.get(3)?,
        parent_id: row.get(4)?,
        note: row.get(5)?,
        created_at: row.get(6)?,
        modified_at: row.get(7)?,
        version: row.get(8)?,
        deleted: row.get::<_, i64>(9)? != 0,
        archived: row.get::<_, i64>(10)? != 0,
    })
}

/// Extension trait for optional query results.
trait OptionalExt<T> {
    fn optional(self) -> Result<Option<T>, rusqlite::Error>;
}

impl<T> OptionalExt<T> for rusqlite::Result<T> {
    fn optional(self) -> Result<Option<T>, rusqlite::Error> {
        match self {
            Ok(v) => Ok(Some(v)),
            Err(rusqlite::Error::QueryReturnedNoRows) => Ok(None),
            Err(e) => Err(e),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::storage::schema::initialize;

    // ── R-04 lifecycle ──────────────────────────────────────────────────────

    fn ctx(conn: &Connection) -> SyncContext {
        SyncContext {
            device_id: crate::storage::sync::device_id(conn).unwrap(),
            lamport_clock: crate::storage::sync::tick_lamport(conn).unwrap(),
        }
    }

    fn new_account(conn: &Connection, name: &str, account_type: AccountType) -> Account {
        let tx = conn.unchecked_transaction().unwrap();
        let c = ctx(&tx);
        let a = create_account_with_sync_in(
            &tx,
            &NewAccount {
                name: name.into(),
                account_type,
                commodity: None,
                parent_id: None,
                note: None,
            },
            &c,
        )
        .unwrap();
        tx.commit().unwrap();
        a
    }

    #[test]
    fn account_names_follow_the_five_root_hierarchy() {
        for ok in ["Assets", "Assets:Bank:Checking", "Assets:My Bank"] {
            validate_account_name(ok, AccountType::Asset).unwrap();
        }
        validate_account_name("Expenses:Food", AccountType::Expense).unwrap();
        for bad in [
            "",
            "Bank",
            "assets:Bank",
            "Assets:",
            ":Assets",
            "Assets::Bank",
            "Assets: Bank",
            "Assets:Bank ",
            "Assets:My  Bank",
            "Assets:Bank;x",
            "Assets:Ba\tnk",
            "Revenue:Salary",
        ] {
            assert!(
                validate_account_name(bad, AccountType::Asset).is_err(),
                "{bad:?}"
            );
        }
        let err = validate_account_name("Expenses:Food", AccountType::Asset).unwrap_err();
        assert!(err.to_string().contains("type expense"), "{err}");
    }

    #[test]
    fn rename_keeps_identity_history_and_syncs() {
        let conn = setup();
        let cash = new_account(&conn, "Assets:Cash", AccountType::Asset);
        let tx = conn.unchecked_transaction().unwrap();
        let c = ctx(&tx);
        let renamed = rename_account_with_sync_in(&tx, &cash.id, "Assets:Wallet", &c).unwrap();
        tx.commit().unwrap();
        assert_eq!(renamed.id, cash.id);
        assert_eq!(renamed.version, cash.version + 1);
        let stored = get_account(&conn, &cash.id, &ListOptions::default())
            .unwrap()
            .unwrap();
        assert_eq!(stored.name, "Assets:Wallet");
        let events = crate::storage::sync::pending_events(&conn).unwrap();
        let last = events.last().unwrap();
        assert_eq!(
            (last.entity_id.as_str(), last.operation.as_str()),
            (cash.id.as_str(), "update")
        );
    }

    #[test]
    fn rename_rejects_collisions_wrong_roots_and_unknown_accounts() {
        let conn = setup();
        let cash = new_account(&conn, "Assets:Cash", AccountType::Asset);
        let bank = new_account(&conn, "Assets:Bank", AccountType::Asset);
        let tx = conn.unchecked_transaction().unwrap();
        let c = ctx(&tx);
        for (id, name) in [
            (&cash.id, "Assets:Bank"),
            (&cash.id, "assets:bank"),
            (&cash.id, "ASSETS:BANK"),
            (&cash.id, "Liabilities:Cash"),
            (&cash.id, "Assets::Cash"),
        ] {
            assert!(
                rename_account_with_sync_in(&tx, id, name, &c).is_err(),
                "{name}"
            );
        }
        assert!(matches!(
            rename_account_with_sync_in(&tx, "missing", "Assets:X", &c),
            Err(StorageError::NotFound(_))
        ));
        // Renaming to its own name (or a case change of it) is allowed.
        rename_account_with_sync_in(&tx, &bank.id, "Assets:BANK", &c).unwrap();
        // Archived accounts still own their names.
        set_account_archived_with_sync_in(&tx, &cash.id, true, &c).unwrap();
        assert!(matches!(
            ensure_account_name_free(&tx, "Assets:Cash", None),
            Err(StorageError::ConstraintViolation(_))
        ));
    }

    #[test]
    fn archive_hides_nothing_but_refuses_new_postings_and_syncs() {
        use crate::storage::transactions::{
            NewPosting, NewTransaction, TransactionStatus, create_transaction_with_sync_in,
        };
        let conn = setup();
        let cash = new_account(&conn, "Assets:Cash", AccountType::Asset);
        let equity = new_account(&conn, "Equity:Opening", AccountType::Equity);
        let txn = |amount: &str| NewTransaction {
            date: "2024-01-01".into(),
            status: TransactionStatus::Cleared,
            code: None,
            description: "x".into(),
            comment: None,
            postings: vec![
                NewPosting {
                    account_id: cash.id.clone(),
                    amount_quantity: Some(amount.into()),
                    amount_commodity: None,
                    balance_assertion_quantity: None,
                    balance_assertion_commodity: None,
                },
                NewPosting {
                    account_id: equity.id.clone(),
                    amount_quantity: Some(format!("-{amount}")),
                    amount_commodity: None,
                    balance_assertion_quantity: None,
                    balance_assertion_commodity: None,
                },
            ],
            tags: Vec::new(),
        };
        let tx = conn.unchecked_transaction().unwrap();
        let c = ctx(&tx);
        create_transaction_with_sync_in(&tx, &txn("5"), &c).unwrap();
        let archived = set_account_archived_with_sync_in(&tx, &cash.id, true, &c).unwrap();
        assert!(archived.archived);
        let err = create_transaction_with_sync_in(&tx, &txn("1"), &c).unwrap_err();
        assert!(err.to_string().contains("archived"), "{err}");
        tx.commit().unwrap();

        // History stays; the archived flag round-trips through storage and sync.
        assert_eq!(
            crate::storage::transactions::list_transactions(&conn, &ListOptions::default())
                .unwrap()
                .len(),
            1
        );
        let stored = get_account(&conn, &cash.id, &ListOptions::default())
            .unwrap()
            .unwrap();
        assert!(stored.archived);
        let event = crate::storage::sync::pending_events(&conn)
            .unwrap()
            .pop()
            .unwrap();
        let payload: crate::sync::payload::AccountPayload =
            serde_json::from_slice(&event.payload).unwrap();
        assert!(payload.archived);

        // Restoring allows postings again.
        let tx = conn.unchecked_transaction().unwrap();
        let c = ctx(&tx);
        set_account_archived_with_sync_in(&tx, &cash.id, false, &c).unwrap();
        create_transaction_with_sync_in(&tx, &txn("1"), &c).unwrap();
        tx.commit().unwrap();
    }

    fn setup() -> Connection {
        let mut conn = Connection::open_in_memory().unwrap();
        initialize(&mut conn).unwrap();
        conn
    }

    fn sample_account() -> NewAccount {
        NewAccount {
            name: "Assets:Checking:Chase".into(),
            account_type: AccountType::Asset,
            commodity: Some("USD".into()),
            parent_id: None,
            note: Some("Primary checking".into()),
        }
    }

    // --- Create ---

    #[test]
    fn create_account_succeeds() {
        let conn = setup();
        let acct = create_account(&conn, &sample_account()).unwrap();

        assert!(!acct.id.is_empty(), "expected `acct.id` to be non-empty");
        assert_eq!(acct.name, "Assets:Checking:Chase");
        assert_eq!(acct.account_type, AccountType::Asset);
        assert_eq!(acct.commodity.as_deref(), Some("USD"));
        assert_eq!(acct.version, 1);
        assert!(!acct.deleted);
    }

    #[test]
    fn create_duplicate_name_fails() {
        let conn = setup();
        create_account(&conn, &sample_account()).unwrap();

        let result = create_account(&conn, &sample_account());
        assert!(matches!(result, Err(StorageError::ConstraintViolation(_))));
    }

    #[test]
    fn create_after_soft_delete_reuses_name() {
        let conn = setup();
        let acct = create_account(&conn, &sample_account()).unwrap();
        soft_delete_account(&conn, &acct.id).unwrap();

        // Same name should now be available
        let acct2 = create_account(&conn, &sample_account()).unwrap();
        assert_ne!(acct.id, acct2.id);
        assert_eq!(acct2.name, "Assets:Checking:Chase");
    }

    // --- Get ---

    #[test]
    fn get_account_by_id() {
        let conn = setup();
        let created = create_account(&conn, &sample_account()).unwrap();

        let fetched = get_account(&conn, &created.id, &ListOptions::default())
            .unwrap()
            .unwrap();
        assert_eq!(fetched.id, created.id);
        assert_eq!(fetched.name, created.name);
    }

    #[test]
    fn get_deleted_account_excluded_by_default() {
        let conn = setup();
        let acct = create_account(&conn, &sample_account()).unwrap();
        soft_delete_account(&conn, &acct.id).unwrap();

        assert!(
            get_account(&conn, &acct.id, &ListOptions::default())
                .unwrap()
                .is_none()
        );
    }

    #[test]
    fn get_deleted_account_with_include_deleted() {
        let conn = setup();
        let acct = create_account(&conn, &sample_account()).unwrap();
        soft_delete_account(&conn, &acct.id).unwrap();

        let opts = ListOptions {
            include_deleted: true,
        };
        let fetched = get_account(&conn, &acct.id, &opts).unwrap().unwrap();
        assert!(fetched.deleted);
    }

    #[test]
    fn get_nonexistent_returns_none() {
        let conn = setup();
        assert!(
            get_account(&conn, "no-such-id", &ListOptions::default())
                .unwrap()
                .is_none()
        );
    }

    #[test]
    fn get_by_name() {
        let conn = setup();
        let created = create_account(&conn, &sample_account()).unwrap();

        let fetched = get_account_by_name(&conn, "Assets:Checking:Chase")
            .unwrap()
            .unwrap();
        assert_eq!(fetched.id, created.id);
    }

    // --- List ---

    #[test]
    fn list_accounts_sorted_by_name() {
        let conn = setup();
        create_account(
            &conn,
            &NewAccount {
                name: "Expenses:Food".into(),
                account_type: AccountType::Expense,
                commodity: None,
                parent_id: None,
                note: None,
            },
        )
        .unwrap();
        create_account(
            &conn,
            &NewAccount {
                name: "Assets:Cash".into(),
                account_type: AccountType::Asset,
                commodity: None,
                parent_id: None,
                note: None,
            },
        )
        .unwrap();

        let accounts = list_accounts(&conn, &ListOptions::default()).unwrap();
        assert_eq!(accounts.len(), 2);
        assert_eq!(accounts[0].name, "Assets:Cash");
        assert_eq!(accounts[1].name, "Expenses:Food");
    }

    #[test]
    fn list_excludes_deleted_by_default() {
        let conn = setup();
        let acct = create_account(&conn, &sample_account()).unwrap();
        soft_delete_account(&conn, &acct.id).unwrap();

        assert!(
            list_accounts(&conn, &ListOptions::default())
                .unwrap()
                .is_empty()
        );
    }

    // --- Update ---

    #[test]
    fn update_account_succeeds() {
        let conn = setup();
        let acct = create_account(&conn, &sample_account()).unwrap();

        let updated = update_account(
            &conn,
            &acct.id,
            &AccountUpdate {
                name: "Assets:Checking:BofA".into(),
                account_type: AccountType::Asset,
                commodity: Some("USD".into()),
                parent_id: None,
                note: Some("Switched banks".into()),
                expected_version: 1,
            },
        )
        .unwrap();

        assert_eq!(updated.name, "Assets:Checking:BofA");
        assert_eq!(updated.version, 2);
    }

    #[test]
    fn update_with_wrong_version_fails() {
        let conn = setup();
        let acct = create_account(&conn, &sample_account()).unwrap();

        let result = update_account(
            &conn,
            &acct.id,
            &AccountUpdate {
                name: "New Name".into(),
                account_type: AccountType::Asset,
                commodity: None,
                parent_id: None,
                note: None,
                expected_version: 99,
            },
        );
        assert!(matches!(result, Err(StorageError::Conflict(_))));
    }

    // --- Soft delete ---

    #[test]
    fn soft_delete_preserves_row() {
        let conn = setup();
        let acct = create_account(&conn, &sample_account()).unwrap();
        soft_delete_account(&conn, &acct.id).unwrap();

        let opts = ListOptions {
            include_deleted: true,
        };
        let all = list_accounts(&conn, &opts).unwrap();
        assert_eq!(all.len(), 1);
        assert!(all[0].deleted);
        assert_eq!(all[0].version, 2); // bumped from 1 to 2
    }

    #[test]
    fn soft_delete_nonexistent_fails() {
        let conn = setup();
        assert!(matches!(
            soft_delete_account(&conn, "no-such-id"),
            Err(StorageError::NotFound(_))
        ));
    }

    #[test]
    fn double_soft_delete_fails() {
        let conn = setup();
        let acct = create_account(&conn, &sample_account()).unwrap();
        soft_delete_account(&conn, &acct.id).unwrap();

        assert!(matches!(
            soft_delete_account(&conn, &acct.id),
            Err(StorageError::NotFound(_))
        ));
    }

    // --- All account types ---

    #[test]
    fn all_account_types_round_trip() {
        let conn = setup();
        for (i, at) in [
            AccountType::Asset,
            AccountType::Liability,
            AccountType::Income,
            AccountType::Expense,
            AccountType::Equity,
        ]
        .iter()
        .enumerate()
        {
            let acct = create_account(
                &conn,
                &NewAccount {
                    name: format!("Type{i}:Test"),
                    account_type: *at,
                    commodity: None,
                    parent_id: None,
                    note: None,
                },
            )
            .unwrap();

            let fetched = get_account(&conn, &acct.id, &ListOptions::default())
                .unwrap()
                .unwrap();
            assert_eq!(fetched.account_type, *at);
        }
    }

    // --- Sync emitter ---

    fn sync_ctx(device: &str, lamport: u64) -> SyncContext {
        SyncContext {
            device_id: device.into(),
            lamport_clock: lamport,
        }
    }

    #[test]
    fn update_account_with_sync_emits_update_event() {
        use crate::storage::sync::pending_events;

        let conn = setup();
        let acct =
            create_account_with_sync(&conn, &sample_account(), &sync_ctx("dev_a", 1)).unwrap();

        let updated = update_account_with_sync(
            &conn,
            &acct.id,
            &AccountUpdate {
                name: "Assets:Checking:Renamed".into(),
                account_type: acct.account_type,
                commodity: acct.commodity.clone(),
                parent_id: acct.parent_id.clone(),
                note: acct.note.clone(),
                expected_version: acct.version,
            },
            &sync_ctx("dev_a", 2),
        )
        .unwrap();

        // Canonical row reflects the update, keeping the original created_at.
        assert_eq!(updated.name, "Assets:Checking:Renamed");
        assert_eq!(updated.version, acct.version + 1);
        assert_eq!(updated.created_at, acct.created_at);
        let fetched = get_account(&conn, &acct.id, &ListOptions::default())
            .unwrap()
            .unwrap();
        assert_eq!(fetched.name, "Assets:Checking:Renamed");

        // Exactly one create + one update event landed in the outbox.
        let pending = pending_events(&conn).unwrap();
        assert_eq!(pending.len(), 2);
        let update_ev = pending
            .iter()
            .find(|e| e.operation == "update")
            .expect("update event recorded");
        assert_eq!(update_ev.entity_type, "account");
        assert_eq!(update_ev.entity_id, acct.id);
        #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
        let expected_version = updated.version as u32;
        assert_eq!(update_ev.version, expected_version);
    }

    #[test]
    fn update_account_with_sync_version_conflict_emits_nothing() {
        use crate::storage::sync::pending_event_count;

        let conn = setup();
        let acct =
            create_account_with_sync(&conn, &sample_account(), &sync_ctx("dev_a", 1)).unwrap();

        // Stale expected_version is rejected and records no outbox event.
        let result = update_account_with_sync(
            &conn,
            &acct.id,
            &AccountUpdate {
                name: "Assets:Checking:Stale".into(),
                account_type: acct.account_type,
                commodity: acct.commodity.clone(),
                parent_id: acct.parent_id.clone(),
                note: acct.note.clone(),
                expected_version: acct.version + 99,
            },
            &sync_ctx("dev_a", 2),
        );
        assert!(matches!(result, Err(StorageError::Conflict(_))));

        // Only the original create event remains; the failed update rolled back.
        assert_eq!(pending_event_count(&conn).unwrap(), 1);
    }
}
