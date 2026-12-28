//! Commodity definitions (release-alpha R-11).
//!
//! A commodity is any symbol an amount is in (`USD`, `EUR`, `AAPL`). Amounts
//! can use a symbol without defining it; a *definition* adds a display
//! precision (decimal places) and an optional name, and syncs like other vault
//! data. Display precision only changes how amounts are shown
//! ([`crate::accounting::quantity::display`]); stored amounts are never
//! rounded.
//!
//! The symbol is the commodity's identity and can't be renamed (postings and
//! prices refer to it by symbol). The entity id is derived from the symbol
//! ([`commodity_id`]), so two devices that define the same symbol offline agree
//! on one entity and their edits meet as versions of it. Deleting a definition
//! soft-deletes the row; defining the symbol again revives it with a newer
//! version.

use rusqlite::{Connection, OptionalExtension};
use sha2::{Digest, Sha256};

use super::error::StorageError;
use super::sync::SyncContext;
use crate::accounting::quantity::MAX_DISPLAY_PLACES;

/// A defined commodity.
#[derive(Clone, PartialEq, Eq)]
pub struct Commodity {
    pub id: String,
    pub symbol: String,
    pub name: Option<String>,
    pub decimal_places: u32,
    pub created_at: String,
    pub modified_at: String,
    pub version: i64,
}

impl std::fmt::Debug for Commodity {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Commodity")
            .field("id", &self.id)
            .field("version", &self.version)
            .finish_non_exhaustive()
    }
}

/// A symbol in use or defined: `definition` is `None` when the symbol appears
/// in postings or prices but has no definition (amounts then show as stored).
#[derive(Clone, PartialEq, Eq)]
pub struct CommodityInfo {
    pub symbol: String,
    pub definition: Option<Commodity>,
}

impl std::fmt::Debug for CommodityInfo {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("CommodityInfo")
            .field("defined", &self.definition.is_some())
            .finish_non_exhaustive()
    }
}

/// The entity id for `symbol`: a `UUIDv8` from SHA-256 of a domain tag and the
/// symbol. It only ever travels inside encrypted payloads.
pub fn commodity_id(symbol: &str) -> String {
    let digest = Sha256::new()
        .chain_update(b"ldgr-commodity-id-v1\0")
        .chain_update(symbol.as_bytes())
        .finalize();
    let mut bytes = [0u8; 16];
    bytes.copy_from_slice(&digest[..16]);
    uuid::Builder::from_custom_bytes(bytes)
        .into_uuid()
        .to_string()
}

/// Check that `symbol` can be a commodity: 1 to 32 characters, no whitespace
/// or control characters, none of `;"@=*,()`, and not shaped like a number
/// (it can't start with a digit, `-`, `+` or `.`), so it reads unambiguously
/// next to an amount and exports to hledger.
///
/// # Errors
///
/// [`StorageError::InvalidInput`] naming the rule (never the symbol).
pub fn validate_symbol(symbol: &str) -> Result<(), StorageError> {
    let invalid = |why: &str| {
        Err(StorageError::InvalidInput(format!(
            "commodity symbol {why}"
        )))
    };
    let len = symbol.chars().count();
    if len == 0 {
        return invalid("is empty");
    }
    if len > 32 {
        return invalid("is longer than 32 characters");
    }
    if symbol
        .chars()
        .any(|c| c.is_whitespace() || c.is_control() || ";\"@=*,()".contains(c))
    {
        return invalid("can't contain spaces or any of ; \" @ = * , ( )");
    }
    if symbol
        .chars()
        .next()
        .is_some_and(|c| c.is_ascii_digit() || "-+.".contains(c))
    {
        return invalid("can't start with a digit, '-', '+' or '.'");
    }
    Ok(())
}

fn validate_places(decimal_places: u32) -> Result<(), StorageError> {
    if decimal_places > MAX_DISPLAY_PLACES {
        return Err(StorageError::InvalidInput(format!(
            "display precision must be 0 to {MAX_DISPLAY_PLACES} decimal places"
        )));
    }
    Ok(())
}

