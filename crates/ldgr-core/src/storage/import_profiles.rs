//! Saved CSV column mappings for statement imports (release-alpha R-07).
//!
//! A profile is a named [`CsvMapping`], optionally tied to the account and
//! commodity it imports into, plus the heading row it was made from so the
//! app can recognize the bank's next export. Profiles are versioned,
//! soft-deleted vault entities that sync like accounts.

use rusqlite::{Connection, OptionalExtension};
use uuid::Uuid;

use super::error::StorageError;
use super::sync::SyncContext;
use crate::import::CsvMapping;
use crate::sync::payload::{self, DeletePayload, ImportProfilePayload};

/// The longest profile name.
pub const MAX_NAME_CHARS: usize = 100;

/// A saved import profile.
#[derive(Clone, PartialEq, Eq)]
pub struct ImportProfile {
    pub id: String,
    pub name: String,
    pub account_id: Option<String>,
    pub commodity: Option<String>,
    pub mapping: CsvMapping,
    pub header: Option<Vec<String>>,
    pub created_at: String,
    pub modified_at: String,
    pub version: i64,
}

impl std::fmt::Debug for ImportProfile {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ImportProfile")
            .field("id", &self.id)
            .field("version", &self.version)
            .finish_non_exhaustive()
    }
}

/// The editable fields of a profile.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ProfileInput {
    pub name: String,
    pub account_id: Option<String>,
    pub commodity: Option<String>,
    pub mapping: CsvMapping,
    pub header: Option<Vec<String>>,
}

fn clean_name(name: &str) -> Result<String, StorageError> {
    let name = name.split_whitespace().collect::<Vec<_>>().join(" ");
    if name.is_empty() {
        return Err(StorageError::InvalidInput(
            "the profile needs a name".into(),
        ));
    }
    if name.chars().count() > MAX_NAME_CHARS {
        return Err(StorageError::InvalidInput(format!(
            "the profile name is longer than {MAX_NAME_CHARS} characters"
        )));
    }
    if name.chars().any(char::is_control) {
        return Err(StorageError::InvalidInput(
            "the profile name can't contain control characters".into(),
        ));
    }
    Ok(name)
}

/// Check a profile's fields; returns them cleaned.
fn validate(input: &ProfileInput) -> Result<ProfileInput, StorageError> {
    input
        .mapping
        .validate()
        .map_err(|e| StorageError::InvalidInput(e.to_string()))?;
    if let Some(symbol) = &input.commodity {
        super::commodities::validate_symbol(symbol)?;
    }
    let header = input.header.as_ref().map(|h| {
        h.iter()
            .take(256)
            .map(|c| {
                crate::import::profile::clean_text(c)
                    .chars()
                    .take(200)
                    .collect()
            })
            .collect()
    });
    Ok(ProfileInput {
        name: clean_name(&input.name)?,
        header,
        ..input.clone()
    })
}

/// A local write's account must exist (archived accounts can't receive
/// imports, but a profile may still point at one).
fn ensure_account(conn: &Connection, account_id: Option<&str>) -> Result<(), StorageError> {
    let Some(id) = account_id else { return Ok(()) };
    let exists: bool = conn
        .query_row(
            "SELECT 1 FROM accounts WHERE id = ?1 AND deleted = 0",
            [id],
            |_| Ok(true),
        )
        .optional()?
        .unwrap_or(false);
    if exists {
        Ok(())
    } else {
        Err(StorageError::NotFound(
            "the profile's account doesn't exist".into(),
        ))
    }
}

fn ensure_name_free(
    conn: &Connection,
    name: &str,
    except: Option<&str>,
) -> Result<(), StorageError> {
    let taken: Option<String> = conn
        .query_row(
            "SELECT id FROM import_profiles
             WHERE deleted = 0 AND lower(name) = lower(?1) AND id IS NOT ?2 LIMIT 1",
            rusqlite::params![name, except],
            |r| r.get(0),
        )
        .optional()?;
    match taken {
        Some(_) => Err(StorageError::ConstraintViolation(
            "another import profile already has this name".into(),
        )),
        None => Ok(()),
    }
}

const COLUMNS: &str =
    "id, name, account_id, commodity, mapping, header, created_at, modified_at, version";

fn row_to_profile(row: &rusqlite::Row<'_>) -> rusqlite::Result<ImportProfile> {
    let json_error = |i: usize, e: serde_json::Error| {
        rusqlite::Error::FromSqlConversionFailure(i, rusqlite::types::Type::Text, Box::new(e))
    };
    let mapping: String = row.get(4)?;
    let header: Option<String> = row.get(5)?;
    Ok(ImportProfile {
        id: row.get(0)?,
        name: row.get(1)?,
        account_id: row.get(2)?,
        commodity: row.get(3)?,
        mapping: serde_json::from_str(&mapping).map_err(|e| json_error(4, e))?,
        header: header
            .map(|h| serde_json::from_str(&h).map_err(|e| json_error(5, e)))
            .transpose()?,
        created_at: row.get(6)?,
        modified_at: row.get(7)?,
        version: row.get(8)?,
    })
}

