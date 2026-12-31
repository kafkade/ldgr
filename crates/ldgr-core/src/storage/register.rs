//! Register queries (release-alpha R-06): postings in date order with running
//! balances per commodity, searchable, filterable and paged.
//!
//! # Semantics
//!
//! - **Scope.** The selected accounts (all when none are selected), optionally
//!   with their sub-accounts (accounts named `<name>:…`). Each posting to an
//!   account in scope is one row; a parent and child selected together never
//!   produce duplicate rows.
//! - **Order.** Transactions are ordered by `(date, id)`: civil `YYYY-MM-DD`
//!   dates, then the transaction id (`UUIDv7`, so creation order on a device,
//!   kept across edits and identical on every device). Postings keep their
//!   order within a transaction. Pages list transactions newest first and the
//!   postings of each transaction in their own order.
//! - **Balances.** `running_balance` is the scope's balance after the row and
//!   `account_balance` the row's own account's balance after the row, both per
//!   commodity (zeros omitted) and *historical*: computed over every posting in
//!   scope, whatever the date, status and search filters (filters only choose
//!   which rows are returned).
//! - **Amounts.** An omitted amount is inferred (see
//!   [`balancing`](crate::accounting::balancing)); one that can't be inferred
//!   (legacy, imported or synced data), or stored text that isn't an exact
//!   decimal, is returned as `None`, left out of the balances, and every later
//!   row has `balance_incomplete` set. Such a row never stops the register
//!   from loading, and nothing is inferred from an unreadable amount. A
//!   commodity whose balance can't be totalled exactly is left out of that
//!   balance from then on, with `balance_incomplete` set.
//! - **Privacy.** `Debug` output of queries and rows omits ledger data.
//! - **Filters.** Inclusive date range, any of the given statuses, and a search
//!   term matched case-insensitively against the description (which holds the
//!   payee) or, when it is a decimal number, against the row's amount ignoring
//!   sign (`50` matches `-50.00`, including inferred amounts). With
//!   `search_separators` the number is read in the owner's format
//!   (`1.950,00` in German), strictly, as entry reads it.
//! - **Paging.** `total` counts all matching rows. Each call is its own
//!   snapshot; callers reload after a write.

use std::collections::{BTreeMap, HashMap, HashSet, VecDeque};

use rusqlite::Connection;
use rust_decimal::Decimal;

use super::error::StorageError;
use super::transactions::TransactionStatus;
use crate::accounting::balancing::{self, PostingAmount, ResolvedAmount};
use crate::accounting::quantity;

/// The largest page a register query returns.
pub const MAX_PAGE_SIZE: usize = 500;

/// What to list. See the [module docs](self) for the semantics.
#[derive(Clone, Default)]
pub struct RegisterQuery {
    /// Account ids; empty selects every account.
    pub account_ids: Vec<String>,
    pub include_subaccounts: bool,
    /// Inclusive civil dates (`YYYY-MM-DD`).
    pub begin: Option<String>,
    pub end: Option<String>,
    /// Empty matches every status.
    pub statuses: Vec<TransactionStatus>,
    pub search: Option<String>,
    /// The owner's number format (spec 006): when set, `search` counts as an
    /// amount only if it reads as one in this format (`1.950,00` in German),
    /// never guessed; when `None`, only canonical numbers (`1950.00`).
    pub search_separators: Option<quantity::LocaleSeparators>,
    pub offset: usize,
    /// 1 to [`MAX_PAGE_SIZE`].
    pub limit: usize,
}

/// One posting in the register.
#[derive(Clone, PartialEq, Eq)]
pub struct RegisterRow {
    pub transaction_id: String,
    pub transaction_version: i64,
    pub date: String,
    pub status: TransactionStatus,
    pub description: String,
    pub posting_id: String,
    pub account_id: String,
    /// The accounts of the transaction's other postings, each once, in
    /// posting order, never `account_id` itself: the route a list shows
    /// ("Utilities ← Checking").
    pub counterpart_account_ids: Vec<String>,
    /// `None` when the amount was omitted and can't be inferred.
    pub amount: Option<ResolvedAmount>,
    pub running_balance: Vec<(String, Decimal)>,
    pub account_balance: Vec<(String, Decimal)>,
    /// Some earlier amount in scope couldn't be resolved, so the balances
    /// leave it out.
    pub balance_incomplete: bool,
}

/// A page of rows plus the number of rows matching the query.
#[derive(Clone, PartialEq, Eq)]
pub struct RegisterPage {
    pub rows: Vec<RegisterRow>,
    pub total: usize,
}

