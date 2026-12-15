//! Reports (release-alpha R-10, J7): a balance sheet at a date, an income
//! statement for a period, and net worth over time.
//!
//! Design: [ADR-014](../../../../docs/adr/014-report-engine-and-valuation.md) and
//! `specs/001-reports/`.
//!
//! # Semantics
//!
//! - **Reading.** Whole, non-deleted transactions are read in register order
//!   (`date`, then id, then posting order), filtered by date per transaction,
//!   so an omitted amount is inferred from its whole transaction exactly as in
//!   the register and the account tree.
//! - **Classification.** By each account's *stored* type. Each section has its
//!   own hierarchy built from the names of its accounts only, so an account
//!   whose name disagrees with its type (legacy or synced data) is still
//!   reported under its type and never counted twice.
//! - **Exactness.** Sums are exact per commodity. A commodity whose sum can't be
//!   represented exactly is left out of `amounts` and listed in `inexact`; an
//!   amount that can't be read or inferred is left out and flagged
//!   `incomplete` (its commodity) or `incomplete_unknown` (commodity unknown).
//!   Ledger data never makes a report fail.
//! - **Signs.** Amounts are display-signed: assets and expenses as stored,
//!   liabilities, equity and income negated so their normal balance is
//!   positive. Net worth is assets plus liabilities in ledger signs (so assets
//!   minus liabilities as displayed); net income is income minus expenses as
//!   displayed.
//! - **Unclosed income (D8).** The balance sheet's equity ends with a computed
//!   line, "Net income, not closed": income and expenses up to the date. The
//!   equity section's total includes it once, so per complete commodity
//!   assets − liabilities − equity = 0 as displayed.
//! - **Valuation (D1).** With a target commodity, each amount is converted with
//!   the latest non-deleted *direct* price (commodity → target) dated on or
//!   before the valuation date; same-day prices go to the most recently
//!   modified, then the greatest id. No inversion, no chains. An amount
//!   without such a price is listed in `not_converted`, never counted as zero;
//!   a product that isn't exact is flagged. Any omission marks the converted
//!   value `partial`.
//! - **Net worth over time.** One ordered scan; at each point the per-account
//!   balances are reduced exactly as the balance sheet reduces them, so each
//!   point equals the balance sheet's net worth at its date, flags included.
//! - **Privacy.** `Debug` output omits names and amounts.

use std::collections::{BTreeMap, BTreeSet, HashMap};

use chrono::{Datelike, NaiveDate};
use rusqlite::Connection;
use rust_decimal::Decimal;

use super::accounts::{self, Account, AccountType, ListOptions};
use super::commodities;
use super::error::StorageError;
use super::register::{StoredPosting, Totals, resolve_postings, text};
use crate::accounting::balancing::ResolvedAmount;
use crate::accounting::quantity;

/// The most points a net worth series may have.
pub const MAX_POINTS: usize = 1200;

const CANCELLED: &str = "cancelled because the vault was locked";

/// One segment of a hierarchy key: the name as shown, and for a historical
/// (soft-deleted) account's own node, its id. The id keeps historical
/// accounts apart from each other and from any active account, whatever
/// their names contain.
type Segment = (String, Option<String>);

// ── Public types ───────────────────────────────────────────────────────────────

/// The amounts of one line, section total or point.
#[derive(Clone, Default, PartialEq, Eq)]
pub struct ReportValue {
    /// Exact, display-signed, non-zero sums by commodity (inexact ones left out).
    pub amounts: Vec<(String, Decimal)>,
    /// Commodities whose sum couldn't be represented exactly.
    pub inexact: Vec<String>,
    /// Commodities known to miss at least one amount.
    pub incomplete: Vec<String>,
    /// An amount of unknown commodity is missing.
    pub incomplete_unknown: bool,
    /// With a target: the exact sum of every amount that could be converted.
    /// `None` when there was something to convert and none of it could be.
    pub converted: Option<Decimal>,
    /// A conversion or the converted sum couldn't be represented exactly.
    pub converted_inexact: bool,
    /// Amounts without a usable price, in their own commodity.
    pub not_converted: Vec<(String, Decimal)>,
    /// With a target: `converted` leaves something out.
    pub partial: bool,
}