/// Every active profile, by name ignoring case.
///
/// # Errors
///
/// [`StorageError::Database`] on query failure or a corrupt mapping.
pub fn list_profiles(conn: &Connection) -> Result<Vec<ImportProfile>, StorageError> {
    let mut profiles: Vec<ImportProfile> = conn
        .prepare(&format!(
            "SELECT {COLUMNS} FROM import_profiles WHERE deleted = 0"
        ))?
        .query_map([], row_to_profile)?
        .collect::<Result<_, _>>()?;
    profiles.sort_by_cached_key(|p| (p.name.to_lowercase(), p.id.clone()));
    Ok(profiles)
}

/// One active profile.
///
/// # Errors
///
/// [`StorageError::Database`] on query failure.
pub fn get_profile(conn: &Connection, id: &str) -> Result<Option<ImportProfile>, StorageError> {
    Ok(conn
        .query_row(
            &format!("SELECT {COLUMNS} FROM import_profiles WHERE id = ?1 AND deleted = 0"),
            [id],
            row_to_profile,
        )
        .optional()?)
}

fn mapping_json(mapping: &CsvMapping) -> Result<String, StorageError> {
    serde_json::to_string(mapping)
        .map_err(|e| StorageError::InvalidInput(format!("failed to serialize mapping: {e}")))
}

fn header_json(header: Option<&Vec<String>>) -> Result<Option<String>, StorageError> {
    header
        .map(serde_json::to_string)
        .transpose()
        .map_err(|e| StorageError::InvalidInput(format!("failed to serialize header: {e}")))
}

/// Save a new profile, recording a sync event.
///
/// # Errors
///
/// [`StorageError::InvalidInput`] for invalid fields, `NotFound` for an
/// unknown account, `ConstraintViolation` for a name already in use.
pub fn create_profile_with_sync_in(
    db_tx: &rusqlite::Transaction<'_>,
    input: &ProfileInput,
    ctx: &SyncContext,
) -> Result<ImportProfile, StorageError> {
    let input = validate(input)?;
    ensure_account(db_tx, input.account_id.as_deref())?;
    ensure_name_free(db_tx, &input.name, None)?;
    let now = now_iso8601();
    let profile = ImportProfile {
        id: Uuid::now_v7().to_string(),
        name: input.name,
        account_id: input.account_id,
        commodity: input.commodity,
        mapping: input.mapping,
        header: input.header,
        created_at: now.clone(),
        modified_at: now,
        version: 1,
    };
    db_tx.execute(
        "INSERT INTO import_profiles
             (id, name, account_id, commodity, mapping, header, created_at, modified_at, version)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?7, 1)",
        rusqlite::params![
            profile.id,
            profile.name,
            profile.account_id,
            profile.commodity,
            mapping_json(&profile.mapping)?,
            header_json(profile.header.as_ref())?,
            profile.created_at,
        ],
    )?;
    record(db_tx, &profile, "create", ctx)?;
    Ok(profile)
}

/// Replace a profile's fields if it's still at `expected_version`.
///
/// # Errors
///
/// `NotFound` if it doesn't exist, `Conflict` on a version mismatch, and as
/// [`create_profile_with_sync_in`].
pub fn update_profile_with_sync_in(
    db_tx: &rusqlite::Transaction<'_>,
    id: &str,
    expected_version: i64,
    input: &ProfileInput,
    ctx: &SyncContext,
) -> Result<ImportProfile, StorageError> {
    let input = validate(input)?;
    let current = get_profile(db_tx, id)?
        .ok_or_else(|| StorageError::NotFound("the import profile doesn't exist".into()))?;
    if current.version != expected_version {
        return Err(StorageError::Conflict(
            "the import profile was changed elsewhere".into(),
        ));
    }
    ensure_account(db_tx, input.account_id.as_deref())?;
    ensure_name_free(db_tx, &input.name, Some(id))?;
    let profile = ImportProfile {
        name: input.name,
        account_id: input.account_id,
        commodity: input.commodity,
        mapping: input.mapping,
        header: input.header,
        modified_at: now_iso8601(),
        version: next_version(current.version)?,
        ..current
    };
    db_tx.execute(
        "UPDATE import_profiles SET name = ?1, account_id = ?2, commodity = ?3, mapping = ?4,
             header = ?5, modified_at = ?6, version = ?7
         WHERE id = ?8 AND deleted = 0",
        rusqlite::params![
            profile.name,
            profile.account_id,
            profile.commodity,
            mapping_json(&profile.mapping)?,
            header_json(profile.header.as_ref())?,
            profile.modified_at,
            profile.version,
            id,
        ],
    )?;
    record(db_tx, &profile, "update", ctx)?;
    Ok(profile)
}

