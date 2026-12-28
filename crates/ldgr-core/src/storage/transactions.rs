//! Transaction and posting CRUD operations.
//!
//! Transactions are the atomic unit of double-entry accounting. Each transaction
//! contains two or more postings that must balance (enforced by the accounting
//! module, not at the storage layer).
//!
//! Creating or updating a transaction is atomic: the transaction row and all its
//! postings are written in a single `SQLite` transaction.

use rusqlite::Connection;
use uuid::Uuid;

use super::accounts::ListOptions;
use super::error::StorageError;
use super::sync::SyncContext;
use crate::accounting::tags::{self, Tag};

// ── Types ──────────────────────────────────────────────────────────────────────

/// Transaction status (cleared, pending, or unmarked).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TransactionStatus {
    Unmarked,
    Pending,
    Cleared,
}

impl TransactionStatus {
    /// Convert to the string stored in `SQLite`.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Unmarked => "unmarked",
            Self::Pending => "pending",
            Self::Cleared => "cleared",
        }
    }

    pub(crate) fn from_str(s: &str) -> Result<Self, StorageError> {
        match s {
            "unmarked" => Ok(Self::Unmarked),
            "pending" => Ok(Self::Pending),
            "cleared" => Ok(Self::Cleared),
            _ => Err(StorageError::InvalidInput(format!(
                "unknown transaction status: {s}"
            ))),
        }
    }
}

/// A persisted transaction with its postings.
#[derive(Debug, Clone)]
pub struct Transaction {
    pub id: String,
    pub date: String,
    pub status: TransactionStatus,
    pub code: Option<String>,
    pub description: String,
    pub comment: Option<String>,
    pub created_at: String,
    pub modified_at: String,
    pub version: i64,
    pub deleted: bool,
    pub postings: Vec<Posting>,
    /// Structured tags, in key order (release-alpha R-05).
    pub tags: Vec<Tag>,
}

/// A persisted posting row.
#[derive(Debug, Clone)]
pub struct Posting {
    pub id: String,
    pub transaction_id: String,
    pub account_id: String,
    pub amount_quantity: Option<String>,
    pub amount_commodity: Option<String>,
    pub balance_assertion_quantity: Option<String>,
    pub balance_assertion_commodity: Option<String>,
    pub posting_order: i64,
    pub created_at: String,
    pub version: i64,
}

/// Input for creating a new transaction.
#[derive(Debug, Clone)]
pub struct NewTransaction {
    pub date: String,
    pub status: TransactionStatus,
    pub code: Option<String>,
    pub description: String,
    pub comment: Option<String>,
    pub postings: Vec<NewPosting>,
    /// Tags to store, already validated by [`tags::normalize_tags`] (any
    /// order; stored and read in key order).
    pub tags: Vec<Tag>,
}

/// Input for a new posting within a transaction.
#[derive(Debug, Clone)]
pub struct NewPosting {
    pub account_id: String,
    pub amount_quantity: Option<String>,
    pub amount_commodity: Option<String>,
    pub balance_assertion_quantity: Option<String>,
    pub balance_assertion_commodity: Option<String>,
}

/// Input for updating an existing transaction (full replacement).
#[derive(Debug, Clone)]
pub struct TransactionUpdate {
    pub date: String,
    pub status: TransactionStatus,
    pub code: Option<String>,
    pub description: String,
    pub comment: Option<String>,
    pub postings: Vec<NewPosting>,
    /// The transaction's tags after the edit (they replace the stored ones).
    pub tags: Vec<Tag>,
    /// Parallel to `postings`: the id of the stored posting each one edits
    /// (keeping its id, creation time and balance assertion), or `None` for a
    /// new posting. Empty means every posting is new. Only
    /// [`update_transaction_with_sync_in`] honours it.
    pub retained_posting_ids: Vec<Option<String>>,
    /// Must match the current version or the update is rejected.
    pub expected_version: i64,
}

// ── CRUD operations ────────────────────────────────────────────────────────────

/// Create a new transaction with its postings atomically.
///
/// # Errors
///
/// Returns [`StorageError::InvalidInput`] if the postings list is empty.
pub fn create_transaction(
    conn: &Connection,
    input: &NewTransaction,
) -> Result<Transaction, StorageError> {
    if input.postings.is_empty() {
        return Err(StorageError::InvalidInput(
            "transaction must have at least one posting".into(),
        ));
    }

    let txn_id = Uuid::now_v7().to_string();
    let now = now_iso8601();

    let db_tx = conn.unchecked_transaction()?;
    ensure_postable(&db_tx, &input.postings)?;

    db_tx.execute(
        "INSERT INTO transactions (id, date, status, code, description, comment, created_at, modified_at)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)",
        rusqlite::params![
            txn_id,
            input.date,
            input.status.as_str(),
            input.code,
            input.description,
            input.comment,
            now,
            now,
        ],
    )?;

    let postings = insert_postings(&db_tx, &txn_id, &input.postings, &now)?;
    write_tags(&db_tx, &txn_id, &input.tags)?;

    db_tx.commit()?;

    Ok(Transaction {
        id: txn_id,
        date: input.date.clone(),
        status: input.status,
        code: input.code.clone(),
        description: input.description.clone(),
        comment: input.comment.clone(),
        created_at: now.clone(),
        modified_at: now,
        version: 1,
        deleted: false,
        postings,
        tags: sorted_tags(&input.tags),
    })
}

/// Get a transaction by ID, including its postings.
///
/// Postings reference accounts that may be soft-deleted (historical data).
pub fn get_transaction(
    conn: &Connection,
    id: &str,
    opts: &ListOptions,
) -> Result<Option<Transaction>, StorageError> {
    let sql = if opts.include_deleted {
        "SELECT id, date, status, code, description, comment, created_at, modified_at, version, deleted
         FROM transactions WHERE id = ?1"
    } else {
        "SELECT id, date, status, code, description, comment, created_at, modified_at, version, deleted
         FROM transactions WHERE id = ?1 AND deleted = 0"
    };

    let mut stmt = conn.prepare(sql)?;
    let txn = match stmt.query_row([id], row_to_transaction_header) {
        Ok(t) => t,
        Err(rusqlite::Error::QueryReturnedNoRows) => return Ok(None),
        Err(e) => return Err(e.into()),
    };

    let postings = fetch_postings(conn, &txn.id)?;
    let tags = fetch_tags(conn, &txn.id)?;
    Ok(Some(Transaction {
        postings,
        tags,
        ..txn
    }))
}

/// List all transactions with their postings.
pub fn list_transactions(
    conn: &Connection,
    opts: &ListOptions,
) -> Result<Vec<Transaction>, StorageError> {
    let sql = if opts.include_deleted {
        "SELECT id, date, status, code, description, comment, created_at, modified_at, version, deleted
         FROM transactions ORDER BY date DESC, id DESC"
    } else {
        "SELECT id, date, status, code, description, comment, created_at, modified_at, version, deleted
         FROM transactions WHERE deleted = 0 ORDER BY date DESC, id DESC"
    };

    let mut stmt = conn.prepare(sql)?;
    let headers: Vec<Transaction> = stmt
        .query_map([], row_to_transaction_header)?
        .collect::<Result<Vec<_>, _>>()?;

    // One query each for every transaction's postings and tags, not one per
    // transaction.
    let mut all_postings = fetch_all_postings(conn)?;
    let mut all_tags = fetch_all_tags(conn)?;
    let mut result = Vec::with_capacity(headers.len());
    for txn in headers {
        let postings = all_postings.remove(&txn.id).unwrap_or_default();
        let tags = all_tags.remove(&txn.id).unwrap_or_default();
        result.push(Transaction {
            postings,
            tags,
            ..txn
        });
    }

    Ok(result)
}

