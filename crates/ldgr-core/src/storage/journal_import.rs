//! hledger journal import (release-alpha R-09).
//!
//! Two phases. [`plan`] reads the vault and a parsed [`Journal`] and works out
//! everything the import would do — accounts to create or reuse, commodity
//! definitions, prices, transactions — checking every rule on the way and
//! collecting each problem as a line-numbered [`JournalIssue`] instead of
//! stopping at the first. [`apply_in`] then writes an issue-free plan inside the
//! caller's SQL transaction, so a failure anywhere leaves accounts, commodities,
//! prices, transactions and the sync outbox unchanged.
//!
//! Rules (see `docs/journal-subset.md`):
//! - Account names start with one of the five roots in any capitalization
//!   (normalized: `assets:bank` → `Assets:bank`) and follow the R-04 name rules.
//!   A name matching an existing account ignoring case reuses it; posting to an
//!   archived account is an issue.
//! - Every transaction balances per commodity (at most one amount inferred).
//! - Balance assertions are checked in import order: for account A alone (not
//!   its sub-accounts) in commodity C, the vault's postings to A dated on or
//!   before the transaction's date, then the journal's transactions in (date,
//!   file order), each posting added before its own assertion is checked.
//! - Commodity directives define the symbol (precision from the directive's
//!   sample amount, else the most decimals the journal uses for it, else 2); a
//!   symbol already defined keeps its definition.
//! - Price directives add a price unless the vault already has the same value
//!   for that pair and date; a different value is an issue.
//!
//! Issues are fixed text (release-alpha N-12): no amounts, names or source
//! text. Assertion expected and actual amounts are returned separately in
//! [`AssertionFailure`], for the preview only.

use std::collections::{HashMap, HashSet};

use rust_decimal::Decimal;
use sha2::{Digest, Sha256};

use crate::accounting::balancing::{self, PostingAmount};
use crate::accounting::quantity::{self, MAX_DISPLAY_PLACES};
use crate::accounting::types::{Amount, Journal, Status as JournalStatus};

use super::accounts::{self, AccountType, ListOptions, NewAccount, ROOT_ACCOUNTS};
use super::commodities;
use super::error::StorageError;
use super::prices::{self, NewPrice};
use super::sync::{self, SyncContext};
use super::transactions::{self, NewPosting, NewTransaction, TransactionStatus};

/// A problem that stops the import, at a 1-based line of the journal.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct JournalIssue {
    pub line: usize,
    /// Fixed text, never containing journal content.
    pub message: String,
}

impl std::fmt::Display for JournalIssue {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "line {}: {}", self.line, self.message)
    }
}

/// A balance assertion that doesn't hold: for the preview only.
#[derive(Clone, PartialEq, Eq)]
pub struct AssertionFailure {
    pub line: usize,
    pub account: String,
    /// `""` for amounts without a commodity.
    pub commodity: String,
    pub expected: Decimal,
    pub actual: Decimal,
}

impl std::fmt::Debug for AssertionFailure {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("AssertionFailure")
            .field("line", &self.line)
            .finish_non_exhaustive()
    }
}

/// An account the journal refers to.
#[derive(Clone, PartialEq, Eq)]
pub struct PlannedAccount {
    /// The name it will have (an existing account's name when reused).
    pub name: String,
    pub account_type: AccountType,
    /// Where the journal first names it.
    pub line: usize,
    /// The existing account reused, if any.
    pub existing_id: Option<String>,
    /// Other spellings in the journal (case or root normalization).
    pub spellings: Vec<String>,
}

/// A `commodity` directive's effect.
#[derive(Clone, PartialEq, Eq)]
pub struct PlannedCommodity {
    pub symbol: String,
    pub precision: u32,
    pub line: usize,
    /// Already defined in the vault: its definition is kept.
    pub kept: bool,
}

/// A `P` directive's effect.
#[derive(Clone, PartialEq, Eq)]
pub struct PlannedPrice {
    pub line: usize,
    pub commodity: String,
    pub currency: String,
    pub price: Decimal,
    pub date: String,
    /// The vault already has this price: nothing to write.
    pub existing: bool,
}

#[derive(Clone, PartialEq, Eq)]
struct PlannedPosting {
    /// The account's key (see [`account_key`]).
    key: String,
    quantity: Option<Decimal>,
    commodity: Option<String>,
    assertion: Option<Amount>,
    /// The posting's line in the journal (its assertion is reported there).
    line: usize,
}

#[derive(Clone, PartialEq, Eq)]
struct PlannedTransaction {
    line: usize,
    date: String,
    status: TransactionStatus,
    code: Option<String>,
    description: String,
    comment: Option<String>,
    tags: Vec<crate::accounting::tags::Tag>,
    postings: Vec<PlannedPosting>,
}

/// Everything an import would do, and what stops it.
#[derive(Clone, Default)]
pub struct JournalPlan {
    pub issues: Vec<JournalIssue>,
    pub assertion_failures: Vec<AssertionFailure>,
    /// Accounts the journal names, in order of first appearance.
    pub accounts: Vec<PlannedAccount>,
    pub commodities: Vec<PlannedCommodity>,
    pub prices: Vec<PlannedPrice>,
    pub assertions_checked: u32,
    /// Journal transactions that match ones already in the vault (a warning).
    pub likely_duplicates: u32,
    pub first_date: Option<String>,
    pub last_date: Option<String>,
    transactions: Vec<PlannedTransaction>,
    /// Account key → index in `accounts`.
    account_index: HashMap<String, usize>,
}

impl std::fmt::Debug for JournalPlan {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("JournalPlan")
            .field("issues", &self.issues.len())
            .field("accounts", &self.accounts.len())
            .field("transactions", &self.transactions.len())
            .finish_non_exhaustive()
    }
}

/// What an import did.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ImportSummary {
    pub accounts_created: u32,
    pub transactions_imported: u32,
    pub commodities_defined: u32,
    pub prices_added: u32,
}

/// Why an import didn't happen.
#[derive(Debug)]
pub enum JournalImportError {
    /// The journal can't be imported as it is.
    Issues(Vec<JournalIssue>),
    /// The vault couldn't be read or written.
    Storage(StorageError),
}

