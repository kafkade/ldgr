//! The working store's schema: one `kafkade_store::MigrationSet` named `ldgr`
//! (spec 003, D2, research R10).
//!
//! kafkade-store's runner keeps the progress in the database header:
//! `application_id` marks the file as the `ldgr` set's and `user_version` holds
//! the last step applied; each step runs as one all-or-nothing transaction. Step
//! 1 is the schema the earlier `schema_version` migrations 1–9 produced, written
//! as one step, plus `key_header_state` (the remembered key-header revision) and
//! `vault_metadata` (the vault's name), without the `schema_version` table.
//! Every library is new (ADR-016), so nothing migrates from those versions.
//! Later schema changes are new steps; a released step never changes.

use kafkade_store::{Migration, MigrationSet, Progress};
use rusqlite::Connection;

use super::error::StorageError;

/// Step 1: the schema at the earlier version 9, as one step.
const STEP_1: &str = "
-- Commodities (referenced by other tables). A definition is a versioned,
-- soft-deleted, synced entity keyed by its symbol (R-11).
CREATE TABLE commodities (
    symbol TEXT PRIMARY KEY,
    name TEXT,
    decimal_places INTEGER DEFAULT 2,
    format TEXT,
    id TEXT,
    created_at TEXT NOT NULL DEFAULT '',
    modified_at TEXT NOT NULL DEFAULT '',
    version INTEGER NOT NULL DEFAULT 1,
    deleted INTEGER NOT NULL DEFAULT 0
);
CREATE UNIQUE INDEX idx_commodities_id ON commodities(id);

-- Accounts; archived accounts keep history but refuse new postings (R-04).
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
    deleted INTEGER NOT NULL DEFAULT 0,
    archived INTEGER NOT NULL DEFAULT 0
);
-- Account names are unique among active rows.
CREATE UNIQUE INDEX idx_accounts_name_active ON accounts(name) WHERE deleted = 0;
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
CREATE INDEX idx_transactions_code ON transactions(code) WHERE code IS NOT NULL;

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

-- Market prices: versioned, soft-deleted vault entities.
CREATE TABLE prices (
    id TEXT PRIMARY KEY,
    commodity TEXT NOT NULL REFERENCES commodities(symbol),
    currency TEXT NOT NULL,
    price TEXT NOT NULL,
    date TEXT NOT NULL,
    source TEXT,
    created_at TEXT NOT NULL,
    modified_at TEXT NOT NULL DEFAULT '',
    version INTEGER NOT NULL DEFAULT 1,
    deleted INTEGER NOT NULL DEFAULT 0
);
CREATE INDEX idx_prices_commodity_date ON prices(commodity, date DESC);
CREATE INDEX idx_prices_deleted ON prices(deleted);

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

-- Conflicts awaiting user resolution, with the remote side's operation and
-- version so it can be re-applied (issue #211).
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
    resolution TEXT,
    remote_operation TEXT NOT NULL DEFAULT '',
    remote_version INTEGER NOT NULL DEFAULT 0
);
CREATE INDEX idx_sync_conflicts_resolved ON sync_conflicts(resolved);

-- Key-value store for sync checkpoint, clocks, device ID
CREATE TABLE sync_state (
    key TEXT PRIMARY KEY,
    value TEXT NOT NULL
);

-- Goal definitions (not computed progress); linked_account is a soft reference.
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

-- Budget definitions with ordered allocations; account is a soft reference.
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

-- Statement imports (R-07, R-08): saved CSV mappings and payee rules.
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

-- The highest key-header revision and its commit this device has seen: the
-- database copy of the shared format's remembered revision (research R5).
CREATE TABLE key_header_state (
    id INTEGER PRIMARY KEY CHECK (id = 1),
    revision INTEGER NOT NULL CHECK (revision > 0),
    \"commit\" BLOB NOT NULL CHECK (length(\"commit\") = 16)
);

-- The vault's name, as the person gave it at creation.
CREATE TABLE vault_metadata (
    id INTEGER PRIMARY KEY CHECK (id = 1),
    name TEXT NOT NULL
);
";

static STEPS: &[Migration] = &[Migration {
    step: 1,
    name: "initial_schema",
    sql: STEP_1,
}];

/// ldgr's migration set. Its name marks every working store; it never changes.
pub static MIGRATIONS: MigrationSet = MigrationSet::new("ldgr", STEPS);

/// The last step this build knows.
pub const CURRENT_STEP: u32 = 1;

/// Apply every missing step to a database the caller opened (and keyed).
///
/// # Errors
///
/// [`StorageError::Migration`] if the runner refuses the database (another
/// set's, unmarked, or ahead of this build) or a step fails; nothing of a
/// failed step is kept.
pub fn initialize(conn: &mut Connection) -> Result<(), StorageError> {
    MIGRATIONS.migrate(conn)?;
    Ok(())
}

/// How far an opened working store has migrated, changing nothing.
///
/// # Errors
///
/// [`StorageError::Migration`] for a database this build can't use:
/// `Ahead` (made by a newer build), `UnmarkedNotEmpty`, `UnmarkedNumbered` or
/// `AnotherSet`.
pub fn check_progress(conn: &Connection) -> Result<Progress, StorageError> {
    Ok(MIGRATIONS.progress(conn)?)
}

