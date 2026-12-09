//! `SQLite` schema definitions and migration mechanism.
//!
//! Schema versioning uses a `schema_version` table with a single row.
//! Migrations are numbered functions applied in order. All pending
//! migrations (and the version table itself) run inside a single transaction
//! for atomicity.

use rusqlite::Connection;

use super::error::StorageError;

/// Current schema version (incremented with each migration).
pub const CURRENT_VERSION: u32 = 9;

/// Initialize the database schema, running any pending migrations.
///
/// This function is idempotent — safe to call on every app startup.
/// All pending migrations run inside a single transaction.
///
/// # Errors
///
/// Returns [`StorageError::Database`] if any migration step fails.
pub fn initialize(conn: &Connection) -> Result<(), StorageError> {
    initialize_gated(conn, &|| Ok(()))
}

/// Like [`initialize`], with `before_commit` run right before the single
/// transaction (version table, migrations, version row) commits; an error
/// rolls everything back.
///
/// # Errors
///
/// Returns [`StorageError`] if a migration step fails or `before_commit` does.
pub fn initialize_gated(
    conn: &Connection,
    before_commit: &dyn Fn() -> Result<(), StorageError>,
) -> Result<(), StorageError> {
    let tx = conn.unchecked_transaction()?;
    tx.execute_batch(
        "CREATE TABLE IF NOT EXISTS schema_version (
            version INTEGER NOT NULL
        );",
    )?;

    let version = current_version(&tx)?;

    if version < CURRENT_VERSION {
        // Run each pending migration
        for v in (version + 1)..=CURRENT_VERSION {
            run_migration(&tx, v)?;
        }

        // Update schema version
        if version == 0 {
            tx.execute(
                "INSERT INTO schema_version (version) VALUES (?1)",
                [CURRENT_VERSION],
            )?;
        } else {
            tx.execute("UPDATE schema_version SET version = ?1", [CURRENT_VERSION])?;
        }
    }

    before_commit()?;
    tx.commit()?;
    Ok(())
}

/// Query the current schema version. Returns 0 if no version row exists.
pub fn current_version(conn: &Connection) -> Result<u32, StorageError> {
    let mut stmt = conn.prepare("SELECT version FROM schema_version LIMIT 1")?;
    let version = stmt.query_row([], |row| row.get::<_, u32>(0)).unwrap_or(0);
    Ok(version)
}

/// Dispatch to the correct migration function by version number.
fn run_migration(conn: &Connection, version: u32) -> Result<(), StorageError> {
    match version {
        1 => migrate_v1(conn),
        2 => migrate_v2(conn),
        3 => migrate_v3(conn),
        4 => migrate_v4(conn),
        5 => migrate_v5(conn),
        6 => migrate_v6(conn),
        7 => migrate_v7(conn),
        8 => migrate_v8(conn),
        9 => migrate_v9(conn),
        _ => Err(StorageError::Database(rusqlite::Error::QueryReturnedNoRows)),
    }
}

