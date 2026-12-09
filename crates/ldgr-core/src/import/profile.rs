//! CSV column mappings and the statement rows they produce (release-alpha R-07).
//!
//! A [`CsvMapping`] says which columns hold the date, description and amount
//! (one signed column, or separate money-out and money-in columns), the date
//! format, the decimal separator and an optional bank transaction id. Saved
//! with a name and account it is an import *profile* (see
//! `storage::import_profiles`). [`read_csv_statement`] applies a mapping to a
//! document; [`suggest_mapping`] proposes one from the document itself.
//!
//! Amounts are the change in the imported account's balance: positive is
//! money in. Errors carry the line number and never the cell's value.

use rust_decimal::Decimal;
use serde::{Deserialize, Serialize};

use super::amount::{DecimalSeparator, parse_bank_amount};
use super::csv::{CsvRecord, DELIMITERS, detect_delimiter, read_records};

/// Date formats a mapping can use (`chrono` syntax) with an example of each.
pub const DATE_FORMATS: &[(&str, &str)] = &[
    ("%Y-%m-%d", "2024-01-31"),
    ("%m/%d/%Y", "01/31/2024"),
    ("%d/%m/%Y", "31/01/2024"),
    ("%d.%m.%Y", "31.01.2024"),
    ("%d-%m-%Y", "31-01-2024"),
    ("%m-%d-%Y", "01-31-2024"),
    ("%Y/%m/%d", "2024/01/31"),
    ("%m/%d/%y", "01/31/24"),
    ("%d/%m/%y", "31/01/24"),
    ("%d.%m.%y", "31.01.24"),
    ("%Y%m%d", "20240131"),
    ("%d %b %Y", "31 Jan 2024"),
    ("%b %d, %Y", "Jan 31, 2024"),
];

/// The most header rows a mapping may skip, and the highest column index.
const MAX_HEADER_ROWS: u32 = 50;
const MAX_COLUMN: u32 = 255;
/// Longest bank transaction id kept as a transaction code.
const MAX_CODE_LEN: usize = 255;

/// Where a statement's amounts are.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum AmountColumns {
    /// One signed amount column.
    Single { column: u32 },
    /// Money out and money in in separate columns (either may be blank).
    Split { out_column: u32, in_column: u32 },
}

/// How to read a bank's CSV export.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CsvMapping {
    /// One of [`DELIMITERS`], or `None` to detect it.
    pub delimiter: Option<char>,
    /// Rows at the top to skip (column headings).
    pub header_rows: u32,
    pub date_column: u32,
    /// One of [`DATE_FORMATS`].
    pub date_format: String,
    pub description_column: u32,
    pub amount: AmountColumns,
    pub decimal_separator: DecimalSeparator,
    /// Negate every amount (for exports that show spending as positive).
    pub flip_sign: bool,
    /// A column with the bank's transaction id, kept as the transaction code
    /// so re-importing finds it exactly.
    pub id_column: Option<u32>,
}

/// Why a mapping can't be used.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum MappingError {
    #[error("the delimiter must be a comma, semicolon, tab or '|'")]
    Delimiter,
    #[error("the date format isn't one ldgr supports")]
    DateFormat,
    #[error("at most {MAX_HEADER_ROWS} header rows can be skipped")]
    HeaderRows,
    #[error("a column number is out of range")]
    Column,
    #[error("money out and money in must be different columns")]
    SameColumns,
}

impl CsvMapping {
    /// Check the mapping's settings (not the document).
    ///
    /// # Errors
    ///
    /// The first [`MappingError`] found.
    pub fn validate(&self) -> Result<(), MappingError> {
        if self.delimiter.is_some_and(|d| !DELIMITERS.contains(&d)) {
            return Err(MappingError::Delimiter);
        }
        if !DATE_FORMATS.iter().any(|(f, _)| *f == self.date_format) {
            return Err(MappingError::DateFormat);
        }
        if self.header_rows > MAX_HEADER_ROWS {
            return Err(MappingError::HeaderRows);
        }
        let mut columns = vec![self.date_column, self.description_column];
        match self.amount {
            AmountColumns::Single { column } => columns.push(column),
            AmountColumns::Split {
                out_column,
                in_column,
            } => {
                if out_column == in_column {
                    return Err(MappingError::SameColumns);
                }
                columns.extend([out_column, in_column]);
            }
        }
        columns.extend(self.id_column);
        if columns.iter().any(|c| *c > MAX_COLUMN) {
            return Err(MappingError::Column);
        }
        Ok(())
    }
}