impl From<StorageError> for JournalImportError {
    fn from(e: StorageError) -> Self {
        Self::Storage(e)
    }
}

impl JournalPlan {
    /// A plan that only reports `issues` (for a journal that didn't parse).
    pub fn from_issues(issues: Vec<JournalIssue>) -> Self {
        Self {
            issues,
            ..Self::default()
        }
    }

    /// Transactions the import would add.
    pub fn transaction_count(&self) -> usize {
        self.transactions.len()
    }

    /// Accounts the import would create.
    pub fn new_accounts(&self) -> impl Iterator<Item = &PlannedAccount> {
        self.accounts.iter().filter(|a| a.existing_id.is_none())
    }

    /// Whether it can be imported: no issues and something to write.
    pub fn is_importable(&self) -> bool {
        self.issues.is_empty()
            && (!self.transactions.is_empty()
                || self.new_accounts().next().is_some()
                || self.commodities.iter().any(|c| !c.kept)
                || self.prices.iter().any(|p| !p.existing))
    }

    /// A digest of every decision, for binding a commit to its preview.
    pub fn digest(&self) -> [u8; 32] {
        let mut h = Sha256::new();
        let mut field = |bytes: &[u8]| {
            h.update((bytes.len() as u64).to_le_bytes());
            h.update(bytes);
        };
        field(b"ldgr-journal-plan-v1");
        for i in &self.issues {
            field(i.to_string().as_bytes());
        }
        for a in &self.accounts {
            field(a.name.as_bytes());
            field(format!("{:?}", a.account_type).as_bytes());
            field(a.existing_id.as_deref().unwrap_or("new").as_bytes());
            for s in &a.spellings {
                field(s.as_bytes());
            }
        }
        for c in &self.commodities {
            field(format!("{}|{}|{}", c.symbol, c.precision, c.kept).as_bytes());
        }
        for p in &self.prices {
            field(format!("{}|{}", p.line, p.existing).as_bytes());
        }
        field(
            format!(
                "{}|{}|{}",
                self.transactions.len(),
                self.assertions_checked,
                self.likely_duplicates
            )
            .as_bytes(),
        );
        h.finalize().into()
    }
}

/// The issues a parse produced.
pub fn parse_issues(errors: &[crate::accounting::parser::ParseError]) -> Vec<JournalIssue> {
    errors
        .iter()
        .map(|e| JournalIssue {
            line: e.line,
            message: e.message.clone(),
        })
        .collect()
}

fn issue(plan: &mut JournalPlan, line: usize, message: impl Into<String>) {
    plan.issues.push(JournalIssue {
        line,
        message: message.into(),
    });
}

/// The name with its root in canonical case, and the root's type; `None` when
/// the first segment isn't one of the five roots in any capitalization.
fn normalize_root(name: &str) -> Option<(String, AccountType)> {
    let (root, rest) = name
        .split_once(':')
        .map_or((name, None), |(r, s)| (r, Some(s)));
    let (canonical, account_type) = ROOT_ACCOUNTS
        .iter()
        .find(|(r, _)| r.eq_ignore_ascii_case(root))?;
    Some((
        rest.map_or_else(|| (*canonical).to_string(), |s| format!("{canonical}:{s}")),
        *account_type,
    ))
}

/// Accounts are the same when their names are equal ignoring ASCII case, as
/// SQLite's `lower()` (used by the vault's uniqueness check) compares them.
fn account_key(name: &str) -> String {
    name.to_ascii_lowercase()
}

/// Work out what importing `journal` would do. Reads only.
///
/// # Errors
///
/// [`StorageError`] when the vault can't be read.
pub fn plan(conn: &rusqlite::Connection, journal: &Journal) -> Result<JournalPlan, StorageError> {
    let mut plan = JournalPlan::default();
    plan_accounts(conn, journal, &mut plan)?;
    plan_transactions(journal, &mut plan);
    plan_commodities(conn, journal, &mut plan)?;
    plan_prices(conn, journal, &mut plan)?;
    check_assertions(conn, &mut plan)?;
    count_duplicates(conn, &mut plan)?;
    plan.issues.sort_by_key(|i| i.line);
    Ok(plan)
}

fn plan_accounts(
    conn: &rusqlite::Connection,
    journal: &Journal,
    plan: &mut JournalPlan,
) -> Result<(), StorageError> {
    let mut existing: HashMap<String, Vec<accounts::Account>> = HashMap::new();
    for a in accounts::list_accounts(conn, &ListOptions::default())? {
        existing.entry(account_key(&a.name)).or_default().push(a);
    }
    // Every reference in line order: (name, line, posts to it).
    let mut refs: Vec<(&str, usize, bool)> = journal
        .account_declarations
        .iter()
        .map(|d| (d.name.as_str(), d.source_line, false))
        .collect();
    for t in &journal.transactions {
        for p in &t.postings {
            refs.push((p.account.as_str(), p.source_line.max(t.source_line), true));
        }
    }
    refs.sort_by_key(|r| r.1);

    let mut refused: HashSet<String> = HashSet::new();
    let mut archived_reported: HashSet<String> = HashSet::new();
    for (raw, line, posts) in refs {
        let Some((name, account_type)) = normalize_root(raw) else {
            if refused.insert(account_key(raw)) {
                issue(
                    plan,
                    line,
                    "account names must start with Assets, Liabilities, Equity, Income or Expenses",
                );
            }
            continue;
        };
        let key = account_key(&name);
        if refused.contains(&key) {
            continue;
        }
        if let Some(&i) = plan.account_index.get(&key) {
            let planned = &mut plan.accounts[i];
            if raw != planned.name && !planned.spellings.iter().any(|s| s == raw) {
                planned.spellings.push(raw.to_string());
            }
            if posts {
                check_archived(conn, plan, &key, line, &mut archived_reported)?;
            }
            continue;
        }
        if let Err(e) = accounts::validate_account_name(&name, account_type) {
            refused.insert(key);
            issue(plan, line, storage_message(&e));
            continue;
        }
        let planned = match existing.get(&key).map(Vec::as_slice) {
            Some([one]) => {
                if one.account_type != account_type {
                    refused.insert(key);
                    issue(
                        plan,
                        line,
                        "an existing account with this name has a different type",
                    );
                    continue;
                }
                PlannedAccount {
                    name: one.name.clone(),
                    account_type,
                    line,
                    existing_id: Some(one.id.clone()),
                    spellings: (raw != one.name)
                        .then(|| raw.to_string())
                        .into_iter()
                        .collect(),
                }
            }
            Some(_) => {
                refused.insert(key);
                issue(
                    plan,
                    line,
                    "two existing accounts have this name ignoring case; rename one first",
                );
                continue;
            }
            None => PlannedAccount {
                spellings: (raw != name).then(|| raw.to_string()).into_iter().collect(),
                name,
                account_type,
                line,
                existing_id: None,
            },
        };
        plan.account_index.insert(key.clone(), plan.accounts.len());
        plan.accounts.push(planned);
        if posts {
            check_archived(conn, plan, &key, line, &mut archived_reported)?;
        }
    }
    Ok(())
}