/// Migration v1: Initial schema — core tables.
fn migrate_v1(conn: &Connection) -> Result<(), StorageError> {
    conn.execute_batch(
        "
        -- Commodities (referenced by other tables)
        CREATE TABLE commodities (
            symbol TEXT PRIMARY KEY,
            name TEXT,
            decimal_places INTEGER DEFAULT 2,
            format TEXT
        );

        -- Accounts
        CREATE TABLE accounts (
            id TEXT PRIMARY KEY,
            name TEXT NOT NULL,
            type TEXT NOT NULL,
            commodity TEXT,
            parent_id TEXT REFERENCES accounts(id),
            note TEXT,
            created_at TEXT NOT NULL,
            modified_at TEXT NOT NULL,
            version INTEGER NOT NULL DEFAULT 1,
            deleted INTEGER NOT NULL DEFAULT 0
        );

        -- Partial unique index: account names are unique among active rows
        CREATE UNIQUE INDEX idx_accounts_name_active
            ON accounts(name) WHERE deleted = 0;

        CREATE INDEX idx_accounts_parent ON accounts(parent_id);
        CREATE INDEX idx_accounts_type ON accounts(type);

        -- Transactions
        CREATE TABLE transactions (
            id TEXT PRIMARY KEY,
            date TEXT NOT NULL,
            status TEXT NOT NULL DEFAULT 'unmarked',
            code TEXT,
            description TEXT NOT NULL,
            comment TEXT,
            created_at TEXT NOT NULL,
            modified_at TEXT NOT NULL,
            version INTEGER NOT NULL DEFAULT 1,
            deleted INTEGER NOT NULL DEFAULT 0
        );

        CREATE INDEX idx_transactions_date ON transactions(date);
        CREATE INDEX idx_transactions_status ON transactions(status);

        -- Postings (belong to transactions)
        CREATE TABLE postings (
            id TEXT PRIMARY KEY,
            transaction_id TEXT NOT NULL REFERENCES transactions(id),
            account_id TEXT NOT NULL REFERENCES accounts(id),
            amount_quantity TEXT,
            amount_commodity TEXT,
            balance_assertion_quantity TEXT,
            balance_assertion_commodity TEXT,
            posting_order INTEGER NOT NULL,
            created_at TEXT NOT NULL,
            version INTEGER NOT NULL DEFAULT 1
        );

        CREATE INDEX idx_postings_transaction ON postings(transaction_id);
        CREATE INDEX idx_postings_account ON postings(account_id);

        -- Tags (on transactions and postings)
        CREATE TABLE tags (
            id TEXT PRIMARY KEY,
            entity_type TEXT NOT NULL,
            entity_id TEXT NOT NULL,
            key TEXT NOT NULL,
            value TEXT
        );

        CREATE INDEX idx_tags_entity ON tags(entity_type, entity_id);

        -- Market Prices
        CREATE TABLE prices (
            id TEXT PRIMARY KEY,
            commodity TEXT NOT NULL REFERENCES commodities(symbol),
            currency TEXT NOT NULL,
            price TEXT NOT NULL,
            date TEXT NOT NULL,
            source TEXT,
            created_at TEXT NOT NULL
        );

        CREATE INDEX idx_prices_commodity_date ON prices(commodity, date DESC);
        ",
    )?;

    Ok(())
}

/// Migration v2: Sync tables — event outbox, conflicts, and state.
fn migrate_v2(conn: &Connection) -> Result<(), StorageError> {
    conn.execute_batch(
        "
        -- Outbox for local mutations awaiting sync
        CREATE TABLE sync_events (
            id TEXT PRIMARY KEY,
            device_id TEXT NOT NULL,
            entity_type TEXT NOT NULL,
            entity_id TEXT NOT NULL,
            operation TEXT NOT NULL,
            payload BLOB NOT NULL,
            lamport_clock INTEGER NOT NULL,
            version INTEGER NOT NULL,
            created_at TEXT NOT NULL,
            synced INTEGER NOT NULL DEFAULT 0
        );

        CREATE INDEX idx_sync_events_synced ON sync_events(synced);
        CREATE INDEX idx_sync_events_entity ON sync_events(entity_type, entity_id);

        -- Conflicts awaiting user resolution
        CREATE TABLE sync_conflicts (
            id TEXT PRIMARY KEY,
            entity_type TEXT NOT NULL,
            entity_id TEXT NOT NULL,
            local_event_id TEXT NOT NULL,
            remote_event_id TEXT NOT NULL,
            local_payload BLOB NOT NULL,
            remote_payload BLOB NOT NULL,
            detected_at TEXT NOT NULL,
            resolved INTEGER NOT NULL DEFAULT 0,
            resolution TEXT
        );

        CREATE INDEX idx_sync_conflicts_resolved ON sync_conflicts(resolved);

        -- Key-value store for sync checkpoint, clocks, device ID
        CREATE TABLE sync_state (
            key TEXT PRIMARY KEY,
            value TEXT NOT NULL
        );
        ",
    )?;

    Ok(())
}

/// Migration v3: Store the remote event's operation + version on conflicts so
/// clients can faithfully re-apply the remote side ("keep remote"), not just
/// keep local. See issue #211.
fn migrate_v3(conn: &Connection) -> Result<(), StorageError> {
    conn.execute_batch(
        "
        ALTER TABLE sync_conflicts ADD COLUMN remote_operation TEXT NOT NULL DEFAULT '';
        ALTER TABLE sync_conflicts ADD COLUMN remote_version INTEGER NOT NULL DEFAULT 0;
        ",
    )?;

    Ok(())
}

