//! Journal and CSV rendering of a ledger export (release-alpha R-13; spec
//! `specs/002-export`, ADR-015).
//!
//! Pure computation over a [`Document`] built by
//! [`storage::ledger_export`](crate::storage::ledger_export): no database
//! access, no clock, no file access.
//!
//! - **Journal** (`contracts/export-formats.md`, research R7): header comment,
//!   `commodity`, `account` and `P` directives, then entries in register order.
//!   Amounts are written as `QUANTITY SYMBOL` with the stored exact decimal,
//!   never rounded; omitted amounts stay omitted.
//! - **Round trip** (research R2): [`check_round_trip`] parses the rendered
//!   journal back with ldgr's own parser and reports every regular entry that
//!   wouldn't come back identical. The grammar has no escaping, so such an
//!   entry is a problem, never repaired.
//! - **CSV** (research R6): UTF-8 with a byte-order mark, CRLF line ends,
//!   RFC 4180 quoting, one row per posting, and a leading `'` on text cells
//!   that a spreadsheet would read as a formula.

use std::fmt::Write as _;

use rust_decimal::Decimal;

use crate::accounting::parser::parse_journal;
use crate::accounting::tags::{Tag, compose_comment, split_comment};
use crate::accounting::types as journal;

/// Transaction status.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Status {
    Unmarked,
    Pending,
    Cleared,
}

impl Status {
    fn csv(self) -> &'static str {
        match self {
            Self::Unmarked => "unmarked",
            Self::Pending => "pending",
            Self::Cleared => "cleared",
        }
    }

    fn from_journal(s: journal::Status) -> Self {
        match s {
            journal::Status::Unmarked => Self::Unmarked,
            journal::Status::Pending => Self::Pending,
            journal::Status::Cleared => Self::Cleared,
        }
    }
}

/// An exact amount; `commodity` is `""` for an amount without one.
#[derive(Clone, PartialEq, Eq)]
pub struct Amount {
    pub quantity: Decimal,
    pub commodity: String,
}

/// What the header says about the file.
pub struct Header {
    /// The `ldgr-core` version.
    pub version: String,
    /// The app's civil "today".
    pub export_date: String,
    /// `None` for the whole ledger, else the selection in words.
    pub selection: Option<String>,
}

pub struct CommodityDecl {
    pub symbol: String,
    /// `None` when the commodity has no definition (no display precision).
    pub decimal_places: Option<u32>,
}

pub struct AccountDecl {
    pub name: String,
    pub archived: bool,
}

pub struct PriceLine {
    pub date: String,
    pub commodity: String,
    pub price: Decimal,
    pub currency: String,
}

/// A regular transaction, or the opening or closing entry of a selection.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum EntryKind {
    Transaction,
    Opening,
    Closing,
}

pub struct Entry {
    pub kind: EntryKind,
    /// The transaction id (empty for opening and closing entries).
    pub id: String,
    pub date: String,
    pub status: Status,
    pub code: Option<String>,
    pub description: String,
    pub note: Option<String>,
    pub tags: Vec<Tag>,
    pub postings: Vec<EntryPosting>,
}

pub struct EntryPosting {
    pub account: String,
    /// As stored; `None` when the amount was left out.
    pub amount: Option<Amount>,
    /// The amount after inference (CSV), `None` when it can't be resolved.
    pub resolved: Option<Amount>,
    pub inferred: bool,
    pub assertion: Option<Amount>,
    /// Write the assertion as a comment instead (research R3).
    pub assertion_as_comment: bool,
    /// The opening entry's counterpart posting (not a CSV row).
    pub counterpart: bool,
}

pub struct Document {
    pub header: Header,
    pub commodities: Vec<CommodityDecl>,
    pub accounts: Vec<AccountDecl>,
    pub prices: Vec<PriceLine>,
    pub entries: Vec<Entry>,
}

impl std::fmt::Debug for Document {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Document")
            .field("entries", &self.entries.len())
            .finish_non_exhaustive()
    }
}

/// Why an entry can't be written exactly.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RoundTripIssue {
    Description,
    Code,
    Account,
}

const PAD: usize = 40;

fn fmt_amount(a: &Amount) -> String {
    if a.commodity.is_empty() {
        a.quantity.to_string()
    } else {
        format!("{} {}", a.quantity, a.commodity)
    }
}

fn header_lines(h: &Header) -> Vec<String> {
    let mut lines = Vec::new();
    match &h.selection {
        None => lines.push(format!(
            "; Exported from ldgr {} on {}. Whole ledger.",
            h.version, h.export_date
        )),
        Some(selection) => {
            lines.push(format!(
                "; Exported from ldgr {} on {}.",
                h.version, h.export_date
            ));
            lines.push(format!("; Selection: {selection}."));
            lines.push(
                "; Opening balances on the first day and closing checks on the last day cover the"
                    .into(),
            );
            lines.push(
                "; selected accounts only; other accounts show only the postings of the transactions"
                    .into(),
            );
            lines.push("; included.".into());
        }
    }
    lines.push(
        "; This file is not encrypted. The vault remains the authority; changes here don't flow back."
            .into(),
    );
    lines.push(
        "; Not preserved: archived flags (marked below), commodity names, price sources, payee rules,"
            .into(),
    );
    lines.push(
        "; CSV import profiles, sync state, ids, version history, and balance assertions written"
            .into(),
    );
    lines.push("; as comments.".into());
    lines
}

