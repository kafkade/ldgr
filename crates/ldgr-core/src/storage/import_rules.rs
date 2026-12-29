//! Payee → account import rules (release-alpha R-08).
//!
//! Versioned, soft-deleted vault entities that sync. Local writes require an
//! active, unarchived target account and refuse a second rule with the same
//! pattern and match type (ignoring case). Matching is
//! [`crate::import::rules::find_rule`].

use rusqlite::{Connection, OptionalExtension};
use uuid::Uuid;

use super::error::StorageError;
use super::sync::SyncContext;
use crate::import::rules::{ImportRule, MatchType, clean_pattern};
use crate::sync::payload::{self, DeletePayload, ImportRulePayload};

/// A stored rule with its version.
#[derive(Clone, PartialEq, Eq)]
pub struct StoredRule {
    pub rule: ImportRule,
    pub created_at: String,
    pub modified_at: String,
    pub version: i64,
}

impl std::fmt::Debug for StoredRule {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("StoredRule")
            .field("rule", &self.rule)
            .field("version", &self.version)
            .finish_non_exhaustive()
    }
}

fn pattern(p: &str) -> Result<String, StorageError> {
    clean_pattern(p).map_err(|e| StorageError::InvalidInput(e.to_string()))
}

fn ensure_target(conn: &Connection, account_id: &str) -> Result<(), StorageError> {
    match super::accounts::account_archived(conn, account_id)? {
        None => Err(StorageError::NotFound(
            "the rule's account doesn't exist".into(),
        )),
        Some(true) => Err(StorageError::InvalidInput(
            "the rule's account is archived".into(),
        )),
        Some(false) => Ok(()),
    }
}

fn ensure_unique(
    conn: &Connection,
    pattern: &str,
    match_type: MatchType,
    except: Option<&str>,
) -> Result<(), StorageError> {
    let taken: Option<String> = conn
        .query_row(
            "SELECT id FROM import_rules
             WHERE deleted = 0 AND lower(pattern) = lower(?1) AND match_type = ?2
               AND id IS NOT ?3 LIMIT 1",
            rusqlite::params![pattern, match_type.as_str(), except],
            |r| r.get(0),
        )
        .optional()?;
    match taken {
        Some(_) => Err(StorageError::ConstraintViolation(
            "a rule with this pattern already exists".into(),
        )),
        None => Ok(()),
    }
}

/// The account id stored on a rule, resolved from an id or a name.
fn account_id_of(conn: &Connection, id_or_name: &str) -> Result<String, StorageError> {
    conn.query_row(
        "SELECT id FROM accounts WHERE deleted = 0 AND (id = ?1 OR name = ?1)
         ORDER BY id = ?1 DESC LIMIT 1",
        [id_or_name],
        |r| r.get(0),
    )
    .optional()?
    .ok_or_else(|| StorageError::NotFound("the rule's account doesn't exist".into()))
}

const COLUMNS: &str = "id, pattern, match_type, account_id, created_at, modified_at, version";

fn row_to_rule(row: &rusqlite::Row<'_>) -> rusqlite::Result<StoredRule> {
    let match_type: String = row.get(2)?;
    Ok(StoredRule {
        rule: ImportRule {
            id: row.get(0)?,
            pattern: row.get(1)?,
            // An unknown type (from a newer build) never matches broadly.
            match_type: MatchType::parse(&match_type).unwrap_or(MatchType::Exact),
            account_id: row.get(3)?,
        },
        created_at: row.get(4)?,
        modified_at: row.get(5)?,
        version: row.get(6)?,
    })
}

/// Every active rule, by pattern ignoring case.
///
/// # Errors
///
/// [`StorageError::Database`] on query failure.
pub fn list_rules(conn: &Connection) -> Result<Vec<StoredRule>, StorageError> {
    let mut rules: Vec<StoredRule> = conn
        .prepare(&format!(
            "SELECT {COLUMNS} FROM import_rules WHERE deleted = 0"
        ))?
        .query_map([], row_to_rule)?
        .collect::<Result<_, _>>()?;
    rules.sort_by_cached_key(|r| (r.rule.pattern.to_lowercase(), r.rule.id.clone()));
    Ok(rules)
}