fn clean_name(name: Option<&str>) -> Option<String> {
    name.map(str::trim)
        .filter(|n| !n.is_empty())
        .map(str::to_string)
}

const COLUMNS: &str = "id, symbol, name, decimal_places, created_at, modified_at, version";

fn row_to_commodity(row: &rusqlite::Row<'_>) -> rusqlite::Result<Commodity> {
    Ok(Commodity {
        id: row.get(0)?,
        symbol: row.get(1)?,
        name: row.get(2)?,
        decimal_places: row
            .get::<_, Option<i64>>(3)?
            .and_then(|p| u32::try_from(p).ok())
            .map_or(2, |p| p.min(MAX_DISPLAY_PLACES)),
        created_at: row.get(4)?,
        modified_at: row.get(5)?,
        version: row.get(6)?,
    })
}

/// Make sure `symbol` has a row (prices reference commodities by symbol): an
/// unknown symbol is registered *undefined* (a deleted row with its id), which
/// doesn't sync and can be defined later. Existing rows are left alone.
///
/// # Errors
///
/// [`StorageError::Database`] on write failure.
pub fn ensure_symbol_row(conn: &Connection, symbol: &str) -> Result<(), StorageError> {
    conn.execute(
        "INSERT OR IGNORE INTO commodities (symbol, id, deleted, version) VALUES (?1, ?2, 1, 1)",
        rusqlite::params![symbol, commodity_id(symbol)],
    )?;
    Ok(())
}

/// The active definition of `symbol`, if any.
///
/// # Errors
///
/// [`StorageError::Database`] on query failure.
pub fn get_commodity(conn: &Connection, symbol: &str) -> Result<Option<Commodity>, StorageError> {
    Ok(conn
        .query_row(
            &format!("SELECT {COLUMNS} FROM commodities WHERE symbol = ?1 AND deleted = 0"),
            [symbol],
            row_to_commodity,
        )
        .optional()?)
}

/// Every defined symbol plus every symbol used by an active posting or price,
/// sorted ignoring case.
///
/// # Errors
///
/// [`StorageError::Database`] on query failure.
pub fn list_commodities(conn: &Connection) -> Result<Vec<CommodityInfo>, StorageError> {
    let mut defined: std::collections::HashMap<String, Commodity> = conn
        .prepare(&format!(
            "SELECT {COLUMNS} FROM commodities WHERE deleted = 0"
        ))?
        .query_map([], row_to_commodity)?
        .map(|c| c.map(|c| (c.symbol.clone(), c)))
        .collect::<Result<_, _>>()?;
    let used: Vec<String> = conn
        .prepare(
            "SELECT p.amount_commodity FROM postings p
                 JOIN transactions t ON t.id = p.transaction_id
                 WHERE t.deleted = 0 AND p.amount_commodity IS NOT NULL
             UNION SELECT commodity FROM prices WHERE deleted = 0
             UNION SELECT currency FROM prices WHERE deleted = 0",
        )?
        .query_map([], |r| r.get::<_, String>(0))?
        .collect::<Result<_, _>>()?;
    let mut symbols: Vec<String> = defined.keys().cloned().collect();
    symbols.extend(used.into_iter().filter(|s| !s.is_empty()));
    symbols.sort_by_cached_key(|s| (s.to_lowercase(), s.clone()));
    symbols.dedup();
    Ok(symbols
        .into_iter()
        .map(|symbol| CommodityInfo {
            definition: defined.remove(&symbol),
            symbol,
        })
        .collect())
}

