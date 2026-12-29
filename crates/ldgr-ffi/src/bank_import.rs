//! Statement import, import profiles and payee rules across the FFI
//! (release-alpha R-07, R-08).
//!
//! The platform passes the picked file's bytes; Rust decodes, parses,
//! classifies and commits them (N-05). [`LdgrVault::preview_statement`] and
//! [`LdgrVault::commit_statement`] take the same [`FfiStatementSource`], and
//! the commit re-checks the preview inside its write transaction, so what is
//! committed is exactly what the user reviewed. Amounts cross as exact
//! decimal text.

use ldgr_core::import::profile::{DATE_FORMATS, SAMPLE_ROWS, clean_text};
use ldgr_core::import::{
    self, AmountColumns, CsvMapping, DecimalSeparator, MatchType, Statement, decode_text,
};
use ldgr_core::storage::bank_import::{self, RowAction, RowDecision, RowStatus, SeenStatus};
use ldgr_core::storage::{import_profiles, import_rules};

use super::{LdgrError, LdgrVault, ffi_version, next_sync_context};

/// The largest statement file accepted.
pub const MAX_STATEMENT_BYTES: usize = 16 * 1024 * 1024;
/// The most rows one import may have.
pub const MAX_STATEMENT_ROWS: usize = 50_000;

/// A CSV column mapping. Amounts are either in `amount_column`, or in
/// `out_column` (money out) and `in_column` (money in).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FfiCsvMapping {
    /// `,`, `;`, a tab or `|`; `None` detects it.
    pub delimiter: Option<String>,
    pub header_rows: u32,
    pub date_column: u32,
    /// One of [`import_date_formats`].
    pub date_format: String,
    pub description_column: u32,
    pub amount_column: Option<u32>,
    pub out_column: Option<u32>,
    pub in_column: Option<u32>,
    pub decimal_comma: bool,
    pub flip_sign: bool,
    pub id_column: Option<u32>,
}

pub struct FfiDateFormat {
    pub format: String,
    pub example: String,
}