impl std::fmt::Debug for RegisterQuery {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("RegisterQuery")
            .field("accounts", &self.account_ids.len())
            .field("offset", &self.offset)
            .field("limit", &self.limit)
            .finish_non_exhaustive()
    }
}

impl std::fmt::Debug for RegisterRow {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("RegisterRow")
            .field("transaction_id", &self.transaction_id)
            .field("posting_id", &self.posting_id)
            .finish_non_exhaustive()
    }
}

impl std::fmt::Debug for RegisterPage {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("RegisterPage")
            .field("rows", &self.rows)
            .field("total", &self.total)
            .finish()
    }
}

/// Run a register query. `cancelled` is polled while folding; when it returns
/// `true` the query stops with [`StorageError::Conflict`].
///
/// # Errors
///
/// [`StorageError::InvalidInput`] for a bad page size and
/// [`StorageError::NotFound`] for an unknown account.
pub fn register(
    conn: &Connection,
    query: &RegisterQuery,
    cancelled: &dyn Fn() -> bool,
) -> Result<RegisterPage, StorageError> {
    if query.limit == 0 || query.limit > MAX_PAGE_SIZE {
        return Err(StorageError::InvalidInput(format!(
            "page size must be between 1 and {MAX_PAGE_SIZE}"
        )));
    }
    let scope = scope_accounts(conn, query)?;
    let search = Search::new(query.search.as_deref(), query.search_separators);

    let mut sql = String::from(
        "SELECT t.id, t.version, t.date, t.status, t.description,
                p.id, p.account_id, p.amount_quantity, p.amount_commodity
         FROM transactions t JOIN postings p ON p.transaction_id = t.id
         WHERE t.deleted = 0",
    );
    let ids: Vec<&String> = scope.iter().flatten().collect();
    if !ids.is_empty() {
        let marks = vec!["?"; ids.len()].join(", ");
        sql.push_str(" AND t.id IN (SELECT transaction_id FROM postings WHERE account_id IN (");
        sql.push_str(&marks);
        sql.push_str("))");
    }
    sql.push_str(" ORDER BY t.date, t.id, p.posting_order");

    let mut stmt = conn.prepare(&sql)?;
    let mut rows = stmt.query(rusqlite::params_from_iter(ids.iter()))?;

    let keep = query.offset.saturating_add(query.limit);
    let mut fold = Fold::default();
    let mut pages: VecDeque<Vec<RegisterRow>> = VecDeque::new();
    let mut buffered = 0usize;
    let mut total = 0usize;
    let mut header: Option<Header> = None;
    let mut postings: Vec<StoredPosting> = Vec::new();
    let mut read = 0usize;

    loop {
        let row = rows.next()?;
        let same = match (row, &header) {
            (Some(r), Some(h)) => text(r, 0)? == Some(h.id.as_str()),
            _ => false,
        };
        if !same && let Some(h) = header.take() {
            let matched = fold.transaction(&h, &postings, scope.as_ref(), query, &search);
            postings.clear();
            if !matched.is_empty() {
                total += matched.len();
                buffered += matched.len();
                pages.push_back(matched);
                while pages
                    .front()
                    .is_some_and(|oldest| buffered - oldest.len() >= keep)
                {
                    buffered -= pages.pop_front().map_or(0, |g| g.len());
                }
            }
        }
        let Some(row) = row else { break };
        read += 1;
        if read.is_multiple_of(4096) && cancelled() {
            return Err(StorageError::Conflict(
                "cancelled because the vault was locked".into(),
            ));
        }
        if header.is_none() {
            header = Some(Header::from_row(row)?);
        }
        postings.push(StoredPosting::from_row(row)?);
    }
    if cancelled() {
        return Err(StorageError::Conflict(
            "cancelled because the vault was locked".into(),
        ));
    }

    let rows = pages
        .into_iter()
        .rev()
        .flatten()
        .skip(query.offset)
        .take(query.limit)
        .collect();
    Ok(RegisterPage { rows, total })
}

/// The account ids in scope, or `None` for every account.
fn scope_accounts(
    conn: &Connection,
    query: &RegisterQuery,
) -> Result<Option<HashSet<String>>, StorageError> {
    if query.account_ids.is_empty() {
        return Ok(None);
    }
    let mut scope = HashSet::new();
    let mut name_of = conn.prepare("SELECT name FROM accounts WHERE id = ?1 AND deleted = 0")?;
    let mut children = conn.prepare(
        "SELECT id FROM accounts
         WHERE deleted = 0 AND substr(name, 1, length(?1) + 1) = ?1 || ':'",
    )?;
    for id in &query.account_ids {
        let name: String = name_of.query_row([id], |r| r.get(0)).map_err(|e| match e {
            rusqlite::Error::QueryReturnedNoRows => {
                StorageError::NotFound(format!("account '{id}'"))
            }
            other => other.into(),
        })?;
        scope.insert(id.clone());
        if query.include_subaccounts {
            for child in children.query_map([&name], |r| r.get::<_, String>(0))? {
                scope.insert(child?);
            }
        }
    }
    Ok(Some(scope))
}