/// Update a transaction and replace all its postings atomically.
///
/// Uses optimistic concurrency via `expected_version`.
///
/// # Errors
///
/// Returns [`StorageError::Conflict`] on version mismatch,
/// [`StorageError::InvalidInput`] if postings list is empty.
pub fn update_transaction(
    conn: &Connection,
    id: &str,
    update: &TransactionUpdate,
) -> Result<Transaction, StorageError> {
    if update.postings.is_empty() {
        return Err(StorageError::InvalidInput(
            "transaction must have at least one posting".into(),
        ));
    }
    if !update.retained_posting_ids.is_empty() {
        return Err(StorageError::InvalidInput(
            "retained posting ids need update_transaction_with_sync_in".into(),
        ));
    }

    let now = now_iso8601();
    let new_version = next_version(update.expected_version)?;

    let db_tx = conn.unchecked_transaction()?;
    ensure_postable(&db_tx, &update.postings)?;

    let rows = db_tx.execute(
        "UPDATE transactions
         SET date = ?1, status = ?2, code = ?3, description = ?4, comment = ?5,
             modified_at = ?6, version = ?7
         WHERE id = ?8 AND version = ?9 AND deleted = 0",
        rusqlite::params![
            update.date,
            update.status.as_str(),
            update.code,
            update.description,
            update.comment,
            now,
            new_version,
            id,
            update.expected_version,
        ],
    )?;

    if rows == 0 {
        db_tx.rollback()?;
        return Err(StorageError::Conflict(format!(
            "transaction '{id}' was modified or deleted (expected version {})",
            update.expected_version
        )));
    }

    // Replace postings: delete old, insert new
    db_tx.execute("DELETE FROM postings WHERE transaction_id = ?1", [id])?;
    let postings = insert_postings(&db_tx, id, &update.postings, &now)?;
    write_tags(&db_tx, id, &update.tags)?;

    db_tx.commit()?;

    Ok(Transaction {
        id: id.to_string(),
        date: update.date.clone(),
        status: update.status,
        code: update.code.clone(),
        description: update.description.clone(),
        comment: update.comment.clone(),
        created_at: String::new(),
        modified_at: now,
        version: new_version,
        deleted: false,
        postings,
        tags: sorted_tags(&update.tags),
    })
}

/// Soft-delete a transaction by setting `deleted = 1`.
///
/// Postings are preserved (they reference the soft-deleted transaction).
pub fn soft_delete_transaction(conn: &Connection, id: &str) -> Result<(), StorageError> {
    let rows = conn.execute(
        "UPDATE transactions SET deleted = 1, version = version + 1, modified_at = ?1
         WHERE id = ?2 AND deleted = 0",
        rusqlite::params![now_iso8601(), id],
    )?;

    if rows == 0 {
        return Err(StorageError::NotFound(format!("transaction '{id}'")));
    }
    Ok(())
}

// ── Sync-aware variants ────────────────────────────────────────────────────────

/// Create a new transaction with postings and atomic sync event recording.
pub fn create_transaction_with_sync(
    conn: &Connection,
    input: &NewTransaction,
    ctx: &SyncContext,
) -> Result<Transaction, StorageError> {
    let db_tx = conn.unchecked_transaction()?;
    let result = create_transaction_with_sync_in(&db_tx, input, ctx)?;
    db_tx.commit()?;
    Ok(result)
}

/// Like [`create_transaction_with_sync`], inside a transaction the caller owns and commits.
pub fn create_transaction_with_sync_in(
    db_tx: &rusqlite::Transaction<'_>,
    input: &NewTransaction,
    ctx: &SyncContext,
) -> Result<Transaction, StorageError> {
    if input.postings.is_empty() {
        return Err(StorageError::InvalidInput(
            "transaction must have at least one posting".into(),
        ));
    }

    ensure_postable(db_tx, &input.postings)?;

    let txn_id = Uuid::now_v7().to_string();
    let now = now_iso8601();

    db_tx.execute(
        "INSERT INTO transactions (id, date, status, code, description, comment, created_at, modified_at)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)",
        rusqlite::params![
            txn_id,
            input.date,
            input.status.as_str(),
            input.code,
            input.description,
            input.comment,
            now,
            now,
        ],
    )?;

    let postings = insert_postings(db_tx, &txn_id, &input.postings, &now)?;
    write_tags(db_tx, &txn_id, &input.tags)?;

    let payload = crate::sync::payload::to_bytes(&crate::sync::payload::TransactionPayload {
        id: txn_id.clone(),
        date: input.date.clone(),
        status: input.status.as_str().to_string(),
        code: input.code.clone(),
        description: input.description.clone(),
        comment: input.comment.clone(),
        created_at: now.clone(),
        modified_at: now.clone(),
        postings: postings.iter().map(posting_to_payload).collect(),
        tags: tags_to_payload(&input.tags),
    })
    .map_err(|e| {
        StorageError::InvalidInput(format!("failed to serialize transaction payload: {e}"))
    })?;

    super::sync::record_event(
        db_tx,
        &ctx.device_id,
        "transaction",
        &txn_id,
        "create",
        &payload,
        ctx.lamport_clock,
        1,
    )?;

    Ok(Transaction {
        id: txn_id,
        date: input.date.clone(),
        status: input.status,
        code: input.code.clone(),
        description: input.description.clone(),
        comment: input.comment.clone(),
        created_at: now.clone(),
        modified_at: now,
        version: 1,
        deleted: false,
        postings,
        tags: sorted_tags(&input.tags),
    })
}

/// Update a transaction and replace its postings with atomic sync event recording.
///
/// See [`update_transaction_with_sync_in`].
///
/// # Errors
///
/// As [`update_transaction_with_sync_in`].
pub fn update_transaction_with_sync(
    conn: &Connection,
    id: &str,
    update: &TransactionUpdate,
    ctx: &SyncContext,
) -> Result<Transaction, StorageError> {
    let db_tx = conn.unchecked_transaction()?;
    let result = update_transaction_with_sync_in(&db_tx, id, update, ctx)?;
    db_tx.commit()?;
    Ok(result)
}

/// Edit a transaction in place (a true versioned edit, release-alpha R-05),
/// inside a transaction the caller owns and commits.
///
/// The transaction keeps its id and creation time; its version goes from
/// `update.expected_version` to the next one (optimistic concurrency). Postings
/// are replaced; one listed in `update.retained_posting_ids` keeps its identity
/// and balance assertion. Emits one `update` event carrying the full
/// post-update [`TransactionPayload`](crate::sync::payload::TransactionPayload).
/// Everything is validated before the first write; if an error is still
/// returned after writing (a database failure), the caller must roll back its
/// transaction rather than commit it.
///
/// Archived accounts (R-04): a posting to one is allowed only when it retains a
/// posting to the same account whose resolved amount is unchanged, so an edit
/// can fix a description without restoring the account but can't change what
/// the account received.
///
/// # Errors
///
/// [`StorageError::NotFound`] if the transaction doesn't exist or was deleted,
/// [`StorageError::Conflict`] on a version mismatch, and
/// [`StorageError::InvalidInput`] for no postings, an unknown or repeated
/// retained id, a retained asserted posting moved to another account, or a
/// changed posting to an archived account.
pub fn update_transaction_with_sync_in(
    db_tx: &rusqlite::Transaction<'_>,
    id: &str,
    update: &TransactionUpdate,
    ctx: &SyncContext,
) -> Result<Transaction, StorageError> {
    if update.postings.is_empty() {
        return Err(StorageError::InvalidInput(
            "transaction must have at least one posting".into(),
        ));
    }
    if !update.retained_posting_ids.is_empty()
        && update.retained_posting_ids.len() != update.postings.len()
    {
        return Err(StorageError::InvalidInput(
            "retained posting ids must match the postings one for one".into(),
        ));
    }

    let (created_at, current_version): (String, i64) = db_tx
        .query_row(
            "SELECT created_at, version FROM transactions WHERE id = ?1 AND deleted = 0",
            [id],
            |row| Ok((row.get(0)?, row.get(1)?)),
        )
        .map_err(|e| match e {
            rusqlite::Error::QueryReturnedNoRows => {
                StorageError::NotFound(format!("transaction '{id}'"))
            }
            other => StorageError::Database(other),
        })?;
    if current_version != update.expected_version {
        return Err(StorageError::Conflict(format!(
            "transaction '{id}' was modified (expected version {}, found {current_version})",
            update.expected_version
        )));
    }
    let new_version = next_version(current_version)?;
    let event_version = u32::try_from(new_version)
        .map_err(|_| StorageError::InvalidInput("transaction version overflow".into()))?;

    let old_postings = fetch_postings(db_tx, id)?;
    let retained = match_retained(&old_postings, update)?;
    ensure_edit_postable(db_tx, &old_postings, &update.postings, &retained)?;

    let now = now_iso8601();
    db_tx.execute(
        "UPDATE transactions
         SET date = ?1, status = ?2, code = ?3, description = ?4, comment = ?5,
             modified_at = ?6, version = ?7
         WHERE id = ?8 AND version = ?9 AND deleted = 0",
        rusqlite::params![
            update.date,
            update.status.as_str(),
            update.code,
            update.description,
            update.comment,
            now,
            new_version,
            id,
            current_version,
        ],
    )?;

    db_tx.execute("DELETE FROM postings WHERE transaction_id = ?1", [id])?;
    let postings = insert_postings_retaining(db_tx, id, &update.postings, &retained, &now)?;
    write_tags(db_tx, id, &update.tags)?;

    let payload = crate::sync::payload::to_bytes(&crate::sync::payload::TransactionPayload {
        id: id.to_string(),
        date: update.date.clone(),
        status: update.status.as_str().to_string(),
        code: update.code.clone(),
        description: update.description.clone(),
        comment: update.comment.clone(),
        created_at: created_at.clone(),
        modified_at: now.clone(),
        postings: postings.iter().map(posting_to_payload).collect(),
        tags: tags_to_payload(&update.tags),
    })
    .map_err(|e| {
        StorageError::InvalidInput(format!("failed to serialize transaction payload: {e}"))
    })?;

    super::sync::record_event(
        db_tx,
        &ctx.device_id,
        "transaction",
        id,
        "update",
        &payload,
        ctx.lamport_clock,
        event_version,
    )?;

    Ok(Transaction {
        id: id.to_string(),
        date: update.date.clone(),
        status: update.status,
        code: update.code.clone(),
        description: update.description.clone(),
        comment: update.comment.clone(),
        created_at,
        modified_at: now,
        version: new_version,
        deleted: false,
        postings,
        tags: sorted_tags(&update.tags),
    })
}