pub struct FfiCsvInspection {
    pub delimiter: String,
    /// The first records, headings included.
    pub sample: Vec<Vec<String>>,
    pub column_count: u32,
    pub suggested: Option<FfiCsvMapping>,
    /// Date formats that read the whole date column.
    pub date_formats: Vec<String>,
    /// A saved profile whose heading row matches this file's.
    pub profile_id: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FfiStatementKind {
    Csv,
    Ofx,
}

pub struct FfiStatementSource {
    pub data: Vec<u8>,
    pub kind: FfiStatementKind,
    /// Required for CSV.
    pub mapping: Option<FfiCsvMapping>,
    pub account_id: String,
    /// The commodity to import in: the account's own when it has one.
    pub commodity: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FfiImportRowStatus {
    New,
    Duplicate,
    Uncertain,
}

pub struct FfiMatchedTransaction {
    pub transaction_id: String,
    pub date: String,
    pub description: String,
    pub amount: String,
}

pub struct FfiImportRow {
    pub line: u32,
    pub date: String,
    pub description: String,
    pub amount: String,
    pub code: Option<String>,
    pub status: FfiImportRowStatus,
    pub matched: Option<FfiMatchedTransaction>,
    /// `None` when the suggestion is an Unknown account the commit creates.
    pub suggested_account_id: Option<String>,
    pub suggested_account_name: String,
    pub rule_id: Option<String>,
}

pub struct FfiRowError {
    pub line: u32,
    pub message: String,
}

pub struct FfiImportPreview {
    pub rows: Vec<FfiImportRow>,
    /// Rows that couldn't be read; they aren't imported.
    pub errors: Vec<FfiRowError>,
    /// The currency the file names (OFX `CURDEF`).
    pub statement_currency: Option<String>,
    /// The CSV heading row, to save with a profile.
    pub header: Option<Vec<String>>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FfiImportAction {
    /// Import a new row, skip a duplicate; an uncertain row needs a choice.
    Default,
    Import,
    Skip,
}

/// The user's decision for one previewed row, in preview order.
pub struct FfiImportDecision {
    pub action: FfiImportAction,
    /// The other side's account (id or name); `None` takes the suggestion.
    pub counter_account: Option<String>,
    /// The row's status and matched transaction as previewed.
    pub seen_status: FfiImportRowStatus,
    pub seen_transaction_id: Option<String>,
}

pub struct FfiImportResult {
    pub imported: u32,
    pub skipped: u32,
    pub accounts_created: u32,
}

pub struct FfiImportProfile {
    pub id: String,
    pub version: u64,
    pub name: String,
    pub account_id: Option<String>,
    pub commodity: Option<String>,
    pub mapping: FfiCsvMapping,
    pub header: Option<Vec<String>>,
}

pub struct FfiImportRule {
    pub id: String,
    pub version: u64,
    pub pattern: String,
    /// `contains`, `starts_with` or `exact`.
    pub match_type: String,
    pub account_id: String,
}

/// The date formats a CSV mapping can use.
pub fn import_date_formats() -> Vec<FfiDateFormat> {
    DATE_FORMATS
        .iter()
        .map(|(format, example)| FfiDateFormat {
            format: (*format).to_string(),
            example: (*example).to_string(),
        })
        .collect()
}

/// Whether `data` is an OFX/QFX document or CSV.
pub fn detect_statement_kind(data: Vec<u8>) -> FfiStatementKind {
    super::guard(|| {
        let head = &data[..data.len().min(64 * 1024)];
        let text = decode_text(head).to_ascii_lowercase();
        Ok(if text.contains("<ofx>") || text.contains("ofxheader") {
            FfiStatementKind::Ofx
        } else {
            FfiStatementKind::Csv
        })
    })
    .unwrap_or(FfiStatementKind::Csv)
}

fn invalid(message: impl Into<String>) -> LdgrError {
    LdgrError::InvalidInput(message.into())
}

fn to_mapping(m: &FfiCsvMapping) -> Result<CsvMapping, LdgrError> {
    let delimiter = match m.delimiter.as_deref() {
        None | Some("") => None,
        Some(d) => {
            let mut chars = d.chars();
            match (chars.next(), chars.next()) {
                (Some(c), None) => Some(c),
                _ => return Err(invalid("the delimiter must be one character")),
            }
        }
    };
    let amount = match (m.amount_column, m.out_column, m.in_column) {
        (Some(column), None, None) => AmountColumns::Single { column },
        (None, Some(out_column), Some(in_column)) => AmountColumns::Split {
            out_column,
            in_column,
        },
        _ => {
            return Err(invalid(
                "choose an amount column, or a money-out and a money-in column",
            ));
        }
    };
    let mapping = CsvMapping {
        delimiter,
        header_rows: m.header_rows,
        date_column: m.date_column,
        date_format: m.date_format.clone(),
        description_column: m.description_column,
        amount,
        decimal_separator: if m.decimal_comma {
            DecimalSeparator::Comma
        } else {
            DecimalSeparator::Point
        },
        flip_sign: m.flip_sign,
        id_column: m.id_column,
    };
    mapping.validate().map_err(|e| invalid(e.to_string()))?;
    Ok(mapping)
}

fn from_mapping(m: &CsvMapping) -> FfiCsvMapping {
    let (amount_column, out_column, in_column) = match m.amount {
        AmountColumns::Single { column } => (Some(column), None, None),
        AmountColumns::Split {
            out_column,
            in_column,
        } => (None, Some(out_column), Some(in_column)),
    };
    FfiCsvMapping {
        delimiter: m.delimiter.map(String::from),
        header_rows: m.header_rows,
        date_column: m.date_column,
        date_format: m.date_format.clone(),
        description_column: m.description_column,
        amount_column,
        out_column,
        in_column,
        decimal_comma: m.decimal_separator == DecimalSeparator::Comma,
        flip_sign: m.flip_sign,
        id_column: m.id_column,
    }
}

fn check_size(data: &[u8]) -> Result<(), LdgrError> {
    if data.len() > MAX_STATEMENT_BYTES {
        return Err(invalid(format!(
            "the file is larger than {} MB",
            MAX_STATEMENT_BYTES / (1024 * 1024)
        )));
    }
    Ok(())
}

fn line(n: usize) -> u32 {
    u32::try_from(n).unwrap_or(u32::MAX)
}

/// Decode and parse a statement, and check its currency against the
/// requested commodity. Pure: runs before the store is touched.
fn read_statement(source: &FfiStatementSource) -> Result<Statement, LdgrError> {
    check_size(&source.data)?;
    let text = decode_text(&source.data);
    let statement = match source.kind {
        FfiStatementKind::Csv => {
            let mapping = source
                .mapping
                .as_ref()
                .ok_or_else(|| invalid("a CSV statement needs a column mapping"))?;
            import::read_csv_statement(&text, &to_mapping(mapping)?).map_err(invalid)?
        }
        FfiStatementKind::Ofx => import::read_ofx_statement(&text).map_err(invalid)?,
    };
    if statement.rows.len() + statement.errors.len() > MAX_STATEMENT_ROWS {
        return Err(invalid(format!(
            "the statement has more than {MAX_STATEMENT_ROWS} rows; import it in parts"
        )));
    }
    if let (Some(file), Some(chosen)) = (&statement.currency, &source.commodity)
        && file != chosen
    {
        return Err(invalid(format!(
            "this statement is in {file}; import it in {file}"
        )));
    }
    Ok(statement)
}

fn status_of(status: &RowStatus) -> (FfiImportRowStatus, Option<FfiMatchedTransaction>) {
    let matched = |m: &bank_import::MatchedTransaction| FfiMatchedTransaction {
        transaction_id: m.transaction_id.clone(),
        date: m.date.clone(),
        description: m.description.clone(),
        amount: m.amount.to_string(),
    };
    match status {
        RowStatus::New => (FfiImportRowStatus::New, None),
        RowStatus::Duplicate(m) => (FfiImportRowStatus::Duplicate, Some(matched(m))),
        RowStatus::Uncertain(m) => (FfiImportRowStatus::Uncertain, Some(matched(m))),
    }
}

fn to_decision(d: &FfiImportDecision) -> Result<RowDecision, LdgrError> {
    let matched = || {
        d.seen_transaction_id
            .clone()
            .ok_or_else(|| invalid("a duplicate decision needs the matched transaction"))
    };
    Ok(RowDecision {
        action: match d.action {
            FfiImportAction::Default => RowAction::Default,
            FfiImportAction::Import => RowAction::Import,
            FfiImportAction::Skip => RowAction::Skip,
        },
        counter_account: d.counter_account.clone().filter(|a| !a.is_empty()),
        seen: match d.seen_status {
            FfiImportRowStatus::New => SeenStatus::New,
            FfiImportRowStatus::Duplicate => SeenStatus::Duplicate(matched()?),
            FfiImportRowStatus::Uncertain => SeenStatus::Uncertain(matched()?),
        },
    })
}

fn parse_match_type(s: &str) -> Result<MatchType, LdgrError> {
    MatchType::parse(s)
        .ok_or_else(|| invalid("the match type must be contains, starts_with or exact"))
}

fn to_ffi_profile(p: import_profiles::ImportProfile) -> Result<FfiImportProfile, LdgrError> {
    Ok(FfiImportProfile {
        version: ffi_version(p.version)?,
        mapping: from_mapping(&p.mapping),
        id: p.id,
        name: p.name,
        account_id: p.account_id,
        commodity: p.commodity,
        header: p.header,
    })
}

fn profile_input(
    name: String,
    account_id: Option<String>,
    commodity: Option<String>,
    mapping: &FfiCsvMapping,
    header: Option<Vec<String>>,
) -> Result<import_profiles::ProfileInput, LdgrError> {
    Ok(import_profiles::ProfileInput {
        name,
        account_id: account_id.filter(|a| !a.is_empty()),
        commodity: commodity.filter(|c| !c.is_empty()),
        mapping: to_mapping(mapping)?,
        header,
    })
}

/// Headings compared ignoring case and spacing.
fn heading_key(row: &[String]) -> Vec<String> {
    row.iter().map(|c| clean_text(c).to_lowercase()).collect()
}

impl LdgrVault {
    /// Read the start of a CSV file: a sample of its rows, a suggested
    /// mapping, the date formats its date column fits, and a saved profile
    /// made from a file with the same headings.
    pub fn inspect_csv(
        &self,
        data: Vec<u8>,
        delimiter: Option<String>,
    ) -> Result<FfiCsvInspection, LdgrError> {
        self.guarded(|| {
            check_size(&data)?;
            let delimiter = match delimiter.as_deref() {
                None | Some("") => None,
                Some(d) => d.chars().next(),
            };
            let text = decode_text(&data);
            let suggestion = import::suggest_mapping(&text, delimiter).map_err(invalid)?;
            let profiles = self.with_store(|s| {
                let profiles = import_profiles::list_profiles(s.conn)?;
                s.check()?;
                Ok(profiles)
            })?;
            let profile_id = suggestion.sample.first().and_then(|first| {
                let key = heading_key(first);
                profiles
                    .iter()
                    .find(|p| {
                        p.mapping.header_rows > 0
                            && p.header.as_deref().map(heading_key).as_ref() == Some(&key)
                    })
                    .map(|p| p.id.clone())
            });
            Ok(FfiCsvInspection {
                delimiter: suggestion.delimiter.to_string(),
                sample: suggestion.sample.into_iter().take(SAMPLE_ROWS).collect(),
                column_count: suggestion.column_count,
                suggested: suggestion.mapping.as_ref().map(from_mapping),
                date_formats: suggestion.date_formats,
                profile_id,
            })
        })
    }