impl ReportValue {
    /// Whether the value carries any flag.
    #[must_use]
    pub fn is_flagged(&self) -> bool {
        !self.inexact.is_empty()
            || !self.incomplete.is_empty()
            || self.incomplete_unknown
            || self.converted_inexact
    }
}

/// One account (or implicit parent) of a section.
#[derive(Clone, PartialEq, Eq)]
pub struct ReportLine {
    /// Full name, e.g. `Assets:Bank:Checking`.
    pub name: String,
    /// Last segment, e.g. `Checking`.
    pub segment: String,
    /// 0 for a root.
    pub depth: usize,
    /// `None` for an implicit parent.
    pub account_id: Option<String>,
    pub account_type: AccountType,
    pub archived: bool,
    /// The account's own postings.
    pub own: ReportValue,
    /// Own plus every descendant in the section.
    pub total: ReportValue,
}

/// The kind of a report section.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SectionKind {
    Assets,
    Liabilities,
    Equity,
    Income,
    Expenses,
}

impl SectionKind {
    #[must_use]
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Assets => "assets",
            Self::Liabilities => "liabilities",
            Self::Equity => "equity",
            Self::Income => "income",
            Self::Expenses => "expenses",
        }
    }

    fn account_type(self) -> AccountType {
        match self {
            Self::Assets => AccountType::Asset,
            Self::Liabilities => AccountType::Liability,
            Self::Equity => AccountType::Equity,
            Self::Income => AccountType::Income,
            Self::Expenses => AccountType::Expense,
        }
    }

    fn negated(self) -> bool {
        matches!(self, Self::Liabilities | Self::Equity | Self::Income)
    }
}

/// A section: listed lines depth first, and the total of all its accounts.
#[derive(Clone, PartialEq, Eq)]
pub struct ReportSection {
    pub kind: SectionKind,
    pub lines: Vec<ReportLine>,
    /// For equity on a balance sheet, includes "Net income, not closed".
    pub total: ReportValue,
}

/// A price used for a conversion.
#[derive(Clone, PartialEq, Eq)]
pub struct Valuation {
    pub commodity: String,
    pub target: String,
    pub price: Decimal,
    pub price_date: String,
}

/// Balance sheet at a date (inclusive).
#[derive(Clone, PartialEq, Eq)]
pub struct BalanceSheet {
    pub date: String,
    pub target: Option<String>,
    pub assets: ReportSection,
    pub liabilities: ReportSection,
    pub equity: ReportSection,
    /// Income and expenses up to the date, display-signed (D8).
    pub net_income_not_closed: ReportValue,
    pub net_worth: ReportValue,
    pub valuations: Vec<Valuation>,
}

/// Income statement for an inclusive period.
#[derive(Clone, PartialEq, Eq)]
pub struct IncomeStatement {
    pub begin: String,
    pub end: String,
    pub target: Option<String>,
    pub income: ReportSection,
    pub expenses: ReportSection,
    pub net_income: ReportValue,
    /// Prices at `end`.
    pub valuations: Vec<Valuation>,
}

/// Spacing of net worth points.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Interval {
    Month,
    Quarter,
    Year,
}

impl Interval {
    /// Parse `month`, `quarter` or `year`.
    ///
    /// # Errors
    ///
    /// [`StorageError::InvalidInput`] for anything else.
    pub fn parse(s: &str) -> Result<Self, StorageError> {
        match s {
            "month" => Ok(Self::Month),
            "quarter" => Ok(Self::Quarter),
            "year" => Ok(Self::Year),
            _ => Err(StorageError::InvalidInput(
                "interval must be month, quarter or year".into(),
            )),
        }
    }

    #[must_use]
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Month => "month",
            Self::Quarter => "quarter",
            Self::Year => "year",
        }
    }
}

/// Net worth at one date.
#[derive(Clone, PartialEq, Eq)]
pub struct NetWorthPoint {
    pub date: String,
    pub value: ReportValue,
    pub valuations: Vec<Valuation>,
}

/// Net worth at each interval end in a range, and at the range end.
#[derive(Clone, PartialEq, Eq)]
pub struct NetWorthSeries {
    pub begin: String,
    pub end: String,
    pub interval: Interval,
    pub target: Option<String>,
    pub points: Vec<NetWorthPoint>,
}

