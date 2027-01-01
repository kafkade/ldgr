//! `SQLite` storage layer for ldgr.
//!
//! The vault is internally a `SQLite` database with versioned rows (soft deletes,
//! version column). All decimal amounts are stored as TEXT for precision.
//!
//! This module is gated behind the `sqlite` feature flag.

#[cfg(feature = "sqlite")]
pub mod account_tree;
#[cfg(feature = "sqlite")]
pub mod accounts;
#[cfg(feature = "sqlite")]
pub mod bank_import;
#[cfg(all(feature = "sqlite", feature = "budget"))]
pub mod budgets;
#[cfg(feature = "sqlite")]
pub mod commodities;
#[cfg(feature = "sqlite")]
pub mod dashboard;
#[cfg(feature = "sqlite")]
pub mod error;
#[cfg(all(feature = "sqlite", feature = "goals"))]
pub mod goals;
#[cfg(feature = "sqlite")]
pub mod import_profiles;
#[cfg(feature = "sqlite")]
pub mod import_rules;
#[cfg(feature = "sqlite")]
pub mod journal_import;
#[cfg(feature = "sqlite")]
pub mod ledger_export;
#[cfg(feature = "sqlite")]
pub mod opening_balances;
#[cfg(feature = "sqlite")]
pub mod prices;
#[cfg(feature = "sqlite")]
pub mod register;
#[cfg(feature = "sqlite")]
pub mod reports;
#[cfg(feature = "sqlite")]
mod scan;
#[cfg(feature = "sqlite")]
pub mod schema;
#[cfg(feature = "sqlite")]
pub mod sync;
#[cfg(feature = "sqlite")]
pub mod transactions;