/// Migration v4: Goals — a versioned, soft-delete `goals` table so financial
/// goal definitions become a first-class, persisted vault entity. Stores only
/// the goal *definition* (not computed progress). `target_amount` is stored as
/// TEXT for decimal precision; `linked_account` is a soft reference (no FK, as
/// the referenced account may not exist on every device). See issue #214.
fn migrate_v4(conn: &Connection) -> Result<(), StorageError> {
    conn.execute_batch(
        "
        CREATE TABLE goals (
            id TEXT PRIMARY KEY,
            name TEXT NOT NULL,
            goal_type TEXT NOT NULL,
            target_amount TEXT NOT NULL,
            target_date TEXT,
            linked_account TEXT,
            created_at TEXT NOT NULL,
            modified_at TEXT NOT NULL,
            version INTEGER NOT NULL DEFAULT 1,
            deleted INTEGER NOT NULL DEFAULT 0
        );

        CREATE INDEX idx_goals_type ON goals(goal_type);
        CREATE INDEX idx_goals_deleted ON goals(deleted);
        ",
    )?;

    Ok(())
}

/// Migration v5: Bring the dormant `prices` table into the versioned-row model
/// so observed price points become a first-class, soft-deletable, sync-ready
/// vault entity (mirroring accounts/transactions/goals). Adds `modified_at`,
/// `version`, and `deleted` columns via `ALTER TABLE` (preserving any existing
/// rows) and backfills `modified_at` from `created_at`. This canonical price
/// store is distinct from the `market_cache` HTTP-response cache. See issue
/// #215.
fn migrate_v5(conn: &Connection) -> Result<(), StorageError> {
    conn.execute_batch(
        "
        ALTER TABLE prices ADD COLUMN modified_at TEXT NOT NULL DEFAULT '';
        ALTER TABLE prices ADD COLUMN version INTEGER NOT NULL DEFAULT 1;
        ALTER TABLE prices ADD COLUMN deleted INTEGER NOT NULL DEFAULT 0;

        -- Backfill modified_at for any pre-existing rows.
        UPDATE prices SET modified_at = created_at WHERE modified_at = '';

        CREATE INDEX idx_prices_deleted ON prices(deleted);
        ",
    )?;

    Ok(())
}

/// Migration v6: Budgets — a versioned, soft-delete `budgets` table plus an
/// ordered `budget_allocations` child table so budget *definitions* become a
/// first-class, persisted vault entity (mirroring accounts/transactions/goals).
///
/// Storage-model choice: the nested `allocations` collection is stored in a
/// dedicated child table (like `postings` on `transactions`), NOT an embedded
/// JSON column. A child table gives deterministic, reproduced-on-read ordering
/// via `allocation_order` (which the future sync payload depends on, like
/// `posting_order`) and stays consistent with the existing parent+child model.
///
/// Only the budget *definition* (allocations) is persisted — the computed
/// `BudgetReport` / `BudgetVsActual` stay pure compute. `amount` is stored as
/// TEXT for decimal precision; `account` is a soft reference (no FK, as the
/// referenced account may not exist on every device). See issue #216.
fn migrate_v6(conn: &Connection) -> Result<(), StorageError> {
    conn.execute_batch(
        "
        CREATE TABLE budgets (
            id TEXT PRIMARY KEY,
            name TEXT NOT NULL,
            method TEXT NOT NULL,
            period TEXT NOT NULL,
            created_at TEXT NOT NULL,
            modified_at TEXT NOT NULL,
            version INTEGER NOT NULL DEFAULT 1,
            deleted INTEGER NOT NULL DEFAULT 0
        );

        CREATE INDEX idx_budgets_deleted ON budgets(deleted);

        -- Allocations (belong to budgets); allocation_order preserves the
        -- caller-supplied order on read (matters for the sync payload).
        CREATE TABLE budget_allocations (
            id TEXT PRIMARY KEY,
            budget_id TEXT NOT NULL REFERENCES budgets(id),
            account TEXT NOT NULL,
            amount TEXT NOT NULL,
            rollover INTEGER NOT NULL DEFAULT 0,
            allocation_order INTEGER NOT NULL,
            created_at TEXT NOT NULL,
            version INTEGER NOT NULL DEFAULT 1
        );

        CREATE INDEX idx_budget_allocations_budget ON budget_allocations(budget_id);
        ",
    )?;

    Ok(())
}