macro_rules! redacted_debug {
    ($($t:ty),*) => {$(
        impl std::fmt::Debug for $t {
            fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
                f.debug_struct(stringify!($t)).finish_non_exhaustive()
            }
        }
    )*};
}
redacted_debug!(
    ReportValue,
    ReportLine,
    ReportSection,
    Valuation,
    BalanceSheet,
    IncomeStatement,
    NetWorthPoint,
    NetWorthSeries
);

// ── Entry points ───────────────────────────────────────────────────────────────

/// The balance sheet at `date` (every transaction dated on or before it).
///
/// # Errors
///
/// [`StorageError::InvalidInput`] for a malformed date or target,
/// [`StorageError::Conflict`] when `cancelled` returns `true`, and database
/// errors. Ledger data never fails the report.
pub fn balance_sheet(
    conn: &Connection,
    date: &str,
    target: Option<&str>,
    cancelled: &dyn Fn() -> bool,
) -> Result<BalanceSheet, StorageError> {
    parse_civil(date)?;
    validate_target(target)?;
    let snapshot = read_snapshot(conn)?;
    let read: &Connection = snapshot.as_deref().unwrap_or(conn);
    let accounts = all_accounts(read)?;
    let book = PriceBook::load(read, target, cancelled)?;
    let mut own = HashMap::new();
    scan(
        read,
        &DateFilter::UpTo(date),
        cancelled,
        |_, postings, resolved| {
            fold(&mut own, postings, resolved);
            Ok(())
        },
    )?;
    let mut valuer = valuer_at(book.as_ref(), date);
    let sheet = reduce_sheet(&accounts, &own, valuer.as_mut());
    check(cancelled)?;
    Ok(BalanceSheet {
        date: date.to_string(),
        target: target.map(str::to_string),
        assets: sheet.assets,
        liabilities: sheet.liabilities,
        equity: sheet.equity,
        net_income_not_closed: sheet.net_income_not_closed,
        net_worth: sheet.net_worth,
        valuations: valuer.map(Valuer::into_valuations).unwrap_or_default(),
    })
}

/// The income statement for `begin`..=`end`.
///
/// # Errors
///
/// As [`balance_sheet`], and [`StorageError::InvalidInput`] when
/// `begin > end`.
pub fn income_statement(
    conn: &Connection,
    begin: &str,
    end: &str,
    target: Option<&str>,
    cancelled: &dyn Fn() -> bool,
) -> Result<IncomeStatement, StorageError> {
    check_range(begin, end)?;
    validate_target(target)?;
    let snapshot = read_snapshot(conn)?;
    let read: &Connection = snapshot.as_deref().unwrap_or(conn);
    let accounts = all_accounts(read)?;
    let book = PriceBook::load(read, target, cancelled)?;
    let mut own = HashMap::new();
    scan(
        read,
        &DateFilter::Between(begin, end),
        cancelled,
        |_, postings, resolved| {
            fold(&mut own, postings, resolved);
            Ok(())
        },
    )?;
    let mut valuer = valuer_at(book.as_ref(), end);
    let income = section(SectionKind::Income, &accounts, &own, valuer.as_mut());
    let expenses = section(SectionKind::Expenses, &accounts, &own, valuer.as_mut());
    let mut net = income.acc.clone();
    net.merge(&expenses.acc);
    let net_income = value(&net, true, valuer.as_mut());
    check(cancelled)?;
    Ok(IncomeStatement {
        begin: begin.to_string(),
        end: end.to_string(),
        target: target.map(str::to_string),
        income: income.section,
        expenses: expenses.section,
        net_income,
        valuations: valuer.map(Valuer::into_valuations).unwrap_or_default(),
    })
}