/// Define `symbol` with a display precision and optional name, recording a
/// sync event. A symbol whose definition was deleted is defined again (same
/// id, newer version).
///
/// # Errors
///
/// [`StorageError::InvalidInput`] for an invalid symbol or precision,
/// [`StorageError::Conflict`] if it's already defined.
pub fn define_commodity_with_sync_in(
    db_tx: &rusqlite::Transaction<'_>,
    symbol: &str,
    name: Option<&str>,
    decimal_places: u32,
    ctx: &SyncContext,
) -> Result<Commodity, StorageError> {
    validate_symbol(symbol)?;
    validate_places(decimal_places)?;
    let existing: Option<(i64, bool)> = db_tx
        .query_row(
            "SELECT version, deleted FROM commodities WHERE symbol = ?1",
            [symbol],
            |r| Ok((r.get(0)?, r.get::<_, i64>(1)? != 0)),
        )
        .optional()?;
    let now = now_iso8601();
    let id = commodity_id(symbol);
    let name = clean_name(name);
    let (version, operation) = match existing {
        Some((_, false)) => {
            return Err(StorageError::Conflict(
                "this commodity is already defined".into(),
            ));
        }
        Some((version, true)) => (next_version(version)?, "update"),
        None => (1, "create"),
    };
    db_tx.execute(
        "INSERT INTO commodities
             (symbol, id, name, decimal_places, created_at, modified_at, version, deleted)
         VALUES (?1, ?2, ?3, ?4, ?5, ?5, ?6, 0)
         ON CONFLICT(symbol) DO UPDATE SET
             id = excluded.id, name = excluded.name, decimal_places = excluded.decimal_places,
             created_at = excluded.created_at, modified_at = excluded.modified_at,
             version = excluded.version, deleted = 0, format = NULL",
        rusqlite::params![symbol, id, name, decimal_places, now, version],
    )?;
    let commodity = Commodity {
        id,
        symbol: symbol.to_string(),
        name,
        decimal_places,
        created_at: now.clone(),
        modified_at: now,
        version,
    };
    record(db_tx, &commodity, operation, ctx)?;
    Ok(commodity)
}

/// Change a definition's name and precision (optimistic concurrency).
///
/// # Errors
///
/// [`StorageError::NotFound`] if `symbol` isn't defined,
/// [`StorageError::Conflict`] on a version mismatch,
/// [`StorageError::InvalidInput`] for an invalid precision.
pub fn update_commodity_with_sync_in(
    db_tx: &rusqlite::Transaction<'_>,
    symbol: &str,
    expected_version: i64,
    name: Option<&str>,
    decimal_places: u32,
    ctx: &SyncContext,
) -> Result<Commodity, StorageError> {
    validate_places(decimal_places)?;
    let current = get_commodity(db_tx, symbol)?
        .ok_or_else(|| StorageError::NotFound("this commodity isn't defined".into()))?;
    if current.version != expected_version {
        return Err(StorageError::Conflict(
            "the commodity was changed elsewhere".into(),
        ));
    }
    let version = next_version(current.version)?;
    let now = now_iso8601();
    let name = clean_name(name);
    db_tx.execute(
        "UPDATE commodities SET name = ?1, decimal_places = ?2, modified_at = ?3, version = ?4
         WHERE symbol = ?5 AND version = ?6 AND deleted = 0",
        rusqlite::params![name, decimal_places, now, version, symbol, current.version],
    )?;
    let commodity = Commodity {
        name,
        decimal_places,
        modified_at: now,
        version,
        ..current
    };
    record(db_tx, &commodity, "update", ctx)?;
    Ok(commodity)
}

/// Delete a definition (amounts in the symbol then show as stored). Postings
/// and prices are unaffected.
///
/// # Errors
///
/// [`StorageError::NotFound`] if `symbol` isn't defined.
pub fn delete_commodity_with_sync_in(
    db_tx: &rusqlite::Transaction<'_>,
    symbol: &str,
    ctx: &SyncContext,
) -> Result<(), StorageError> {
    let current = get_commodity(db_tx, symbol)?
        .ok_or_else(|| StorageError::NotFound("this commodity isn't defined".into()))?;
    let version = next_version(current.version)?;
    db_tx.execute(
        "UPDATE commodities SET deleted = 1, version = ?1, modified_at = ?2 WHERE symbol = ?3",
        rusqlite::params![version, now_iso8601(), symbol],
    )?;
    let payload = crate::sync::payload::to_bytes(&crate::sync::payload::DeletePayload {
        id: current.id.clone(),
    })
    .map_err(|e| StorageError::InvalidInput(format!("failed to serialize payload: {e}")))?;
    super::sync::record_event(
        db_tx,
        &ctx.device_id,
        "commodity",
        &current.id,
        "delete",
        &payload,
        ctx.lamport_clock,
        event_version(version)?,
    )?;
    Ok(())
}