/// One transaction read from a statement.
#[derive(Clone, PartialEq, Eq)]
pub struct StatementRow {
    /// The 1-based line it starts on.
    pub line: usize,
    /// Civil `YYYY-MM-DD` date.
    pub date: String,
    pub description: String,
    /// Change in the account's balance (positive is money in).
    pub amount: Decimal,
    /// The bank's transaction id (OFX `FITID` or a CSV id column).
    pub code: Option<String>,
}

impl std::fmt::Debug for StatementRow {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("StatementRow")
            .field("line", &self.line)
            .finish_non_exhaustive()
    }
}

/// A row that couldn't be read.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RowError {
    pub line: usize,
    pub message: String,
}

/// The transactions read from a statement, rows that couldn't be read, and
/// what the file says about itself.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Statement {
    pub rows: Vec<StatementRow>,
    pub errors: Vec<RowError>,
    /// The statement's currency, when the file names one (OFX `CURDEF`).
    pub currency: Option<String>,
    /// The CSV header row, for matching a saved profile.
    pub header: Option<Vec<String>>,
}

/// Read a CSV statement with `mapping`.
///
/// # Errors
///
/// A [`MappingError`]'s or [`super::csv::CsvError`]'s message when the
/// mapping or the document can't be used at all. Rows that can't be read are
/// listed in [`Statement::errors`].
pub fn read_csv_statement(text: &str, mapping: &CsvMapping) -> Result<Statement, String> {
    mapping.validate().map_err(|e| e.to_string())?;
    let delimiter = mapping.delimiter.unwrap_or_else(|| detect_delimiter(text));
    let records = read_records(text, delimiter).map_err(|e| e.to_string())?;
    let skip = mapping.header_rows as usize;
    let mut statement = Statement {
        header: skip
            .checked_sub(1)
            .and_then(|i| records.get(i))
            .map(|r| r.fields.clone()),
        ..Statement::default()
    };
    for record in records.iter().skip(skip) {
        match read_row(record, mapping) {
            Ok(row) => statement.rows.push(row),
            Err(message) => statement.errors.push(RowError {
                line: record.line,
                message,
            }),
        }
    }
    Ok(statement)
}

fn read_row(record: &CsvRecord, mapping: &CsvMapping) -> Result<StatementRow, String> {
    let cell = |column: u32, what: &str| {
        record
            .fields
            .get(column as usize)
            .map(String::as_str)
            .ok_or_else(|| format!("there's no {what} column (column {})", column + 1))
    };
    let date_text = cell(mapping.date_column, "date")?;
    let date = parse_date(date_text, &mapping.date_format).ok_or_else(|| {
        let example = DATE_FORMATS
            .iter()
            .find(|(f, _)| *f == mapping.date_format)
            .map_or("", |(_, e)| e);
        format!("the date isn't a real date in the {example} format")
    })?;
    let description = clean_text(cell(mapping.description_column, "description")?);
    let amount =
        |raw: &str| parse_bank_amount(raw, mapping.decimal_separator).map_err(|e| e.to_string());
    let mut value = match mapping.amount {
        AmountColumns::Single { column } => {
            amount(cell(column, "amount")?)?.ok_or("the amount is blank")?
        }
        AmountColumns::Split {
            out_column,
            in_column,
        } => {
            let out = amount(cell(out_column, "money out")?)?;
            let inflow = amount(cell(in_column, "money in")?)?;
            match (
                out.filter(|v| !v.is_zero()),
                inflow.filter(|v| !v.is_zero()),
            ) {
                (Some(_), Some(_)) => {
                    return Err("both money out and money in are filled".into());
                }
                (Some(o), None) => -o.abs(),
                (None, Some(i)) => i.abs(),
                (None, None) if out.is_some() || inflow.is_some() => Decimal::ZERO,
                (None, None) => return Err("the amount is blank".into()),
            }
        }
    };
    if mapping.flip_sign {
        value = -value;
    }
    if value.is_zero() {
        value = Decimal::ZERO;
    }
    let code = match mapping.id_column {
        Some(column) => clean_code(cell(column, "id")?),
        None => None,
    };
    Ok(StatementRow {
        line: record.line,
        date,
        description,
        amount: value,
        code,
    })
}