/// Borrow a TEXT (or NULL) column without allocating.
pub(crate) fn text<'r>(
    row: &'r rusqlite::Row<'_>,
    idx: usize,
) -> Result<Option<&'r str>, StorageError> {
    row.get_ref(idx)?.as_str_or_null().map_err(|e| {
        StorageError::Database(rusqlite::Error::FromSqlConversionFailure(
            idx,
            rusqlite::types::Type::Text,
            Box::new(e),
        ))
    })
}

struct Header {
    id: String,
    version: i64,
    date: String,
    status: TransactionStatus,
    description: String,
}

impl Header {
    fn from_row(row: &rusqlite::Row<'_>) -> Result<Self, StorageError> {
        Ok(Self {
            id: row.get(0)?,
            version: row.get(1)?,
            date: row.get(2)?,
            status: TransactionStatus::from_str(text(row, 3)?.unwrap_or_default())?,
            description: row.get(4)?,
        })
    }
}

/// A stored amount: omitted, exact decimal text, or unreadable text.
#[derive(Clone, Copy)]
pub(crate) enum Stored {
    Omitted,
    Exact(Decimal),
    Unreadable,
}

pub(crate) struct StoredPosting {
    pub(crate) posting_id: String,
    pub(crate) account_id: String,
    pub(crate) quantity: Stored,
    pub(crate) commodity: String,
}

impl StoredPosting {
    /// Read columns 5 (id), 6 (account), 7 (quantity) and 8 (commodity).
    pub(crate) fn from_row(row: &rusqlite::Row<'_>) -> Result<Self, StorageError> {
        let commodity = text(row, 8);
        let quantity = match (text(row, 7), &commodity) {
            (_, Err(_)) | (Err(_), _) => Stored::Unreadable,
            (Ok(None), _) => Stored::Omitted,
            (Ok(Some(q)), _) => quantity::parse_exact(q).map_or(Stored::Unreadable, Stored::Exact),
        };
        Ok(Self {
            posting_id: row.get(5)?,
            account_id: row.get(6)?,
            quantity,
            commodity: commodity.ok().flatten().unwrap_or_default().to_string(),
        })
    }
}

/// Resolve one transaction's stored amounts leniently: omitted amounts are
/// inferred, and nothing is inferred when any amount is unreadable.
pub(crate) fn resolve_postings(postings: &[StoredPosting]) -> Vec<Option<ResolvedAmount>> {
    if postings
        .iter()
        .any(|p| matches!(p.quantity, Stored::Unreadable))
    {
        return postings
            .iter()
            .map(|p| match p.quantity {
                Stored::Exact(quantity) => Some(ResolvedAmount {
                    quantity,
                    commodity: p.commodity.clone(),
                    inferred: false,
                }),
                Stored::Omitted | Stored::Unreadable => None,
            })
            .collect();
    }
    let amounts: Vec<_> = postings
        .iter()
        .map(|p| PostingAmount {
            quantity: match p.quantity {
                Stored::Exact(q) => Some(q),
                Stored::Omitted | Stored::Unreadable => None,
            },
            commodity: &p.commodity,
        })
        .collect();
    balancing::resolve_lenient(&amounts)
}

#[derive(Default)]
struct Fold {
    scope: Totals,
    accounts: HashMap<String, Totals>,
    incomplete: bool,
}