fn record(
    db_tx: &rusqlite::Transaction<'_>,
    c: &Commodity,
    operation: &str,
    ctx: &SyncContext,
) -> Result<(), StorageError> {
    let payload = crate::sync::payload::to_bytes(&crate::sync::payload::CommodityPayload {
        id: c.id.clone(),
        symbol: c.symbol.clone(),
        name: c.name.clone(),
        decimal_places: c.decimal_places,
        created_at: c.created_at.clone(),
        modified_at: c.modified_at.clone(),
    })
    .map_err(|e| StorageError::InvalidInput(format!("failed to serialize payload: {e}")))?;
    super::sync::record_event(
        db_tx,
        &ctx.device_id,
        "commodity",
        &c.id,
        operation,
        &payload,
        ctx.lamport_clock,
        event_version(c.version)?,
    )?;
    Ok(())
}

fn next_version(version: i64) -> Result<i64, StorageError> {
    version
        .checked_add(1)
        .ok_or_else(|| StorageError::InvalidInput("commodity version overflow".into()))
}

fn event_version(version: i64) -> Result<u32, StorageError> {
    u32::try_from(version)
        .map_err(|_| StorageError::InvalidInput("commodity version overflow".into()))
}

// ── Remote apply (sync ingest) ───────────────────────────────────────────────

/// Apply a remote `Create`/`Update` commodity event: written iff the commodity
/// is unknown locally or `version` is newer. Never records an outbox event.
///
/// # Errors
///
/// [`StorageError::InvalidInput`] if the symbol or precision is invalid or the
/// id doesn't belong to the symbol.
pub fn apply_remote_commodity(
    conn: &Connection,
    payload: &crate::sync::payload::CommodityPayload,
    version: i64,
) -> Result<bool, StorageError> {
    validate_symbol(&payload.symbol)?;
    validate_places(payload.decimal_places)?;
    if payload.id != commodity_id(&payload.symbol) {
        return Err(StorageError::InvalidInput(
            "remote commodity id doesn't match its symbol".into(),
        ));
    }
    if let Some(local) = current_commodity_version(conn, &payload.id)?
        && local >= version
    {
        return Ok(false);
    }
    conn.execute(
        "INSERT INTO commodities
             (symbol, id, name, decimal_places, created_at, modified_at, version, deleted)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, 0)
         ON CONFLICT(symbol) DO UPDATE SET
             id = excluded.id, name = excluded.name, decimal_places = excluded.decimal_places,
             created_at = excluded.created_at, modified_at = excluded.modified_at,
             version = excluded.version, deleted = 0",
        rusqlite::params![
            payload.symbol,
            payload.id,
            clean_name(payload.name.as_deref()),
            payload.decimal_places,
            payload.created_at,
            payload.modified_at,
            version,
        ],
    )?;
    Ok(true)
}

/// Apply a remote `Delete` commodity event (soft delete), iff newer.
///
/// # Errors
///
/// [`StorageError::Database`] on write failure.
pub fn apply_remote_commodity_delete(
    conn: &Connection,
    id: &str,
    version: i64,
) -> Result<bool, StorageError> {
    match current_commodity_version(conn, id)? {
        Some(local) if local < version => {
            conn.execute(
                "UPDATE commodities SET deleted = 1, version = ?1, modified_at = ?2 WHERE id = ?3",
                rusqlite::params![version, now_iso8601(), id],
            )?;
            Ok(true)
        }
        _ => Ok(false),
    }
}