/// Parse a statement date in `format` to `YYYY-MM-DD`. A time after the date
/// (`2024-01-31 10:22`, `2024-01-31T10:22:00`) is ignored.
pub fn parse_date(text: &str, format: &str) -> Option<String> {
    use chrono::Datelike;
    let text = text.trim();
    let parse = |s: &str| chrono::NaiveDate::parse_from_str(s, format).ok();
    let date = parse(text).or_else(|| {
        if format.contains(' ') {
            return None;
        }
        let head = text.split(['T', ' ']).next()?;
        (head.len() < text.len()).then(|| parse(head)).flatten()
    })?;
    (1..=9999)
        .contains(&date.year())
        .then(|| date.format("%Y-%m-%d").to_string())
}

/// A description as one line: control characters become spaces and runs of
/// whitespace collapse, so the same payee always reads the same.
pub fn clean_text(text: &str) -> String {
    text.split(|c: char| c.is_whitespace() || c.is_control())
        .filter(|s| !s.is_empty())
        .collect::<Vec<_>>()
        .join(" ")
}

/// A bank transaction id usable as an hledger transaction code: trimmed,
/// non-empty, at most 255 characters, without `)` or control characters.
/// Anything else is dropped (the row is then matched by its fields).
pub fn clean_code(text: &str) -> Option<String> {
    let code = text.trim();
    (!code.is_empty()
        && code.chars().count() <= MAX_CODE_LEN
        && !code.chars().any(|c| c == ')' || c.is_control()))
    .then(|| code.to_string())
}

/// A proposed mapping and a sample of the document to confirm it against.
#[derive(Clone, PartialEq, Eq)]
pub struct MappingSuggestion {
    pub delimiter: char,
    /// The first records (header included), at most [`SAMPLE_ROWS`].
    pub sample: Vec<Vec<String>>,
    /// The most columns any inspected record has.
    pub column_count: u32,
    /// A complete mapping when the columns could be identified.
    pub mapping: Option<CsvMapping>,
    /// Every date format that reads the date column (but for a stray row or
    /// two), in [`DATE_FORMATS`] order.
    pub date_formats: Vec<String>,
}

impl std::fmt::Debug for MappingSuggestion {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("MappingSuggestion")
            .field("column_count", &self.column_count)
            .field("mapping", &self.mapping)
            .finish_non_exhaustive()
    }
}

/// Records shown in a suggestion's sample.
pub const SAMPLE_ROWS: usize = 8;
/// Records inspected to identify columns.
const INSPECT_ROWS: usize = 200;

/// Propose a mapping for `text` from its headings and values.
///
/// # Errors
///
/// A [`super::csv::CsvError`]'s message when the document can't be read.
pub fn suggest_mapping(text: &str, delimiter: Option<char>) -> Result<MappingSuggestion, String> {
    let delimiter = delimiter.unwrap_or_else(|| detect_delimiter(text));
    let records = read_records(text, delimiter).map_err(|e| e.to_string())?;
    let column_count = records
        .iter()
        .take(INSPECT_ROWS)
        .map(|r| r.fields.len())
        .max()
        .unwrap_or(0);
    let mut suggestion = MappingSuggestion {
        delimiter,
        sample: records
            .iter()
            .take(SAMPLE_ROWS)
            .map(|r| r.fields.clone())
            .collect(),
        column_count: u32::try_from(column_count).unwrap_or(u32::MAX),
        mapping: None,
        date_formats: Vec::new(),
    };
    let Some(first) = records.first() else {
        return Ok(suggestion);
    };
    let has_header = looks_like_header(&first.fields);
    let body: Vec<&CsvRecord> = records
        .iter()
        .skip(usize::from(has_header))
        .take(INSPECT_ROWS)
        .collect();
    let headings: Vec<String> = if has_header {
        first.fields.iter().map(|h| h.to_lowercase()).collect()
    } else {
        Vec::new()
    };
    let guess = Guess {
        body,
        headings,
        column_count,
        separator: DecimalSeparator::Point,
    };
    let guess = Guess {
        separator: guess.separator(delimiter),
        ..guess
    };

    let date_column = guess
        .named(&["date", "datum", "fecha", "posted"])
        .filter(|c| !guess.date_formats(*c).is_empty())
        .or_else(|| (0..column_count).find(|i| !guess.date_formats(*i).is_empty()));
    let Some(date_column) = date_column else {
        return Ok(suggestion);
    };
    suggestion.date_formats = guess.date_formats(date_column);

    let Some((amount, amount_columns)) = guess.amount(date_column) else {
        return Ok(suggestion);
    };
    let mut used = amount_columns;
    used.push(date_column);
    let Some(description_column) = guess.description(&used) else {
        return Ok(suggestion);
    };
    used.push(description_column);
    let id_column = guess
        .named(&["transaction id", "fitid", "reference id", "id"])
        .filter(|c| !used.contains(c));

    suggestion.mapping = Some(CsvMapping {
        delimiter: Some(delimiter),
        header_rows: u32::from(has_header),
        date_column: col(date_column),
        date_format: suggestion.date_formats[0].clone(),
        description_column: col(description_column),
        amount,
        decimal_separator: guess.separator,
        flip_sign: false,
        id_column: id_column.map(col),
    });
    Ok(suggestion)
}