    /// Read a statement and classify each row against the vault: new,
    /// duplicate (already imported) or uncertain (the user decides), with a
    /// suggested account for the other side. Rows that can't be read are
    /// listed with their line. Writes nothing.
    pub fn preview_statement(
        &self,
        source: FfiStatementSource,
    ) -> Result<FfiImportPreview, LdgrError> {
        self.guarded(|| {
            let statement = read_statement(&source)?;
            let Statement {
                rows,
                errors,
                currency,
                header,
            } = statement;
            let previewed = self.with_store(|s| {
                let p = bank_import::preview(
                    s.conn,
                    rows,
                    &source.account_id,
                    source.commodity.as_deref(),
                )?;
                s.check()?;
                Ok(p)
            })?;
            Ok(FfiImportPreview {
                rows: previewed
                    .into_iter()
                    .map(|p| {
                        let (status, matched) = status_of(&p.status);
                        FfiImportRow {
                            line: line(p.row.line),
                            date: p.row.date,
                            description: p.row.description,
                            amount: p.row.amount.to_string(),
                            code: p.row.code,
                            status,
                            matched,
                            suggested_account_id: p.suggestion.account_id,
                            suggested_account_name: p.suggestion.account_name,
                            rule_id: p.suggestion.rule_id,
                        }
                    })
                    .collect(),
                errors: errors
                    .into_iter()
                    .map(|e| FfiRowError {
                        line: line(e.line),
                        message: e.message,
                    })
                    .collect(),
                statement_currency: currency,
                header,
            })
        })
    }