fn next_version(version: i64) -> Result<i64, StorageError> {
    version
        .checked_add(1)
        .ok_or_else(|| StorageError::InvalidInput("transaction version overflow".into()))
}

/// Map `update.retained_posting_ids` to the stored postings they edit.
fn match_retained<'a>(
    old: &'a [Posting],
    update: &TransactionUpdate,
) -> Result<Vec<Option<&'a Posting>>, StorageError> {
    let mut seen = std::collections::HashSet::new();
    update
        .retained_posting_ids
        .iter()
        .zip(&update.postings)
        .map(|(pid, new)| {
            let Some(pid) = pid else { return Ok(None) };
            if !seen.insert(pid.as_str()) {
                return Err(StorageError::InvalidInput(format!(
                    "posting '{pid}' is listed twice"
                )));
            }
            let old = old.iter().find(|p| &p.id == pid).ok_or_else(|| {
                StorageError::InvalidInput(format!(
                    "posting '{pid}' doesn't belong to this transaction"
                ))
            })?;
            if old.account_id != new.account_id
                && old.balance_assertion_quantity.is_some()
                && new.balance_assertion_quantity.is_none()
            {
                return Err(StorageError::InvalidInput(format!(
                    "posting '{pid}' has a balance assertion and can't move to another account"
                )));
            }
            Ok(Some(old))
        })
        .collect()
}

/// [`ensure_postable`] for an edit: a posting to an archived account must
/// retain a posting to that account with the same resolved amount.
fn ensure_edit_postable(
    conn: &Connection,
    old: &[Posting],
    new: &[NewPosting],
    retained: &[Option<&Posting>],
) -> Result<(), StorageError> {
    let old_resolved = resolve_stored(
        old.iter()
            .map(|p| (&p.amount_quantity, &p.amount_commodity)),
    );
    let new_resolved = resolve_stored(
        new.iter()
            .map(|p| (&p.amount_quantity, &p.amount_commodity)),
    );
    for (i, p) in new.iter().enumerate() {
        if super::accounts::account_archived(conn, &p.account_id)? != Some(true) {
            continue;
        }
        let unchanged = retained.get(i).copied().flatten().is_some_and(|o| {
            let j = old.iter().position(|x| x.id == o.id);
            o.account_id == p.account_id
                && j.is_some_and(|j| {
                    same_amount(old_resolved[j].as_ref(), new_resolved[i].as_ref())
                })
        });
        if !unchanged {
            return Err(StorageError::InvalidInput(format!(
                "account '{}' is archived; restore it before changing its postings",
                p.account_id
            )));
        }
    }
    Ok(())
}

fn same_amount(
    a: Option<&crate::accounting::balancing::ResolvedAmount>,
    b: Option<&crate::accounting::balancing::ResolvedAmount>,
) -> bool {
    match (a, b) {
        (Some(a), Some(b)) => a.quantity == b.quantity && a.commodity == b.commodity,
        _ => false,
    }
}

/// Resolve stored `(quantity, commodity)` text leniently; an amount that isn't
/// exact decimal text is unresolved.
fn resolve_stored<'a>(
    amounts: impl Iterator<Item = (&'a Option<String>, &'a Option<String>)>,
) -> Vec<Option<crate::accounting::balancing::ResolvedAmount>> {
    use crate::accounting::{balancing, quantity};
    let parsed: Vec<_> = amounts
        .map(|(q, c)| {
            let q = q.as_deref().map(quantity::parse_exact);
            (q, c.as_deref().unwrap_or(""))
        })
        .collect();
    if parsed.iter().any(|(q, _)| matches!(q, Some(Err(_)))) {
        return vec![None; parsed.len()];
    }
    let amounts: Vec<_> = parsed
        .iter()
        .map(|(q, c)| balancing::PostingAmount {
            quantity: q.as_ref().map(|q| *q.as_ref().expect("checked above")),
            commodity: c,
        })
        .collect();
    balancing::resolve_lenient(&amounts)
}

/// Soft-delete a transaction with atomic sync event recording.
pub fn soft_delete_transaction_with_sync(
    conn: &Connection,
    id: &str,
    expected_version: Option<i64>,
    ctx: &SyncContext,
) -> Result<(), StorageError> {
    let db_tx = conn.unchecked_transaction()?;
    soft_delete_transaction_with_sync_in(&db_tx, id, expected_version, ctx)?;
    db_tx.commit()?;
    Ok(())
}

/// Like [`soft_delete_transaction_with_sync`], inside a transaction the caller owns and commits.
///
/// With `expected_version` (a versioned delete, release-alpha R-05), the
/// transaction must still be at that version: otherwise nothing is written and
/// the error is [`StorageError::Conflict`]. A transaction that doesn't exist
/// or is already deleted is [`StorageError::NotFound`].
pub fn soft_delete_transaction_with_sync_in(
    db_tx: &rusqlite::Transaction<'_>,
    id: &str,
    expected_version: Option<i64>,
    ctx: &SyncContext,
) -> Result<(), StorageError> {
    // Read the current version so the delete event carries the resulting
    // (post-delete) entity version for the remote apply path's staleness check.
    let current_version: i64 = db_tx
        .query_row(
            "SELECT version FROM transactions WHERE id = ?1 AND deleted = 0",
            [id],
            |row| row.get(0),
        )
        .map_err(|e| match e {
            rusqlite::Error::QueryReturnedNoRows => {
                StorageError::NotFound(format!("transaction '{id}'"))
            }
            other => StorageError::Database(other),
        })?;
    if expected_version.is_some_and(|expected| expected != current_version) {
        return Err(StorageError::Conflict(format!(
            "transaction '{id}' was modified (expected version {}, found {current_version})",
            expected_version.unwrap_or_default()
        )));
    }
    let new_version = next_version(current_version)?;
    let version_u32 = u32::try_from(new_version)
        .map_err(|_| StorageError::InvalidInput("transaction version overflow".into()))?;

    let rows = db_tx.execute(
        "UPDATE transactions SET deleted = 1, version = ?1, modified_at = ?2
         WHERE id = ?3 AND version = ?4 AND deleted = 0",
        rusqlite::params![new_version, now_iso8601(), id, current_version],
    )?;
    if rows != 1 {
        return Err(StorageError::Conflict(format!(
            "transaction '{id}' changed while it was being deleted"
        )));
    }

    let payload =
        crate::sync::payload::to_bytes(&crate::sync::payload::DeletePayload { id: id.to_string() })
            .map_err(|e| {
                StorageError::InvalidInput(format!("failed to serialize delete payload: {e}"))
            })?;

    super::sync::record_event(
        db_tx,
        &ctx.device_id,
        "transaction",
        id,
        "delete",
        &payload,
        ctx.lamport_clock,
        version_u32,
    )?;

    Ok(())
}