fn col(i: usize) -> u32 {
    u32::try_from(i).unwrap_or(u32::MAX)
}

/// The inspected part of a document, for [`suggest_mapping`].
struct Guess<'a> {
    body: Vec<&'a CsvRecord>,
    /// Lowercased headings, empty without a header row.
    headings: Vec<String>,
    column_count: usize,
    separator: DecimalSeparator,
}

impl Guess<'_> {
    fn column(&self, i: usize) -> impl Iterator<Item = &str> {
        self.body
            .iter()
            .filter_map(move |r| r.fields.get(i).map(String::as_str))
    }

    fn named(&self, words: &[&str]) -> Option<usize> {
        self.headings
            .iter()
            .position(|h| words.iter().any(|w| h.contains(w)))
            .filter(|i| *i < self.column_count)
    }

    fn date_formats(&self, i: usize) -> Vec<String> {
        let values: Vec<&str> = self.column(i).filter(|v| !v.trim().is_empty()).collect();
        if values.is_empty() {
            return Vec::new();
        }
        DATE_FORMATS
            .iter()
            .filter(|(f, _)| {
                let read = values.iter().filter(|v| parse_date(v, f).is_some()).count();
                mostly(read, values.len())
            })
            .map(|(f, _)| (*f).to_string())
            .collect()
    }

    fn is_amounts(&self, i: usize) -> bool {
        let (mut read, mut filled) = (0, 0);
        for v in self.column(i) {
            match parse_bank_amount(v, self.separator) {
                Ok(Some(_)) => {
                    read += 1;
                    filled += 1;
                }
                Ok(None) => {}
                Err(_) => filled += 1,
            }
        }
        mostly(read, filled)
    }

    /// Split money-out/money-in columns when both are named, else one
    /// amount column (named, or the last numeric one that isn't a balance).
    fn amount(&self, date_column: usize) -> Option<(AmountColumns, Vec<usize>)> {
        if let (Some(out_column), Some(in_column)) = (
            self.named(&["debit", "withdrawal", "paid out", "money out", "outflow"]),
            self.named(&["credit", "deposit", "paid in", "money in", "inflow"]),
        ) && out_column != in_column
            && self.is_amounts(out_column)
            && self.is_amounts(in_column)
        {
            let columns = AmountColumns::Split {
                out_column: col(out_column),
                in_column: col(in_column),
            };
            return Some((columns, vec![out_column, in_column]));
        }
        let column = self
            .named(&["amount", "betrag", "importe", "montant", "value"])
            .filter(|c| *c != date_column && self.is_amounts(*c))
            .or_else(|| {
                (0..self.column_count)
                    .rev()
                    .filter(|i| *i != date_column && !self.is_balance(*i))
                    .find(|i| self.is_amounts(*i))
            })?;
        Some((
            AmountColumns::Single {
                column: col(column),
            },
            vec![column],
        ))
    }

    /// A named description column, else the unused column with the most
    /// text that isn't a number.
    fn description(&self, used: &[usize]) -> Option<usize> {
        self.named(&[
            "description",
            "payee",
            "merchant",
            "details",
            "narrative",
            "name",
            "memo",
            "beschreibung",
            "concepto",
            "libellé",
        ])
        .filter(|c| !used.contains(c))
        .or_else(|| {
            (0..self.column_count)
                .filter(|i| !used.contains(i) && !self.is_amounts(*i))
                .max_by_key(|i| self.column(*i).map(str::len).sum::<usize>())
        })
    }

    fn is_balance(&self, i: usize) -> bool {
        self.headings
            .get(i)
            .is_some_and(|h| h.contains("balance") || h.contains("saldo") || h.contains("solde"))
    }

    /// A decimal comma when more cells end in `,` and one or two digits than
    /// in `.` and one or two digits (never in a comma-delimited file).
    fn separator(&self, delimiter: char) -> DecimalSeparator {
        if delimiter == ',' {
            return DecimalSeparator::Point;
        }
        let (mut comma, mut point) = (0, 0);
        for cell in self.body.iter().flat_map(|r| r.fields.iter()) {
            let cell = cell.trim().trim_end_matches(|c: char| !c.is_ascii_digit());
            let Some(pos) = cell.rfind([',', '.']) else {
                continue;
            };
            let tail = &cell[pos + 1..];
            if (1..=2).contains(&tail.len()) && tail.bytes().all(|b| b.is_ascii_digit()) {
                if cell[pos..].starts_with(',') {
                    comma += 1;
                } else {
                    point += 1;
                }
            }
        }
        if comma > point {
            DecimalSeparator::Comma
        } else {
            DecimalSeparator::Point
        }
    }
}