/// Migration v7: archived accounts (release-alpha R-04). An archived account
/// keeps its history and name but is hidden from pickers and refuses new
/// postings.
fn migrate_v7(conn: &Connection) -> Result<(), StorageError> {
    conn.execute_batch("ALTER TABLE accounts ADD COLUMN archived INTEGER NOT NULL DEFAULT 0;")?;
    Ok(())
}

/// Migration v8: commodity definitions become versioned, soft-deleted, synced
/// vault entities (R-11). The symbol stays the primary key; `id` is derived from
/// it. Rows that existed before were bare symbols registered implicitly (no
/// user definition), so they start out deleted (undefined) and can be defined
/// again.
fn migrate_v8(conn: &Connection) -> Result<(), StorageError> {
    conn.execute_batch(
        "
        ALTER TABLE commodities ADD COLUMN id TEXT;
        ALTER TABLE commodities ADD COLUMN created_at TEXT NOT NULL DEFAULT '';
        ALTER TABLE commodities ADD COLUMN modified_at TEXT NOT NULL DEFAULT '';
        ALTER TABLE commodities ADD COLUMN version INTEGER NOT NULL DEFAULT 1;
        ALTER TABLE commodities ADD COLUMN deleted INTEGER NOT NULL DEFAULT 0;
        UPDATE commodities SET deleted = 1;
        ",
    )?;
    let symbols: Vec<String> = conn
        .prepare("SELECT symbol FROM commodities")?
        .query_map([], |r| r.get(0))?
        .collect::<Result<_, _>>()?;
    for symbol in symbols {
        conn.execute(
            "UPDATE commodities SET id = ?1 WHERE symbol = ?2",
            rusqlite::params![super::commodities::commodity_id(&symbol), symbol],
        )?;
    }
    conn.execute_batch("CREATE UNIQUE INDEX idx_commodities_id ON commodities(id);")?;
    Ok(())
}