/// Delete a profile (soft delete, synced).
///
/// # Errors
///
/// `NotFound` if it doesn't exist.
pub fn delete_profile_with_sync_in(
    db_tx: &rusqlite::Transaction<'_>,
    id: &str,
    ctx: &SyncContext,
) -> Result<(), StorageError> {
    let current = get_profile(db_tx, id)?
        .ok_or_else(|| StorageError::NotFound("the import profile doesn't exist".into()))?;
    let version = next_version(current.version)?;
    db_tx.execute(
        "UPDATE import_profiles SET deleted = 1, version = ?1, modified_at = ?2 WHERE id = ?3",
        rusqlite::params![version, now_iso8601(), id],
    )?;
    let bytes = payload::to_bytes(&DeletePayload { id: id.to_string() })
        .map_err(|e| StorageError::InvalidInput(format!("failed to serialize payload: {e}")))?;
    super::sync::record_event(
        db_tx,
        &ctx.device_id,
        "import_profile",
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
    p: &ImportProfile,
    operation: &str,
    ctx: &SyncContext,
) -> Result<(), StorageError> {
    let bytes = payload::to_bytes(&ImportProfilePayload {
        id: p.id.clone(),
        name: p.name.clone(),
        account_id: p.account_id.clone(),
        commodity: p.commodity.clone(),
        mapping: p.mapping.clone(),
        header: p.header.clone(),
        created_at: p.created_at.clone(),
        modified_at: p.modified_at.clone(),
    })
    .map_err(|e| StorageError::InvalidInput(format!("failed to serialize payload: {e}")))?;
    super::sync::record_event(
        db_tx,
        &ctx.device_id,
        "import_profile",
        &p.id,
        operation,
        &bytes,
        ctx.lamport_clock,
        event_version(p.version)?,
    )?;
    Ok(())
}

// ── Remote apply (sync ingest) ───────────────────────────────────────────────

/// Apply a remote `Create`/`Update`: written iff unknown locally or newer.
/// Never records an outbox event. Names may collide across devices; the
/// account may not have arrived yet.
///
/// # Errors
///
/// [`StorageError::InvalidInput`] for an invalid mapping, name or commodity.
pub fn apply_remote_profile(
    conn: &Connection,
    p: &ImportProfilePayload,
    version: i64,
) -> Result<bool, StorageError> {
    let input = validate(&ProfileInput {
        name: p.name.clone(),
        account_id: p.account_id.clone(),
        commodity: p.commodity.clone(),
        mapping: p.mapping.clone(),
        header: p.header.clone(),
    })?;
    if current_profile_version(conn, &p.id)?.is_some_and(|local| local >= version) {
        return Ok(false);
    }
    conn.execute(
        "INSERT INTO import_profiles
             (id, name, account_id, commodity, mapping, header, created_at, modified_at,
              version, deleted)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, 0)
         ON CONFLICT(id) DO UPDATE SET
             name = excluded.name, account_id = excluded.account_id,
             commodity = excluded.commodity, mapping = excluded.mapping,
             header = excluded.header, created_at = excluded.created_at,
             modified_at = excluded.modified_at, version = excluded.version, deleted = 0",
        rusqlite::params![
            p.id,
            input.name,
            input.account_id,
            input.commodity,
            mapping_json(&input.mapping)?,
            header_json(input.header.as_ref())?,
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
pub fn apply_remote_profile_delete(
    conn: &Connection,
    id: &str,
    version: i64,
) -> Result<bool, StorageError> {
    match current_profile_version(conn, id)? {
        Some(local) if local < version => {
            conn.execute(
                "UPDATE import_profiles SET deleted = 1, version = ?1, modified_at = ?2
                 WHERE id = ?3",
                rusqlite::params![version, now_iso8601(), id],
            )?;
            Ok(true)
        }
        _ => Ok(false),
    }
}

/// Current version of a profile row (deleted rows included).
///
/// # Errors
///
/// [`StorageError::Database`] on query failure.
pub fn current_profile_version(conn: &Connection, id: &str) -> Result<Option<i64>, StorageError> {
    Ok(conn
        .query_row(
            "SELECT version FROM import_profiles WHERE id = ?1",
            [id],
            |r| r.get(0),
        )
        .optional()?)
}

fn next_version(version: i64) -> Result<i64, StorageError> {
    version
        .checked_add(1)
        .ok_or_else(|| StorageError::InvalidInput("import profile version overflow".into()))
}

fn event_version(version: i64) -> Result<u32, StorageError> {
    u32::try_from(version)
        .map_err(|_| StorageError::InvalidInput("import profile version overflow".into()))
}

fn now_iso8601() -> String {
    chrono::Utc::now().to_rfc3339()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::import::{AmountColumns, DecimalSeparator};
    use crate::storage::schema::initialize;
    use crate::storage::sync::{device_id, pending_events, tick_lamport};

    fn setup() -> Connection {
        let mut conn = Connection::open_in_memory().unwrap();
        initialize(&mut conn).unwrap();
        conn
    }

    fn ctx(conn: &Connection) -> SyncContext {
        SyncContext {
            device_id: device_id(conn).unwrap(),
            lamport_clock: tick_lamport(conn).unwrap(),
        }
    }

    fn mapping() -> CsvMapping {
        CsvMapping {
            delimiter: Some(','),
            header_rows: 1,
            date_column: 0,
            date_format: "%Y-%m-%d".into(),
            description_column: 1,
            amount: AmountColumns::Single { column: 2 },
            decimal_separator: DecimalSeparator::Point,
            flip_sign: false,
            id_column: None,
        }
    }

    fn input(name: &str) -> ProfileInput {
        ProfileInput {
            name: name.into(),
            account_id: None,
            commodity: Some("USD".into()),
            mapping: mapping(),
            header: Some(vec!["Date".into(), "Description".into(), "Amount".into()]),
        }
    }

    #[test]
    fn create_update_delete_round_trip_with_events() {
        let conn = setup();
        let tx = conn.unchecked_transaction().unwrap();
        let p = create_profile_with_sync_in(&tx, &input("  Chase   checking "), &ctx(&tx)).unwrap();
        assert_eq!(p.name, "Chase checking");
        let mut changed = input("Chase");
        changed.mapping.flip_sign = true;
        let p2 = update_profile_with_sync_in(&tx, &p.id, 1, &changed, &ctx(&tx)).unwrap();
        assert_eq!(p2.version, 2);
        assert!(matches!(
            update_profile_with_sync_in(&tx, &p.id, 1, &changed, &ctx(&tx)),
            Err(StorageError::Conflict(_))
        ));
        assert!(get_profile(&tx, &p.id).unwrap().unwrap().mapping.flip_sign);
        delete_profile_with_sync_in(&tx, &p.id, &ctx(&tx)).unwrap();
        assert_eq!(list_profiles(&tx).unwrap().len(), 0);
        tx.commit().unwrap();
        let ops: Vec<(String, String)> = pending_events(&conn)
            .unwrap()
            .into_iter()
            .map(|e| (e.entity_type, e.operation))
            .collect();
        assert_eq!(
            ops,
            vec![
                ("import_profile".into(), "create".into()),
                ("import_profile".into(), "update".into()),
                ("import_profile".into(), "delete".into()),
            ]
        );
    }

    #[test]
    fn names_are_unique_ignoring_case_and_fields_are_checked() {
        let conn = setup();
        let tx = conn.unchecked_transaction().unwrap();
        create_profile_with_sync_in(&tx, &input("Chase"), &ctx(&tx)).unwrap();
        assert!(matches!(
            create_profile_with_sync_in(&tx, &input("chase"), &ctx(&tx)),
            Err(StorageError::ConstraintViolation(_))
        ));
        assert!(create_profile_with_sync_in(&tx, &input("  "), &ctx(&tx)).is_err());
        let mut bad = input("Bad");
        bad.mapping.date_format = "%s".into();
        assert!(create_profile_with_sync_in(&tx, &bad, &ctx(&tx)).is_err());
        let mut missing = input("Missing");
        missing.account_id = Some("nope".into());
        assert!(matches!(
            create_profile_with_sync_in(&tx, &missing, &ctx(&tx)),
            Err(StorageError::NotFound(_))
        ));
    }

    #[test]
    fn remote_apply_is_newer_wins_and_idempotent() {
        let conn = setup();
        let payload = ImportProfilePayload {
            id: "p1".into(),
            name: "Remote".into(),
            account_id: Some("acct-not-here-yet".into()),
            commodity: None,
            mapping: mapping(),
            header: None,
            created_at: "t".into(),
            modified_at: "t".into(),
        };
        assert!(apply_remote_profile(&conn, &payload, 2).unwrap());
        assert!(!apply_remote_profile(&conn, &payload, 2).unwrap());
        assert!(!apply_remote_profile_delete(&conn, "p1", 1).unwrap());
        assert!(apply_remote_profile_delete(&conn, "p1", 3).unwrap());
        assert_eq!(list_profiles(&conn).unwrap().len(), 0);
        let mut bad = payload;
        bad.mapping.date_format = "%s".into();
        assert!(apply_remote_profile(&conn, &bad, 9).is_err());
        assert!(pending_events(&conn).unwrap().is_empty());
    }
}