    /// Import a previewed statement with one decision per previewed row, in
    /// one SQL transaction. `Conflict` if the vault changed since the
    /// preview (preview again); nothing is written on any error.
    pub fn commit_statement(
        &self,
        source: FfiStatementSource,
        decisions: Vec<FfiImportDecision>,
    ) -> Result<FfiImportResult, LdgrError> {
        self.guarded(|| {
            let statement = read_statement(&source)?;
            let decisions = decisions
                .iter()
                .map(to_decision)
                .collect::<Result<Vec<_>, _>>()?;
            let summary = self.write(|tx, _| {
                Ok(bank_import::commit_in(
                    tx,
                    statement.rows,
                    &source.account_id,
                    source.commodity.as_deref(),
                    &decisions,
                )?)
            })?;
            Ok(FfiImportResult {
                imported: summary.imported,
                skipped: summary.skipped,
                accounts_created: summary.accounts_created,
            })
        })
    }

    /// Saved CSV import profiles, by name.
    pub fn list_import_profiles(&self) -> Result<Vec<FfiImportProfile>, LdgrError> {
        self.with_store(|s| {
            let profiles = import_profiles::list_profiles(s.conn)?;
            s.check()?;
            profiles.into_iter().map(to_ffi_profile).collect()
        })
    }

    /// Save a CSV import profile. Returns its id.
    pub fn add_import_profile(
        &self,
        name: String,
        account_id: Option<String>,
        commodity: Option<String>,
        mapping: FfiCsvMapping,
        header: Option<Vec<String>>,
    ) -> Result<String, LdgrError> {
        self.guarded(|| {
            let input = profile_input(name, account_id, commodity, &mapping, header)?;
            self.write(|tx, _| {
                let ctx = next_sync_context(tx)?;
                Ok(import_profiles::create_profile_with_sync_in(tx, &input, &ctx)?.id)
            })
        })
    }