/// Migration v9: statement imports (R-07, R-08). Saved CSV column mappings
/// (`import_profiles`, the mapping as JSON) and payee → account rules
/// (`import_rules`), both versioned, soft-deleted, synced vault entities.
/// Account references are soft (no foreign key), as for goals.
fn migrate_v9(conn: &Connection) -> Result<(), StorageError> {
    conn.execute_batch(
        "
        CREATE TABLE import_profiles (
            id TEXT PRIMARY KEY,
            name TEXT NOT NULL,
            account_id TEXT,
            commodity TEXT,
            mapping TEXT NOT NULL,
            header TEXT,
            created_at TEXT NOT NULL,
            modified_at TEXT NOT NULL,
            version INTEGER NOT NULL DEFAULT 1,
            deleted INTEGER NOT NULL DEFAULT 0
        );

        CREATE TABLE import_rules (
            id TEXT PRIMARY KEY,
            pattern TEXT NOT NULL,
            match_type TEXT NOT NULL,
            account_id TEXT NOT NULL,
            created_at TEXT NOT NULL,
            modified_at TEXT NOT NULL,
            version INTEGER NOT NULL DEFAULT 1,
            deleted INTEGER NOT NULL DEFAULT 0
        );

        CREATE INDEX idx_transactions_code ON transactions(code) WHERE code IS NOT NULL;
        ",
    )?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_failing_gate_leaves_a_fresh_database_untouched() {
        let conn = Connection::open_in_memory().unwrap();
        let err = initialize_gated(&conn, &|| Err(StorageError::Conflict("cancelled".into())));
        assert!(err.is_err());
        let tables: i64 = conn
            .query_row("SELECT count(*) FROM sqlite_master", [], |r| r.get(0))
            .unwrap();
        assert_eq!(tables, 0, "nothing committed, not even the version table");
        initialize(&conn).unwrap();
        assert_eq!(current_version(&conn).unwrap(), CURRENT_VERSION);
    }

    fn memory_db() -> Connection {
        Connection::open_in_memory().expect("in-memory SQLite should work")
    }

    #[test]
    fn initialize_creates_all_tables() {
        let conn = memory_db();
        initialize(&conn).unwrap();

        let tables: Vec<String> = conn
            .prepare("SELECT name FROM sqlite_master WHERE type='table' ORDER BY name")
            .unwrap()
            .query_map([], |row| row.get(0))
            .unwrap()
            .collect::<Result<_, _>>()
            .unwrap();

        for expected in [
            "accounts",
            "budget_allocations",
            "budgets",
            "commodities",
            "goals",
            "import_profiles",
            "import_rules",
            "postings",
            "prices",
            "schema_version",
            "sync_conflicts",
            "sync_events",
            "sync_state",
            "tags",
            "transactions",
        ] {
            assert!(
                tables.contains(&expected.to_string()),
                "missing table: {expected}"
            );
        }
    }

    #[test]
    fn initialize_sets_version() {
        let conn = memory_db();
        initialize(&conn).unwrap();
        assert_eq!(current_version(&conn).unwrap(), CURRENT_VERSION);
    }

    #[test]
    fn initialize_is_idempotent() {
        let conn = memory_db();
        initialize(&conn).unwrap();
        initialize(&conn).unwrap();
        assert_eq!(current_version(&conn).unwrap(), CURRENT_VERSION);
    }

    #[test]
    fn sync_conflicts_has_remote_op_and_version_columns() {
        let conn = memory_db();
        initialize(&conn).unwrap();

        let columns: Vec<String> = conn
            .prepare("SELECT name FROM pragma_table_info('sync_conflicts')")
            .unwrap()
            .query_map([], |row| row.get(0))
            .unwrap()
            .collect::<Result<_, _>>()
            .unwrap();

        assert!(
            columns.contains(&"remote_operation".to_string()),
            "sync_conflicts missing remote_operation column"
        );
        assert!(
            columns.contains(&"remote_version".to_string()),
            "sync_conflicts missing remote_version column"
        );
    }

    #[test]
    fn migrate_v3_upgrades_from_v2() {
        // Simulate a database left at schema v2 (before issue #211) and confirm
        // the v3 migration adds the columns without dropping existing rows.
        let conn = memory_db();
        conn.execute_batch("CREATE TABLE IF NOT EXISTS schema_version (version INTEGER NOT NULL);")
            .unwrap();
        let tx = conn.unchecked_transaction().unwrap();
        migrate_v1(&tx).unwrap();
        migrate_v2(&tx).unwrap();
        tx.execute("INSERT INTO schema_version (version) VALUES (2)", [])
            .unwrap();
        tx.execute(
            "INSERT INTO sync_conflicts
                 (id, entity_type, entity_id, local_event_id, remote_event_id, local_payload, remote_payload, detected_at)
             VALUES ('c1', 'transaction', 'txn1', 'e1', 'e2', X'00', X'01', '2024-01-01T00:00:00Z')",
            [],
        )
        .unwrap();
        tx.commit().unwrap();

        // Running initialize should apply v3.
        initialize(&conn).unwrap();
        assert_eq!(current_version(&conn).unwrap(), CURRENT_VERSION);

        let (op, ver): (String, i64) = conn
            .query_row(
                "SELECT remote_operation, remote_version FROM sync_conflicts WHERE id = 'c1'",
                [],
                |row| Ok((row.get(0)?, row.get(1)?)),
            )
            .unwrap();
        assert_eq!(op, "");
        assert_eq!(ver, 0);
    }

    #[test]
    fn migrate_v4_upgrades_from_v3() {
        // Simulate a database left at schema v3 (before issue #214) and confirm
        // the v4 migration adds the goals table without dropping existing rows.
        let conn = memory_db();
        conn.execute_batch("CREATE TABLE IF NOT EXISTS schema_version (version INTEGER NOT NULL);")
            .unwrap();
        let tx = conn.unchecked_transaction().unwrap();
        migrate_v1(&tx).unwrap();
        migrate_v2(&tx).unwrap();
        migrate_v3(&tx).unwrap();
        tx.execute("INSERT INTO schema_version (version) VALUES (3)", [])
            .unwrap();
        tx.execute(
            "INSERT INTO accounts (id, name, type, created_at, modified_at)
             VALUES ('a1', 'Assets:Savings', 'asset', '2024-01-01T00:00:00Z', '2024-01-01T00:00:00Z')",
            [],
        )
        .unwrap();
        tx.commit().unwrap();

        // Running initialize should apply v4.
        initialize(&conn).unwrap();
        assert_eq!(current_version(&conn).unwrap(), CURRENT_VERSION);

        // Pre-existing data survived the migration.
        let name: String = conn
            .query_row("SELECT name FROM accounts WHERE id = 'a1'", [], |row| {
                row.get(0)
            })
            .unwrap();
        assert_eq!(name, "Assets:Savings");

        // The new goals table exists and is usable.
        conn.execute(
            "INSERT INTO goals
                 (id, name, goal_type, target_amount, created_at, modified_at)
             VALUES ('g1', 'Emergency Fund', 'emergency_fund', '10000', '2024-01-01T00:00:00Z', '2024-01-01T00:00:00Z')",
            [],
        )
        .unwrap();
        let count: i64 = conn
            .query_row("SELECT COUNT(*) FROM goals", [], |row| row.get(0))
            .unwrap();
        assert_eq!(count, 1);
    }

    #[test]
    fn migrate_v5_upgrades_from_v4() {
        // Simulate a database left at schema v4 (before issue #215) and confirm
        // the v5 migration adds the versioned-row columns to `prices` without
        // dropping existing rows.
        let conn = memory_db();
        conn.execute_batch("CREATE TABLE IF NOT EXISTS schema_version (version INTEGER NOT NULL);")
            .unwrap();
        let tx = conn.unchecked_transaction().unwrap();
        migrate_v1(&tx).unwrap();
        migrate_v2(&tx).unwrap();
        migrate_v3(&tx).unwrap();
        migrate_v4(&tx).unwrap();
        tx.execute("INSERT INTO schema_version (version) VALUES (4)", [])
            .unwrap();
        // A commodity + a pre-existing (v1-shaped) price row.
        tx.execute("INSERT INTO commodities (symbol) VALUES ('AAPL')", [])
            .unwrap();
        tx.execute(
            "INSERT INTO prices (id, commodity, currency, price, date, source, created_at)
             VALUES ('p1', 'AAPL', 'USD', '185.50', '2024-01-15', 'yahoo', '2024-01-15T00:00:00Z')",
            [],
        )
        .unwrap();
        tx.commit().unwrap();

        // Running initialize should apply v5.
        initialize(&conn).unwrap();
        assert_eq!(current_version(&conn).unwrap(), CURRENT_VERSION);

        // The new versioned-row columns exist.
        let columns: Vec<String> = conn
            .prepare("SELECT name FROM pragma_table_info('prices')")
            .unwrap()
            .query_map([], |row| row.get(0))
            .unwrap()
            .collect::<Result<_, _>>()
            .unwrap();
        for expected in ["modified_at", "version", "deleted"] {
            assert!(
                columns.contains(&expected.to_string()),
                "prices missing {expected} column"
            );
        }

        // Pre-existing row survived, defaults applied, and modified_at backfilled
        // from created_at.
        let (price, modified_at, version, deleted): (String, String, i64, i64) = conn
            .query_row(
                "SELECT price, modified_at, version, deleted FROM prices WHERE id = 'p1'",
                [],
                |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?, row.get(3)?)),
            )
            .unwrap();
        assert_eq!(price, "185.50");
        assert_eq!(modified_at, "2024-01-15T00:00:00Z");
        assert_eq!(version, 1);
        assert_eq!(deleted, 0);
    }

    #[test]
    fn migrate_v6_upgrades_from_v5() {
        // Simulate a database left at schema v5 (before issue #216) and confirm
        // the v6 migration adds the budgets + budget_allocations tables without
        // dropping existing rows.
        let conn = memory_db();
        conn.execute_batch("CREATE TABLE IF NOT EXISTS schema_version (version INTEGER NOT NULL);")
            .unwrap();
        let tx = conn.unchecked_transaction().unwrap();
        migrate_v1(&tx).unwrap();
        migrate_v2(&tx).unwrap();
        migrate_v3(&tx).unwrap();
        migrate_v4(&tx).unwrap();
        migrate_v5(&tx).unwrap();
        tx.execute("INSERT INTO schema_version (version) VALUES (5)", [])
            .unwrap();
        tx.execute(
            "INSERT INTO accounts (id, name, type, created_at, modified_at)
             VALUES ('a1', 'Expenses:Food', 'expense', '2024-01-01T00:00:00Z', '2024-01-01T00:00:00Z')",
            [],
        )
        .unwrap();
        tx.commit().unwrap();

        // Running initialize should apply v6.
        initialize(&conn).unwrap();
        assert_eq!(current_version(&conn).unwrap(), CURRENT_VERSION);

        // Pre-existing data survived the migration.
        let name: String = conn
            .query_row("SELECT name FROM accounts WHERE id = 'a1'", [], |row| {
                row.get(0)
            })
            .unwrap();
        assert_eq!(name, "Expenses:Food");

        // The new budgets + budget_allocations tables exist and are usable.
        conn.execute(
            "INSERT INTO budgets (id, name, method, period, created_at, modified_at)
             VALUES ('bud1', 'Monthly', 'envelope', 'monthly', '2024-01-01T00:00:00Z', '2024-01-01T00:00:00Z')",
            [],
        )
        .unwrap();
        conn.execute(
            "INSERT INTO budget_allocations
                 (id, budget_id, account, amount, rollover, allocation_order, created_at)
             VALUES ('al1', 'bud1', 'Expenses:Food', '500', 1, 0, '2024-01-01T00:00:00Z')",
            [],
        )
        .unwrap();
        let count: i64 = conn
            .query_row("SELECT COUNT(*) FROM budget_allocations", [], |row| {
                row.get(0)
            })
            .unwrap();
        assert_eq!(count, 1);
    }

    #[test]
    fn migrate_v8_upgrades_from_v7() {
        let conn = memory_db();
        conn.execute_batch("CREATE TABLE IF NOT EXISTS schema_version (version INTEGER NOT NULL);")
            .unwrap();
        let tx = conn.unchecked_transaction().unwrap();
        for v in 1..=7 {
            run_migration(&tx, v).unwrap();
        }
        tx.execute("INSERT INTO schema_version (version) VALUES (7)", [])
            .unwrap();
        tx.execute("INSERT INTO commodities (symbol) VALUES ('DOGE')", [])
            .unwrap();
        tx.execute(
            "INSERT INTO prices (id, commodity, currency, price, date, created_at)
             VALUES ('p1', 'DOGE', 'USD', '0.08', '2024-01-15', '2024-01-15T00:00:00Z')",
            [],
        )
        .unwrap();
        tx.commit().unwrap();

        initialize(&conn).unwrap();
        assert_eq!(current_version(&conn).unwrap(), CURRENT_VERSION);
        let (id, deleted): (String, i64) = conn
            .query_row(
                "SELECT id, deleted FROM commodities WHERE symbol = 'DOGE'",
                [],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .unwrap();
        // The bare symbol keeps the price's reference but isn't a definition.
        assert_eq!(id, crate::storage::commodities::commodity_id("DOGE"));
        assert_eq!(deleted, 1);
        let price: String = conn
            .query_row("SELECT price FROM prices WHERE id = 'p1'", [], |r| r.get(0))
            .unwrap();
        assert_eq!(price, "0.08");
    }

    #[test]
    fn empty_db_has_version_zero() {
        let conn = memory_db();
        conn.execute_batch("CREATE TABLE IF NOT EXISTS schema_version (version INTEGER NOT NULL);")
            .unwrap();
        assert_eq!(current_version(&conn).unwrap(), 0);
    }

    #[test]
    fn indexes_created() {
        let conn = memory_db();
        initialize(&conn).unwrap();

        let indexes: Vec<String> = conn
            .prepare("SELECT name FROM sqlite_master WHERE type='index' AND name LIKE 'idx_%'")
            .unwrap()
            .query_map([], |row| row.get(0))
            .unwrap()
            .collect::<Result<_, _>>()
            .unwrap();

        for expected in [
            "idx_accounts_name_active",
            "idx_accounts_parent",
            "idx_accounts_type",
            "idx_transactions_date",
            "idx_transactions_status",
            "idx_postings_transaction",
            "idx_postings_account",
            "idx_tags_entity",
            "idx_prices_commodity_date",
            "idx_prices_deleted",
            "idx_goals_type",
            "idx_goals_deleted",
            "idx_budgets_deleted",
            "idx_budget_allocations_budget",
            "idx_commodities_id",
        ] {
            assert!(
                indexes.contains(&expected.to_string()),
                "missing index: {expected}"
            );
        }
    }
}
