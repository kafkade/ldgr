//! Statement import: CSV and OFX/QFX reading, column mappings, duplicate
//! matching and payee rules (release-alpha R-07, R-08).
//!
//! Pure computation, no I/O: callers pass the file's bytes and get statement
//! rows back. Writing to the vault is `storage::bank_import`.

pub mod amount;
pub mod csv;
pub mod matching;
pub mod ofx;
pub mod profile;
pub mod rules;
pub mod text;

pub use amount::{DecimalSeparator, parse_bank_amount};
pub use csv::parse_csv;
pub use matching::{ExistingPosting, MatchStatus, match_rows};
pub use ofx::read_ofx_statement;
pub use profile::{
    AmountColumns, CsvMapping, Statement, StatementRow, read_csv_statement, suggest_mapping,
};
pub use rules::{ImportRule, MatchType, find_rule};
pub use text::decode_text;