fn check_archived(
    conn: &rusqlite::Connection,
    plan: &mut JournalPlan,
    key: &str,
    line: usize,
    reported: &mut HashSet<String>,
) -> Result<(), StorageError> {
    let Some(id) = plan
        .account_index
        .get(key)
        .and_then(|&i| plan.accounts[i].existing_id.clone())
    else {
        return Ok(());
    };
    if accounts::account_archived(conn, &id)? == Some(true) && reported.insert(key.to_string()) {
        issue(
            plan,
            line,
            "the account is archived; restore it to import into it",
        );
    }
    Ok(())
}

fn plan_transactions(journal: &Journal, plan: &mut JournalPlan) {
    for t in &journal.transactions {
        let mut postings = Vec::with_capacity(t.postings.len());
        let mut usable = true;
        for p in &t.postings {
            let key = normalize_root(&p.account)
                .map_or_else(|| account_key(&p.account), |(name, _)| account_key(&name));
            if !plan.account_index.contains_key(&key) {
                usable = false;
            }
            postings.push(PlannedPosting {
                key,
                quantity: p.amount.as_ref().map(|a| a.quantity),
                commodity: p
                    .amount
                    .as_ref()
                    .map(|a| a.commodity.clone())
                    .filter(|c| !c.is_empty()),
                assertion: p.balance_assertion.clone(),
                line: if p.source_line == 0 {
                    t.source_line
                } else {
                    p.source_line
                },
            });
        }
        let amounts: Vec<PostingAmount<'_>> = postings
            .iter()
            .map(|p| PostingAmount {
                quantity: p.quantity,
                commodity: p.commodity.as_deref().unwrap_or(""),
            })
            .collect();
        // A refused account was reported already; balance is checked on the rest.
        if !usable {
            continue;
        }
        if let Err(e) = balancing::check_balanced(&amounts) {
            issue(plan, t.source_line, e.to_string());
            continue;
        }
        // The comment becomes a note and structured tags when nothing is lost
        // (release-alpha R-05); otherwise it's kept whole as the note.
        let (comment, tags) = match t
            .comment
            .as_deref()
            .map(crate::accounting::tags::split_comment)
        {
            Some(Some((note, tags))) => (note, tags),
            Some(None) => (t.comment.clone(), Vec::new()),
            None => (None, Vec::new()),
        };
        plan.first_date = Some(
            plan.first_date
                .take()
                .map_or(t.date.clone(), |d| d.min(t.date.clone())),
        );
        plan.last_date = Some(
            plan.last_date
                .take()
                .map_or(t.date.clone(), |d| d.max(t.date.clone())),
        );
        plan.transactions.push(PlannedTransaction {
            line: t.source_line,
            date: t.date.clone(),
            status: match t.status {
                JournalStatus::Unmarked => TransactionStatus::Unmarked,
                JournalStatus::Pending => TransactionStatus::Pending,
                JournalStatus::Cleared => TransactionStatus::Cleared,
            },
            code: t.code.clone(),
            description: t.description.clone(),
            comment,
            tags,
            postings,
        });
    }
}

fn plan_commodities(
    conn: &rusqlite::Connection,
    journal: &Journal,
    plan: &mut JournalPlan,
) -> Result<(), StorageError> {
    // The most decimal places the journal writes for each symbol.
    let mut used: HashMap<&str, u32> = HashMap::new();
    let amounts = journal
        .transactions
        .iter()
        .flat_map(|t| &t.postings)
        .flat_map(|p| p.amount.iter().chain(p.balance_assertion.iter()))
        .chain(journal.price_directives.iter().map(|p| &p.price));
    for a in amounts {
        let entry = used.entry(a.commodity.as_str()).or_insert(0);
        *entry = (*entry).max(a.quantity.scale());
    }
    let mut seen: HashMap<String, u32> = HashMap::new();
    for d in &journal.commodity_declarations {
        if let Err(e) = commodities::validate_symbol(&d.symbol) {
            issue(plan, d.source_line, storage_message(&e));
            continue;
        }
        let precision = d
            .precision
            .unwrap_or_else(|| used.get(d.symbol.as_str()).copied().unwrap_or(2))
            .min(MAX_DISPLAY_PLACES);
        match seen.get(&d.symbol) {
            Some(&p) if p == precision => continue,
            Some(_) => {
                issue(
                    plan,
                    d.source_line,
                    "this commodity is declared again with a different precision",
                );
                continue;
            }
            None => {}
        }
        seen.insert(d.symbol.clone(), precision);
        let kept = commodities::get_commodity(conn, &d.symbol)?.is_some();
        plan.commodities.push(PlannedCommodity {
            symbol: d.symbol.clone(),
            precision,
            line: d.source_line,
            kept,
        });
    }
    Ok(())
}