/// Net worth at the end of each `interval` within `begin`..=`end`, plus at
/// `end` when it isn't an interval end.
///
/// # Errors
///
/// As [`income_statement`], and [`StorageError::InvalidInput`] for more than
/// [`MAX_POINTS`] points.
pub fn net_worth_series(
    conn: &Connection,
    begin: &str,
    end: &str,
    interval: Interval,
    target: Option<&str>,
    cancelled: &dyn Fn() -> bool,
) -> Result<NetWorthSeries, StorageError> {
    check_range(begin, end)?;
    validate_target(target)?;
    let dates = points(parse_civil(begin)?, parse_civil(end)?, interval)?;
    let snapshot = read_snapshot(conn)?;
    let read: &Connection = snapshot.as_deref().unwrap_or(conn);
    let accounts = all_accounts(read)?;
    let book = PriceBook::load(read, target, cancelled)?;

    let mut own: HashMap<String, Acc> = HashMap::new();
    let mut out = Vec::with_capacity(dates.len());
    let mut next = 0usize;
    let mut emit = |own: &HashMap<String, Acc>, upto: Option<&str>| -> Result<(), StorageError> {
        while next < dates.len() && upto.is_none_or(|d| dates[next].as_str() < d) {
            check(cancelled)?;
            let date = &dates[next];
            let mut valuer = valuer_at(book.as_ref(), date);
            let net = net_worth_acc(&accounts, own);
            out.push(NetWorthPoint {
                date: date.clone(),
                value: value(&net, false, valuer.as_mut()),
                valuations: valuer.map(Valuer::into_valuations).unwrap_or_default(),
            });
            next += 1;
        }
        Ok(())
    };
    scan(
        read,
        &DateFilter::UpTo(end),
        cancelled,
        |date, postings, resolved| {
            emit(&own, Some(date))?;
            fold(&mut own, postings, resolved);
            Ok(())
        },
    )?;
    emit(&own, None)?;
    check(cancelled)?;
    Ok(NetWorthSeries {
        begin: begin.to_string(),
        end: end.to_string(),
        interval,
        target: target.map(str::to_string),
        points: out,
    })
}

/// The date of the earliest non-deleted transaction, if any.
///
/// # Errors
///
/// Database errors.
pub fn first_transaction_date(conn: &Connection) -> Result<Option<String>, StorageError> {
    Ok(conn.query_row(
        "SELECT MIN(date) FROM transactions WHERE deleted = 0",
        [],
        |r| r.get(0),
    )?)
}

// ── Accumulation ───────────────────────────────────────────────────────────────

/// Exact per-commodity sums plus what's known to be missing (ledger signs).
#[derive(Default, Clone)]
struct Acc {
    totals: Totals,
    incomplete: BTreeSet<String>,
    unknown: bool,
}

impl Acc {
    fn merge(&mut self, other: &Self) {
        self.totals.merge(&other.totals);
        self.incomplete.extend(other.incomplete.iter().cloned());
        self.unknown |= other.unknown;
    }
}

fn fold(
    own: &mut HashMap<String, Acc>,
    postings: &[StoredPosting],
    resolved: Vec<Option<ResolvedAmount>>,
) {
    for (p, amount) in postings.iter().zip(resolved) {
        let acc = own.entry(p.account_id.clone()).or_default();
        match amount {
            Some(a) => {
                acc.totals.add(&a);
            }
            None if !p.commodity.is_empty() => {
                acc.incomplete.insert(p.commodity.clone());
            }
            // An omitted or unreadable amount with no commodity recorded.
            None => acc.unknown = true,
        }
    }
}

enum DateFilter<'a> {
    UpTo(&'a str),
    Between(&'a str, &'a str),
}

/// Call `f` with each non-deleted transaction's date, postings and resolved
/// amounts, in register order.
fn scan(
    conn: &Connection,
    filter: &DateFilter<'_>,
    cancelled: &dyn Fn() -> bool,
    mut f: impl FnMut(&str, &[StoredPosting], Vec<Option<ResolvedAmount>>) -> Result<(), StorageError>,
) -> Result<(), StorageError> {
    let condition = match filter {
        DateFilter::UpTo(_) => "t.date <= ?1",
        DateFilter::Between(..) => "t.date >= ?1 AND t.date <= ?2",
    };
    let sql = format!(
        "SELECT t.id, t.date, NULL, NULL, NULL,
                p.id, p.account_id, p.amount_quantity, p.amount_commodity
         FROM transactions t JOIN postings p ON p.transaction_id = t.id
         WHERE t.deleted = 0 AND {condition}
         ORDER BY t.date, t.id, p.posting_order"
    );
    let mut stmt = conn.prepare(&sql)?;
    let mut rows = match filter {
        DateFilter::UpTo(end) => stmt.query([end])?,
        DateFilter::Between(begin, end) => stmt.query([begin, end])?,
    };
    let mut current: Option<(String, String)> = None;
    let mut postings: Vec<StoredPosting> = Vec::new();
    let mut read = 0usize;
    loop {
        let row = rows.next()?;
        let same = match (row, &current) {
            (Some(r), Some((id, _))) => text(r, 0)? == Some(id.as_str()),
            _ => false,
        };
        if !same && let Some((_, date)) = current.take() {
            let resolved = resolve_postings(&postings);
            f(&date, &postings, resolved)?;
            postings.clear();
        }
        let Some(row) = row else { break };
        read += 1;
        if read.is_multiple_of(4096) {
            check(cancelled)?;
        }
        if current.is_none() {
            current = Some((row.get(0)?, row.get(1)?));
        }
        postings.push(StoredPosting::from_row(row)?);
    }
    check(cancelled)
}

