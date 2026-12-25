//! Plaintext export (release-alpha R-13, J12): the whole ledger, or a date
//! range and accounts, as an hledger journal or a CSV.
//!
//! Design: [ADR-015](../../../../docs/adr/015-plaintext-export.md) and
//! `specs/002-export/` (research R2–R5, `contracts/export-formats.md`).
//!
//! # Semantics
//!
//! - **One read.** Accounts, commodities, prices, tags and transactions are
//!   read in one SQLite read transaction, in register order `(date, id,
//!   posting_order)`; omitted amounts resolve as in the register.
//! - **Exact or nothing.** Anything that can't be written so that ldgr's own
//!   parser reads it back identically is an [`ExportProblem`]; with any
//!   problem the result has no content. Nothing is escaped, replaced or
//!   dropped to make it fit.
//! - **Assertions.** A stored balance assertion is checked against the
//!   account's own running balance (that commodity, subaccounts excluded).
//!   One that no longer holds, or in a selection one on an account outside
//!   it, is written as a comment and counted as an [`ExportNotice`].
//! - **Selection.** A date range and/or accounts (each optionally with its
//!   subaccounts, `<name>:…`). The file holds the transactions in the range
//!   with a posting to a selected account, whole; an opening entry on the first
//!   day sets each selected account's starting balance against
//!   `Equity:Opening Balances` (or `Equity:Opening Balances (export)` when that
//!   account is selected); a closing entry on the last day asserts each
//!   selected account's closing balance with zero amounts.
//! - **Reconciliation.** Per selected account and commodity, in ledger signs:
//!   opening, increases, decreases, closing, exactly; opening + increases −
//!   decreases = closing.
//! - **Privacy.** `Debug` output omits ledger data; errors carry no ledger
//!   text (problems carry it as data, for the owner's review screen).

use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};

use rusqlite::Connection;
use rust_decimal::Decimal;

use super::accounts::{self, Account, ListOptions};
use super::commodities;
use super::error::StorageError;
use super::opening_balances::DEFAULT_OPENING_EQUITY;
use super::register::Stored;
use super::scan::{FullTransaction, check, parse_civil, read_snapshot, scan_full};
use super::transactions::{TransactionStatus, fetch_all_tags};
use crate::accounting::balancing::{self, PostingAmount};
use crate::accounting::quantity::{self, checked_exact_add};
use crate::export::ledger::{
    self as render, AccountDecl, Amount, CommodityDecl, Document, Entry, EntryKind, EntryPosting,
    Header, PriceLine, RoundTripIssue,
};

/// Description of the opening entry of a selection.
pub const OPENING_DESCRIPTION: &str = "Opening balances (ldgr export)";
/// Description of the closing entry of a selection.
pub const CLOSING_DESCRIPTION: &str = "Closing balances (ldgr export)";

// ── Public types ───────────────────────────────────────────────────────────────

/// The file format.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ExportFormat {
    Journal,
    Csv,
}

impl ExportFormat {
    /// `"journal"` or `"csv"`.
    ///
    /// # Errors
    ///
    /// [`StorageError::InvalidInput`] for anything else.
    pub fn parse(s: &str) -> Result<Self, StorageError> {
        match s {
            "journal" => Ok(Self::Journal),
            "csv" => Ok(Self::Csv),
            _ => Err(StorageError::InvalidInput(
                "unknown export format (expected journal or csv)".into(),
            )),
        }
    }
}

/// A selected account.
#[derive(Clone)]
pub struct ExportAccount {
    pub account_id: String,
    pub include_subaccounts: bool,
}

/// What to export. A range or accounts make it a selection; neither is the
/// whole ledger.
#[derive(Clone)]
pub struct ExportRequest {
    pub format: ExportFormat,
    /// Inclusive civil dates.
    pub begin_date: Option<String>,
    pub end_date: Option<String>,
    /// Empty: every account.
    pub accounts: Vec<ExportAccount>,
    /// The app's civil "today", written in the header.
    pub export_date: String,
}

impl ExportRequest {
    /// Whether this is a selection rather than the whole ledger.
    #[must_use]
    pub fn is_selection(&self) -> bool {
        self.begin_date.is_some() || self.end_date.is_some() || !self.accounts.is_empty()
    }
}

impl std::fmt::Debug for ExportRequest {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ExportRequest")
            .field("format", &self.format)
            .field("selection", &self.is_selection())
            .field("accounts", &self.accounts.len())
            .finish_non_exhaustive()
    }
}