fn plan_prices(
    conn: &rusqlite::Connection,
    journal: &Journal,
    plan: &mut JournalPlan,
) -> Result<(), StorageError> {
    let mut in_file: HashSet<(String, String, String)> = HashSet::new();
    let mut stmt = conn.prepare(
        "SELECT price FROM prices
         WHERE deleted = 0 AND commodity = ?1 AND currency = ?2 AND date = ?3",
    )?;
    for d in &journal.price_directives {
        let currency = d.price.commodity.clone();
        if let Err(e) = prices::validate_price(&d.commodity, &currency, d.price.quantity) {
            issue(plan, d.source_line, storage_message(&e));
            continue;
        }
        if !in_file.insert((d.commodity.clone(), currency.clone(), d.date.clone())) {
            issue(
                plan,
                d.source_line,
                "the journal has another price for this pair on this date",
            );
            continue;
        }
        let stored: Vec<String> = stmt
            .query_map(rusqlite::params![d.commodity, currency, d.date], |r| {
                r.get(0)
            })?
            .collect::<Result<_, _>>()?;
        let same = |text: &String| quantity::parse_exact(text).is_ok_and(|v| v == d.price.quantity);
        if !stored.iter().all(same) {
            issue(
                plan,
                d.source_line,
                "the vault has a different price for this pair on this date",
            );
            continue;
        }
        plan.prices.push(PlannedPrice {
            line: d.source_line,
            commodity: d.commodity.clone(),
            currency,
            price: d.price.quantity,
            date: d.date.clone(),
            existing: !stored.is_empty(),
        });
    }
    Ok(())
}

/// One posting to an account in the vault: its date and resolved amount
/// (`None` when it can't be resolved).
type VaultPosting = (String, Option<(Decimal, String)>);

/// Every active posting to `account_id`, with inferred amounts resolved.
fn vault_postings(
    conn: &rusqlite::Connection,
    account_id: &str,
) -> Result<Vec<VaultPosting>, StorageError> {
    let txns: Vec<(String, String)> = conn
        .prepare(
            "SELECT DISTINCT t.id, t.date FROM transactions t
             JOIN postings p ON p.transaction_id = t.id
             WHERE t.deleted = 0 AND p.account_id = ?1",
        )?
        .query_map([account_id], |r| Ok((r.get(0)?, r.get(1)?)))?
        .collect::<Result<_, _>>()?;
    let mut postings_of = conn.prepare(
        "SELECT account_id, amount_quantity, amount_commodity FROM postings
         WHERE transaction_id = ?1 ORDER BY posting_order",
    )?;
    let mut out = Vec::new();
    for (id, date) in txns {
        let rows: Vec<(String, Option<String>, Option<String>)> = postings_of
            .query_map([&id], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))?
            .collect::<Result<_, _>>()?;
        let mut readable = true;
        let quantities: Vec<Option<Decimal>> = rows
            .iter()
            .map(|(_, q, _)| match q.as_deref().map(quantity::parse_exact) {
                Some(Ok(v)) => Some(v),
                Some(Err(_)) => {
                    readable = false;
                    None
                }
                None => None,
            })
            .collect();
        let amounts: Vec<PostingAmount<'_>> = rows
            .iter()
            .zip(&quantities)
            .map(|((_, _, c), q)| PostingAmount {
                quantity: *q,
                commodity: c.as_deref().unwrap_or(""),
            })
            .collect();
        let resolved = balancing::resolve_lenient(&amounts);
        for ((account, _, _), r) in rows.iter().zip(resolved) {
            if account == account_id {
                let value = r.filter(|_| readable).map(|r| (r.quantity, r.commodity));
                out.push((date.clone(), value));
            }
        }
    }
    Ok(out)
}

fn check_assertions(
    conn: &rusqlite::Connection,
    plan: &mut JournalPlan,
) -> Result<(), StorageError> {
    if !plan
        .transactions
        .iter()
        .any(|t| t.postings.iter().any(|p| p.assertion.is_some()))
    {
        return Ok(());
    }
    let mut vault: HashMap<String, Vec<VaultPosting>> = HashMap::new();
    let mut order: Vec<usize> = (0..plan.transactions.len()).collect();
    order.sort_by(|&a, &b| {
        plan.transactions[a]
            .date
            .cmp(&plan.transactions[b].date)
            .then(a.cmp(&b))
    });
    // Journal running sums per (account key, commodity); `None` once inexact.
    let mut running: HashMap<(String, String), Option<Decimal>> = HashMap::new();
    let mut failures = Vec::new();
    let mut issues = Vec::new();
    let mut checked = 0u32;
    for i in order {
        let t = &plan.transactions[i];
        let amounts: Vec<PostingAmount<'_>> = t
            .postings
            .iter()
            .map(|p| PostingAmount {
                quantity: p.quantity,
                commodity: p.commodity.as_deref().unwrap_or(""),
            })
            .collect();
        let Ok(resolved) = balancing::check_balanced(&amounts) else {
            continue;
        };
        for (p, r) in t.postings.iter().zip(&resolved) {
            let slot = running
                .entry((p.key.clone(), r.commodity.clone()))
                .or_insert(Some(Decimal::ZERO));
            *slot = slot.and_then(|sum| quantity::checked_exact_add(sum, r.quantity));
            let Some(assertion) = &p.assertion else {
                continue;
            };
            checked += 1;
            let line = p.line;
            let account = &plan.accounts[plan.account_index[&p.key]];
            let journal_sum = running
                .get(&(p.key.clone(), assertion.commodity.clone()))
                .copied()
                .unwrap_or(Some(Decimal::ZERO));
            let vault_sum = match &account.existing_id {
                None => Some(Decimal::ZERO),
                Some(id) => {
                    if !vault.contains_key(id) {
                        vault.insert(id.clone(), vault_postings(conn, id)?);
                    }
                    sum_until(&vault[id], &t.date, &assertion.commodity)
                }
            };
            let actual = vault_sum
                .zip(journal_sum)
                .and_then(|(a, b)| quantity::checked_exact_add(a, b));
            match actual {
                None => issues.push(JournalIssue {
                    line,
                    message: "can't check this balance assertion: the account's amounts can't be totalled exactly".into(),
                }),
                Some(actual) if actual != assertion.quantity => {
                    issues.push(JournalIssue {
                        line,
                        message: "balance assertion failed".into(),
                    });
                    failures.push(AssertionFailure {
                        line,
                        account: account.name.clone(),
                        commodity: assertion.commodity.clone(),
                        expected: assertion.quantity,
                        actual,
                    });
                }
                Some(_) => {}
            }
        }
    }
    plan.assertions_checked = checked;
    plan.issues.extend(issues);
    plan.assertion_failures = failures;
    Ok(())
}