/// One entry as journal text, ending with a newline.
pub fn render_entry(entry: &Entry) -> String {
    let mut out = String::new();
    out.push_str(&entry.date);
    match entry.status {
        Status::Cleared => out.push_str(" *"),
        Status::Pending => out.push_str(" !"),
        Status::Unmarked => {}
    }
    if let Some(code) = &entry.code {
        let _ = write!(out, " ({code})");
    }
    out.push(' ');
    out.push_str(&entry.description);
    if let Some(comment) = compose_comment(entry.note.as_deref(), &entry.tags) {
        let _ = write!(out, "  ; {comment}");
    }
    out.push('\n');
    for p in &entry.postings {
        out.push_str("    ");
        out.push_str(&p.account);
        if let Some(a) = &p.amount {
            let pad = PAD.saturating_sub(p.account.len()).max(2);
            let text = fmt_amount(a);
            // Right-align short amounts after the account column.
            let width = 12usize.saturating_sub(text.len());
            let _ = write!(out, "{}{}{}", " ".repeat(pad), " ".repeat(width), text);
        }
        if let Some(a) = &p.assertion {
            if p.assertion_as_comment {
                let _ = write!(
                    out,
                    "  ; ldgr: balance assertion no longer holds (= {})",
                    fmt_amount(a)
                );
            } else {
                // Without an amount, the two-space separator ends the account.
                let sep = if p.amount.is_some() { " " } else { "  " };
                let _ = write!(out, "{sep}= {}", fmt_amount(a));
            }
        }
        out.push('\n');
    }
    out
}

/// The whole journal.
pub fn render_journal(doc: &Document) -> String {
    let mut out = String::new();
    for line in header_lines(&doc.header) {
        out.push_str(&line);
        out.push('\n');
    }
    if !doc.commodities.is_empty() {
        out.push('\n');
        for c in &doc.commodities {
            match c.decimal_places {
                // hledger needs a decimal point in the sample: `1.` for none.
                Some(0) => {
                    let _ = writeln!(out, "commodity 1. {}", c.symbol);
                }
                Some(places) => {
                    let sample = Decimal::new(10_i64.pow(places.min(18)), places.min(18));
                    let _ = writeln!(out, "commodity {sample} {}", c.symbol);
                }
                None => {
                    let _ = writeln!(out, "commodity {}", c.symbol);
                }
            }
        }
    }
    if !doc.accounts.is_empty() {
        out.push('\n');
        for a in &doc.accounts {
            if a.archived {
                let _ = writeln!(out, "account {}  ; archived in ldgr", a.name);
            } else {
                let _ = writeln!(out, "account {}", a.name);
            }
        }
    }
    if !doc.prices.is_empty() {
        out.push('\n');
        for p in &doc.prices {
            let _ = writeln!(
                out,
                "P {} {} {} {}",
                p.date, p.commodity, p.price, p.currency
            );
        }
    }
    for e in &doc.entries {
        out.push('\n');
        out.push_str(&render_entry(e));
    }
    out
}

// ── Round trip ─────────────────────────────────────────────────────────────────

/// What ldgr's import keeps of a transaction comment: a note and tags when
/// nothing is lost, else the whole comment as the note.
fn imported_comment(comment: Option<&str>) -> (Option<String>, Vec<Tag>) {
    match comment.map(split_comment) {
        Some(Some((note, tags))) => (note, tags),
        Some(None) => (comment.map(str::to_string), Vec::new()),
        None => (None, Vec::new()),
    }
}

fn to_amount(a: Option<&journal::Amount>) -> Option<Amount> {
    a.map(|a| Amount {
        quantity: a.quantity,
        commodity: a.commodity.clone(),
    })
}

/// Compare a parsed transaction with the entry it was rendered from.
fn compare(entry: &Entry, parsed: &journal::Transaction) -> Result<(), RoundTripIssue> {
    if parsed.code != entry.code {
        return Err(blame(entry));
    }
    let (note, tags) = imported_comment(parsed.comment.as_deref());
    let expected = imported_comment(compose_comment(entry.note.as_deref(), &entry.tags).as_deref());
    if parsed.date != entry.date
        || Status::from_journal(parsed.status) != entry.status
        || parsed.description != entry.description
        || (note, tags) != expected
    {
        return Err(RoundTripIssue::Description);
    }
    if parsed.postings.len() != entry.postings.len() {
        return Err(RoundTripIssue::Description);
    }
    for (p, e) in parsed.postings.iter().zip(&entry.postings) {
        if p.account != e.account {
            return Err(RoundTripIssue::Account);
        }
        let assertion = (!e.assertion_as_comment)
            .then(|| e.assertion.clone())
            .flatten();
        if to_amount(p.amount.as_ref()) != e.amount
            || to_amount(p.balance_assertion.as_ref()) != assertion
        {
            return Err(RoundTripIssue::Description);
        }
    }
    Ok(())
}