/// One selected account's figures in one commodity (ledger signs).
#[derive(Clone, PartialEq, Eq)]
pub struct ReconciliationLine {
    pub account_id: String,
    pub account_name: String,
    /// `None` for an account with no balance and no activity.
    pub commodity: Option<String>,
    pub opening: Decimal,
    pub increases: Decimal,
    pub decreases: Decimal,
    pub closing: Decimal,
}

impl std::fmt::Debug for ReconciliationLine {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ReconciliationLine")
            .field("account_id", &self.account_id)
            .finish_non_exhaustive()
    }
}

/// Why something can't be exported exactly.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum ProblemKind {
    /// The description or note can't be written so it reads back the same.
    Description,
    /// The bank's transaction code can't be written so it reads back the same.
    Code,
    /// An amount is unreadable, or the transaction doesn't balance or its
    /// omitted amount can't be inferred.
    Amount,
    /// Account names that would merge, or a type that disagrees with the
    /// name's root.
    AccountName,
    /// A total that can't be computed exactly.
    Total,
    /// A price that is unreadable, or two prices for one pair on one day.
    Price,
}

impl ProblemKind {
    #[must_use]
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Description => "description",
            Self::Code => "code",
            Self::Amount => "amount",
            Self::AccountName => "account-name",
            Self::Total => "total",
            Self::Price => "price",
        }
    }
}

/// Something that stops the export, with what the owner needs to find it.
#[derive(Clone, PartialEq, Eq)]
pub struct ExportProblem {
    pub kind: ProblemKind,
    pub transaction_id: Option<String>,
    pub date: Option<String>,
    pub description: Option<String>,
    pub account_id: Option<String>,
    pub account_name: Option<String>,
    pub commodity: Option<String>,
}

impl std::fmt::Debug for ExportProblem {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ExportProblem")
            .field("kind", &self.kind)
            .field("transaction_id", &self.transaction_id)
            .field("account_id", &self.account_id)
            .finish_non_exhaustive()
    }
}

/// Written, but worth knowing.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum NoticeKind {
    /// A stored balance assertion that no longer holds, written as a comment.
    StaleAssertion,
    /// In a selection, an assertion on an account outside it, written as a
    /// comment.
    AssertionOutsideSelection,
}

impl NoticeKind {
    #[must_use]
    pub fn as_str(self) -> &'static str {
        match self {
            Self::StaleAssertion => "stale-assertion",
            Self::AssertionOutsideSelection => "assertion-outside-selection",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ExportNotice {
    pub kind: NoticeKind,
    pub count: u32,
}

/// The export: the file, or the problems that stop it.
#[derive(Clone)]
pub struct ExportResult {
    /// The file; `None` when `problems` isn't empty.
    pub content: Option<Vec<u8>>,
    pub problems: Vec<ExportProblem>,
    pub notices: Vec<ExportNotice>,
    /// Selection only.
    pub reconciliation: Vec<ReconciliationLine>,
    /// Transactions written (not the opening and closing entries).
    pub transactions: u32,
    pub postings: u32,
    pub first_date: Option<String>,
    pub last_date: Option<String>,
    /// The opening entry's counterpart, when there is one.
    pub counterpart: Option<String>,
}

impl std::fmt::Debug for ExportResult {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ExportResult")
            .field("has_content", &self.content.is_some())
            .field("problems", &self.problems)
            .field("notices", &self.notices)
            .field("transactions", &self.transactions)
            .field("postings", &self.postings)
            .finish_non_exhaustive()
    }
}

// ── Export ─────────────────────────────────────────────────────────────────────

/// Build the export described by `request` from one snapshot of the store.
///
/// # Errors
///
/// [`StorageError::InvalidInput`] for a malformed date, a start after the
/// end, or an unknown or deleted account; [`StorageError::Conflict`] when
/// `cancelled` returns `true`; database errors. Ledger data never makes the
/// export fail: it becomes a problem.
pub fn export_ledger(
    conn: &Connection,
    request: &ExportRequest,
    cancelled: &dyn Fn() -> bool,
) -> Result<ExportResult, StorageError> {
    parse_civil(&request.export_date)?;
    let begin = request.begin_date.as_deref();
    let end = request.end_date.as_deref();
    if let Some(b) = begin {
        parse_civil(b)?;
    }
    if let Some(e) = end {
        parse_civil(e)?;
    }
    if let (Some(b), Some(e)) = (begin, end)
        && b > e
    {
        return Err(StorageError::InvalidInput(
            "the start date is after the end date".into(),
        ));
    }

    let snapshot = read_snapshot(conn)?;
    let read: &Connection = snapshot.as_deref().unwrap_or(conn);

    let accounts = accounts::list_accounts(
        read,
        &ListOptions {
            include_deleted: true,
        },
    )?;
    let by_id: HashMap<&str, &Account> = accounts.iter().map(|a| (a.id.as_str(), a)).collect();
    for selected in &request.accounts {
        match by_id.get(selected.account_id.as_str()) {
            Some(a) if !a.deleted => {}
            _ => {
                return Err(StorageError::InvalidInput(
                    "an account to export doesn't exist or was deleted".into(),
                ));
            }
        }
    }
    let commodity_info = commodities::list_commodities(read)?;
    let prices = read_prices(read)?;
    let mut tags = fetch_all_tags(read)?;
    let mut transactions = Vec::new();
    scan_full(read, cancelled, |t| {
        transactions.push(t);
        Ok(())
    })?;
    let without_postings = transactions_without_postings(read)?;
    check(cancelled)?;

    let mut b = Builder {
        request,
        selection: request.is_selection(),
        begin,
        end,
        by_id: &by_id,
        scope: scope(request, &accounts),
        problems: Vec::new(),
        notices: BTreeMap::new(),
        running: HashMap::new(),
        unavailable: HashSet::new(),
        rec: BTreeMap::new(),
        entries: Vec::new(),
        used_accounts: BTreeSet::new(),
        used_commodities: BTreeSet::new(),
        transactions: 0,
        postings: 0,
        first_date: None,
        last_date: None,
        latest_date: None,
    };
    for (id, date, description) in without_postings {
        b.problem(
            ProblemKind::Amount,
            Some((&id, &date, &description)),
            None,
            None,
        );
    }
    for (i, t) in transactions.iter().enumerate() {
        if i % 4096 == 0 {
            check(cancelled)?;
        }
        let t_tags = tags.remove(&t.id).unwrap_or_default();
        b.transaction(t, t_tags);
    }
    check(cancelled)?;
    b.finish(&accounts, &commodity_info, &prices, cancelled)
}

/// `(id, date, description)` of non-deleted transactions with no postings.
fn transactions_without_postings(
    conn: &Connection,
) -> Result<Vec<(String, String, String)>, StorageError> {
    let mut stmt = conn.prepare(
        "SELECT t.id, t.date, t.description FROM transactions t
         WHERE t.deleted = 0
           AND NOT EXISTS (SELECT 1 FROM postings p WHERE p.transaction_id = t.id)
         ORDER BY t.date, t.id",
    )?;
    let rows = stmt
        .query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))?
        .collect::<Result<Vec<_>, _>>()?;
    Ok(rows)
}