/// The vault's postings in `commodity` dated on or before `date`; `None` when
/// one of them (in any commodity) can't be resolved or the sum isn't exact.
fn sum_until(postings: &[VaultPosting], date: &str, commodity: &str) -> Option<Decimal> {
    let mut sum = Decimal::ZERO;
    for (d, value) in postings {
        if d.as_str() > date {
            continue;
        }
        let (q, c) = value.as_ref()?;
        if c == commodity {
            sum = quantity::checked_exact_add(sum, *q)?;
        }
    }
    Some(sum)
}

/// A transaction's identity for the duplicate warning: date, description and
/// its postings (account id, amount, commodity) in a canonical order.
type Signature = (String, String, Vec<(String, String, String)>);

fn count_duplicates(
    conn: &rusqlite::Connection,
    plan: &mut JournalPlan,
) -> Result<(), StorageError> {
    let (Some(first), Some(last)) = (plan.first_date.clone(), plan.last_date.clone()) else {
        return Ok(());
    };
    let mut existing: HashMap<Signature, u32> = HashMap::new();
    let headers: Vec<(String, String, String)> = conn
        .prepare(
            "SELECT id, date, description FROM transactions
             WHERE deleted = 0 AND date >= ?1 AND date <= ?2",
        )?
        .query_map([&first, &last], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))?
        .collect::<Result<_, _>>()?;
    let mut postings_of = conn.prepare(
        "SELECT account_id, amount_quantity, amount_commodity FROM postings
         WHERE transaction_id = ?1 ORDER BY posting_order",
    )?;
    for (id, date, description) in headers {
        let rows: Vec<(String, Option<String>, Option<String>)> = postings_of
            .query_map([&id], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))?
            .collect::<Result<_, _>>()?;
        let quantities: Option<Vec<Option<Decimal>>> = rows
            .iter()
            .map(|(_, q, _)| q.as_deref().map(quantity::parse_exact).transpose().ok())
            .collect();
        let Some(quantities) = quantities else {
            continue;
        };
        let amounts: Vec<PostingAmount<'_>> = rows
            .iter()
            .zip(&quantities)
            .map(|((_, _, c), q)| PostingAmount {
                quantity: *q,
                commodity: c.as_deref().unwrap_or(""),
            })
            .collect();
        let Ok(resolved) = balancing::resolve(&amounts) else {
            continue;
        };
        let mut legs: Vec<(String, String, String)> = rows
            .iter()
            .zip(resolved)
            .map(|((a, _, _), r)| (a.clone(), r.quantity.normalize().to_string(), r.commodity))
            .collect();
        legs.sort();
        *existing.entry((date, description, legs)).or_insert(0) += 1;
    }
    let mut count = 0;
    for t in &plan.transactions {
        let amounts: Vec<PostingAmount<'_>> = t
            .postings
            .iter()
            .map(|p| PostingAmount {
                quantity: p.quantity,
                commodity: p.commodity.as_deref().unwrap_or(""),
            })
            .collect();
        let Ok(resolved) = balancing::resolve(&amounts) else {
            continue;
        };
        let mut legs = Vec::with_capacity(resolved.len());
        let mut known = true;
        for (p, r) in t.postings.iter().zip(resolved) {
            match &plan.accounts[plan.account_index[&p.key]].existing_id {
                Some(id) => {
                    legs.push((id.clone(), r.quantity.normalize().to_string(), r.commodity));
                }
                None => known = false,
            }
        }
        if !known {
            continue;
        }
        legs.sort();
        if let Some(n) = existing.get_mut(&(t.date.clone(), t.description.clone(), legs))
            && *n > 0
        {
            *n -= 1;
            count += 1;
        }
    }
    plan.likely_duplicates = count;
    Ok(())
}

/// A storage error's message for an issue: its fixed text (the vault's rule
/// messages never repeat the input).
fn storage_message(e: &StorageError) -> String {
    match e {
        StorageError::InvalidInput(m) | StorageError::Conflict(m) | StorageError::NotFound(m) => {
            m.clone()
        }
        StorageError::ConstraintViolation(_)
        | StorageError::Database(_)
        | StorageError::Migration(_) => "the vault refused this line".into(),
    }
}

/// Write an issue-free plan inside the caller's SQL transaction.
///
/// # Errors
///
/// [`JournalImportError::Issues`] if the plan has issues;
/// [`JournalImportError::Storage`] on a write failure (the caller rolls back).
pub fn apply_in(
    db_tx: &rusqlite::Transaction<'_>,
    plan: &JournalPlan,
) -> Result<ImportSummary, JournalImportError> {
    if !plan.issues.is_empty() {
        return Err(JournalImportError::Issues(plan.issues.clone()));
    }
    let mut summary = ImportSummary::default();
    for c in plan.commodities.iter().filter(|c| !c.kept) {
        commodities::define_commodity_with_sync_in(
            db_tx,
            &c.symbol,
            None,
            c.precision,
            &next_context(db_tx)?,
        )?;
        summary.commodities_defined += 1;
    }
    let mut ids: HashMap<String, String> = HashMap::new();
    for (key, &i) in &plan.account_index {
        if let Some(id) = &plan.accounts[i].existing_id {
            ids.insert(key.clone(), id.clone());
        }
    }
    let mut new_accounts: Vec<(&String, &PlannedAccount)> = plan
        .account_index
        .iter()
        .map(|(k, &i)| (k, &plan.accounts[i]))
        .filter(|(_, a)| a.existing_id.is_none())
        .collect();
    new_accounts.sort_by_key(|(_, a)| a.line);
    for (key, a) in new_accounts {
        accounts::ensure_account_name_free(db_tx, &a.name, None)?;
        let created = accounts::create_account_with_sync_in(
            db_tx,
            &NewAccount {
                name: a.name.clone(),
                account_type: a.account_type,
                commodity: None,
                parent_id: None,
                note: None,
            },
            &next_context(db_tx)?,
        )?;
        ids.insert(key.clone(), created.id);
        summary.accounts_created += 1;
    }
    for p in plan.prices.iter().filter(|p| !p.existing) {
        prices::create_price_with_sync_in(
            db_tx,
            &NewPrice {
                commodity: p.commodity.clone(),
                currency: p.currency.clone(),
                price: p.price,
                date: p.date.clone(),
                source: Some("journal".into()),
            },
            &next_context(db_tx)?,
        )?;
        summary.prices_added += 1;
    }
    for t in &plan.transactions {
        let postings = t
            .postings
            .iter()
            .map(|p| NewPosting {
                account_id: ids[&p.key].clone(),
                amount_quantity: p.quantity.map(|q| q.to_string()),
                amount_commodity: p.commodity.clone(),
                balance_assertion_quantity: p.assertion.as_ref().map(|a| a.quantity.to_string()),
                balance_assertion_commodity: p
                    .assertion
                    .as_ref()
                    .map(|a| a.commodity.clone())
                    .filter(|c| !c.is_empty()),
            })
            .collect();
        transactions::create_transaction_with_sync_in(
            db_tx,
            &NewTransaction {
                date: t.date.clone(),
                status: t.status,
                code: t.code.clone(),
                description: t.description.clone(),
                comment: t.comment.clone(),
                postings,
                tags: t.tags.clone(),
            },
            &next_context(db_tx)?,
        )?;
        summary.transactions_imported += 1;
    }
    Ok(summary)
}