    /// Replace a profile's fields if it's still at `expected_version`.
    /// Returns the new version.
    #[allow(clippy::too_many_arguments)]
    pub fn update_import_profile(
        &self,
        id: String,
        expected_version: u64,
        name: String,
        account_id: Option<String>,
        commodity: Option<String>,
        mapping: FfiCsvMapping,
        header: Option<Vec<String>>,
    ) -> Result<u64, LdgrError> {
        self.guarded(|| {
            let input = profile_input(name, account_id, commodity, &mapping, header)?;
            let expected = super::expected_version_of(expected_version)?;
            self.write(|tx, _| {
                let ctx = next_sync_context(tx)?;
                let p =
                    import_profiles::update_profile_with_sync_in(tx, &id, expected, &input, &ctx)?;
                ffi_version(p.version)
            })
        })
    }

    /// Delete a profile.
    pub fn delete_import_profile(&self, id: String) -> Result<(), LdgrError> {
        self.guarded(|| {
            self.write(|tx, _| {
                let ctx = next_sync_context(tx)?;
                Ok(import_profiles::delete_profile_with_sync_in(tx, &id, &ctx)?)
            })
        })
    }

    /// Payee → account rules, by pattern.
    pub fn list_import_rules(&self) -> Result<Vec<FfiImportRule>, LdgrError> {
        self.with_store(|s| {
            let rules = import_rules::list_rules(s.conn)?;
            s.check()?;
            rules
                .into_iter()
                .map(|r| {
                    Ok(FfiImportRule {
                        version: ffi_version(r.version)?,
                        match_type: r.rule.match_type.as_str().to_string(),
                        id: r.rule.id,
                        pattern: r.rule.pattern,
                        account_id: r.rule.account_id,
                    })
                })
                .collect()
        })
    }

    /// Add a rule; `account` is an id or name. Returns its id.
    pub fn add_import_rule(
        &self,
        pattern: String,
        match_type: String,
        account: String,
    ) -> Result<String, LdgrError> {
        self.guarded(|| {
            let match_type = parse_match_type(&match_type)?;
            self.write(|tx, _| {
                let ctx = next_sync_context(tx)?;
                Ok(import_rules::create_rule_with_sync_in(
                    tx, &pattern, match_type, &account, &ctx,
                )?
                .rule
                .id)
            })
        })
    }

    /// Change a rule if it's still at `expected_version`. Returns the new
    /// version.
    pub fn update_import_rule(
        &self,
        id: String,
        expected_version: u64,
        pattern: String,
        match_type: String,
        account: String,
    ) -> Result<u64, LdgrError> {
        self.guarded(|| {
            let match_type = parse_match_type(&match_type)?;
            let expected = super::expected_version_of(expected_version)?;
            self.write(|tx, _| {
                let ctx = next_sync_context(tx)?;
                let r = import_rules::update_rule_with_sync_in(
                    tx, &id, expected, &pattern, match_type, &account, &ctx,
                )?;
                ffi_version(r.version)
            })
        })
    }