/// Update just the status of a transaction (e.g., mark as cleared during reconciliation).
pub fn set_transaction_status(
    conn: &Connection,
    id: &str,
    status: TransactionStatus,
) -> Result<(), StorageError> {
    let rows = conn.execute(
        "UPDATE transactions SET status = ?1, version = version + 1, modified_at = ?2
         WHERE id = ?3 AND deleted = 0",
        rusqlite::params![status.as_str(), now_iso8601(), id],
    )?;

    if rows == 0 {
        return Err(StorageError::NotFound(format!("transaction '{id}'")));
    }
    Ok(())
}

/// List transactions that have postings referencing a specific account.
///
/// Ordered by date ascending. Filters by status if provided.
pub fn list_transactions_for_account(
    conn: &Connection,
    account_id: &str,
    status_filter: Option<TransactionStatus>,
    before_date: Option<&str>,
) -> Result<Vec<Transaction>, StorageError> {
    let mut sql = String::from(
        "SELECT DISTINCT t.id, t.date, t.status, t.code, t.description, t.comment,
                t.created_at, t.modified_at, t.version, t.deleted
         FROM transactions t
         JOIN postings p ON t.id = p.transaction_id
         WHERE t.deleted = 0 AND p.account_id = ?1",
    );
    let mut params: Vec<Box<dyn rusqlite::types::ToSql>> = vec![Box::new(account_id.to_string())];

    if let Some(status) = status_filter {
        sql.push_str(" AND t.status = ?2");
        params.push(Box::new(status.as_str().to_string()));

        if let Some(date) = before_date {
            sql.push_str(" AND t.date <= ?3");
            params.push(Box::new(date.to_string()));
        }
    } else if let Some(date) = before_date {
        sql.push_str(" AND t.date <= ?2");
        params.push(Box::new(date.to_string()));
    }

    sql.push_str(" ORDER BY t.date ASC, t.id ASC");

    let param_refs: Vec<&dyn rusqlite::types::ToSql> =
        params.iter().map(std::convert::AsRef::as_ref).collect();
    let mut stmt = conn.prepare(&sql)?;
    let headers: Vec<Transaction> = stmt
        .query_map(param_refs.as_slice(), row_to_transaction_header)?
        .collect::<Result<Vec<_>, _>>()?;

    let mut result = Vec::with_capacity(headers.len());
    for txn in headers {
        let postings = fetch_postings(conn, &txn.id)?;
        let tags = fetch_tags(conn, &txn.id)?;
        result.push(Transaction {
            postings,
            tags,
            ..txn
        });
    }

    Ok(result)
}

fn now_iso8601() -> String {
    chrono::Utc::now().to_rfc3339()
}

// ── Remote apply (sync ingest) ───────────────────────────────────────────────

/// Build a [`crate::sync::payload::PostingPayload`] from a stored posting.
fn posting_to_payload(p: &Posting) -> crate::sync::payload::PostingPayload {
    crate::sync::payload::PostingPayload {
        id: p.id.clone(),
        account_id: p.account_id.clone(),
        amount_quantity: p.amount_quantity.clone(),
        amount_commodity: p.amount_commodity.clone(),
        balance_assertion_quantity: p.balance_assertion_quantity.clone(),
        balance_assertion_commodity: p.balance_assertion_commodity.clone(),
        created_at: p.created_at.clone(),
        version: p.version,
    }
}

/// Apply a remote `Create`/`Update` transaction event to the canonical tables.
///
/// Upserts the transaction header and **replaces** its postings (delete + insert
/// by explicit id), reproducing the remote entity exactly. Writes only the
/// canonical tables — never records a `sync_events` outbox row, so applied
/// remote events do not echo into our outbox.
///
/// Staleness rule: applied iff the transaction is unknown locally **or** the
/// incoming `version` is strictly greater than the local row's version.
///
/// Must be called inside an outer `SQLite` transaction (the ingest pipeline
/// provides one) so the header + posting writes are atomic.
///
/// Returns `true` if written, `false` if stale.
pub fn apply_remote_transaction(
    conn: &Connection,
    payload: &crate::sync::payload::TransactionPayload,
    version: i64,
) -> Result<bool, StorageError> {
    // Validate the status string and tags before touching the tables.
    let status = TransactionStatus::from_str(&payload.status)?;
    let tags = tags::normalize_tags(
        payload
            .tags
            .iter()
            .map(|t| Tag {
                key: t.key.clone(),
                value: t.value.clone(),
            })
            .collect(),
    )
    .map_err(|e| StorageError::InvalidInput(format!("transaction tags: {e}")))?;

    if let Some(local_version) = current_transaction_version(conn, &payload.id)?
        && local_version >= version
    {
        return Ok(false);
    }

    conn.execute(
        "INSERT INTO transactions
             (id, date, status, code, description, comment, created_at, modified_at, version, deleted)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, 0)
         ON CONFLICT(id) DO UPDATE SET
             date = excluded.date,
             status = excluded.status,
             code = excluded.code,
             description = excluded.description,
             comment = excluded.comment,
             created_at = excluded.created_at,
             modified_at = excluded.modified_at,
             version = excluded.version,
             deleted = 0",
        rusqlite::params![
            payload.id,
            payload.date,
            status.as_str(),
            payload.code,
            payload.description,
            payload.comment,
            payload.created_at,
            payload.modified_at,
            version,
        ],
    )?;

    // Replace postings wholesale to mirror the remote transaction exactly.
    conn.execute(
        "DELETE FROM postings WHERE transaction_id = ?1",
        [&payload.id],
    )?;

    for (i, p) in payload.postings.iter().enumerate() {
        let order =
            i64::try_from(i).map_err(|_| StorageError::InvalidInput("too many postings".into()))?;
        conn.execute(
            "INSERT INTO postings (id, transaction_id, account_id, amount_quantity, amount_commodity,
                 balance_assertion_quantity, balance_assertion_commodity, posting_order, created_at, version)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10)",
            rusqlite::params![
                p.id,
                payload.id,
                p.account_id,
                p.amount_quantity,
                p.amount_commodity,
                p.balance_assertion_quantity,
                p.balance_assertion_commodity,
                order,
                p.created_at,
                p.version,
            ],
        )?;
    }

    // Tags mirror the payload too; a payload without them clears them (see
    // `TransactionPayload::tags`).
    write_tags(conn, &payload.id, &tags)?;

    Ok(true)
}

/// Apply a remote `Delete` transaction event (soft delete by explicit id).
///
/// No-op (returns `false`) if the transaction is unknown locally or the incoming
/// `version` is not strictly greater than the local row's version. Postings are
/// preserved, matching [`soft_delete_transaction`].
pub fn apply_remote_transaction_delete(
    conn: &Connection,
    id: &str,
    version: i64,
) -> Result<bool, StorageError> {
    match current_transaction_version(conn, id)? {
        Some(local_version) if local_version < version => {
            conn.execute(
                "UPDATE transactions SET deleted = 1, version = ?1, modified_at = ?2 WHERE id = ?3",
                rusqlite::params![version, now_iso8601(), id],
            )?;
            Ok(true)
        }
        _ => Ok(false),
    }
}

/// Current version of a transaction row (including soft-deleted rows), if any.
pub(crate) fn current_transaction_version(
    conn: &Connection,
    id: &str,
) -> Result<Option<i64>, StorageError> {
    use rusqlite::OptionalExtension;
    let mut stmt = conn.prepare("SELECT version FROM transactions WHERE id = ?1")?;
    let result = stmt
        .query_row([id], |row| row.get::<_, i64>(0))
        .optional()?;
    Ok(result)
}

/// Insert postings for a transaction, assigning `posting_order` by list position.
/// Local writes never post to an archived account (R-04). Checked before
/// anything is written. The remote apply path doesn't call this: postings
/// concurrent with an archive are kept (ADR-013).
fn ensure_postable(conn: &Connection, postings: &[NewPosting]) -> Result<(), StorageError> {
    for p in postings {
        if super::accounts::account_archived(conn, &p.account_id)? == Some(true) {
            return Err(StorageError::InvalidInput(format!(
                "account '{}' is archived; restore it before posting to it",
                p.account_id
            )));
        }
    }
    Ok(())
}