/// Whether `read` of `total` values fit, allowing a few that don't (a
/// summary row at the end, say): at most one in ten, and at least one fits.
fn mostly(read: usize, total: usize) -> bool {
    read > 0 && total - read <= (total / 10).max(1)
}

/// A first row reads as headings when none of its cells is a date or
/// contains a digit.
fn looks_like_header(fields: &[String]) -> bool {
    fields.iter().all(|f| {
        let f = f.trim();
        DATE_FORMATS
            .iter()
            .all(|(fmt, _)| parse_date(f, fmt).is_none())
            && !f.chars().any(|c| c.is_ascii_digit())
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn mapping() -> CsvMapping {
        CsvMapping {
            delimiter: Some(','),
            header_rows: 1,
            date_column: 0,
            date_format: "%m/%d/%Y".into(),
            description_column: 1,
            amount: AmountColumns::Single { column: 2 },
            decimal_separator: DecimalSeparator::Point,
            flip_sign: false,
            id_column: None,
        }
    }

    const BANK: &str = "Date,Description,Amount,Balance\n\
        01/15/2024,\"WHOLE  FOODS #123\",-42.50,1457.50\n\
        01/16/2024,DIRECT DEPOSIT,\"2,500.00\",3957.50\n";

    #[test]
    fn reads_rows_with_exact_amounts_and_line_numbers() {
        let s = read_csv_statement(BANK, &mapping()).unwrap();
        assert!(s.errors.is_empty(), "{:?}", s.errors);
        assert_eq!(s.rows.len(), 2);
        assert_eq!(s.rows[0].date, "2024-01-15");
        assert_eq!(s.rows[0].description, "WHOLE FOODS #123");
        assert_eq!(s.rows[0].amount.to_string(), "-42.50");
        assert_eq!(s.rows[1].amount.to_string(), "2500.00");
        assert_eq!(s.rows[1].line, 3);
        assert_eq!(s.header.as_ref().unwrap()[0], "Date");
    }

    #[test]
    fn bad_rows_are_listed_by_line_without_their_values() {
        let text = "Date,Description,Amount\n01/15/2024,A,-1\nTotal,,99999.99\n\
                    02/30/2024,B,1\n01/17/2024,C,1x2\n01/18/2024\n";
        let s = read_csv_statement(text, &mapping()).unwrap();
        assert_eq!(s.rows.len(), 1);
        let lines: Vec<usize> = s.errors.iter().map(|e| e.line).collect();
        assert_eq!(lines, vec![3, 4, 5, 6]);
        assert!(s.errors.iter().all(|e| !e.message.contains("99999")));
    }

    #[test]
    fn split_columns_flip_sign_and_ids() {
        let text = "Date;Text;Out;In;Ref\n31.01.2024;Rent;1.200,00;;A1\n\
                    01.02.2024;Pay;;2.000,50;A2\n02.02.2024;Both;1,00;2,00;A3\n";
        let mut m = mapping();
        m.delimiter = Some(';');
        m.date_format = "%d.%m.%Y".into();
        m.amount = AmountColumns::Split {
            out_column: 2,
            in_column: 3,
        };
        m.decimal_separator = DecimalSeparator::Comma;
        m.id_column = Some(4);
        let s = read_csv_statement(text, &m).unwrap();
        assert_eq!(s.rows[0].amount.to_string(), "-1200.00");
        assert_eq!(s.rows[1].amount.to_string(), "2000.50");
        assert_eq!(s.rows[0].code.as_deref(), Some("A1"));
        assert_eq!(s.errors.len(), 1);

        m.flip_sign = true;
        let s = read_csv_statement(text, &m).unwrap();
        assert_eq!(s.rows[0].amount.to_string(), "1200.00");
    }

    #[test]
    fn invalid_mappings_are_refused() {
        let mut m = mapping();
        m.date_format = "%s".into();
        assert!(read_csv_statement(BANK, &m).is_err());
        let mut m = mapping();
        m.delimiter = Some('x');
        assert_eq!(m.validate(), Err(MappingError::Delimiter));
        let mut m = mapping();
        m.amount = AmountColumns::Split {
            out_column: 2,
            in_column: 2,
        };
        assert_eq!(m.validate(), Err(MappingError::SameColumns));
    }

    #[test]
    fn codes_that_cant_be_hledger_codes_are_dropped() {
        assert_eq!(clean_code(" 123 "), Some("123".into()));
        assert_eq!(clean_code("a)b"), None);
        assert_eq!(clean_code(""), None);
        assert_eq!(clean_code(&"x".repeat(256)), None);
    }

    #[test]
    fn dates_with_times_and_impossible_dates() {
        assert_eq!(
            parse_date("2024-01-31T10:22:00", "%Y-%m-%d").as_deref(),
            Some("2024-01-31")
        );
        assert_eq!(
            parse_date("2024-01-31 10:22", "%Y-%m-%d").as_deref(),
            Some("2024-01-31")
        );
        assert_eq!(parse_date("2024-02-30", "%Y-%m-%d"), None);
        assert_eq!(
            parse_date("Jan 31, 2024", "%b %d, %Y").as_deref(),
            Some("2024-01-31")
        );
    }

    #[test]
    fn suggests_a_mapping_from_headings() {
        let s = suggest_mapping(BANK, None).unwrap();
        assert_eq!(s.delimiter, ',');
        assert_eq!(s.column_count, 4);
        let m = s.mapping.unwrap();
        assert_eq!(m.header_rows, 1);
        assert_eq!(m.date_column, 0);
        assert_eq!(m.description_column, 1);
        assert_eq!(m.amount, AmountColumns::Single { column: 2 });
        assert_eq!(m.date_format, "%m/%d/%Y");
        assert_eq!(m.decimal_separator, DecimalSeparator::Point);
    }

    #[test]
    fn suggests_split_columns_and_a_decimal_comma() {
        let text = "Buchungstag;Beschreibung;Debit;Credit\n31.01.2024;Miete;1.200,00;\n\
                    01.02.2024;Gehalt;;2.000,50\n";
        let m = suggest_mapping(text, None).unwrap().mapping.unwrap();
        assert_eq!(m.delimiter, Some(';'));
        assert_eq!(m.date_format, "%d.%m.%Y");
        assert_eq!(
            m.amount,
            AmountColumns::Split {
                out_column: 2,
                in_column: 3
            }
        );
        assert_eq!(m.decimal_separator, DecimalSeparator::Comma);
        assert_eq!(m.description_column, 1);
    }

    #[test]
    fn suggests_columns_without_headings_and_lists_ambiguous_date_formats() {
        let text = "01/02/2024,COFFEE,-4.50\n03/04/2024,BOOKS,-12.00\n";
        let s = suggest_mapping(text, None).unwrap();
        let m = s.mapping.unwrap();
        assert_eq!(m.header_rows, 0);
        assert_eq!(m.description_column, 1);
        assert_eq!(m.amount, AmountColumns::Single { column: 2 });
        assert!(s.date_formats.contains(&"%m/%d/%Y".to_string()));
        assert!(s.date_formats.contains(&"%d/%m/%Y".to_string()));
    }

    #[test]
    fn a_summary_row_doesnt_stop_the_suggestion() {
        let text = format!("{BANK}Total,,2453.00\n");
        let m = suggest_mapping(&text, None).unwrap().mapping.unwrap();
        assert_eq!(m.amount, AmountColumns::Single { column: 2 });
    }

    #[test]
    fn mapping_round_trips_through_json() {
        let m = mapping();
        let json = serde_json::to_string(&m).unwrap();
        assert_eq!(serde_json::from_str::<CsvMapping>(&json).unwrap(), m);
    }
}