fn check(cancelled: &dyn Fn() -> bool) -> Result<(), StorageError> {
    if cancelled() {
        Err(StorageError::Conflict(CANCELLED.into()))
    } else {
        Ok(())
    }
}

// ── Reduction ──────────────────────────────────────────────────────────────────

struct Built {
    section: ReportSection,
    /// The section's total in ledger signs.
    acc: Acc,
}

struct Sheet {
    assets: ReportSection,
    liabilities: ReportSection,
    equity: ReportSection,
    net_income_not_closed: ReportValue,
    net_worth: ReportValue,
}

fn reduce_sheet(
    accounts: &[Account],
    own: &HashMap<String, Acc>,
    mut valuer: Option<&mut Valuer<'_>>,
) -> Sheet {
    let assets = section(SectionKind::Assets, accounts, own, valuer.as_deref_mut());
    let liabilities = section(
        SectionKind::Liabilities,
        accounts,
        own,
        valuer.as_deref_mut(),
    );
    let mut equity = section(SectionKind::Equity, accounts, own, valuer.as_deref_mut());
    let unclosed = unclosed_acc(accounts, own);
    let net_income_not_closed = value(&unclosed, true, valuer.as_deref_mut());
    let mut equity_total = equity.acc.clone();
    equity_total.merge(&unclosed);
    equity.section.total = value(&equity_total, true, valuer.as_deref_mut());
    let mut net = assets.acc.clone();
    net.merge(&liabilities.acc);
    let net_worth = value(&net, false, valuer);
    Sheet {
        assets: assets.section,
        liabilities: liabilities.section,
        equity: equity.section,
        net_income_not_closed,
        net_worth,
    }
}

/// Assets plus liabilities in ledger signs, reduced as in [`reduce_sheet`].
fn net_worth_acc(accounts: &[Account], own: &HashMap<String, Acc>) -> Acc {
    let mut net = section_acc(SectionKind::Assets, accounts, own);
    net.merge(&section_acc(SectionKind::Liabilities, accounts, own));
    net
}

fn unclosed_acc(accounts: &[Account], own: &HashMap<String, Acc>) -> Acc {
    let mut acc = section_acc(SectionKind::Income, accounts, own);
    acc.merge(&section_acc(SectionKind::Expenses, accounts, own));
    acc
}

struct Node {
    account: Option<(String, bool)>,
    own: Acc,
    children: Acc,
    total: Acc,
}