/// A non-deleted price row; `price` is `None` when it isn't exact decimal
/// text.
struct PriceRow {
    commodity: String,
    currency: String,
    price: Option<Decimal>,
    date: String,
}

fn read_prices(conn: &Connection) -> Result<Vec<PriceRow>, StorageError> {
    let mut stmt = conn.prepare(
        "SELECT commodity, currency, price, date FROM prices WHERE deleted = 0
         ORDER BY date, commodity, currency, id",
    )?;
    let rows = stmt
        .query_map([], |r| {
            let text: Option<String> = r.get(2).ok();
            Ok(PriceRow {
                commodity: r.get(0)?,
                currency: r.get(1)?,
                price: text.and_then(|t| quantity::parse_exact(&t).ok()),
                date: r.get(3)?,
            })
        })?
        .collect::<Result<Vec<_>, _>>()?;
    Ok(rows)
}

/// The selected accounts' ids, `None` for every account.
fn scope(request: &ExportRequest, accounts: &[Account]) -> Option<HashSet<String>> {
    if request.accounts.is_empty() {
        return None;
    }
    let mut ids = HashSet::new();
    for selected in &request.accounts {
        let Some(account) = accounts.iter().find(|a| a.id == selected.account_id) else {
            continue;
        };
        ids.insert(account.id.clone());
        if selected.include_subaccounts {
            let prefix = format!("{}:", account.name);
            for a in accounts.iter().filter(|a| !a.deleted) {
                if a.name.starts_with(&prefix) {
                    ids.insert(a.id.clone());
                }
            }
        }
    }
    Some(ids)
}

/// Per selected account and commodity; `None` once a sum can't be exact.
struct Rec {
    opening: Option<Decimal>,
    increases: Option<Decimal>,
    decreases: Option<Decimal>,
}

impl Default for Rec {
    fn default() -> Self {
        Self {
            opening: Some(Decimal::ZERO),
            increases: Some(Decimal::ZERO),
            decreases: Some(Decimal::ZERO),
        }
    }
}

fn add(slot: &mut Option<Decimal>, q: Decimal) {
    *slot = slot.and_then(|s| checked_exact_add(s, q));
}