/// One active rule.
///
/// # Errors
///
/// [`StorageError::Database`] on query failure.
pub fn get_rule(conn: &Connection, id: &str) -> Result<Option<StoredRule>, StorageError> {
    Ok(conn
        .query_row(
            &format!("SELECT {COLUMNS} FROM import_rules WHERE id = ?1 AND deleted = 0"),
            [id],
            row_to_rule,
        )
        .optional()?)
}

/// Add a rule. `account` is an account id or name.
///
/// # Errors
///
/// `InvalidInput` for a bad pattern or archived account, `NotFound` for an
/// unknown account, `ConstraintViolation` for a duplicate pattern.
pub fn create_rule_with_sync_in(
    db_tx: &rusqlite::Transaction<'_>,
    pattern_text: &str,
    match_type: MatchType,
    account: &str,
    ctx: &SyncContext,
) -> Result<StoredRule, StorageError> {
    let pattern = pattern(pattern_text)?;
    let account_id = account_id_of(db_tx, account)?;
    ensure_target(db_tx, &account_id)?;
    ensure_unique(db_tx, &pattern, match_type, None)?;
    let now = now_iso8601();
    let stored = StoredRule {
        rule: ImportRule {
            id: Uuid::now_v7().to_string(),
            pattern,
            match_type,
            account_id,
        },
        created_at: now.clone(),
        modified_at: now,
        version: 1,
    };
    db_tx.execute(
        "INSERT INTO import_rules
             (id, pattern, match_type, account_id, created_at, modified_at, version)
         VALUES (?1, ?2, ?3, ?4, ?5, ?5, 1)",
        rusqlite::params![
            stored.rule.id,
            stored.rule.pattern,
            match_type.as_str(),
            stored.rule.account_id,
            stored.created_at,
        ],
    )?;
    record(db_tx, &stored, "create", ctx)?;
    Ok(stored)
}

/// Change a rule if it's still at `expected_version`.
///
/// # Errors
///
/// `NotFound` if it doesn't exist, `Conflict` on a version mismatch, and as
/// [`create_rule_with_sync_in`].
pub fn update_rule_with_sync_in(
    db_tx: &rusqlite::Transaction<'_>,
    id: &str,
    expected_version: i64,
    pattern_text: &str,
    match_type: MatchType,
    account: &str,
    ctx: &SyncContext,
) -> Result<StoredRule, StorageError> {
    let pattern = pattern(pattern_text)?;
    let current = get_rule(db_tx, id)?
        .ok_or_else(|| StorageError::NotFound("the rule doesn't exist".into()))?;
    if current.version != expected_version {
        return Err(StorageError::Conflict(
            "the rule was changed elsewhere".into(),
        ));
    }
    let account_id = account_id_of(db_tx, account)?;
    ensure_target(db_tx, &account_id)?;
    ensure_unique(db_tx, &pattern, match_type, Some(id))?;
    let stored = StoredRule {
        rule: ImportRule {
            id: id.to_string(),
            pattern,
            match_type,
            account_id,
        },
        modified_at: now_iso8601(),
        version: next_version(current.version)?,
        created_at: current.created_at,
    };
    db_tx.execute(
        "UPDATE import_rules SET pattern = ?1, match_type = ?2, account_id = ?3,
             modified_at = ?4, version = ?5
         WHERE id = ?6 AND deleted = 0",
        rusqlite::params![
            stored.rule.pattern,
            match_type.as_str(),
            stored.rule.account_id,
            stored.modified_at,
            stored.version,
            id,
        ],
    )?;
    record(db_tx, &stored, "update", ctx)?;
    Ok(stored)
}

/// Delete a rule (soft delete, synced).
///
/// # Errors
///
/// `NotFound` if it doesn't exist.
pub fn delete_rule_with_sync_in(
    db_tx: &rusqlite::Transaction<'_>,
    id: &str,
    ctx: &SyncContext,
) -> Result<(), StorageError> {
    let current = get_rule(db_tx, id)?
        .ok_or_else(|| StorageError::NotFound("the rule doesn't exist".into()))?;
    let version = next_version(current.version)?;
    db_tx.execute(
        "UPDATE import_rules SET deleted = 1, version = ?1, modified_at = ?2 WHERE id = ?3",
        rusqlite::params![version, now_iso8601(), id],
    )?;
    let bytes = payload::to_bytes(&DeletePayload { id: id.to_string() })
        .map_err(|e| StorageError::InvalidInput(format!("failed to serialize payload: {e}")))?;
    super::sync::record_event(
        db_tx,
        &ctx.device_id,
        "import_rule",
        id,
        "delete",
        &bytes,
        ctx.lamport_clock,
        event_version(version)?,
    )?;
    Ok(())
}