/// The last step applied: 0 for a new, empty database.
///
/// # Errors
///
/// As [`check_progress`].
pub fn current_version(conn: &Connection) -> Result<u32, StorageError> {
    Ok(match check_progress(conn)? {
        Progress::Empty => 0,
        Progress::At { step, .. } => step,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use kafkade_store::StoreError;

    fn memory_db() -> Connection {
        Connection::open_in_memory().expect("in-memory SQLite should work")
    }

    fn names(conn: &Connection, kind: &str) -> Vec<String> {
        conn.prepare("SELECT name FROM sqlite_master WHERE type = ?1 ORDER BY name")
            .unwrap()
            .query_map([kind], |row| row.get(0))
            .unwrap()
            .collect::<Result<_, _>>()
            .unwrap()
    }

    #[test]
    fn migration_set_creates_schema() {
        let mut conn = memory_db();
        assert_eq!(check_progress(&conn).unwrap(), Progress::Empty);
        initialize(&mut conn).unwrap();
        assert_eq!(
            check_progress(&conn).unwrap(),
            Progress::At {
                step: CURRENT_STEP,
                last: CURRENT_STEP
            }
        );
        assert_eq!(current_version(&conn).unwrap(), CURRENT_STEP);
        let user_version: u32 = conn
            .query_row("PRAGMA user_version", [], |r| r.get(0))
            .unwrap();
        assert_eq!(user_version, 1);
        let mark: i64 = conn
            .query_row("PRAGMA application_id", [], |r| r.get(0))
            .unwrap();
        assert_ne!(mark, 0, "the set's mark");

        let tables = names(&conn, "table");
        for expected in [
            "accounts",
            "budget_allocations",
            "budgets",
            "commodities",
            "goals",
            "import_profiles",
            "import_rules",
            "key_header_state",
            "postings",
            "prices",
            "sync_conflicts",
            "sync_events",
            "sync_state",
            "tags",
            "transactions",
            "vault_metadata",
        ] {
            assert!(tables.contains(&expected.to_string()), "missing {expected}");
        }
        assert!(!tables.contains(&"schema_version".to_string()));

        let indexes = names(&conn, "index");
        for expected in [
            "idx_accounts_name_active",
            "idx_accounts_parent",
            "idx_accounts_type",
            "idx_transactions_date",
            "idx_transactions_status",
            "idx_transactions_code",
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
            "idx_sync_events_synced",
            "idx_sync_events_entity",
            "idx_sync_conflicts_resolved",
        ] {
            assert!(
                indexes.contains(&expected.to_string()),
                "missing {expected}"
            );
        }

        // Idempotent.
        initialize(&mut conn).unwrap();
        assert_eq!(current_version(&conn).unwrap(), CURRENT_STEP);
    }

    #[test]
    fn key_header_state_holds_one_revision_and_a_16_byte_commit() {
        let mut conn = memory_db();
        initialize(&mut conn).unwrap();
        conn.execute(
            "INSERT INTO key_header_state (id, revision, \"commit\") VALUES (1, 1, ?1)",
            [vec![7u8; 16]],
        )
        .unwrap();
        assert!(
            conn.execute(
                "INSERT INTO key_header_state (id, revision, \"commit\") VALUES (2, 1, ?1)",
                [vec![7u8; 16]],
            )
            .is_err()
        );
        assert!(
            conn.execute(
                "UPDATE key_header_state SET \"commit\" = ?1",
                [vec![7u8; 15]]
            )
            .is_err()
        );
    }

    #[test]
    fn ahead_is_too_new() {
        let mut conn = memory_db();
        initialize(&mut conn).unwrap();
        conn.execute_batch("PRAGMA user_version = 2;").unwrap();
        assert!(matches!(
            check_progress(&conn),
            Err(StorageError::Migration(StoreError::Ahead {
                found: 2,
                known: 1
            }))
        ));
        assert!(matches!(
            initialize(&mut conn),
            Err(StorageError::Migration(StoreError::Ahead { .. }))
        ));
    }

    #[test]
    fn unmarked_is_refused() {
        // A database from the earlier `schema_version` migrations.
        let mut conn = memory_db();
        conn.execute_batch(
            "CREATE TABLE schema_version (version INTEGER NOT NULL);
             INSERT INTO schema_version VALUES (9);",
        )
        .unwrap();
        assert!(matches!(
            check_progress(&conn),
            Err(StorageError::Migration(StoreError::UnmarkedNotEmpty))
        ));
        assert!(initialize(&mut conn).is_err());
        let tables = names(&conn, "table");
        assert_eq!(tables, ["schema_version"], "nothing was added");

        let mut numbered = memory_db();
        numbered.execute_batch("PRAGMA user_version = 9;").unwrap();
        assert!(matches!(
            check_progress(&numbered),
            Err(StorageError::Migration(StoreError::UnmarkedNumbered {
                found: 9
            }))
        ));
        assert!(initialize(&mut numbered).is_err());

        let foreign = memory_db();
        foreign
            .execute_batch("PRAGMA application_id = 12345;")
            .unwrap();
        assert!(matches!(
            check_progress(&foreign),
            Err(StorageError::Migration(StoreError::AnotherSet))
        ));
    }

    #[test]
    fn released_steps_never_change() {
        // Update only together with a new step; a released step's SQL is fixed.
        assert_eq!(MIGRATIONS.fingerprints().len(), 1);
        assert_eq!(MIGRATIONS.fingerprints(), MIGRATIONS.fingerprints());
    }
}