/// Blame a failed parse on the code when it can't be written, else the
/// description.
fn blame(entry: &Entry) -> RoundTripIssue {
    let bad_code = entry
        .code
        .as_deref()
        .is_some_and(|c| c.contains([')', '\n', '\r']));
    if bad_code {
        RoundTripIssue::Code
    } else {
        RoundTripIssue::Description
    }
}

fn check_one(entry: &Entry) -> Result<(), RoundTripIssue> {
    match parse_journal(&render_entry(entry)) {
        Ok(j) if j.transactions.len() == 1 => compare(entry, &j.transactions[0]),
        _ => Err(blame(entry)),
    }
}

/// Every entry of `entries` that wouldn't parse back identically, by index.
///
/// The whole journal is parsed once; only when that fails or doesn't line up
/// is each entry checked on its own.
pub fn check_round_trip(entries: &[Entry]) -> Vec<(usize, RoundTripIssue)> {
    let mut text = String::new();
    for e in entries {
        text.push_str(&render_entry(e));
        text.push('\n');
    }
    let quick = parse_journal(&text)
        .ok()
        .filter(|j| j.transactions.len() == entries.len());
    let mut issues = Vec::new();
    match quick {
        Some(j) => {
            for (i, (e, t)) in entries.iter().zip(&j.transactions).enumerate() {
                if let Err(issue) = compare(e, t).or_else(|_| check_one(e)) {
                    issues.push((i, issue));
                }
            }
        }
        None => {
            for (i, e) in entries.iter().enumerate() {
                if let Err(issue) = check_one(e) {
                    issues.push((i, issue));
                }
            }
        }
    }
    issues
}

// ── CSV ─────────────────────────────────────────────────────────────────────────

const CSV_HEADER: &str =
    "type,transaction_id,date,status,code,description,note,tags,account,amount,commodity,inferred";

/// One CSV field: the formula guard for text columns, then RFC 4180 quoting.
fn field(value: &str, guard: bool) -> String {
    let guarded = if guard && value.starts_with(['=', '+', '-', '@', '\t', '\r']) {
        format!("'{value}")
    } else {
        value.to_string()
    };
    let quote = guarded.contains([',', '"', '\r', '\n'])
        || guarded.starts_with(' ')
        || guarded.ends_with(' ');
    if quote {
        format!("\"{}\"", guarded.replace('"', "\"\""))
    } else {
        guarded
    }
}

fn csv_row(out: &mut String, cells: &[(&str, bool)]) {
    let row: Vec<String> = cells.iter().map(|(v, g)| field(v, *g)).collect();
    out.push_str(&row.join(","));
    out.push_str("\r\n");
}

/// The CSV, with a byte-order mark.
pub fn render_csv(doc: &Document) -> Vec<u8> {
    let mut out = String::from("\u{feff}");
    out.push_str(CSV_HEADER);
    out.push_str("\r\n");
    for e in &doc.entries {
        match e.kind {
            EntryKind::Transaction => {
                let tags = compose_comment(None, &e.tags).unwrap_or_default();
                for p in &e.postings {
                    let (amount, commodity) = p.resolved.as_ref().map_or_else(
                        || (String::new(), String::new()),
                        |a| (a.quantity.to_string(), a.commodity.clone()),
                    );
                    csv_row(
                        &mut out,
                        &[
                            ("posting", false),
                            (&e.id, false),
                            (&e.date, false),
                            (e.status.csv(), false),
                            (e.code.as_deref().unwrap_or(""), true),
                            (&e.description, true),
                            (e.note.as_deref().unwrap_or(""), true),
                            (&tags, true),
                            (&p.account, true),
                            (&amount, false),
                            (&commodity, false),
                            (if p.inferred { "true" } else { "" }, false),
                        ],
                    );
                }
            }
            EntryKind::Opening | EntryKind::Closing => {
                let (kind, closing) = if e.kind == EntryKind::Opening {
                    ("opening", false)
                } else {
                    ("closing", true)
                };
                for p in e.postings.iter().filter(|p| !p.counterpart) {
                    let a = if closing {
                        p.assertion.as_ref()
                    } else {
                        p.amount.as_ref()
                    };
                    let Some(a) = a else { continue };
                    let quantity = a.quantity.to_string();
                    csv_row(
                        &mut out,
                        &[
                            (kind, false),
                            ("", false),
                            (&e.date, false),
                            ("", false),
                            ("", false),
                            ("", false),
                            ("", false),
                            ("", false),
                            (&p.account, true),
                            (&quantity, false),
                            (&a.commodity, false),
                            ("", false),
                        ],
                    );
                }
            }
        }
    }
    out.into_bytes()
}

#[cfg(test)]
mod tests;