fn insert_postings(
    conn: &Connection,
    transaction_id: &str,
    postings: &[NewPosting],
    now: &str,
) -> Result<Vec<Posting>, StorageError> {
    insert_postings_retaining(conn, transaction_id, postings, &[], now)
}

/// Insert postings; `retained[i]`, when present, is the stored posting that
/// `postings[i]` edits: it keeps that posting's id, creation time and (unless
/// `postings[i]` sets one) balance assertion, and its version is bumped.
fn insert_postings_retaining(
    conn: &Connection,
    transaction_id: &str,
    postings: &[NewPosting],
    retained: &[Option<&Posting>],
    now: &str,
) -> Result<Vec<Posting>, StorageError> {
    let mut result = Vec::with_capacity(postings.len());

    for (i, p) in postings.iter().enumerate() {
        let order =
            i64::try_from(i).map_err(|_| StorageError::InvalidInput("too many postings".into()))?;
        let old = retained.get(i).copied().flatten();
        let (posting_id, created_at, version) = match old {
            Some(old) => (
                old.id.clone(),
                old.created_at.clone(),
                old.version
                    .checked_add(1)
                    .ok_or_else(|| StorageError::InvalidInput("posting version overflow".into()))?,
            ),
            None => (Uuid::now_v7().to_string(), now.to_string(), 1),
        };
        let (assertion_quantity, assertion_commodity) = match old {
            Some(old) if p.balance_assertion_quantity.is_none() => (
                old.balance_assertion_quantity.clone(),
                old.balance_assertion_commodity.clone(),
            ),
            _ => (
                p.balance_assertion_quantity.clone(),
                p.balance_assertion_commodity.clone(),
            ),
        };

        conn.execute(
            "INSERT INTO postings (id, transaction_id, account_id, amount_quantity, amount_commodity,
             balance_assertion_quantity, balance_assertion_commodity, posting_order, created_at, version)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10)",
            rusqlite::params![
                posting_id,
                transaction_id,
                p.account_id,
                p.amount_quantity,
                p.amount_commodity,
                assertion_quantity,
                assertion_commodity,
                order,
                created_at,
                version,
            ],
        )?;

        result.push(Posting {
            id: posting_id,
            transaction_id: transaction_id.to_string(),
            account_id: p.account_id.clone(),
            amount_quantity: p.amount_quantity.clone(),
            amount_commodity: p.amount_commodity.clone(),
            balance_assertion_quantity: assertion_quantity,
            balance_assertion_commodity: assertion_commodity,
            posting_order: order,
            created_at,
            version,
        });
    }

    Ok(result)
}

const TAG_ENTITY: &str = "transaction";

fn sorted_tags(tags: &[Tag]) -> Vec<Tag> {
    let mut tags = tags.to_vec();
    tags.sort();
    tags
}

fn tags_to_payload(tags: &[Tag]) -> Vec<crate::sync::payload::TagPayload> {
    sorted_tags(tags)
        .into_iter()
        .map(|t| crate::sync::payload::TagPayload {
            key: t.key,
            value: t.value,
        })
        .collect()
}

/// Replace a transaction's tags (inside the caller's SQL transaction).
fn write_tags(conn: &Connection, transaction_id: &str, tags: &[Tag]) -> Result<(), StorageError> {
    conn.execute(
        "DELETE FROM tags WHERE entity_type = ?1 AND entity_id = ?2",
        [TAG_ENTITY, transaction_id],
    )?;
    for tag in tags {
        conn.execute(
            "INSERT INTO tags (id, entity_type, entity_id, key, value) VALUES (?1, ?2, ?3, ?4, ?5)",
            rusqlite::params![
                Uuid::now_v7().to_string(),
                TAG_ENTITY,
                transaction_id,
                tag.key,
                tag.value
            ],
        )?;
    }
    Ok(())
}

fn row_to_tag(row: &rusqlite::Row<'_>) -> rusqlite::Result<Tag> {
    Ok(Tag {
        key: row.get(0)?,
        value: row.get::<_, Option<String>>(1)?.unwrap_or_default(),
    })
}

/// A transaction's tags in key order.
fn fetch_tags(conn: &Connection, transaction_id: &str) -> Result<Vec<Tag>, StorageError> {
    let mut stmt = conn.prepare(
        "SELECT key, value FROM tags WHERE entity_type = ?1 AND entity_id = ?2 ORDER BY key",
    )?;
    let tags = stmt
        .query_map([TAG_ENTITY, transaction_id], row_to_tag)?
        .collect::<Result<Vec<_>, _>>()?;
    Ok(tags)
}

/// Every transaction's tags, by transaction id, in key order.
pub(crate) fn fetch_all_tags(
    conn: &Connection,
) -> Result<std::collections::HashMap<String, Vec<Tag>>, StorageError> {
    let mut stmt = conn.prepare(
        "SELECT entity_id, key, value FROM tags WHERE entity_type = ?1 ORDER BY entity_id, key",
    )?;
    let mut rows = stmt.query([TAG_ENTITY])?;
    let mut all: std::collections::HashMap<String, Vec<Tag>> = std::collections::HashMap::new();
    while let Some(row) = rows.next()? {
        all.entry(row.get(0)?).or_default().push(Tag {
            key: row.get(1)?,
            value: row.get::<_, Option<String>>(2)?.unwrap_or_default(),
        });
    }
    Ok(all)
}

const POSTING_COLUMNS: &str = "id, transaction_id, account_id, amount_quantity, amount_commodity,
     balance_assertion_quantity, balance_assertion_commodity, posting_order, created_at, version";

fn row_to_posting(row: &rusqlite::Row<'_>) -> rusqlite::Result<Posting> {
    Ok(Posting {
        id: row.get(0)?,
        transaction_id: row.get(1)?,
        account_id: row.get(2)?,
        amount_quantity: row.get(3)?,
        amount_commodity: row.get(4)?,
        balance_assertion_quantity: row.get(5)?,
        balance_assertion_commodity: row.get(6)?,
        posting_order: row.get(7)?,
        created_at: row.get(8)?,
        version: row.get(9)?,
    })
}

/// Fetch all postings for a transaction, ordered by `posting_order`.
fn fetch_postings(conn: &Connection, transaction_id: &str) -> Result<Vec<Posting>, StorageError> {
    let mut stmt = conn.prepare(&format!(
        "SELECT {POSTING_COLUMNS} FROM postings WHERE transaction_id = ?1 ORDER BY posting_order"
    ))?;
    let rows = stmt
        .query_map([transaction_id], row_to_posting)?
        .collect::<Result<Vec<_>, _>>()?;
    Ok(rows)
}

/// Every posting, grouped by transaction id, each group ordered by
/// `posting_order`.
fn fetch_all_postings(
    conn: &Connection,
) -> Result<std::collections::HashMap<String, Vec<Posting>>, StorageError> {
    let mut stmt = conn.prepare(&format!(
        "SELECT {POSTING_COLUMNS} FROM postings ORDER BY transaction_id, posting_order"
    ))?;
    let mut all: std::collections::HashMap<String, Vec<Posting>> = std::collections::HashMap::new();
    for posting in stmt.query_map([], row_to_posting)? {
        let posting = posting?;
        all.entry(posting.transaction_id.clone())
            .or_default()
            .push(posting);
    }
    Ok(all)
}