fn record(
    db_tx: &rusqlite::Transaction<'_>,
    r: &StoredRule,
    operation: &str,
    ctx: &SyncContext,
) -> Result<(), StorageError> {
    let bytes = payload::to_bytes(&ImportRulePayload {
        id: r.rule.id.clone(),
        pattern: r.rule.pattern.clone(),
        match_type: r.rule.match_type.as_str().to_string(),
        account_id: r.rule.account_id.clone(),
        created_at: r.created_at.clone(),
        modified_at: r.modified_at.clone(),
    })
    .map_err(|e| StorageError::InvalidInput(format!("failed to serialize payload: {e}")))?;
    super::sync::record_event(
        db_tx,
        &ctx.device_id,
        "import_rule",
        &r.rule.id,
        operation,
        &bytes,
        ctx.lamport_clock,
        event_version(r.version)?,
    )?;
    Ok(())
}

// ── Remote apply (sync ingest) ───────────────────────────────────────────────

/// Apply a remote `Create`/`Update`: written iff unknown locally or newer.
/// Never records an outbox event. The account may not have arrived yet.
///
/// # Errors
///
/// [`StorageError::InvalidInput`] for an invalid pattern or match type.
pub fn apply_remote_rule(
    conn: &Connection,
    p: &ImportRulePayload,
    version: i64,
) -> Result<bool, StorageError> {
    let pattern = pattern(&p.pattern)?;
    let match_type = MatchType::parse(&p.match_type)
        .ok_or_else(|| StorageError::InvalidInput("unknown rule match type".into()))?;
    if p.account_id.is_empty() {
        return Err(StorageError::InvalidInput("the rule has no account".into()));
    }
    if current_rule_version(conn, &p.id)?.is_some_and(|local| local >= version) {
        return Ok(false);
    }
    conn.execute(
        "INSERT INTO import_rules
             (id, pattern, match_type, account_id, created_at, modified_at, version, deleted)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, 0)
         ON CONFLICT(id) DO UPDATE SET
             pattern = excluded.pattern, match_type = excluded.match_type,
             account_id = excluded.account_id, created_at = excluded.created_at,
             modified_at = excluded.modified_at, version = excluded.version, deleted = 0",
        rusqlite::params![
            p.id,
            pattern,
            match_type.as_str(),
            p.account_id,
            p.created_at,
            p.modified_at,
            version,
        ],
    )?;
    Ok(true)
}

/// Apply a remote `Delete` (soft delete), iff newer.
///
/// # Errors
///
/// [`StorageError::Database`] on write failure.
pub fn apply_remote_rule_delete(
    conn: &Connection,
    id: &str,
    version: i64,
) -> Result<bool, StorageError> {
    match current_rule_version(conn, id)? {
        Some(local) if local < version => {
            conn.execute(
                "UPDATE import_rules SET deleted = 1, version = ?1, modified_at = ?2 WHERE id = ?3",
                rusqlite::params![version, now_iso8601(), id],
            )?;
            Ok(true)
        }
        _ => Ok(false),
    }
}

/// Current version of a rule row (deleted rows included).
///
/// # Errors
///
/// [`StorageError::Database`] on query failure.
pub fn current_rule_version(conn: &Connection, id: &str) -> Result<Option<i64>, StorageError> {
    Ok(conn
        .query_row(
            "SELECT version FROM import_rules WHERE id = ?1",
            [id],
            |r| r.get(0),
        )
        .optional()?)
}

fn next_version(version: i64) -> Result<i64, StorageError> {
    version
        .checked_add(1)
        .ok_or_else(|| StorageError::InvalidInput("rule version overflow".into()))
}

fn event_version(version: i64) -> Result<u32, StorageError> {
    u32::try_from(version).map_err(|_| StorageError::InvalidInput("rule version overflow".into()))
}