impl Fold {
    /// Fold one transaction's postings into the balances and return its rows
    /// that match the filters, in posting order.
    fn transaction(
        &mut self,
        h: &Header,
        postings: &[StoredPosting],
        scope: Option<&HashSet<String>>,
        query: &RegisterQuery,
        search: &Search,
    ) -> Vec<RegisterRow> {
        let resolved = resolve_postings(postings);
        let mut out = Vec::new();
        for (p, amount) in postings.iter().zip(resolved) {
            if scope.is_some_and(|s| !s.contains(&p.account_id)) {
                continue;
            }
            if !self.accounts.contains_key(&p.account_id) {
                self.accounts
                    .insert(p.account_id.clone(), Totals::default());
            }
            let account = self
                .accounts
                .get_mut(&p.account_id)
                .expect("inserted above");
            match &amount {
                Some(a) => {
                    let exact = self.scope.add(a);
                    if !(account.add(a) && exact) {
                        self.incomplete = true;
                    }
                }
                None => self.incomplete = true,
            }
            if !matches(h, amount.as_ref(), query, search) {
                continue;
            }
            out.push(RegisterRow {
                transaction_id: h.id.clone(),
                transaction_version: h.version,
                date: h.date.clone(),
                status: h.status,
                description: h.description.clone(),
                posting_id: p.posting_id.clone(),
                account_id: p.account_id.clone(),
                counterpart_account_ids: counterparts(postings, &p.account_id),
                amount,
                running_balance: self.scope.nonzero(),
                account_balance: account.nonzero(),
                balance_incomplete: self.incomplete,
            });
        }
        out
    }
}

/// The other postings' accounts, each once, in posting order.
fn counterparts(postings: &[StoredPosting], own: &str) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for p in postings {
        if p.account_id != own && !out.contains(&p.account_id) {
            out.push(p.account_id.clone());
        }
    }
    out
}

/// Exact per-commodity sums. A commodity whose sum can't be represented
/// exactly is dropped for good (`None`) instead of failing the whole read.
#[derive(Default, Clone)]
pub(crate) struct Totals(BTreeMap<String, Option<Decimal>>);

impl Totals {
    /// Add an amount; `false` if its commodity's sum is (now) unavailable.
    pub(crate) fn add(&mut self, a: &ResolvedAmount) -> bool {
        self.add_parts(&a.commodity, a.quantity)
    }

    fn add_parts(&mut self, commodity: &str, quantity: Decimal) -> bool {
        if !self.0.contains_key(commodity) {
            self.0.insert(commodity.to_string(), Some(Decimal::ZERO));
        }
        let slot = self.0.get_mut(commodity).expect("inserted above");
        *slot = slot.and_then(|sum| quantity::checked_exact_add(sum, quantity));
        slot.is_some()
    }

    /// Add every sum of `other`; `false` if any commodity is unavailable.
    pub(crate) fn merge(&mut self, other: &Self) -> bool {
        let mut exact = true;
        for (commodity, sum) in &other.0 {
            if let Some(q) = sum {
                exact &= self.add_parts(commodity, *q);
            } else {
                self.0.insert(commodity.clone(), None);
                exact = false;
            }
        }
        exact
    }

    /// Whether some commodity's sum was dropped.
    pub(crate) fn has_unavailable(&self) -> bool {
        self.0.values().any(Option::is_none)
    }

    /// The commodities whose sum was dropped, in order.
    pub(crate) fn unavailable(&self) -> Vec<String> {
        self.0
            .iter()
            .filter(|(_, v)| v.is_none())
            .map(|(c, _)| c.clone())
            .collect()
    }

    /// Available non-zero sums, by commodity.
    pub(crate) fn nonzero(&self) -> Vec<(String, Decimal)> {
        self.0
            .iter()
            .filter_map(|(c, v)| v.filter(|v| !v.is_zero()).map(|v| (c.clone(), v)))
            .collect()
    }
}

fn matches(
    p: &Header,
    amount: Option<&ResolvedAmount>,
    query: &RegisterQuery,
    search: &Search,
) -> bool {
    query.begin.as_deref().is_none_or(|b| p.date.as_str() >= b)
        && query.end.as_deref().is_none_or(|e| p.date.as_str() <= e)
        && (query.statuses.is_empty() || query.statuses.contains(&p.status))
        && search.matches(&p.description, amount)
}

struct Search {
    text: Option<String>,
    amount: Option<Decimal>,
}

impl Search {
    fn new(term: Option<&str>, separators: Option<quantity::LocaleSeparators>) -> Self {
        let term = term.map(str::trim).filter(|t| !t.is_empty());
        let amount = |t: &str| match separators {
            Some(sep) => quantity::normalize_localized(t, sep)
                .ok()
                .and_then(|canonical| quantity::parse_exact(&canonical).ok()),
            None => quantity::parse_exact(t).ok(),
        };
        Self {
            text: term.map(str::to_lowercase),
            amount: term.and_then(amount).map(|d| d.abs()),
        }
    }