fn row_to_transaction_header(row: &rusqlite::Row<'_>) -> rusqlite::Result<Transaction> {
    let status_str: String = row.get(2)?;
    let status =
        TransactionStatus::from_str(&status_str).map_err(|_e| rusqlite::Error::InvalidQuery)?;

    Ok(Transaction {
        id: row.get(0)?,
        date: row.get(1)?,
        status,
        code: row.get(3)?,
        description: row.get(4)?,
        comment: row.get(5)?,
        created_at: row.get(6)?,
        modified_at: row.get(7)?,
        version: row.get(8)?,
        deleted: row.get::<_, i64>(9)? != 0,
        postings: Vec::new(), // filled in by caller
        tags: Vec::new(),     // filled in by caller
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::storage::accounts::{self, AccountType, NewAccount};
    use crate::storage::schema::initialize;

    fn setup() -> Connection {
        let mut conn = Connection::open_in_memory().unwrap();
        initialize(&mut conn).unwrap();
        conn
    }

    fn create_test_accounts(conn: &Connection) -> (String, String) {
        let a1 = accounts::create_account(
            conn,
            &NewAccount {
                name: "Assets:Checking".into(),
                account_type: AccountType::Asset,
                commodity: None,
                parent_id: None,
                note: None,
            },
        )
        .unwrap();
        let a2 = accounts::create_account(
            conn,
            &NewAccount {
                name: "Expenses:Food".into(),
                account_type: AccountType::Expense,
                commodity: None,
                parent_id: None,
                note: None,
            },
        )
        .unwrap();
        (a1.id, a2.id)
    }

    fn sample_transaction(checking_id: &str, food_id: &str) -> NewTransaction {
        NewTransaction {
            date: "2024-01-15".into(),
            status: TransactionStatus::Cleared,
            code: Some("1001".into()),
            description: "Whole Foods".into(),
            comment: Some("Weekly groceries".into()),
            postings: vec![
                NewPosting {
                    account_id: food_id.into(),
                    amount_quantity: Some("42.50".into()),
                    amount_commodity: Some("USD".into()),
                    balance_assertion_quantity: None,
                    balance_assertion_commodity: None,
                },
                NewPosting {
                    account_id: checking_id.into(),
                    amount_quantity: Some("-42.50".into()),
                    amount_commodity: Some("USD".into()),
                    balance_assertion_quantity: None,
                    balance_assertion_commodity: None,
                },
            ],
            tags: Vec::new(),
        }
    }

    // --- Create ---

    #[test]
    fn create_transaction_with_postings() {
        let conn = setup();
        let (checking, food) = create_test_accounts(&conn);

        let txn = create_transaction(&conn, &sample_transaction(&checking, &food)).unwrap();

        assert!(!txn.id.is_empty(), "expected `txn.id` to be non-empty");
        assert_eq!(txn.date, "2024-01-15");
        assert_eq!(txn.status, TransactionStatus::Cleared);
        assert_eq!(txn.description, "Whole Foods");
        assert_eq!(txn.postings.len(), 2);
        assert_eq!(txn.postings[0].posting_order, 0);
        assert_eq!(txn.postings[1].posting_order, 1);
        assert_eq!(txn.version, 1);
    }

    #[test]
    fn create_transaction_rejects_empty_postings() {
        let conn = setup();
        let result = create_transaction(
            &conn,
            &NewTransaction {
                date: "2024-01-15".into(),
                status: TransactionStatus::Unmarked,
                code: None,
                description: "No postings".into(),
                comment: None,
                postings: vec![],
                tags: Vec::new(),
            },
        );
        assert!(matches!(result, Err(StorageError::InvalidInput(_))));
    }

    // --- Get ---

    #[test]
    fn get_transaction_with_postings() {
        let conn = setup();
        let (checking, food) = create_test_accounts(&conn);
        let created = create_transaction(&conn, &sample_transaction(&checking, &food)).unwrap();

        let fetched = get_transaction(&conn, &created.id, &ListOptions::default())
            .unwrap()
            .unwrap();
        assert_eq!(fetched.id, created.id);
        assert_eq!(fetched.postings.len(), 2);
        assert_eq!(
            fetched.postings[0].amount_quantity.as_deref(),
            Some("42.50")
        );
    }

    #[test]
    fn get_nonexistent_transaction_returns_none() {
        let conn = setup();
        assert!(
            get_transaction(&conn, "no-such-id", &ListOptions::default())
                .unwrap()
                .is_none()
        );
    }

    // --- List ---

    #[test]
    fn list_transactions_ordered_by_date_desc() {
        let conn = setup();
        let (checking, food) = create_test_accounts(&conn);

        create_transaction(
            &conn,
            &NewTransaction {
                date: "2024-01-10".into(),
                status: TransactionStatus::Cleared,
                code: None,
                description: "Earlier".into(),
                comment: None,
                postings: vec![NewPosting {
                    account_id: checking.clone(),
                    amount_quantity: Some("10".into()),
                    amount_commodity: Some("USD".into()),
                    balance_assertion_quantity: None,
                    balance_assertion_commodity: None,
                }],
                tags: Vec::new(),
            },
        )
        .unwrap();

        create_transaction(
            &conn,
            &NewTransaction {
                date: "2024-01-20".into(),
                status: TransactionStatus::Cleared,
                code: None,
                description: "Later".into(),
                comment: None,
                postings: vec![NewPosting {
                    account_id: food.clone(),
                    amount_quantity: Some("20".into()),
                    amount_commodity: Some("USD".into()),
                    balance_assertion_quantity: None,
                    balance_assertion_commodity: None,
                }],
                tags: Vec::new(),
            },
        )
        .unwrap();

        let txns = list_transactions(&conn, &ListOptions::default()).unwrap();
        assert_eq!(txns.len(), 2);
        assert_eq!(txns[0].description, "Later"); // newer first
        assert_eq!(txns[1].description, "Earlier");
    }

    // --- Update ---

    #[test]
    fn update_transaction_replaces_postings() {
        let conn = setup();
        let (checking, food) = create_test_accounts(&conn);
        let created = create_transaction(&conn, &sample_transaction(&checking, &food)).unwrap();

        let updated = update_transaction(
            &conn,
            &created.id,
            &TransactionUpdate {
                date: "2024-01-16".into(),
                status: TransactionStatus::Pending,
                code: None,
                description: "Updated Description".into(),
                comment: None,
                postings: vec![NewPosting {
                    account_id: checking.clone(),
                    amount_quantity: Some("100.00".into()),
                    amount_commodity: Some("USD".into()),
                    balance_assertion_quantity: None,
                    balance_assertion_commodity: None,
                }],
                retained_posting_ids: vec![],
                expected_version: 1,
                tags: Vec::new(),
            },
        )
        .unwrap();

        assert_eq!(updated.date, "2024-01-16");
        assert_eq!(updated.description, "Updated Description");
        assert_eq!(updated.status, TransactionStatus::Pending);
        assert_eq!(updated.version, 2);
        assert_eq!(updated.postings.len(), 1);
        assert_eq!(
            updated.postings[0].amount_quantity.as_deref(),
            Some("100.00")
        );
    }

    #[test]
    fn update_with_wrong_version_fails() {
        let conn = setup();
        let (checking, food) = create_test_accounts(&conn);
        let created = create_transaction(&conn, &sample_transaction(&checking, &food)).unwrap();

        let result = update_transaction(
            &conn,
            &created.id,
            &TransactionUpdate {
                date: "2024-01-16".into(),
                status: TransactionStatus::Unmarked,
                code: None,
                description: "Should fail".into(),
                comment: None,
                postings: vec![NewPosting {
                    account_id: checking,
                    amount_quantity: Some("1".into()),
                    amount_commodity: Some("USD".into()),
                    balance_assertion_quantity: None,
                    balance_assertion_commodity: None,
                }],
                retained_posting_ids: vec![],
                expected_version: 99,
                tags: Vec::new(),
            },
        );
        assert!(matches!(result, Err(StorageError::Conflict(_))));
    }

    #[test]
    fn update_rejects_empty_postings() {
        let conn = setup();
        let (checking, food) = create_test_accounts(&conn);
        let created = create_transaction(&conn, &sample_transaction(&checking, &food)).unwrap();

        let result = update_transaction(
            &conn,
            &created.id,
            &TransactionUpdate {
                date: "2024-01-16".into(),
                status: TransactionStatus::Unmarked,
                code: None,
                description: "No postings".into(),
                comment: None,
                postings: vec![],
                retained_posting_ids: vec![],
                expected_version: 1,
                tags: Vec::new(),
            },
        );
        assert!(matches!(result, Err(StorageError::InvalidInput(_))));
    }

    // --- Soft delete ---

    #[test]
    fn soft_delete_preserves_transaction() {
        let conn = setup();
        let (checking, food) = create_test_accounts(&conn);
        let txn = create_transaction(&conn, &sample_transaction(&checking, &food)).unwrap();

        soft_delete_transaction(&conn, &txn.id).unwrap();

        // Default query excludes deleted
        assert!(
            get_transaction(&conn, &txn.id, &ListOptions::default())
                .unwrap()
                .is_none()
        );

        // include_deleted finds it
        let opts = ListOptions {
            include_deleted: true,
        };
        let found = get_transaction(&conn, &txn.id, &opts).unwrap().unwrap();
        assert!(found.deleted);
        assert_eq!(found.postings.len(), 2); // postings preserved
    }

    #[test]
    fn soft_delete_nonexistent_fails() {
        let conn = setup();
        assert!(matches!(
            soft_delete_transaction(&conn, "no-such-id"),
            Err(StorageError::NotFound(_))
        ));
    }

    // --- All statuses ---

    #[test]
    fn all_transaction_statuses_round_trip() {
        let conn = setup();
        let (checking, _food) = create_test_accounts(&conn);

        for status in [
            TransactionStatus::Unmarked,
            TransactionStatus::Pending,
            TransactionStatus::Cleared,
        ] {
            let txn = create_transaction(
                &conn,
                &NewTransaction {
                    date: "2024-06-01".into(),
                    status,
                    code: None,
                    description: format!("{status:?} test"),
                    comment: None,
                    postings: vec![NewPosting {
                        account_id: checking.clone(),
                        amount_quantity: Some("1".into()),
                        amount_commodity: Some("USD".into()),
                        balance_assertion_quantity: None,
                        balance_assertion_commodity: None,
                    }],
                    tags: Vec::new(),
                },
            )
            .unwrap();

            let fetched = get_transaction(&conn, &txn.id, &ListOptions::default())
                .unwrap()
                .unwrap();
            assert_eq!(fetched.status, status);
        }
    }

    // --- Balance assertion ---

    #[test]
    fn posting_with_balance_assertion() {
        let conn = setup();
        let (checking, _food) = create_test_accounts(&conn);

        let txn = create_transaction(
            &conn,
            &NewTransaction {
                date: "2024-03-01".into(),
                status: TransactionStatus::Cleared,
                code: None,
                description: "Balance check".into(),
                comment: None,
                postings: vec![NewPosting {
                    account_id: checking,
                    amount_quantity: Some("500.00".into()),
                    amount_commodity: Some("USD".into()),
                    balance_assertion_quantity: Some("1500.00".into()),
                    balance_assertion_commodity: Some("USD".into()),
                }],
                tags: Vec::new(),
            },
        )
        .unwrap();

        let fetched = get_transaction(&conn, &txn.id, &ListOptions::default())
            .unwrap()
            .unwrap();
        assert_eq!(
            fetched.postings[0].balance_assertion_quantity.as_deref(),
            Some("1500.00")
        );
    }

    // --- Versioned edit (R-05) ---

    fn ctx() -> SyncContext {
        SyncContext {
            device_id: "dev".into(),
            lamport_clock: 1,
        }
    }

    fn np(account: &str, amount: Option<&str>) -> NewPosting {
        NewPosting {
            account_id: account.into(),
            amount_quantity: amount.map(Into::into),
            amount_commodity: amount.map(|_| "USD".into()),
            balance_assertion_quantity: None,
            balance_assertion_commodity: None,
        }
    }

    fn edit(
        conn: &Connection,
        id: &str,
        version: i64,
        description: &str,
        postings: Vec<(NewPosting, Option<String>)>,
    ) -> Result<Transaction, StorageError> {
        let (postings, retained_posting_ids) = postings.into_iter().unzip();
        let db_tx = conn.unchecked_transaction()?;
        let t = update_transaction_with_sync_in(
            &db_tx,
            id,
            &TransactionUpdate {
                date: "2024-01-16".into(),
                status: TransactionStatus::Pending,
                code: Some("1001".into()),
                description: description.into(),
                comment: Some("Weekly groceries".into()),
                postings,
                retained_posting_ids,
                expected_version: version,
                tags: Vec::new(),
            },
            &ctx(),
        )?;
        db_tx.commit()?;
        Ok(t)
    }

    fn snapshot(conn: &Connection, id: &str) -> (Transaction, u32) {
        (
            get_transaction(conn, id, &ListOptions::default())
                .unwrap()
                .unwrap(),
            super::super::sync::pending_event_count(conn).unwrap(),
        )
    }

    #[test]
    fn edit_keeps_identity_and_retained_postings() {
        let conn = setup();
        let (checking, food) = create_test_accounts(&conn);
        let mut input = sample_transaction(&checking, &food);
        input.postings[1].balance_assertion_quantity = Some("100".into());
        input.postings[1].balance_assertion_commodity = Some("USD".into());
        let original = create_transaction(&conn, &input).unwrap();
        let kept = original.postings[1].clone();

        let edited = edit(
            &conn,
            &original.id,
            1,
            "Whole Foods Market",
            vec![
                (np(&food, None), None),
                (np(&checking, Some("-42.50")), Some(kept.id.clone())),
            ],
        )
        .unwrap();
        assert_eq!(edited.version, 2);
        let (stored, events) = snapshot(&conn, &original.id);
        assert_eq!(events, 1);
        assert_eq!(stored.id, original.id);
        assert_eq!(stored.created_at, original.created_at);
        assert_eq!(stored.version, 2);
        assert_eq!(stored.description, "Whole Foods Market");
        assert_eq!(stored.date, "2024-01-16");
        assert_eq!(stored.code.as_deref(), Some("1001"));
        let p = &stored.postings[1];
        assert_eq!(
            (&p.id, &p.created_at, p.version),
            (&kept.id, &kept.created_at, 2)
        );
        assert_eq!(p.balance_assertion_quantity.as_deref(), Some("100"));
        assert_ne!(stored.postings[0].id, original.postings[0].id);
        assert_eq!(stored.postings[0].amount_quantity, None);
    }

    type Edit = Vec<(NewPosting, Option<String>)>;

    #[test]
    fn stale_or_invalid_edits_write_nothing() {
        let conn = setup();
        let (checking, food) = create_test_accounts(&conn);
        let mut input = sample_transaction(&checking, &food);
        input.postings[1].balance_assertion_quantity = Some("100".into());
        let original = create_transaction(&conn, &input).unwrap();
        let before = snapshot(&conn, &original.id);
        let food_id = original.postings[0].id.clone();
        let checking_id = original.postings[1].id.clone();

        let cases: Vec<(i64, Edit)> = vec![
            // Stale version.
            (
                0,
                vec![
                    (np(&food, Some("1")), None),
                    (np(&checking, Some("-1")), None),
                ],
            ),
            // Unknown posting id.
            (
                1,
                vec![
                    (np(&food, Some("1")), Some("nope".into())),
                    (np(&checking, Some("-1")), None),
                ],
            ),
            // The same posting twice.
            (
                1,
                vec![
                    (np(&food, Some("1")), Some(food_id.clone())),
                    (np(&food, Some("-1")), Some(food_id)),
                ],
            ),
            // An asserted posting moved to another account.
            (
                1,
                vec![
                    (np(&food, Some("1")), Some(checking_id)),
                    (np(&checking, Some("-1")), None),
                ],
            ),
        ];
        for (version, postings) in cases {
            assert!(edit(&conn, &original.id, version, "x", postings).is_err());
            assert_eq!(
                snapshot(&conn, &original.id).0.description,
                before.0.description
            );
            assert_eq!(snapshot(&conn, &original.id).1, before.1);
        }
        assert!(matches!(
            edit(&conn, &original.id, 0, "x", vec![(np(&food, None), None)]),
            Err(StorageError::Conflict(_))
        ));
        soft_delete_transaction(&conn, &original.id).unwrap();
        assert!(matches!(
            edit(&conn, &original.id, 2, "x", vec![(np(&food, None), None)]),
            Err(StorageError::NotFound(_))
        ));
    }

    #[test]
    fn edits_leave_archived_accounts_unchanged() {
        let conn = setup();
        let (checking, food) = create_test_accounts(&conn);
        let cash = accounts::create_account(
            &conn,
            &NewAccount {
                name: "Assets:Cash".into(),
                account_type: AccountType::Asset,
                commodity: None,
                parent_id: None,
                note: None,
            },
        )
        .unwrap()
        .id;
        // Food's amount is omitted: inferred from checking.
        let t = create_transaction(
            &conn,
            &NewTransaction {
                postings: vec![np(&food, None), np(&checking, Some("-10"))],
                ..sample_transaction(&checking, &food)
            },
        )
        .unwrap();
        let (f, c) = (t.postings[0].id.clone(), t.postings[1].id.clone());
        let db_tx = conn.unchecked_transaction().unwrap();
        accounts::set_account_archived_with_sync_in(&db_tx, &food, true, &ctx()).unwrap();
        db_tx.commit().unwrap();

        let refused = |postings| {
            matches!(
                edit(&conn, &t.id, 1, "x", postings),
                Err(StorageError::InvalidInput(m)) if m.contains("archived")
            )
        };
        // Changing the counterpart changes what the archived account got.
        assert!(refused(vec![
            (np(&food, None), Some(f.clone())),
            (np(&checking, Some("-11")), Some(c.clone())),
        ]));
        // A new posting to the archived account.
        assert!(refused(vec![
            (np(&food, None), None),
            (np(&checking, Some("-10")), Some(c.clone())),
        ]));
        // Same amount, but moved from another posting.
        assert!(refused(vec![
            (np(&food, Some("-10")), Some(c.clone())),
            (np(&checking, Some("10")), Some(f.clone())),
        ]));
        // Unchanged effect, even with the amount now written out: allowed.
        let edited = edit(
            &conn,
            &t.id,
            1,
            "renamed",
            vec![
                (np(&food, Some("10.00")), Some(f)),
                (np(&cash, Some("-4")), None),
                (np(&checking, Some("-6")), Some(c)),
            ],
        )
        .unwrap();
        assert_eq!(edited.version, 2);
    }

    #[test]
    fn same_day_transactions_list_in_creation_order() {
        let conn = setup();
        let (checking, food) = create_test_accounts(&conn);
        let ids: Vec<_> = (0..20)
            .map(|_| {
                create_transaction(&conn, &sample_transaction(&checking, &food))
                    .unwrap()
                    .id
            })
            .collect();
        // Identical timestamps must not reorder them.
        conn.execute("UPDATE transactions SET created_at = 'x'", [])
            .unwrap();
        let listed: Vec<_> = list_transactions(&conn, &ListOptions::default())
            .unwrap()
            .into_iter()
            .rev()
            .map(|t| t.id)
            .collect();
        assert_eq!(listed, ids);
    }

    // --- Tags and versioned delete (R-05) ---

    fn tag(key: &str, value: &str) -> Tag {
        Tag {
            key: key.into(),
            value: value.into(),
        }
    }

    fn create_synced(conn: &Connection, input: &NewTransaction) -> Transaction {
        let db_tx = conn.unchecked_transaction().unwrap();
        let t = create_transaction_with_sync_in(&db_tx, input, &ctx()).unwrap();
        db_tx.commit().unwrap();
        t
    }

    fn last_payload(conn: &Connection) -> crate::sync::payload::TransactionPayload {
        let events = super::super::sync::pending_events(conn).unwrap();
        crate::sync::payload::from_bytes(&events.last().unwrap().payload).unwrap()
    }

    #[test]
    fn tags_are_stored_read_in_key_order_and_synced() {
        let conn = setup();
        let (checking, food) = create_test_accounts(&conn);
        let mut input = sample_transaction(&checking, &food);
        input.tags = vec![tag("trip", "paris"), tag("reimbursable", "")];
        let created = create_synced(&conn, &input);
        let expected = vec![tag("reimbursable", ""), tag("trip", "paris")];
        assert_eq!(created.tags, expected);
        let read = get_transaction(&conn, &created.id, &ListOptions::default())
            .unwrap()
            .unwrap();
        assert_eq!(read.tags, expected);
        let listed = list_transactions(&conn, &ListOptions::default()).unwrap();
        assert_eq!(listed[0].tags, expected);
        let payload = last_payload(&conn);
        assert_eq!(
            payload
                .tags
                .iter()
                .map(|t| t.key.as_str())
                .collect::<Vec<_>>(),
            ["reimbursable", "trip"]
        );

        // An edit replaces the tags; clearing them leaves none.
        let db_tx = conn.unchecked_transaction().unwrap();
        let edited = update_transaction_with_sync_in(
            &db_tx,
            &created.id,
            &TransactionUpdate {
                date: input.date.clone(),
                status: input.status,
                code: None,
                description: input.description.clone(),
                comment: None,
                postings: input.postings.clone(),
                tags: vec![tag("project", "alpha")],
                retained_posting_ids: Vec::new(),
                expected_version: 1,
            },
            &ctx(),
        )
        .unwrap();
        db_tx.commit().unwrap();
        assert_eq!(edited.tags, vec![tag("project", "alpha")]);
        assert_eq!(last_payload(&conn).tags.len(), 1);
        edit(
            &conn,
            &created.id,
            2,
            "Cleared tags",
            vec![
                (np(&food, Some("42.50")), None),
                (np(&checking, None), None),
            ],
        )
        .unwrap();
        let read = get_transaction(&conn, &created.id, &ListOptions::default())
            .unwrap()
            .unwrap();
        assert_eq!(read.tags, Vec::new());
        let events = super::super::sync::pending_events(&conn).unwrap();
        let bytes = &events.last().unwrap().payload;
        assert!(
            !String::from_utf8_lossy(bytes).contains("\"tags\""),
            "tag-less payloads omit the field"
        );
    }

    #[test]
    fn remote_apply_mirrors_tags_and_rejects_invalid_ones() {
        let conn = setup();
        let (checking, food) = create_test_accounts(&conn);
        let mut input = sample_transaction(&checking, &food);
        input.tags = vec![tag("trip", "paris")];
        let created = create_synced(&conn, &input);
        let mut payload = last_payload(&conn);

        // Applied at a newer version, as a peer's edit would be.
        let remote = &conn;
        payload.tags.push(crate::sync::payload::TagPayload {
            key: "project".into(),
            value: "alpha".into(),
        });
        assert!(apply_remote_transaction(remote, &payload, 2).unwrap());
        let read = get_transaction(remote, &created.id, &ListOptions::default())
            .unwrap()
            .unwrap();
        assert_eq!(
            read.tags,
            vec![tag("project", "alpha"), tag("trip", "paris")]
        );

        // A payload from an earlier build has no tags: they're cleared.
        let legacy = serde_json::to_vec(&serde_json::json!({
            "id": payload.id, "date": payload.date, "status": payload.status,
            "code": payload.code, "description": payload.description,
            "comment": payload.comment, "created_at": payload.created_at,
            "modified_at": payload.modified_at,
            "postings": serde_json::to_value(&payload.postings).unwrap(),
        }))
        .unwrap();
        let legacy: crate::sync::payload::TransactionPayload =
            crate::sync::payload::from_bytes(&legacy).unwrap();
        assert_eq!(legacy.tags, Vec::new());
        assert!(apply_remote_transaction(remote, &legacy, 3).unwrap());
        let read = get_transaction(remote, &created.id, &ListOptions::default())
            .unwrap()
            .unwrap();
        assert_eq!(read.tags, Vec::new());

        // Invalid tags are refused before anything is written.
        payload.tags = vec![crate::sync::payload::TagPayload {
            key: "bad key".into(),
            value: String::new(),
        }];
        assert!(apply_remote_transaction(remote, &payload, 4).is_err());
        assert_eq!(
            current_transaction_version(remote, &created.id).unwrap(),
            Some(3)
        );
    }

    #[test]
    fn versioned_delete_refuses_a_stale_version() {
        let conn = setup();
        let (checking, food) = create_test_accounts(&conn);
        let created = create_synced(&conn, &sample_transaction(&checking, &food));
        let before = snapshot(&conn, &created.id);

        let err =
            soft_delete_transaction_with_sync(&conn, &created.id, Some(7), &ctx()).unwrap_err();
        assert!(matches!(err, StorageError::Conflict(_)), "{err:?}");
        let after = snapshot(&conn, &created.id);
        assert_eq!((after.0.version, after.1), (before.0.version, before.1));

        soft_delete_transaction_with_sync(&conn, &created.id, Some(1), &ctx()).unwrap();
        assert!(
            get_transaction(&conn, &created.id, &ListOptions::default())
                .unwrap()
                .is_none()
        );
        let err =
            soft_delete_transaction_with_sync(&conn, &created.id, Some(2), &ctx()).unwrap_err();
        assert!(matches!(err, StorageError::NotFound(_)), "{err:?}");
    }
}