    /// Delete a rule.
    pub fn delete_import_rule(&self, id: String) -> Result<(), LdgrError> {
        self.guarded(|| {
            self.write(|tx, _| {
                let ctx = next_sync_context(tx)?;
                Ok(import_rules::delete_rule_with_sync_in(tx, &id, &ctx)?)
            })
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const CSV: &str = "Date,Description,Amount\n\
        2024-01-15,WHOLE FOODS #12,-42.50\n\
        2024-01-16,PAYROLL,\"2,500.00\"\n\
        2024-01-16,COFFEE,-4.50\n\
        Total,,2453.00\n";

    fn vault(dir: &std::path::Path) -> (LdgrVault, String) {
        let vault = LdgrVault::new(dir.to_string_lossy().into()).unwrap();
        vault
            .create_vault_now("pw".into(), "Ledger".into())
            .unwrap();
        let checking = vault
            .add_account("Assets:Checking".into(), "asset".into(), Some("USD".into()))
            .unwrap();
        (vault, checking)
    }

    fn source(
        data: &str,
        kind: FfiStatementKind,
        account: &str,
        mapping: Option<FfiCsvMapping>,
    ) -> FfiStatementSource {
        FfiStatementSource {
            data: data.as_bytes().to_vec(),
            kind,
            mapping,
            account_id: account.into(),
            commodity: Some("USD".into()),
        }
    }

    fn defaults(preview: &FfiImportPreview) -> Vec<FfiImportDecision> {
        preview
            .rows
            .iter()
            .map(|r| FfiImportDecision {
                action: FfiImportAction::Default,
                counter_account: None,
                seen_status: r.status,
                seen_transaction_id: r.matched.as_ref().map(|m| m.transaction_id.clone()),
            })
            .collect()
    }

    #[test]
    fn csv_inspect_preview_commit_and_reimport() {
        let dir = tempfile::tempdir().unwrap();
        let (vault, checking) = vault(dir.path());
        assert_eq!(
            detect_statement_kind(CSV.as_bytes().to_vec()),
            FfiStatementKind::Csv
        );
        let inspection = vault.inspect_csv(CSV.as_bytes().to_vec(), None).unwrap();
        let mapping = inspection.suggested.unwrap();
        assert_eq!(mapping.amount_column, Some(2));
        assert_eq!(inspection.profile_id, None);

        let preview = vault
            .preview_statement(source(
                CSV,
                FfiStatementKind::Csv,
                &checking,
                Some(mapping.clone()),
            ))
            .unwrap();
        assert_eq!(preview.rows.len(), 3);
        assert_eq!(preview.errors.len(), 1);
        assert_eq!(preview.errors[0].line, 5);
        assert_eq!(preview.rows[1].amount, "2500.00");
        assert_eq!(preview.rows[0].suggested_account_name, "Expenses:Unknown");
        let result = vault
            .commit_statement(
                source(CSV, FfiStatementKind::Csv, &checking, Some(mapping.clone())),
                defaults(&preview),
            )
            .unwrap();
        assert_eq!((result.imported, result.accounts_created), (3, 2));

        let again = vault
            .preview_statement(source(
                CSV,
                FfiStatementKind::Csv,
                &checking,
                Some(mapping.clone()),
            ))
            .unwrap();
        assert!(
            again
                .rows
                .iter()
                .all(|r| r.status == FfiImportRowStatus::Duplicate)
        );
        let result = vault
            .commit_statement(
                source(CSV, FfiStatementKind::Csv, &checking, Some(mapping)),
                defaults(&again),
            )
            .unwrap();
        assert_eq!((result.imported, result.skipped), (0, 3));
        assert_eq!(vault.list_transactions().unwrap().len(), 3);
    }

    #[test]
    fn ofx_codes_currency_and_a_stale_commit() {
        let ofx = "OFXHEADER:100\n<OFX><CURDEF>USD<STMTTRN><DTPOSTED>20240115<TRNAMT>-42.50\
                   <FITID>F1<NAME>WHOLE FOODS</STMTTRN></OFX>";
        let dir = tempfile::tempdir().unwrap();
        let (vault, checking) = vault(dir.path());
        assert_eq!(
            detect_statement_kind(ofx.as_bytes().to_vec()),
            FfiStatementKind::Ofx
        );
        let preview = vault
            .preview_statement(source(ofx, FfiStatementKind::Ofx, &checking, None))
            .unwrap();
        assert_eq!(preview.statement_currency.as_deref(), Some("USD"));
        assert_eq!(preview.rows[0].code.as_deref(), Some("F1"));
        let decisions = defaults(&preview);
        vault
            .commit_statement(
                source(ofx, FfiStatementKind::Ofx, &checking, None),
                decisions,
            )
            .unwrap();
        // The same decisions again: the row is a duplicate now, not new.
        assert!(matches!(
            vault.commit_statement(
                source(ofx, FfiStatementKind::Ofx, &checking, None),
                defaults(&preview)
            ),
            Err(LdgrError::Conflict(_))
        ));
        let mut eur = source(ofx, FfiStatementKind::Ofx, &checking, None);
        eur.commodity = Some("EUR".into());
        assert!(matches!(
            vault.preview_statement(eur),
            Err(LdgrError::InvalidInput(_))
        ));
        assert_eq!(
            vault.list_transactions().unwrap()[0].description,
            "WHOLE FOODS"
        );
    }

    #[test]
    fn invalid_sources_are_refused_before_the_store() {
        let dir = tempfile::tempdir().unwrap();
        let (vault, checking) = vault(dir.path());
        assert!(matches!(
            vault.preview_statement(source(CSV, FfiStatementKind::Csv, &checking, None)),
            Err(LdgrError::InvalidInput(_))
        ));
        let mut both = vault
            .inspect_csv(CSV.as_bytes().to_vec(), None)
            .unwrap()
            .suggested
            .unwrap();
        both.out_column = Some(1);
        assert!(matches!(
            vault.preview_statement(source(CSV, FfiStatementKind::Csv, &checking, Some(both))),
            Err(LdgrError::InvalidInput(_))
        ));
        let big = FfiStatementSource {
            data: vec![b'a'; MAX_STATEMENT_BYTES + 1],
            ..source("", FfiStatementKind::Csv, &checking, None)
        };
        assert!(matches!(
            vault.preview_statement(big),
            Err(LdgrError::InvalidInput(_))
        ));
    }

    #[cfg(feature = "server-sync")]
    #[test]
    #[allow(clippy::too_many_lines)]
    fn profiles_and_rules_round_trip_match_and_sync_to_another_device() {
        let dir_a = tempfile::tempdir().unwrap();
        let (vault_a, checking) = vault(dir_a.path());
        let dir_b = tempfile::tempdir().unwrap();
        std::fs::copy(
            dir_a.path().join("library.khdr"),
            dir_b.path().join("library.khdr"),
        )
        .unwrap();
        let vault_b = LdgrVault::new(dir_b.path().to_string_lossy().into()).unwrap();
        vault_b
            .open_as_second_device_now(vault_a.export_vault_key().unwrap())
            .unwrap();
        let catch_up = vault_a.export_pending_batch().unwrap().unwrap();
        vault_b.ingest_batch(catch_up.ciphertext).unwrap();
        vault_a.mark_events_synced(catch_up.event_ids).unwrap();

        let inspection = vault_a.inspect_csv(CSV.as_bytes().to_vec(), None).unwrap();
        let mapping = inspection.suggested.unwrap();
        let header = Some(inspection.sample[0].clone());
        let profile = vault_a
            .add_import_profile(
                "Chase".into(),
                Some(checking.clone()),
                Some("USD".into()),
                mapping.clone(),
                header.clone(),
            )
            .unwrap();
        assert_eq!(
            vault_a
                .inspect_csv(CSV.as_bytes().to_vec(), None)
                .unwrap()
                .profile_id
                .as_deref(),
            Some(profile.as_str())
        );
        let mut flipped = mapping.clone();
        flipped.flip_sign = true;
        assert_eq!(
            vault_a
                .update_import_profile(
                    profile.clone(),
                    1,
                    "Chase".into(),
                    Some(checking.clone()),
                    None,
                    flipped,
                    header
                )
                .unwrap(),
            2
        );
        let groceries = vault_a
            .add_account("Expenses:Groceries".into(), "expense".into(), None)
            .unwrap();
        let rule = vault_a
            .add_import_rule(
                "whole foods".into(),
                "contains".into(),
                "Expenses:Groceries".into(),
            )
            .unwrap();
        assert!(
            vault_a
                .add_import_rule("x".into(), "regex".into(), groceries.clone())
                .is_err()
        );
        assert_eq!(
            vault_a
                .update_import_rule(
                    rule.clone(),
                    1,
                    "WHOLE FOODS".into(),
                    "starts_with".into(),
                    groceries.clone()
                )
                .unwrap(),
            2
        );
        let preview = vault_a
            .preview_statement(source(CSV, FfiStatementKind::Csv, &checking, Some(mapping)))
            .unwrap();
        assert_eq!(
            preview.rows[0].suggested_account_id.as_deref(),
            Some(groceries.as_str())
        );
        assert_eq!(preview.rows[0].rule_id.as_deref(), Some(rule.as_str()));

        let batch = vault_a.export_pending_batch().unwrap().unwrap();
        vault_b.ingest_batch(batch.ciphertext).unwrap();
        let profiles = vault_b.list_import_profiles().unwrap();
        assert_eq!(profiles.len(), 1);
        assert!(profiles[0].mapping.flip_sign);
        assert_eq!(profiles[0].version, 2);
        let rules = vault_b.list_import_rules().unwrap();
        assert_eq!(
            (rules[0].pattern.as_str(), rules[0].match_type.as_str()),
            ("WHOLE FOODS", "starts_with")
        );

        vault_a.delete_import_profile(profile).unwrap();
        vault_a.delete_import_rule(rule).unwrap();
        let batch = vault_a.export_pending_batch().unwrap().unwrap();
        vault_b.ingest_batch(batch.ciphertext).unwrap();
        assert!(vault_b.list_import_profiles().unwrap().is_empty());
        assert!(vault_b.list_import_rules().unwrap().is_empty());
    }
}