    fn matches(&self, description: &str, amount: Option<&ResolvedAmount>) -> bool {
        let Some(text) = &self.text else { return true };
        description.to_lowercase().contains(text)
            || self
                .amount
                .zip(amount)
                .is_some_and(|(n, a)| a.quantity.abs() == n)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::storage::accounts::{self, AccountType, NewAccount};
    use crate::storage::schema::initialize;
    use crate::storage::transactions::{self, NewPosting, NewTransaction};

    fn setup() -> Connection {
        let mut conn = Connection::open_in_memory().unwrap();
        initialize(&mut conn).unwrap();
        conn
    }

    fn account(conn: &Connection, name: &str, account_type: AccountType) -> String {
        accounts::create_account(
            conn,
            &NewAccount {
                name: name.into(),
                account_type,
                commodity: None,
                parent_id: None,
                note: None,
            },
        )
        .unwrap()
        .id
    }

    fn txn(
        conn: &Connection,
        date: &str,
        description: &str,
        status: TransactionStatus,
        postings: &[(&str, Option<&str>, &str)],
    ) -> String {
        transactions::create_transaction(
            conn,
            &NewTransaction {
                date: date.into(),
                status,
                code: None,
                description: description.into(),
                comment: None,
                postings: postings
                    .iter()
                    .map(|(a, q, c)| NewPosting {
                        account_id: (*a).into(),
                        amount_quantity: q.map(Into::into),
                        amount_commodity: (!c.is_empty()).then(|| (*c).into()),
                        balance_assertion_quantity: None,
                        balance_assertion_commodity: None,
                    })
                    .collect(),
                tags: Vec::new(),
            },
        )
        .unwrap()
        .id
    }

    fn query(account_ids: &[&str]) -> RegisterQuery {
        RegisterQuery {
            account_ids: account_ids.iter().map(|a| (*a).to_string()).collect(),
            limit: MAX_PAGE_SIZE,
            ..RegisterQuery::default()
        }
    }

    fn run(conn: &Connection, q: &RegisterQuery) -> RegisterPage {
        register(conn, q, &|| false).unwrap()
    }

    fn bal(v: &[(String, Decimal)]) -> Vec<String> {
        v.iter().map(|(c, q)| format!("{q} {c}")).collect()
    }

    fn descs(p: &RegisterPage) -> Vec<&str> {
        p.rows.iter().map(|r| r.description.as_str()).collect()
    }

    use TransactionStatus::{Cleared, Pending, Unmarked};

    struct Ledger {
        conn: Connection,
        cash: String,
        food: String,
        income: String,
    }

    fn ledger() -> Ledger {
        let conn = setup();
        let cash = account(&conn, "Assets:Cash", AccountType::Asset);
        let food = account(&conn, "Expenses:Food", AccountType::Expense);
        let income = account(&conn, "Income:Salary", AccountType::Income);
        txn(
            &conn,
            "2024-01-01",
            "Salary",
            Cleared,
            &[(&cash, Some("100"), "USD"), (&income, None, "")],
        );
        txn(
            &conn,
            "2024-01-02",
            "Grocer",
            Pending,
            &[
                (&food, Some("30.00"), "USD"),
                (&cash, Some("-30.00"), "USD"),
            ],
        );
        txn(
            &conn,
            "2024-01-02",
            "Bakery",
            Unmarked,
            &[(&food, Some("20"), "USD"), (&cash, None, "")],
        );
        txn(
            &conn,
            "2024-01-03",
            "Exchange",
            Cleared,
            &[(&cash, Some("5"), "EUR"), (&income, Some("-5"), "EUR")],
        );
        Ledger {
            conn,
            cash,
            food,
            income,
        }
    }

    #[test]
    fn rows_list_the_other_postings_accounts() {
        let l = ledger();
        let rent = account(&l.conn, "Expenses:Rent", AccountType::Expense);
        txn(
            &l.conn,
            "2024-01-04",
            "Split",
            Cleared,
            &[
                (&rent, Some("40"), "USD"),
                (&l.food, Some("10"), "USD"),
                (&l.cash, None, ""),
            ],
        );
        txn(
            &l.conn,
            "2024-01-05",
            "Twice",
            Cleared,
            &[
                (&l.cash, Some("1"), "USD"),
                (&l.cash, Some("2"), "USD"),
                (&l.income, Some("-3"), "USD"),
            ],
        );
        let page = run(&l.conn, &query(&[&l.cash]));
        let of = |d: &str| {
            page.rows
                .iter()
                .filter(|r| r.description == d)
                .map(|r| r.counterpart_account_ids.clone())
                .collect::<Vec<_>>()
        };
        // Two postings: the other account.
        assert_eq!(of("Grocer"), [vec![l.food.clone()]]);
        // A split: every other account, in posting order.
        assert_eq!(of("Split"), [vec![rent.clone(), l.food.clone()]]);
        // The row's own account is never listed, even when posted to twice.
        assert_eq!(
            of("Twice"),
            [vec![l.income.clone()], vec![l.income.clone()]]
        );
    }

    #[test]
    fn account_register_is_newest_first_with_running_balance_per_commodity() {
        let l = ledger();
        let page = run(&l.conn, &query(&[&l.cash]));
        assert_eq!(page.total, 4);
        // Same-day transactions keep creation order (Grocer before Bakery).
        assert_eq!(descs(&page), ["Exchange", "Bakery", "Grocer", "Salary"]);
        let balances: Vec<_> = page.rows.iter().map(|r| bal(&r.running_balance)).collect();
        assert_eq!(
            balances,
            [
                vec!["5 EUR", "50.00 USD"],
                vec!["50.00 USD"],
                vec!["70.00 USD"],
                vec!["100 USD"],
            ]
        );
        // The Bakery's cash amount was omitted and is inferred.
        let bakery = &page.rows[1];
        let amount = bakery.amount.as_ref().unwrap();
        assert!(amount.inferred);
        assert_eq!(amount.quantity.to_string(), "-20");
        assert_eq!(amount.commodity, "USD");
        assert_eq!(bakery.account_balance, bakery.running_balance);
        assert!(page.rows.iter().all(|r| !r.balance_incomplete));
    }

    #[test]
    fn filters_choose_rows_but_balances_stay_historical() {
        let l = ledger();
        let mut q = query(&[&l.cash]);
        q.begin = Some("2024-01-02".into());
        q.end = Some("2024-01-02".into());
        let page = run(&l.conn, &q);
        assert_eq!(descs(&page), ["Bakery", "Grocer"]);
        assert_eq!(bal(&page.rows[1].running_balance), ["70.00 USD"]);

        let mut q = query(&[&l.cash]);
        q.statuses = vec![Cleared];
        assert_eq!(descs(&run(&l.conn, &q)), ["Exchange", "Salary"]);
        q.statuses = vec![Pending, Unmarked];
        assert_eq!(descs(&run(&l.conn, &q)), ["Bakery", "Grocer"]);

        let mut q = query(&[&l.cash]);
        q.search = Some("  gRoC ".into());
        let page = run(&l.conn, &q);
        assert_eq!((descs(&page), page.total), (vec!["Grocer"], 1));
        assert_eq!(bal(&page.rows[0].running_balance), ["70.00 USD"]);
        // A number matches amounts regardless of sign and scale, inferred too.
        q.search = Some("30".into());
        assert_eq!(descs(&run(&l.conn, &q)), ["Grocer"]);
        q.search = Some("-20.0".into());
        assert_eq!(descs(&run(&l.conn, &q)), ["Bakery"]);
    }

    fn separators(decimal: char, grouping: char) -> quantity::LocaleSeparators {
        quantity::LocaleSeparators {
            decimal,
            grouping: Some(grouping),
            primary_group: 3,
            secondary_group: 0,
            minimum_grouping_digits: 1,
        }
    }

    #[test]
    fn search_reads_amounts_in_the_owners_number_format() {
        let l = ledger();
        let mut q = query(&[&l.cash]);
        q.search_separators = Some(separators(',', '.'));
        q.search = Some("30,00".into());
        assert_eq!(descs(&run(&l.conn, &q)), ["Grocer"]);
        q.search = Some("\u{2212}20,0".into());
        assert_eq!(descs(&run(&l.conn, &q)), ["Bakery"]);
        // A decimal point in a German format isn't guessed: text only.
        q.search = Some("30.00".into());
        assert_eq!(descs(&run(&l.conn, &q)), Vec::<&str>::new());
        q.search = Some("gRoC".into());
        assert_eq!(descs(&run(&l.conn, &q)), ["Grocer"]);

        let de = Search::new(Some("1.950,00"), Some(separators(',', '.')));
        assert_eq!(de.amount, Some(Decimal::new(195_000, 2)));
        let de = Search::new(Some("1950"), Some(separators(',', '.')));
        assert_eq!(de.amount, Some(Decimal::new(1950, 0)));
        let us = Search::new(Some("1,950.00"), Some(separators('.', ',')));
        assert_eq!(us.amount, Some(Decimal::new(195_000, 2)));
        assert_eq!(
            Search::new(Some("12.50"), Some(separators(',', '.'))).amount,
            None
        );
        // Without a format: today's canonical numbers only.
        assert_eq!(Search::new(Some("1,950.00"), None).amount, None);
        assert_eq!(
            Search::new(Some("1950.00"), None).amount,
            Some(Decimal::new(195_000, 2))
        );
    }

    #[test]
    fn all_accounts_and_selected_accounts() {
        let l = ledger();
        let page = run(&l.conn, &query(&[]));
        assert_eq!(page.total, 8);
        // Postings of a transaction stay in their own order.
        let first: Vec<_> = page.rows[..2].iter().map(|r| &r.account_id).collect();
        assert_eq!(first, [&l.cash, &l.income]);
        let salary = page
            .rows
            .iter()
            .find(|r| r.account_id == l.income && r.date == "2024-01-01");
        assert_eq!(
            salary
                .unwrap()
                .amount
                .as_ref()
                .unwrap()
                .quantity
                .to_string(),
            "-100"
        );
        // The whole ledger balances after each transaction; each row still
        // shows its own account.
        assert_eq!(bal(&page.rows[0].running_balance), ["5 EUR"]);
        assert_eq!(page.rows[1].running_balance.len(), 0);
        assert_eq!(bal(&page.rows[0].account_balance), ["5 EUR", "50.00 USD"]);

        let page = run(&l.conn, &query(&[&l.food, &l.cash]));
        assert_eq!(page.total, 6);
        assert_eq!(bal(&page.rows[0].running_balance), ["5 EUR", "100.00 USD"]);
    }

    #[test]
    fn subaccounts_are_included_once() {
        let conn = setup();
        let bank = account(&conn, "Assets:Bank", AccountType::Asset);
        let savings = account(&conn, "Assets:Bank:Savings", AccountType::Asset);
        let banker = account(&conn, "Assets:Banker", AccountType::Asset);
        let eq = account(&conn, "Equity:Opening", AccountType::Equity);
        txn(
            &conn,
            "2024-01-01",
            "a",
            Cleared,
            &[(&bank, Some("1"), "USD"), (&eq, None, "")],
        );
        txn(
            &conn,
            "2024-01-02",
            "b",
            Cleared,
            &[(&savings, Some("2"), "USD"), (&eq, None, "")],
        );
        txn(
            &conn,
            "2024-01-03",
            "c",
            Cleared,
            &[(&banker, Some("4"), "USD"), (&eq, None, "")],
        );

        assert_eq!(descs(&run(&conn, &query(&[&bank]))), ["a"]);
        let mut q = query(&[&bank, &savings]);
        q.include_subaccounts = true;
        let page = run(&conn, &q);
        assert_eq!(descs(&page), ["b", "a"]);
        assert_eq!(bal(&page.rows[0].running_balance), ["3 USD"]);
        assert_eq!(bal(&page.rows[0].account_balance), ["2 USD"]);
    }

    #[test]
    fn unresolved_amounts_are_shown_and_flag_later_balances() {
        let l = ledger();
        // Legacy data: two omitted amounts can't be inferred.
        txn(
            &l.conn,
            "2024-01-04",
            "Legacy",
            Cleared,
            &[
                (&l.food, Some("1"), "USD"),
                (&l.cash, None, ""),
                (&l.income, None, ""),
            ],
        );
        txn(
            &l.conn,
            "2024-01-05",
            "Later",
            Cleared,
            &[(&l.cash, Some("1"), "USD"), (&l.income, Some("-1"), "USD")],
        );
        let page = run(&l.conn, &query(&[&l.cash]));
        assert_eq!(descs(&page)[..2], ["Later", "Legacy"]);
        assert!(page.rows[1].amount.is_none());
        assert!(page.rows[0].balance_incomplete && page.rows[1].balance_incomplete);
        assert!(!page.rows[2].balance_incomplete);
        assert_eq!(bal(&page.rows[0].running_balance), ["5 EUR", "51.00 USD"]);
    }

    #[test]
    fn an_overflowing_commodity_is_dropped_not_fatal() {
        let conn = setup();
        let a = account(&conn, "Assets:A", AccountType::Asset);
        let e = account(&conn, "Equity:E", AccountType::Equity);
        let max = "79228162514264337593543950335";
        for d in ["2024-01-01", "2024-01-02"] {
            txn(
                &conn,
                d,
                "big",
                Cleared,
                &[(&a, Some(max), "BIG"), (&e, None, "")],
            );
        }
        txn(
            &conn,
            "2024-01-03",
            "small",
            Cleared,
            &[(&a, Some("5"), "USD"), (&e, None, "")],
        );
        let page = run(&conn, &query(&[&a]));
        assert_eq!(descs(&page), ["small", "big", "big"]);
        assert_eq!(bal(&page.rows[0].running_balance), ["5 USD"]);
        assert!(page.rows[0].balance_incomplete && page.rows[1].balance_incomplete);
        assert!(!page.rows[2].balance_incomplete);
    }

    #[test]
    fn pages_split_inside_a_transaction_in_display_order() {
        let conn = setup();
        let a = account(&conn, "Assets:A", AccountType::Asset);
        let b = account(&conn, "Assets:B", AccountType::Asset);
        let e = account(&conn, "Equity:E", AccountType::Equity);
        let first = txn(
            &conn,
            "2024-01-01",
            "first",
            Cleared,
            &[(&a, Some("1"), "USD"), (&e, None, "")],
        );
        let second = txn(
            &conn,
            "2024-01-01",
            "second",
            Cleared,
            &[
                (&a, Some("2"), "USD"),
                (&b, Some("3"), "USD"),
                (&e, None, ""),
            ],
        );
        let mut all = Vec::new();
        for offset in (0..5).step_by(2) {
            let mut q = query(&[]);
            q.offset = offset;
            q.limit = 2;
            let page = run(&conn, &q);
            assert_eq!(page.total, 5);
            all.extend(page.rows);
        }
        let order: Vec<_> = all
            .iter()
            .map(|r| (r.transaction_id.clone(), r.account_id.clone()))
            .collect();
        assert_eq!(
            order,
            [
                (second.clone(), a.clone()),
                (second.clone(), b.clone()),
                (second, e.clone()),
                (first.clone(), a),
                (first, e),
            ]
        );
        // Same balances as one big page.
        assert_eq!(all, run(&conn, &query(&[])).rows);
        let mut q = query(&[]);
        q.offset = 5;
        assert_eq!(run(&conn, &q).rows.len(), 0);
    }

    #[test]
    fn deleted_transactions_are_left_out() {
        let l = ledger();
        let id = txn(
            &l.conn,
            "2024-02-01",
            "Gone",
            Cleared,
            &[(&l.cash, Some("9"), "USD"), (&l.income, None, "")],
        );
        transactions::soft_delete_transaction(&l.conn, &id).unwrap();
        let page = run(&l.conn, &query(&[&l.cash]));
        assert_eq!(page.total, 4);
        assert_eq!(bal(&page.rows[0].running_balance), ["5 EUR", "50.00 USD"]);
    }

    #[test]
    fn bad_queries_and_data_are_errors() {
        let l = ledger();
        let mut q = query(&[]);
        q.limit = 0;
        assert!(matches!(
            register(&l.conn, &q, &|| false),
            Err(StorageError::InvalidInput(_))
        ));
        q.limit = MAX_PAGE_SIZE + 1;
        assert!(matches!(
            register(&l.conn, &q, &|| false),
            Err(StorageError::InvalidInput(_))
        ));
        assert!(matches!(
            register(&l.conn, &query(&["nope"]), &|| false),
            Err(StorageError::NotFound(_))
        ));
        assert!(matches!(
            register(&l.conn, &query(&[]), &|| true),
            Err(StorageError::Conflict(_))
        ));
        // An unreadable stored amount (e.g. synced verbatim) is unresolved,
        // and the omitted amount beside it isn't inferred from it.
        l.conn
            .execute(
                "UPDATE postings SET amount_quantity = '1e2' WHERE amount_quantity = '100'",
                [],
            )
            .unwrap();
        let page = run(&l.conn, &query(&[]));
        assert_eq!(page.total, 8);
        let salary: Vec<_> = page
            .rows
            .iter()
            .filter(|r| r.description == "Salary")
            .collect();
        assert!(salary.iter().all(|r| r.amount.is_none()));
        assert!(page.rows.iter().all(|r| r.balance_incomplete));
        // So is a valid quantity whose commodity can't be read.
        l.conn
            .execute(
                "UPDATE postings SET amount_commodity = x'00' WHERE amount_commodity = 'EUR' AND amount_quantity = '5'",
                [],
            )
            .unwrap();
        let page = run(&l.conn, &query(&[&l.cash]));
        let exchange = page
            .rows
            .iter()
            .find(|r| r.description == "Exchange")
            .unwrap();
        assert!(exchange.amount.is_none());
        assert_eq!(bal(&exchange.running_balance), ["-50.00 USD"]);
        assert!(exchange.balance_incomplete);
        let debug = format!("{page:?} {:?}", query(&[]));
        assert!(
            !debug.contains("Salary") && !debug.contains("USD"),
            "{debug}"
        );
    }
}