/// Plan and apply `journal` inside the caller's transaction.
///
/// # Errors
///
/// As [`plan`] and [`apply_in`].
pub fn import_journal_in(
    db_tx: &rusqlite::Transaction<'_>,
    journal: &Journal,
) -> Result<ImportSummary, JournalImportError> {
    let plan = plan(db_tx, journal)?;
    apply_in(db_tx, &plan)
}

/// Plan and apply `journal` in its own SQL transaction: all or nothing.
///
/// # Errors
///
/// As [`import_journal_in`].
pub fn import_journal(
    conn: &rusqlite::Connection,
    journal: &Journal,
) -> Result<ImportSummary, JournalImportError> {
    let db_tx = conn.unchecked_transaction().map_err(StorageError::from)?;
    let summary = import_journal_in(&db_tx, journal)?;
    db_tx.commit().map_err(StorageError::from)?;
    Ok(summary)
}

fn next_context(conn: &rusqlite::Connection) -> Result<SyncContext, StorageError> {
    Ok(SyncContext {
        device_id: sync::device_id(conn)?,
        lamport_clock: sync::tick_lamport(conn)?,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::accounting::parser::parse_journal;
    use crate::storage::schema;

    fn test_conn() -> rusqlite::Connection {
        let mut conn = rusqlite::Connection::open_in_memory().unwrap();
        schema::initialize(&mut conn).unwrap();
        conn
    }

    #[test]
    fn imports_transactions_and_creates_accounts() {
        let conn = test_conn();
        let journal = parse_journal(
            "2024-01-01 Opening\n    Assets:Checking   $100.00\n    Equity:Opening\n\n\
             2024-01-02 * Coffee\n    Expenses:Food    $4.50\n    Assets:Checking\n",
        )
        .unwrap();

        let summary = import_journal(&conn, &journal).unwrap();
        assert_eq!(summary.transactions_imported, 2);
        // Assets:Checking, Equity:Opening, Expenses:Food = 3 unique accounts.
        assert_eq!(summary.accounts_created, 3);

        let accts = accounts::list_accounts(&conn, &ListOptions::default()).unwrap();
        assert_eq!(accts.len(), 3);

        let txns = transactions::list_transactions(&conn, &ListOptions::default()).unwrap();
        assert_eq!(txns.len(), 2);

        // Postings reference account ids, not names.
        let checking = accts.iter().find(|a| a.name == "Assets:Checking").unwrap();
        let opening = txns.iter().find(|t| t.description == "Opening").unwrap();
        assert!(opening.postings.iter().any(|p| p.account_id == checking.id));
    }

    #[test]
    fn reuses_existing_accounts() {
        let conn = test_conn();
        // Pre-create one of the accounts the journal references.
        let ctx = next_context(&conn).unwrap();
        accounts::create_account_with_sync(
            &conn,
            &NewAccount {
                name: "Assets:Checking".to_string(),
                account_type: AccountType::Asset,
                commodity: None,
                parent_id: None,
                note: None,
            },
            &ctx,
        )
        .unwrap();

        let journal =
            parse_journal("2024-01-02 Coffee\n    Expenses:Food    $4.50\n    Assets:Checking\n")
                .unwrap();

        let summary = import_journal(&conn, &journal).unwrap();
        // Only Expenses:Food is new; Assets:Checking is reused.
        assert_eq!(summary.accounts_created, 1);
        assert_eq!(summary.transactions_imported, 1);
        assert_eq!(
            accounts::list_accounts(&conn, &ListOptions::default())
                .unwrap()
                .len(),
            2
        );
    }

    #[test]
    fn creates_declared_but_unused_accounts() {
        let conn = test_conn();
        let journal = parse_journal("account Assets:Savings\n").unwrap();
        let summary = import_journal(&conn, &journal).unwrap();
        assert_eq!(summary.accounts_created, 1);
        assert_eq!(summary.transactions_imported, 0);
    }

    #[test]
    fn comments_become_a_note_and_tags_only_when_nothing_is_lost() {
        use crate::accounting::tags::Tag;
        use crate::storage::accounts::ListOptions;
        use crate::storage::transactions;

        let conn = test_conn();
        let journal = parse_journal(
            "2024-01-01 Shop  ; weekly shop, trip: paris, reimbursable:\n    Expenses:Food    $4.50\n    Assets:Checking\n\n\
             2024-01-02 Lossy  ; a:1, a:2\n    Expenses:Food    $1.00\n    Assets:Checking\n",
        )
        .unwrap();
        import_journal(&conn, &journal).unwrap();
        let txns = transactions::list_transactions(&conn, &ListOptions::default()).unwrap();
        let shop = txns.iter().find(|t| t.description == "Shop").unwrap();
        assert_eq!(shop.comment.as_deref(), Some("weekly shop"));
        assert_eq!(
            shop.tags,
            vec![
                Tag {
                    key: "reimbursable".into(),
                    value: String::new()
                },
                Tag {
                    key: "trip".into(),
                    value: "paris".into()
                },
            ]
        );
        // A repeated key can't be stored as tags without losing one: the
        // comment is kept whole.
        let lossy = txns.iter().find(|t| t.description == "Lossy").unwrap();
        assert_eq!(lossy.comment.as_deref(), Some("a:1, a:2"));
        assert_eq!(lossy.tags, Vec::new());
    }

    #[test]
    fn a_composed_comment_renders_and_reimports_to_the_same_note_and_tags() {
        use crate::accounting::tags::{Tag, compose_comment, split_comment};
        use crate::export::hledger::to_hledger;

        let tags = vec![
            Tag {
                key: "project".into(),
                value: "alpha".into(),
            },
            Tag {
                key: "trip".into(),
                value: "paris".into(),
            },
        ];
        let mut journal =
            parse_journal("2024-01-01 Shop\n    Expenses:Food    $4.50\n    Assets:Checking\n")
                .unwrap();
        journal.transactions[0].comment = compose_comment(Some("milk, eggs"), &tags);
        let rendered = to_hledger(&journal.transactions);
        let reparsed = parse_journal(&rendered).unwrap();
        let comment = reparsed.transactions[0].comment.as_deref().unwrap();
        assert_eq!(
            split_comment(comment),
            Some((Some("milk, eggs".into()), tags))
        );
    }

    fn plan_of(conn: &rusqlite::Connection, source: &str) -> JournalPlan {
        plan(conn, &parse_journal(source).unwrap()).unwrap()
    }

    fn messages(plan: &JournalPlan) -> Vec<(usize, String)> {
        plan.issues
            .iter()
            .map(|i| (i.line, i.message.clone()))
            .collect()
    }

    fn counts(conn: &rusqlite::Connection) -> [i64; 5] {
        let n = |t: &str| {
            conn.query_row(&format!("SELECT count(*) FROM {t}"), [], |r| r.get(0))
                .unwrap()
        };
        [
            n("accounts"),
            n("transactions"),
            n("prices"),
            n("commodities"),
            n("sync_events"),
        ]
    }

    fn import(
        conn: &rusqlite::Connection,
        source: &str,
    ) -> Result<ImportSummary, JournalImportError> {
        import_journal(conn, &parse_journal(source).unwrap())
    }

    #[test]
    fn roots_in_any_case_are_normalized_and_other_roots_refused() {
        let conn = test_conn();
        let p = plan_of(
            &conn,
            "account assets:Bank\n2024-01-01 x\n    ASSETS:Bank  1 USD\n    equity:Opening\n\n\
             2024-01-02 y\n    Weird:Thing  1 USD\n    Equity:Opening\n",
        );
        assert_eq!(
            messages(&p),
            vec![(
                7,
                "account names must start with Assets, Liabilities, Equity, Income or Expenses"
                    .into()
            )]
        );
        let bank = &p.accounts[0];
        assert_eq!(bank.name, "Assets:Bank");
        assert_eq!(
            bank.spellings,
            vec!["assets:Bank".to_string(), "ASSETS:Bank".to_string()]
        );
        assert_eq!(p.accounts[1].name, "Equity:Opening");
    }

    #[test]
    fn names_reuse_existing_accounts_ignoring_case_and_respect_archive() {
        let conn = test_conn();
        import(&conn, "account Assets:Bank\naccount Expenses:Old\n").unwrap();
        let old = accounts::get_account_by_name(&conn, "Expenses:Old")
            .unwrap()
            .unwrap();
        let tx = conn.unchecked_transaction().unwrap();
        accounts::set_account_archived_with_sync_in(
            &tx,
            &old.id,
            true,
            &next_context(&tx).unwrap(),
        )
        .unwrap();
        tx.commit().unwrap();
        let p = plan_of(
            &conn,
            "account expenses:old\n2024-01-01 x\n    assets:bank  -1 USD\n    Expenses:OLD\n",
        );
        assert!(p.accounts[0].existing_id.is_some());
        assert_eq!(p.new_accounts().count(), 0);
        // Declaring the archived account is fine; posting to it isn't.
        assert_eq!(
            messages(&p),
            vec![(
                4,
                "the account is archived; restore it to import into it".into()
            )]
        );
    }

    #[test]
    fn unbalanced_transactions_are_issues_and_nothing_is_written() {
        let conn = test_conn();
        let before = counts(&conn);
        let err = import(
            &conn,
            "2024-01-01 x\n    Assets:A  1 USD\n    Equity:B  -2 USD\n",
        )
        .unwrap_err();
        let JournalImportError::Issues(issues) = err else {
            panic!()
        };
        assert_eq!(issues[0].line, 1);
        assert_eq!(counts(&conn), before);
    }

    const OPENING: &str =
        "2024-01-01 Opening\n    Assets:Checking  100.00 USD\n    Equity:Opening\n";

    #[test]
    fn assertions_use_the_vault_baseline_and_import_order() {
        let conn = test_conn();
        import(&conn, OPENING).unwrap();
        // Out of file order: Feb 1 is checked after Jan 15. The elided
        // asserting posting is resolved first; the second posting to the
        // same account in that transaction comes after its assertion.
        let source = "2024-02-01 b\n    Assets:Checking  -5 USD = 85 USD\n    Expenses:X\n\n\
                      2024-01-15 a\n    Expenses:X  10 USD\n    Assets:Checking  = 90 USD\n    Assets:Checking  0 USD = 90 USD\n";
        let p = plan_of(&conn, source);
        assert_eq!(messages(&p), vec![]);
        assert_eq!(p.assertions_checked, 3);
        // Sub-accounts don't count; another commodity doesn't count.
        let p = plan_of(
            &conn,
            "2024-03-01 c\n    Assets:Checking:Sub  7 USD\n    Assets:Checking  1 EUR = 100.00 USD\n    Equity:X  -7 USD\n    Equity:X  -1 EUR\n",
        );
        assert_eq!(messages(&p), vec![]);
    }

    #[test]
    fn a_failed_assertion_reports_values_only_in_the_failure() {
        let conn = test_conn();
        import(&conn, OPENING).unwrap();
        let p = plan_of(
            &conn,
            "2024-01-02 x\n    Assets:Checking  -1 USD = 98765.43 USD\n    Expenses:Y\n",
        );
        assert_eq!(messages(&p), vec![(2, "balance assertion failed".into())]);
        let f = &p.assertion_failures[0];
        assert_eq!(
            (f.expected.to_string(), f.actual.to_string()),
            ("98765.43".into(), "99.00".into())
        );
        assert!(!format!("{p:?} {f:?} {}", p.issues[0]).contains("98765"));
        let before = counts(&conn);
        assert!(
            import(
                &conn,
                "2024-01-02 x\n    Assets:Checking  -1 USD = 98765.43 USD\n    Expenses:Y\n"
            )
            .is_err()
        );
        assert_eq!(counts(&conn), before);
    }

    #[test]
    fn same_day_vault_transactions_count_before_imported_ones() {
        let conn = test_conn();
        import(&conn, OPENING).unwrap();
        // A synced transaction on the same day whose id sorts after anything
        // generated now (a future clock on another device).
        let tx = conn.unchecked_transaction().unwrap();
        let mut payload = crate::sync::payload::TransactionPayload {
            id: "ffffffff-ffff-7fff-bfff-ffffffffffff".into(),
            date: "2024-01-10".into(),
            status: "cleared".into(),
            code: None,
            description: "synced".into(),
            comment: None,
            created_at: "t".into(),
            modified_at: "t".into(),
            postings: Vec::new(),
            tags: Vec::new(),
        };
        let checking = accounts::get_account_by_name(&tx, "Assets:Checking")
            .unwrap()
            .unwrap()
            .id;
        let opening = accounts::get_account_by_name(&tx, "Equity:Opening")
            .unwrap()
            .unwrap()
            .id;
        for (i, (account, q)) in [(checking, "-10"), (opening, "10")].into_iter().enumerate() {
            payload.postings.push(crate::sync::payload::PostingPayload {
                id: format!("p{i}"),
                account_id: account,
                amount_quantity: Some(q.into()),
                amount_commodity: Some("USD".into()),
                balance_assertion_quantity: None,
                balance_assertion_commodity: None,
                created_at: "t".into(),
                version: 1,
            });
        }
        transactions::apply_remote_transaction(&tx, &payload, 1).unwrap();
        tx.commit().unwrap();
        let p = plan_of(
            &conn,
            "2024-01-10 x\n    Assets:Checking  -1 USD = 89.00 USD\n    Expenses:Y\n",
        );
        assert_eq!(messages(&p), vec![]);
    }

    #[test]
    fn commodities_infer_precision_and_keep_existing_definitions() {
        let conn = test_conn();
        import(&conn, "commodity USD\n").unwrap();
        let p = plan_of(
            &conn,
            "commodity USD\ncommodity BTC\ncommodity 1,000.000 JPYX\ncommodity EUR\n\
             2024-01-01 x\n    Assets:A  0.12345678 BTC\n    Equity:B\n",
        );
        let c: Vec<(String, u32, bool)> = p
            .commodities
            .iter()
            .map(|c| (c.symbol.clone(), c.precision, c.kept))
            .collect();
        assert_eq!(
            c,
            vec![
                ("USD".into(), 2, true),
                ("BTC".into(), 8, false),
                ("JPYX".into(), 3, false),
                ("EUR".into(), 2, false),
            ]
        );
        let p = plan_of(&conn, "commodity 1.00 GBP\ncommodity 1.000 GBP\n");
        assert_eq!(p.issues.len(), 1);
    }

    #[test]
    fn prices_are_added_skipped_when_identical_and_refused_when_different() {
        let conn = test_conn();
        import(&conn, "P 2024-01-01 EUR 1.08 USD\n").unwrap();
        let p = plan_of(
            &conn,
            "P 2024-01-01 EUR 1.080 USD\nP 2024-01-02 EUR 1.09 USD\nP 2024-01-02 EUR 1.10 USD\n",
        );
        assert_eq!(
            p.prices.iter().map(|p| p.existing).collect::<Vec<_>>(),
            vec![true, false]
        );
        assert_eq!(messages(&p)[0].0, 3);
        let p = plan_of(&conn, "P 2024-01-01 EUR 1.07 USD\nP 2024-01-03 USD 1 USD\n");
        assert_eq!(p.issues.len(), 2);
        // A directives-only journal is importable; the base symbol gets a placeholder row.
        let summary = import(&conn, "P 2024-01-05 AAPL 185.50 USD\n").unwrap();
        assert_eq!(summary.prices_added, 1);
        assert!(commodities::get_commodity(&conn, "AAPL").unwrap().is_none());
    }

    #[test]
    fn several_active_prices_for_a_pair_must_all_agree() {
        let conn = test_conn();
        import(&conn, "P 2024-01-01 EUR 1.08 USD\n").unwrap();
        conn.execute(
            "INSERT INTO prices (id, commodity, currency, price, date, created_at, modified_at)
             VALUES ('remote', 'EUR', 'USD', '1.09', '2024-01-01', 't', 't')",
            [],
        )
        .unwrap();
        let p = plan_of(&conn, "P 2024-01-01 EUR 1.08 USD\n");
        assert_eq!(p.issues.len(), 1);
    }

    #[test]
    fn likely_duplicates_are_counted_one_to_one() {
        let conn = test_conn();
        let one = "2024-01-02 Coffee\n    Expenses:Food  4.50 USD\n    Assets:Checking\n\n";
        import(&conn, one).unwrap();
        let p = plan_of(&conn, &format!("{one}{one}"));
        assert_eq!(p.likely_duplicates, 1);
        assert!(p.is_importable());
    }

    #[test]
    fn a_late_write_failure_leaves_everything_unchanged() {
        let conn = test_conn();
        conn.execute_batch(
            "CREATE TRIGGER boom BEFORE INSERT ON transactions WHEN NEW.description = 'BOOM'
             BEGIN SELECT RAISE(ABORT, 'boom'); END;",
        )
        .unwrap();
        let before = counts(&conn);
        let lamport = sync::lamport_clock(&conn).unwrap();
        let err = import(
            &conn,
            "commodity USD\nP 2024-01-01 EUR 1.08 USD\n2024-01-01 ok\n    Assets:A  1 USD\n    Equity:B\n\n\
             2024-01-02 BOOM\n    Assets:A  1 USD\n    Equity:B\n",
        )
        .unwrap_err();
        assert!(matches!(err, JournalImportError::Storage(_)));
        assert_eq!(counts(&conn), before);
        assert_eq!(sync::lamport_clock(&conn).unwrap(), lamport);
    }
}