struct Builder<'a> {
    request: &'a ExportRequest,
    selection: bool,
    begin: Option<&'a str>,
    end: Option<&'a str>,
    by_id: &'a HashMap<&'a str, &'a Account>,
    scope: Option<HashSet<String>>,
    problems: Vec<ExportProblem>,
    notices: BTreeMap<NoticeKind, u32>,
    /// Each account's own running balance per commodity; `None` once it
    /// can't be known exactly.
    running: HashMap<(String, String), Option<Decimal>>,
    /// Accounts with an amount of unknown commodity: every balance unknown.
    unavailable: HashSet<String>,
    rec: BTreeMap<(String, String), Rec>,
    entries: Vec<Entry>,
    used_accounts: BTreeSet<String>,
    used_commodities: BTreeSet<String>,
    transactions: u32,
    postings: u32,
    first_date: Option<String>,
    last_date: Option<String>,
    latest_date: Option<String>,
}

impl Builder<'_> {
    fn in_scope(&self, account_id: &str) -> bool {
        self.scope.as_ref().is_none_or(|s| s.contains(account_id))
    }

    fn name(&self, account_id: &str) -> Option<&str> {
        self.by_id.get(account_id).map(|a| a.name.as_str())
    }

    fn problem(
        &mut self,
        kind: ProblemKind,
        txn: Option<(&str, &str, &str)>,
        account_id: Option<&str>,
        commodity: Option<&str>,
    ) {
        let problem = ExportProblem {
            kind,
            transaction_id: txn.map(|t| t.0.to_string()),
            date: txn.map(|t| t.1.to_string()),
            description: txn.map(|t| t.2.to_string()),
            account_id: account_id.map(str::to_string),
            account_name: account_id.and_then(|id| self.name(id)).map(str::to_string),
            commodity: commodity.map(str::to_string),
        };
        if !self.problems.contains(&problem) {
            self.problems.push(problem);
        }
    }

    fn notice(&mut self, kind: NoticeKind) {
        *self.notices.entry(kind).or_default() += 1;
    }

    fn transaction(&mut self, t: &FullTransaction, tags: Vec<crate::accounting::tags::Tag>) {
        let before = self.begin.is_some_and(|b| t.date.as_str() < b);
        let after = self.end.is_some_and(|e| t.date.as_str() > e);
        if self
            .latest_date
            .as_deref()
            .is_none_or(|d| d < t.date.as_str())
        {
            self.latest_date = Some(t.date.clone());
        }
        let touches_scope = t.postings.iter().any(|p| self.in_scope(&p.account_id));
        let included = !self.selection || (!before && !after && touches_scope);
        let key = (t.id.as_str(), t.date.as_str(), t.description.as_str());
        if self.selection && !after {
            self.reconcile(t, before, key);
        }
        if included && !self.stored_ok(t) {
            self.problem(ProblemKind::Amount, Some(key), None, None);
        }
        let mut postings = Vec::with_capacity(t.postings.len());
        for i in 0..t.postings.len() {
            self.run_balance(t, i);
            if included {
                postings.push(self.posting(t, i, key));
            }
        }
        if !included {
            return;
        }
        let status = match TransactionStatus::from_str(&t.status) {
            Ok(TransactionStatus::Cleared) => render::Status::Cleared,
            Ok(TransactionStatus::Pending) => render::Status::Pending,
            Ok(TransactionStatus::Unmarked) => render::Status::Unmarked,
            Err(_) => {
                self.problem(ProblemKind::Description, Some(key), None, None);
                render::Status::Unmarked
            }
        };
        self.transactions += 1;
        self.postings += u32::try_from(postings.len()).unwrap_or(u32::MAX);
        if self.first_date.is_none() {
            self.first_date = Some(t.date.clone());
        }
        self.last_date = Some(t.date.clone());
        self.entries.push(Entry {
            kind: EntryKind::Transaction,
            id: t.id.clone(),
            date: t.date.clone(),
            status,
            code: t.code.clone(),
            description: t.description.clone(),
            note: t.comment.clone(),
            tags,
            postings,
        });
    }

    /// Fold a transaction's postings to selected accounts into the
    /// reconciliation: before the range into the opening, inside it into
    /// increases or decreases.
    fn reconcile(&mut self, t: &FullTransaction, before: bool, key: (&str, &str, &str)) {
        for (p, r) in t.postings.iter().zip(&t.resolved) {
            if !self.in_scope(&p.account_id) {
                continue;
            }
            let Some(r) = r else {
                self.problem(ProblemKind::Amount, Some(key), Some(&p.account_id), None);
                continue;
            };
            let rec = self
                .rec
                .entry((p.account_id.clone(), r.commodity.clone()))
                .or_default();
            if before {
                add(&mut rec.opening, r.quantity);
            } else if r.quantity.is_sign_negative() {
                add(&mut rec.decreases, -r.quantity);
            } else {
                add(&mut rec.increases, r.quantity);
            }
        }
    }

    /// Whether the stored amounts can be written: readable, and for the
    /// journal balanced as stored; for the CSV every amount resolved.
    fn stored_ok(&self, t: &FullTransaction) -> bool {
        let unreadable = t
            .postings
            .iter()
            .any(|p| matches!(p.quantity, Stored::Unreadable))
            || t.assertions
                .iter()
                .any(|a| a.as_ref().is_some_and(|a| a.quantity.is_none()));
        if unreadable {
            return false;
        }
        match self.request.format {
            ExportFormat::Journal => {
                let amounts: Vec<PostingAmount<'_>> = t
                    .postings
                    .iter()
                    .map(|p| PostingAmount {
                        quantity: match p.quantity {
                            Stored::Exact(q) => Some(q),
                            _ => None,
                        },
                        commodity: &p.commodity,
                    })
                    .collect();
                balancing::check_balanced(&amounts).is_ok()
            }
            ExportFormat::Csv => t.resolved.iter().all(Option::is_some),
        }
    }

    /// Add posting `i` to its account's own running balance.
    fn run_balance(&mut self, t: &FullTransaction, i: usize) {
        let p = &t.postings[i];
        match &t.resolved[i] {
            Some(r) => {
                let slot = self
                    .running
                    .entry((p.account_id.clone(), r.commodity.clone()))
                    .or_insert(Some(Decimal::ZERO));
                add(slot, r.quantity);
            }
            None if !p.commodity.is_empty() => {
                self.running
                    .insert((p.account_id.clone(), p.commodity.clone()), None);
            }
            None => {
                self.unavailable.insert(p.account_id.clone());
            }
        }
    }

    /// Posting `i` as written, its assertion checked against the running
    /// balance (call after [`Self::run_balance`]).
    fn posting(
        &mut self,
        txn: &FullTransaction,
        index: usize,
        key: (&str, &str, &str),
    ) -> EntryPosting {
        let posting = &txn.postings[index];
        let resolved = &txn.resolved[index];
        let assertion = txn.assertions[index].as_ref().and_then(|a| {
            let q = a.quantity?;
            let holds = !self.unavailable.contains(&posting.account_id)
                && self
                    .running
                    .get(&(posting.account_id.clone(), a.commodity.clone()))
                    .copied()
                    .unwrap_or(Some(Decimal::ZERO))
                    == Some(q);
            Some((
                Amount {
                    quantity: q,
                    commodity: a.commodity.clone(),
                },
                holds,
            ))
        });
        let mut assertion_as_comment = false;
        if let Some((_, holds)) = &assertion {
            if self.selection && !self.in_scope(&posting.account_id) {
                assertion_as_comment = true;
                self.notice(NoticeKind::AssertionOutsideSelection);
            } else if !holds {
                assertion_as_comment = true;
                self.notice(NoticeKind::StaleAssertion);
            }
        }
        let account = if let Some(n) = self.name(&posting.account_id) {
            n.to_string()
        } else {
            self.problem(
                ProblemKind::AccountName,
                Some(key),
                Some(&posting.account_id),
                None,
            );
            String::new()
        };
        self.used_accounts.insert(posting.account_id.clone());
        for c in [
            Some(&posting.commodity),
            resolved.as_ref().map(|r| &r.commodity),
            assertion.as_ref().map(|(a, _)| &a.commodity),
        ]
        .into_iter()
        .flatten()
        {
            if !c.is_empty() {
                self.used_commodities.insert(c.clone());
            }
        }
        EntryPosting {
            account,
            amount: match posting.quantity {
                Stored::Exact(q) => Some(Amount {
                    quantity: q,
                    commodity: posting.commodity.clone(),
                }),
                _ => None,
            },
            resolved: resolved.as_ref().map(|r| Amount {
                quantity: r.quantity,
                commodity: r.commodity.clone(),
            }),
            inferred: resolved.as_ref().is_some_and(|r| r.inferred),
            assertion: assertion.map(|(a, _)| a),
            assertion_as_comment,
            counterpart: false,
        }
    }

    #[allow(clippy::too_many_lines)]
    fn finish(
        mut self,
        accounts: &[Account],
        commodity_info: &[commodities::CommodityInfo],
        prices: &[PriceRow],
        cancelled: &dyn Fn() -> bool,
    ) -> Result<ExportResult, StorageError> {
        // Reconciliation lines and the opening and closing entries.
        let mut reconciliation = Vec::new();
        let mut counterpart = None;
        if self.selection {
            let mut listed: Vec<&Account> = if let Some(ids) = &self.scope {
                accounts.iter().filter(|a| ids.contains(&a.id)).collect()
            } else {
                let with_figures: BTreeSet<&str> =
                    self.rec.keys().map(|(id, _)| id.as_str()).collect();
                accounts
                    .iter()
                    .filter(|a| with_figures.contains(a.id.as_str()))
                    .collect()
            };
            listed.sort_by(|a, b| a.name.cmp(&b.name).then_with(|| a.id.cmp(&b.id)));
            for a in listed {
                let mut any = false;
                let keys: Vec<(String, String)> = self
                    .rec
                    .keys()
                    .filter(|(id, _)| id == &a.id)
                    .cloned()
                    .collect();
                for key in keys {
                    any = true;
                    let rec = &self.rec[&key];
                    let closing = match (rec.opening, rec.increases, rec.decreases) {
                        (Some(o), Some(i), Some(d)) => {
                            checked_exact_add(o, i).and_then(|s| checked_exact_add(s, -d))
                        }
                        _ => None,
                    };
                    let (Some(opening), Some(increases), Some(decreases), Some(closing)) =
                        (rec.opening, rec.increases, rec.decreases, closing)
                    else {
                        self.problem(ProblemKind::Total, None, Some(&a.id), Some(&key.1));
                        continue;
                    };
                    reconciliation.push(ReconciliationLine {
                        account_id: a.id.clone(),
                        account_name: a.name.clone(),
                        commodity: Some(key.1.clone()),
                        opening,
                        increases,
                        decreases,
                        closing,
                    });
                }
                if !any {
                    reconciliation.push(ReconciliationLine {
                        account_id: a.id.clone(),
                        account_name: a.name.clone(),
                        commodity: None,
                        opening: Decimal::ZERO,
                        increases: Decimal::ZERO,
                        decreases: Decimal::ZERO,
                        closing: Decimal::ZERO,
                    });
                }
            }

            // Opening entry.
            if let Some(first) = self.begin {
                let mut postings = Vec::new();
                let mut sums: BTreeMap<String, Option<Decimal>> = BTreeMap::new();
                for line in &reconciliation {
                    let Some(c) = &line.commodity else { continue };
                    if line.opening.is_zero() {
                        continue;
                    }
                    add(
                        sums.entry(c.clone()).or_insert(Some(Decimal::ZERO)),
                        line.opening,
                    );
                    postings.push(EntryPosting {
                        account: line.account_name.clone(),
                        amount: Some(Amount {
                            quantity: line.opening,
                            commodity: c.clone(),
                        }),
                        resolved: None,
                        inferred: false,
                        assertion: None,
                        assertion_as_comment: false,
                        counterpart: false,
                    });
                    self.used_accounts.insert(line.account_id.clone());
                    if !c.is_empty() {
                        self.used_commodities.insert(c.clone());
                    }
                }
                if !postings.is_empty() {
                    let name = counterpart_name(accounts, self.scope.as_ref());
                    if let Some(existing) = accounts.iter().find(|a| !a.deleted && a.name == name) {
                        self.used_accounts.insert(existing.id.clone());
                    }
                    for (c, sum) in sums {
                        let Some(sum) = sum else {
                            self.problem(ProblemKind::Total, None, None, Some(&c));
                            continue;
                        };
                        postings.push(EntryPosting {
                            account: name.clone(),
                            amount: Some(Amount {
                                quantity: -sum,
                                commodity: c,
                            }),
                            resolved: None,
                            inferred: false,
                            assertion: None,
                            assertion_as_comment: false,
                            counterpart: true,
                        });
                    }
                    self.entries.insert(
                        0,
                        Entry {
                            kind: EntryKind::Opening,
                            id: String::new(),
                            date: first.to_string(),
                            status: render::Status::Unmarked,
                            code: None,
                            description: OPENING_DESCRIPTION.into(),
                            note: None,
                            tags: Vec::new(),
                            postings,
                        },
                    );
                    counterpart = Some(name);
                }
            }

            // Closing entry.
            let last = self
                .end
                .map(str::to_string)
                .or_else(|| self.latest_date.clone())
                .unwrap_or_else(|| self.request.export_date.clone());
            let mut postings: Vec<EntryPosting> = reconciliation
                .iter()
                .filter_map(|line| {
                    let c = line.commodity.clone()?;
                    Some(EntryPosting {
                        account: line.account_name.clone(),
                        amount: Some(Amount {
                            quantity: Decimal::ZERO,
                            commodity: c.clone(),
                        }),
                        resolved: None,
                        inferred: false,
                        assertion: Some(Amount {
                            quantity: line.closing,
                            commodity: c,
                        }),
                        assertion_as_comment: false,
                        counterpart: false,
                    })
                })
                .collect();
            for line in &reconciliation {
                self.used_accounts.insert(line.account_id.clone());
            }
            // A transaction needs two postings: repeat the only account with a
            // zero amount.
            if let [only] = postings.as_slice() {
                let twin = EntryPosting {
                    account: only.account.clone(),
                    amount: only.amount.clone(),
                    resolved: None,
                    inferred: false,
                    assertion: None,
                    assertion_as_comment: false,
                    counterpart: true,
                };
                postings.push(twin);
            }
            if !postings.is_empty() {
                self.entries.push(Entry {
                    kind: EntryKind::Closing,
                    id: String::new(),
                    date: last,
                    status: render::Status::Unmarked,
                    code: None,
                    description: CLOSING_DESCRIPTION.into(),
                    note: None,
                    tags: Vec::new(),
                    postings,
                });
            }
        }
        check(cancelled)?;

        // Account declarations and their checks.
        let declared: Vec<&Account> = if self.selection {
            accounts
                .iter()
                .filter(|a| self.used_accounts.contains(&a.id))
                .collect()
        } else {
            accounts
                .iter()
                .filter(|a| !a.deleted || self.used_accounts.contains(&a.id))
                .collect()
        };
        let mut seen: HashMap<String, &Account> = HashMap::new();
        for a in &declared {
            if accounts::validate_account_name(&a.name, a.account_type).is_err() {
                self.problem(ProblemKind::AccountName, None, Some(&a.id), None);
            }
            let key = a.name.to_lowercase();
            if let Some(other) = seen.get(&key) {
                let (x, y) = (other.id.clone(), a.id.clone());
                self.problem(ProblemKind::AccountName, None, Some(&x), None);
                self.problem(ProblemKind::AccountName, None, Some(&y), None);
            } else {
                seen.insert(key, a);
            }
        }
        let mut account_decls: Vec<AccountDecl> = declared
            .iter()
            .map(|a| AccountDecl {
                name: a.name.clone(),
                archived: a.archived && !a.deleted,
            })
            .collect();
        if let Some(name) = &counterpart
            && !account_decls.iter().any(|d| &d.name == name)
        {
            account_decls.push(AccountDecl {
                name: name.clone(),
                archived: false,
            });
        }
        account_decls.sort_by(|a, b| a.name.cmp(&b.name));

        // Prices.
        let mut price_lines = Vec::new();
        let mut seen_prices: HashSet<(&str, &str, &str)> = HashSet::new();
        let mut latest_before: HashMap<(&str, &str), &PriceRow> = HashMap::new();
        for p in prices {
            let wanted = if self.selection {
                if self.end.is_some_and(|e| p.date.as_str() > e) {
                    false
                } else if self.begin.is_some_and(|b| p.date.as_str() < b) {
                    latest_before.insert((&p.commodity, &p.currency), p);
                    false
                } else {
                    true
                }
            } else {
                true
            };
            if wanted {
                self.price_line(p, &mut seen_prices, &mut price_lines);
            }
        }
        let mut earlier: Vec<&PriceRow> = latest_before.into_values().collect();
        earlier.sort_by(|a, b| {
            (&a.date, &a.commodity, &a.currency).cmp(&(&b.date, &b.commodity, &b.currency))
        });
        let mut earlier_lines = Vec::new();
        for p in earlier {
            self.price_line(p, &mut seen_prices, &mut earlier_lines);
        }
        earlier_lines.append(&mut price_lines);
        let price_lines = earlier_lines;
        for p in &price_lines {
            self.used_commodities.insert(p.commodity.clone());
            self.used_commodities.insert(p.currency.clone());
        }

        // Commodities.
        let commodity_decls: Vec<CommodityDecl> = commodity_info
            .iter()
            .filter(|c| !c.symbol.is_empty())
            .filter(|c| !self.selection || self.used_commodities.contains(&c.symbol))
            .map(|c| CommodityDecl {
                symbol: c.symbol.clone(),
                decimal_places: c.definition.as_ref().map(|d| d.decimal_places),
            })
            .collect();

        // Round trip (journal only).
        if self.request.format == ExportFormat::Journal {
            for (i, issue) in render::check_round_trip(&self.entries) {
                let e = &self.entries[i];
                if e.kind != EntryKind::Transaction {
                    continue;
                }
                let key = (e.id.clone(), e.date.clone(), e.description.clone());
                let kind = match issue {
                    RoundTripIssue::Description => ProblemKind::Description,
                    RoundTripIssue::Code => ProblemKind::Code,
                    RoundTripIssue::Account => ProblemKind::AccountName,
                };
                self.problem(kind, Some((&key.0, &key.1, &key.2)), None, None);
            }
        }
        check(cancelled)?;

        let mut problems = std::mem::take(&mut self.problems);
        problems.sort_by(|a, b| {
            (&a.date, &a.transaction_id, &a.account_name, a.kind).cmp(&(
                &b.date,
                &b.transaction_id,
                &b.account_name,
                b.kind,
            ))
        });
        let notices = self
            .notices
            .iter()
            .map(|(&kind, &count)| ExportNotice { kind, count })
            .collect();
        let content = problems.is_empty().then(|| {
            let doc = Document {
                header: Header {
                    version: env!("CARGO_PKG_VERSION").into(),
                    export_date: self.request.export_date.clone(),
                    selection: self
                        .selection
                        .then(|| describe_selection(self.request, self.by_id)),
                },
                commodities: commodity_decls,
                accounts: account_decls,
                prices: price_lines,
                entries: std::mem::take(&mut self.entries),
            };
            match self.request.format {
                ExportFormat::Journal => render::render_journal(&doc).into_bytes(),
                ExportFormat::Csv => render::render_csv(&doc),
            }
        });
        Ok(ExportResult {
            content,
            problems,
            notices,
            reconciliation,
            transactions: self.transactions,
            postings: self.postings,
            first_date: self.first_date,
            last_date: self.last_date,
            counterpart,
        })
    }

    fn price_line<'p>(
        &mut self,
        p: &'p PriceRow,
        seen: &mut HashSet<(&'p str, &'p str, &'p str)>,
        out: &mut Vec<PriceLine>,
    ) {
        let Some(price) = p.price else {
            self.price_problem(p);
            return;
        };
        if !seen.insert((&p.commodity, &p.currency, &p.date)) {
            self.price_problem(p);
            return;
        }
        out.push(PriceLine {
            date: p.date.clone(),
            commodity: p.commodity.clone(),
            price,
            currency: p.currency.clone(),
        });
    }

    fn price_problem(&mut self, p: &PriceRow) {
        let problem = ExportProblem {
            kind: ProblemKind::Price,
            transaction_id: None,
            date: Some(p.date.clone()),
            description: None,
            account_id: None,
            account_name: None,
            commodity: Some(p.commodity.clone()),
        };
        if !self.problems.contains(&problem) {
            self.problems.push(problem);
        }
    }
}