/// The hierarchy of one section's accounts: every node (implicit parents
/// included) with own and subtree totals, keyed by path.
fn hierarchy(
    kind: SectionKind,
    accounts: &[Account],
    own: &HashMap<String, Acc>,
) -> BTreeMap<Vec<Segment>, Node> {
    let mut nodes: BTreeMap<Vec<Segment>, Node> = BTreeMap::new();
    let blank = || Node {
        account: None,
        own: Acc::default(),
        children: Acc::default(),
        total: Acc::default(),
    };
    let wanted = kind.account_type();
    for a in accounts.iter().filter(|a| a.account_type == wanted) {
        // A soft-deleted account still counts while live postings reference
        // it (its transaction must still balance), under a distinct name so
        // it never merges with an active account of the same name.
        if a.deleted && !own.contains_key(&a.id) {
            continue;
        }
        let mut path: Vec<Segment> = a.name.split(':').map(|s| (s.to_string(), None)).collect();
        if a.deleted
            && let Some(last) = path.last_mut()
        {
            last.0.push_str(" (deleted)");
            last.1 = Some(a.id.clone());
        }
        for i in 1..path.len() {
            nodes.entry(path[..i].to_vec()).or_insert_with(blank);
        }
        let node = nodes.entry(path).or_insert_with(blank);
        node.account = Some((a.id.clone(), a.archived));
        if let Some(acc) = own.get(&a.id) {
            node.own.merge(acc);
        }
    }
    // Children before parents, as the account tree does: each subtree's total
    // is its own amounts plus the sum of its children's totals.
    let mut keys: Vec<Vec<Segment>> = nodes.keys().cloned().collect();
    keys.sort_by_key(|k| std::cmp::Reverse(k.len()));
    for key in &keys {
        let node = nodes.get_mut(key).expect("key from map");
        let mut total = node.own.clone();
        total.merge(&node.children);
        node.total = total.clone();
        if key.len() > 1 {
            nodes
                .get_mut(&key[..key.len() - 1])
                .expect("prefixes exist")
                .children
                .merge(&total);
        }
    }
    nodes
}

/// A section's total in ledger signs: the sum of its roots' totals.
fn section_acc(kind: SectionKind, accounts: &[Account], own: &HashMap<String, Acc>) -> Acc {
    let mut total = Acc::default();
    for (key, node) in hierarchy(kind, accounts, own) {
        if key.len() == 1 {
            total.merge(&node.total);
        }
    }
    total
}

fn section(
    kind: SectionKind,
    accounts: &[Account],
    own: &HashMap<String, Acc>,
    mut valuer: Option<&mut Valuer<'_>>,
) -> Built {
    let nodes = hierarchy(kind, accounts, own);
    let mut acc = Acc::default();
    for (key, node) in &nodes {
        if key.len() == 1 {
            acc.merge(&node.total);
        }
    }
    let mut ordered: Vec<&Vec<Segment>> = nodes.keys().collect();
    ordered.sort_by_cached_key(|k| {
        k.iter()
            .map(|(s, id)| (s.to_lowercase(), s.clone(), id.clone()))
            .collect::<Vec<_>>()
    });

    // Listed: a non-zero or flagged total, or a listed descendant. Walk in
    // reverse depth-first order; `below[d]` records whether something listed
    // was seen at depth d since the last node shallower than d.
    let negate = kind.negated();
    let mut listed = vec![false; ordered.len()];
    let mut below: Vec<bool> = Vec::new();
    for (i, key) in ordered.iter().enumerate().rev() {
        let depth = key.len() - 1;
        if below.len() < depth + 2 {
            below.resize(depth + 2, false);
        }
        let has_listed_child = below[depth + 1..].iter().any(|b| *b);
        below[depth + 1..].iter_mut().for_each(|b| *b = false);
        let total = &nodes[*key].total;
        listed[i] = has_listed_child
            || !total.totals.nonzero().is_empty()
            || total.totals.has_unavailable()
            || !total.incomplete.is_empty()
            || total.unknown;
        below[depth] |= listed[i];
    }

    let mut lines = Vec::new();
    for (i, key) in ordered.iter().enumerate() {
        if !listed[i] {
            continue;
        }
        let node = &nodes[*key];
        lines.push(ReportLine {
            name: key
                .iter()
                .map(|(s, _)| s.as_str())
                .collect::<Vec<_>>()
                .join(":"),
            segment: key.last().map(|(s, _)| s.clone()).unwrap_or_default(),
            depth: key.len() - 1,
            account_id: node.account.as_ref().map(|(id, _)| id.clone()),
            account_type: kind.account_type(),
            archived: node.account.as_ref().is_some_and(|(_, a)| *a),
            own: value(&node.own, negate, valuer.as_deref_mut()),
            total: value(&node.total, negate, valuer.as_deref_mut()),
        });
    }
    let total = value(&acc, negate, valuer);
    Built {
        section: ReportSection { kind, lines, total },
        acc,
    }
}