fn now_iso8601() -> String {
    chrono::Utc::now().to_rfc3339()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::storage::accounts::{self, AccountType, NewAccount};
    use crate::storage::schema::initialize;
    use crate::storage::sync::{device_id, pending_events, tick_lamport};

    fn setup() -> (Connection, String) {
        let mut conn = Connection::open_in_memory().unwrap();
        initialize(&mut conn).unwrap();
        let id = accounts::create_account(
            &conn,
            &NewAccount {
                name: "Expenses:Groceries".into(),
                account_type: AccountType::Expense,
                commodity: None,
                parent_id: None,
                note: None,
            },
        )
        .unwrap()
        .id;
        (conn, id)
    }

    fn ctx(conn: &Connection) -> SyncContext {
        SyncContext {
            device_id: device_id(conn).unwrap(),
            lamport_clock: tick_lamport(conn).unwrap(),
        }
    }

    #[test]
    fn create_update_delete_with_events() {
        let (conn, account) = setup();
        let tx = conn.unchecked_transaction().unwrap();
        let r = create_rule_with_sync_in(
            &tx,
            " whole  foods ",
            MatchType::Contains,
            "Expenses:Groceries",
            &ctx(&tx),
        )
        .unwrap();
        assert_eq!(r.rule.pattern, "whole foods");
        assert_eq!(r.rule.account_id, account);
        let r2 = update_rule_with_sync_in(
            &tx,
            &r.rule.id,
            1,
            "WHOLE",
            MatchType::StartsWith,
            &account,
            &ctx(&tx),
        )
        .unwrap();
        assert_eq!(r2.version, 2);
        assert!(matches!(
            update_rule_with_sync_in(
                &tx,
                &r.rule.id,
                1,
                "x",
                MatchType::Exact,
                &account,
                &ctx(&tx)
            ),
            Err(StorageError::Conflict(_))
        ));
        assert_eq!(
            list_rules(&tx).unwrap()[0].rule.match_type,
            MatchType::StartsWith
        );
        delete_rule_with_sync_in(&tx, &r.rule.id, &ctx(&tx)).unwrap();
        assert_eq!(list_rules(&tx).unwrap().len(), 0);
        tx.commit().unwrap();
        let types: Vec<String> = pending_events(&conn)
            .unwrap()
            .into_iter()
            .map(|e| format!("{}:{}", e.entity_type, e.operation))
            .collect();
        assert_eq!(
            types,
            vec![
                "import_rule:create",
                "import_rule:update",
                "import_rule:delete"
            ]
        );
    }

    #[test]
    fn duplicates_and_unusable_accounts_are_refused() {
        let (conn, account) = setup();
        let tx = conn.unchecked_transaction().unwrap();
        create_rule_with_sync_in(&tx, "Coffee", MatchType::Contains, &account, &ctx(&tx)).unwrap();
        assert!(matches!(
            create_rule_with_sync_in(&tx, "COFFEE", MatchType::Contains, &account, &ctx(&tx)),
            Err(StorageError::ConstraintViolation(_))
        ));
        create_rule_with_sync_in(&tx, "COFFEE", MatchType::Exact, &account, &ctx(&tx)).unwrap();
        assert!(matches!(
            create_rule_with_sync_in(&tx, "Tea", MatchType::Contains, "nope", &ctx(&tx)),
            Err(StorageError::NotFound(_))
        ));
        accounts::set_account_archived_with_sync_in(&tx, &account, true, &ctx(&tx)).unwrap();
        assert!(matches!(
            create_rule_with_sync_in(&tx, "Tea", MatchType::Contains, &account, &ctx(&tx)),
            Err(StorageError::InvalidInput(_))
        ));
    }

    #[test]
    fn remote_apply_is_newer_wins_and_validated() {
        let (conn, _) = setup();
        let p = ImportRulePayload {
            id: "r1".into(),
            pattern: "Coffee".into(),
            match_type: "contains".into(),
            account_id: "remote-account".into(),
            created_at: "t".into(),
            modified_at: "t".into(),
        };
        assert!(apply_remote_rule(&conn, &p, 1).unwrap());
        assert!(!apply_remote_rule(&conn, &p, 1).unwrap());
        assert!(apply_remote_rule_delete(&conn, "r1", 2).unwrap());
        let bad = ImportRulePayload {
            match_type: "regex".into(),
            ..p
        };
        assert!(apply_remote_rule(&conn, &bad, 5).is_err());
        assert!(pending_events(&conn).unwrap().is_empty());
    }
}