/// The opening entry's counterpart (research R4): `Equity:Opening Balances`,
/// unless that account is selected; then a name no account uses.
fn counterpart_name(accounts: &[Account], scope: Option<&HashSet<String>>) -> String {
    let taken = |name: &str| {
        let name = name.to_lowercase();
        accounts.iter().any(|a| a.name.to_lowercase() == name)
    };
    let selected = accounts.iter().any(|a| {
        a.name.to_lowercase() == DEFAULT_OPENING_EQUITY.to_lowercase()
            && scope.is_none_or(|s| s.contains(&a.id))
    });
    if !selected {
        return DEFAULT_OPENING_EQUITY.to_string();
    }
    let base = format!("{DEFAULT_OPENING_EQUITY} (export)");
    if !taken(&base) {
        return base;
    }
    let mut n = 2u64;
    loop {
        let name = format!("{base} {n}");
        if !taken(&name) {
            return name;
        }
        n += 1;
    }
}

/// The selection in words, for the journal's header.
fn describe_selection(request: &ExportRequest, by_id: &HashMap<&str, &Account>) -> String {
    let dates = match (&request.begin_date, &request.end_date) {
        (Some(b), Some(e)) => format!("{b} to {e}"),
        (Some(b), None) => format!("{b} to the latest transaction"),
        (None, Some(e)) => format!("the first transaction to {e}"),
        (None, None) => "all dates".into(),
    };
    let accounts = if request.accounts.is_empty() {
        "all accounts".to_string()
    } else {
        let names: Vec<String> = request
            .accounts
            .iter()
            .filter_map(|a| {
                by_id.get(a.account_id.as_str()).map(|acc| {
                    if a.include_subaccounts {
                        format!("{} (with subaccounts)", acc.name)
                    } else {
                        acc.name.clone()
                    }
                })
            })
            .collect();
        format!("accounts: {}", names.join(", "))
    };
    format!("{dates}; {accounts}")
}

#[cfg(test)]
mod tests;