/// Display an accumulation, converting when a valuer is given.
fn value(acc: &Acc, negate: bool, valuer: Option<&mut Valuer<'_>>) -> ReportValue {
    let amounts: Vec<(String, Decimal)> = acc
        .totals
        .nonzero()
        .into_iter()
        .map(|(c, q)| (c, if negate { -q } else { q }))
        .collect();
    let mut v = ReportValue {
        inexact: acc.totals.unavailable(),
        incomplete: acc.incomplete.iter().cloned().collect(),
        incomplete_unknown: acc.unknown,
        ..ReportValue::default()
    };
    if let Some(valuer) = valuer {
        let mut parts = Vec::new();
        for (commodity, q) in &amounts {
            if *commodity == valuer.book.target {
                parts.push(*q);
            } else if let Some(price) = valuer.price(commodity) {
                match quantity::checked_exact_mul(*q, price) {
                    Some(product) => parts.push(product),
                    None => v.converted_inexact = true,
                }
            } else {
                v.not_converted.push((commodity.clone(), *q));
            }
        }
        v.converted = if parts.is_empty() {
            // A genuine zero converts to zero; a value whose amounts are all
            // missing or inexact has nothing converted.
            (amounts.is_empty() && !v.is_flagged()).then_some(Decimal::ZERO)
        } else {
            let sum = quantity::checked_exact_sum(&parts);
            v.converted_inexact |= sum.is_none();
            sum
        };
        v.partial = !v.not_converted.is_empty() || v.is_flagged();
    }
    v.amounts = amounts;
    v
}

// ── Prices ─────────────────────────────────────────────────────────────────────

struct PriceRow {
    date: String,
    price: Decimal,
}

/// Usable, non-deleted prices into one target, per commodity, in D1 order:
/// date, then modification instant, then id, so the last row on or before a
/// date wins. A row that can't be used (unreadable or non-positive price, a
/// malformed date, non-text columns) is skipped, so the next usable row
/// applies; it is never read as zero. A malformed `modified_at` sorts before
/// every valid instant on the same day.
struct PriceBook {
    target: String,
    rows: HashMap<String, Vec<PriceRow>>,
}

/// A price row with its D1 sort key: date, instant, id.
type KeyedPrice = (
    String,
    Option<chrono::DateTime<chrono::Utc>>,
    String,
    PriceRow,
);

impl PriceBook {
    fn load(
        conn: &Connection,
        target: Option<&str>,
        cancelled: &dyn Fn() -> bool,
    ) -> Result<Option<Self>, StorageError> {
        let Some(target) = target else {
            return Ok(None);
        };
        let mut stmt = conn.prepare(
            "SELECT commodity, price, date, modified_at, id FROM prices
             WHERE deleted = 0 AND currency = ?1",
        )?;
        let mut keyed: HashMap<String, Vec<KeyedPrice>> = HashMap::new();
        let mut query = stmt.query([target])?;
        let mut read = 0usize;
        while let Some(r) = query.next()? {
            read += 1;
            if read.is_multiple_of(4096) {
                check(cancelled)?;
            }
            let field = |i| text(r, i).ok().flatten();
            let (Some(commodity), Some(price), Some(date), Some(id)) =
                (field(0), field(1), field(2), field(4))
            else {
                continue;
            };
            let Ok(price) = quantity::parse_exact(price) else {
                continue;
            };
            if price <= Decimal::ZERO || parse_civil(date).is_err() {
                continue;
            }
            let instant = field(3)
                .and_then(|m| chrono::DateTime::parse_from_rfc3339(m).ok())
                .map(|t| t.with_timezone(&chrono::Utc));
            keyed.entry(commodity.to_string()).or_default().push((
                date.to_string(),
                instant,
                id.to_string(),
                PriceRow {
                    date: date.to_string(),
                    price,
                },
            ));
        }
        check(cancelled)?;
        let rows = keyed
            .into_iter()
            .map(|(commodity, mut v)| {
                v.sort_by(|a, b| (&a.0, a.1, &a.2).cmp(&(&b.0, b.1, &b.2)));
                (commodity, v.into_iter().map(|k| k.3).collect())
            })
            .collect();
        Ok(Some(Self {
            target: target.to_string(),
            rows,
        }))
    }
}

/// A valuer at `date`, when a target was requested.
fn valuer_at<'a>(book: Option<&'a PriceBook>, date: &str) -> Option<Valuer<'a>> {
    book.map(|book| Valuer {
        book,
        date: date.to_string(),
        used: BTreeMap::new(),
    })
}