/// Current version of a commodity row by id (including deleted rows).
///
/// # Errors
///
/// [`StorageError::Database`] on query failure.
pub fn current_commodity_version(conn: &Connection, id: &str) -> Result<Option<i64>, StorageError> {
    Ok(conn
        .query_row("SELECT version FROM commodities WHERE id = ?1", [id], |r| {
            r.get(0)
        })
        .optional()?)
}

fn now_iso8601() -> String {
    chrono::Utc::now().to_rfc3339()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::storage::schema::initialize;
    use crate::sync::payload::CommodityPayload;

    fn setup() -> Connection {
        let mut conn = Connection::open_in_memory().unwrap();
        initialize(&mut conn).unwrap();
        conn
    }

    fn ctx() -> SyncContext {
        SyncContext {
            device_id: "d".into(),
            lamport_clock: 1,
        }
    }

    fn with_tx<T>(conn: &Connection, f: impl FnOnce(&rusqlite::Transaction<'_>) -> T) -> T {
        let tx = conn.unchecked_transaction().unwrap();
        let out = f(&tx);
        tx.commit().unwrap();
        out
    }

    fn events(conn: &Connection) -> Vec<(String, i64)> {
        conn.prepare("SELECT operation, version FROM sync_events WHERE entity_type = 'commodity' ORDER BY rowid")
            .unwrap()
            .query_map([], |r| Ok((r.get(0)?, r.get(1)?)))
            .unwrap()
            .collect::<Result<_, _>>()
            .unwrap()
    }

    #[test]
    fn ids_are_stable_per_symbol() {
        assert_eq!(commodity_id("USD"), commodity_id("USD"));
        assert_ne!(commodity_id("USD"), commodity_id("usd"));
        assert_eq!(
            uuid::Uuid::parse_str(&commodity_id("€"))
                .unwrap()
                .get_version_num(),
            8
        );
    }

    #[test]
    fn symbols_are_validated_without_echo() {
        for ok in ["USD", "€", "BTC2", "AAPL", "$", "Ⓒx"] {
            validate_symbol(ok).unwrap();
        }
        for bad in [
            "",
            "U SD",
            "1BTC",
            "-X",
            ".X",
            "A;B",
            "A\"",
            "A@",
            &"X".repeat(33),
        ] {
            let err = validate_symbol(bad).unwrap_err().to_string();
            assert!(bad.is_empty() || !err.contains(bad), "{err}");
        }
    }

    #[test]
    fn define_edit_delete_and_define_again() {
        let conn = setup();
        let c = with_tx(&conn, |tx| {
            define_commodity_with_sync_in(tx, "EUR", Some("  Euro "), 2, &ctx())
        })
        .unwrap();
        assert_eq!((c.name.as_deref(), c.version), (Some("Euro"), 1));
        assert!(matches!(
            with_tx(&conn, |tx| define_commodity_with_sync_in(
                tx,
                "EUR",
                None,
                2,
                &ctx()
            )),
            Err(StorageError::Conflict(_))
        ));
        assert!(matches!(
            with_tx(&conn, |tx| update_commodity_with_sync_in(
                tx,
                "EUR",
                7,
                None,
                3,
                &ctx()
            )),
            Err(StorageError::Conflict(_))
        ));
        assert!(matches!(
            with_tx(&conn, |tx| update_commodity_with_sync_in(
                tx,
                "EUR",
                1,
                None,
                29,
                &ctx()
            )),
            Err(StorageError::InvalidInput(_))
        ));
        let c = with_tx(&conn, |tx| {
            update_commodity_with_sync_in(tx, "EUR", 1, Some(""), 3, &ctx())
        })
        .unwrap();
        assert_eq!((c.name, c.decimal_places, c.version), (None, 3, 2));
        with_tx(&conn, |tx| delete_commodity_with_sync_in(tx, "EUR", &ctx())).unwrap();
        assert!(get_commodity(&conn, "EUR").unwrap().is_none());
        let again = with_tx(&conn, |tx| {
            define_commodity_with_sync_in(tx, "EUR", None, 0, &ctx())
        })
        .unwrap();
        assert_eq!(
            (again.version, again.id.as_str()),
            (4, commodity_id("EUR").as_str())
        );
        assert_eq!(
            events(&conn),
            [
                ("create".into(), 1),
                ("update".into(), 2),
                ("delete".into(), 3),
                ("update".into(), 4),
            ]
        );
    }

    #[test]
    fn lists_defined_and_used_symbols() {
        let conn = setup();
        with_tx(&conn, |tx| {
            define_commodity_with_sync_in(tx, "usd", None, 2, &ctx())
        })
        .unwrap();
        ensure_symbol_row(&conn, "AAPL").unwrap();
        ensure_symbol_row(&conn, "AAPL").unwrap();
        conn.execute_batch(
            "INSERT INTO accounts (id, name, type, created_at, modified_at) VALUES ('a', 'Assets:A', 'asset', '', '');
             INSERT INTO transactions (id, date, description, created_at, modified_at) VALUES ('t', '2024-01-01', 'x', '', '');
             INSERT INTO postings (id, transaction_id, account_id, amount_quantity, amount_commodity, posting_order, created_at)
                 VALUES ('p', 't', 'a', '1', 'EUR', 0, '');
             INSERT INTO transactions (id, date, description, created_at, modified_at, deleted) VALUES ('t2', '2024-01-01', 'x', '', '', 1);
             INSERT INTO postings (id, transaction_id, account_id, amount_quantity, amount_commodity, posting_order, created_at)
                 VALUES ('p2', 't2', 'a', '1', 'GONE', 0, '');
             INSERT INTO prices (id, commodity, currency, price, date, created_at) VALUES ('x', 'AAPL', 'USD', '1', '2024-01-01', '');",
        )
        .unwrap();
        let list = list_commodities(&conn).unwrap();
        let symbols: Vec<_> = list
            .iter()
            .map(|c| (c.symbol.as_str(), c.definition.is_some()))
            .collect();
        assert_eq!(
            symbols,
            [
                ("AAPL", false),
                ("EUR", false),
                ("USD", false),
                ("usd", true)
            ]
        );
    }

    #[test]
    fn remote_definitions_apply_by_version() {
        let conn = setup();
        let payload = |places| CommodityPayload {
            id: commodity_id("JPY"),
            symbol: "JPY".into(),
            name: None,
            decimal_places: places,
            created_at: "c".into(),
            modified_at: "m".into(),
        };
        assert!(apply_remote_commodity(&conn, &payload(0), 2).unwrap());
        assert!(!apply_remote_commodity(&conn, &payload(5), 2).unwrap());
        assert_eq!(
            get_commodity(&conn, "JPY").unwrap().unwrap().decimal_places,
            0
        );
        assert!(apply_remote_commodity_delete(&conn, &commodity_id("JPY"), 3).unwrap());
        assert!(get_commodity(&conn, "JPY").unwrap().is_none());
        assert!(apply_remote_commodity(&conn, &payload(1), 4).unwrap());
        let mut bad = payload(0);
        bad.id = commodity_id("USD");
        assert!(matches!(
            apply_remote_commodity(&conn, &bad, 9),
            Err(StorageError::InvalidInput(_))
        ));
        assert!(events(&conn).is_empty(), "applied remote events don't echo");
    }

    #[test]
    fn a_deleted_bare_symbol_can_be_defined() {
        let conn = setup();
        ensure_symbol_row(&conn, "X").unwrap();
        assert!(get_commodity(&conn, "X").unwrap().is_none());
        with_tx(&conn, |tx| {
            define_commodity_with_sync_in(tx, "X", None, 4, &ctx())
        })
        .unwrap();
        assert_eq!(get_commodity(&conn, "X").unwrap().unwrap().version, 2);
    }
}