struct Valuer<'a> {
    book: &'a PriceBook,
    date: String,
    used: BTreeMap<String, Valuation>,
}

impl Valuer<'_> {
    fn price(&mut self, commodity: &str) -> Option<Decimal> {
        let rows = self.book.rows.get(commodity)?;
        let idx = rows.partition_point(|r| r.date.as_str() <= self.date.as_str());
        let row = rows.get(idx.checked_sub(1)?)?;
        self.used
            .entry(commodity.to_string())
            .or_insert_with(|| Valuation {
                commodity: commodity.to_string(),
                target: self.book.target.clone(),
                price: row.price,
                price_date: row.date.clone(),
            });
        Some(row.price)
    }

    fn into_valuations(self) -> Vec<Valuation> {
        self.used.into_values().collect()
    }
}

// ── Input ──────────────────────────────────────────────────────────────────────

/// One read transaction for the whole report, so accounts, prices and
/// postings describe the same state. A caller already inside a transaction
/// keeps it (its reads are already consistent).
fn read_snapshot(conn: &Connection) -> Result<Option<rusqlite::Transaction<'_>>, StorageError> {
    Ok(if conn.is_autocommit() {
        Some(conn.unchecked_transaction()?)
    } else {
        None
    })
}

/// Every account, soft-deleted ones included: postings of live transactions
/// may still reference them (see [`hierarchy`]).
fn all_accounts(conn: &Connection) -> Result<Vec<Account>, StorageError> {
    accounts::list_accounts(
        conn,
        &ListOptions {
            include_deleted: true,
        },
    )
}

/// A civil `YYYY-MM-DD` date naming a real day.
fn parse_civil(date: &str) -> Result<NaiveDate, StorageError> {
    let shaped = date.len() == 10
        && date.bytes().enumerate().all(|(i, b)| match i {
            4 | 7 => b == b'-',
            _ => b.is_ascii_digit(),
        });
    shaped
        .then(|| NaiveDate::parse_from_str(date, "%Y-%m-%d").ok())
        .flatten()
        .ok_or_else(|| {
            StorageError::InvalidInput(format!(
                "invalid date: {date} (expected a calendar date as YYYY-MM-DD)"
            ))
        })
}

fn check_range(begin: &str, end: &str) -> Result<(), StorageError> {
    if parse_civil(begin)? > parse_civil(end)? {
        return Err(StorageError::InvalidInput(
            "the start date is after the end date".into(),
        ));
    }
    Ok(())
}

fn validate_target(target: Option<&str>) -> Result<(), StorageError> {
    target.map_or(Ok(()), commodities::validate_symbol)
}

/// Interval ends within `begin..=end`, then `end` itself if it isn't one.
fn points(
    begin: NaiveDate,
    end: NaiveDate,
    interval: Interval,
) -> Result<Vec<String>, StorageError> {
    let months = match interval {
        Interval::Month => 1,
        Interval::Quarter => 3,
        Interval::Year => 12,
    };
    // The first interval end on or after `begin`.
    let index = begin.year() * 12 + i32::try_from(begin.month0()).unwrap_or(0);
    let mut period = index - index.rem_euclid(months) + months - 1;
    let mut out = Vec::new();
    loop {
        let (year, month0) = (period.div_euclid(12), period.rem_euclid(12));
        let Some(last) = month_end(year, u32::try_from(month0).unwrap_or(0) + 1) else {
            break;
        };
        if last > end {
            break;
        }
        out.push(last);
        if out.len() > MAX_POINTS {
            return Err(too_many());
        }
        period += months;
    }
    if out.last() != Some(&end) {
        out.push(end);
    }
    if out.len() > MAX_POINTS {
        return Err(too_many());
    }
    Ok(out
        .iter()
        .map(|d| d.format("%Y-%m-%d").to_string())
        .collect())
}

fn too_many() -> StorageError {
    StorageError::InvalidInput(format!(
        "a net worth series may have at most {MAX_POINTS} points"
    ))
}

fn month_end(year: i32, month: u32) -> Option<NaiveDate> {
    let (ny, nm) = if month == 12 {
        (year + 1, 1)
    } else {
        (year, month + 1)
    };
    NaiveDate::from_ymd_opt(ny, nm, 1)?.pred_opt()
}

#[cfg(test)]
mod tests;
