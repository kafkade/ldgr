//! Statement import into the vault (release-alpha R-07, R-08).
//!
//! [`preview`] classifies each statement row against the transactions already
//! posted to the import account in the import commodity (new, duplicate or
//! uncertain; see [`crate::import::matching`]) and suggests the account for
//! the other side: the most specific matching rule, else `Expenses:Unknown`
//! for money out and `Income:Unknown` for money in.
//!
//! [`commit_in`] applies the user's decisions in the caller's SQL
//! transaction: it recomputes the preview first and refuses if any row's
//! status changed since the user saw it, so the commit is exactly what was
//! reviewed. Every imported row becomes one cleared, balanced transaction
//! whose code is the bank's id, recorded for sync. All or nothing.

use std::collections::HashMap;

use rusqlite::Connection;
use rust_decimal::Decimal;

use super::accounts::{self, AccountType, ListOptions, NewAccount};
use super::error::StorageError;
use super::import_rules;
use super::sync::{self, SyncContext};
use super::transactions::{self, NewPosting, NewTransaction, TransactionStatus};
use crate::accounting::balancing::{self, PostingAmount};
use crate::accounting::quantity;
use crate::import::StatementRow;
use crate::import::matching::{ExistingPosting, MatchStatus, UNCERTAIN_DAYS, match_rows};
use crate::import::rules::{ImportRule, find_rule};

/// Default counter-accounts when no rule matches (hledger's convention).
pub const UNKNOWN_EXPENSE: &str = "Expenses:Unknown";
pub const UNKNOWN_INCOME: &str = "Income:Unknown";

/// An existing transaction a row matched.
#[derive(Clone, PartialEq, Eq)]
pub struct MatchedTransaction {
    pub transaction_id: String,
    pub date: String,
    pub description: String,
    pub amount: Decimal,
}

impl std::fmt::Debug for MatchedTransaction {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("MatchedTransaction")
            .field("transaction_id", &self.transaction_id)
            .finish_non_exhaustive()
    }
}

/// A row's status in the preview.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RowStatus {
    New,
    Duplicate(MatchedTransaction),
    Uncertain(MatchedTransaction),
}

impl RowStatus {
    /// What a decision must have seen: the kind and the matched transaction.
    pub fn key(&self) -> SeenStatus {
        match self {
            Self::New => SeenStatus::New,
            Self::Duplicate(m) => SeenStatus::Duplicate(m.transaction_id.clone()),
            Self::Uncertain(m) => SeenStatus::Uncertain(m.transaction_id.clone()),
        }
    }
}

/// A row's status as the user saw it in the preview.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SeenStatus {
    New,
    Duplicate(String),
    Uncertain(String),
}

/// The suggested account for a row's other side.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Suggestion {
    /// The account's id, or `None` for an Unknown account not created yet.
    pub account_id: Option<String>,
    pub account_name: String,
    /// The rule that chose it, if any.
    pub rule_id: Option<String>,
}

/// One previewed row.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PreviewRow {
    pub row: StatementRow,
    pub status: RowStatus,
    pub suggestion: Suggestion,
}

/// What a commit would do to each row.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RowAction {
    /// Import a new row, skip a duplicate; an uncertain row needs a choice.
    Default,
    Import,
    Skip,
}

/// The user's decision for one row, aligned with the preview's rows.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RowDecision {
    pub action: RowAction,
    /// The other side's account (id or name); `None` takes the suggestion.
    pub counter_account: Option<String>,
    /// The status the user saw, checked against the vault at commit.
    pub seen: SeenStatus,
}

/// What a commit did.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct CommitSummary {
    pub imported: u32,
    pub skipped: u32,
    pub accounts_created: u32,
}

/// Check that `account_id` can receive an import in `commodity`; returns it
/// with its name.
///
/// # Errors
///
/// `NotFound` for an unknown account, `InvalidInput` for an archived one, a
/// commodity other than the account's, or an invalid symbol.
pub fn check_target(
    conn: &Connection,
    account_id: &str,
    commodity: Option<&str>,
) -> Result<accounts::Account, StorageError> {
    let account = accounts::get_account(conn, account_id, &ListOptions::default())?
        .filter(|a| !a.deleted)
        .ok_or_else(|| StorageError::NotFound("the import account doesn't exist".into()))?;
    if account.archived {
        return Err(StorageError::InvalidInput(
            "the import account is archived; restore it to import into it".into(),
        ));
    }
    if let Some(symbol) = commodity {
        super::commodities::validate_symbol(symbol)?;
    }
    if let Some(own) = account.commodity.as_deref().filter(|c| !c.is_empty())
        && commodity != Some(own)
    {
        return Err(StorageError::InvalidInput(format!(
            "the import account is in {own}; import this statement in {own}"
        )));
    }
    Ok(account)
}

/// Classify `rows` for an import into `account_id` in `commodity`.
///
/// # Errors
///
/// As [`check_target`], or [`StorageError::Database`].
pub fn preview(
    conn: &Connection,
    rows: Vec<StatementRow>,
    account_id: &str,
    commodity: Option<&str>,
) -> Result<Vec<PreviewRow>, StorageError> {
    check_target(conn, account_id, commodity)?;
    let existing = existing_postings(conn, &rows, account_id, commodity.unwrap_or(""))?;
    let statuses = match_rows(&rows, &existing);
    let rules = usable_rules(conn)?;
    let names = account_names(conn)?;
    Ok(rows
        .into_iter()
        .zip(statuses)
        .map(|(row, status)| {
            let matched = |e: usize| {
                let ex = &existing[e];
                MatchedTransaction {
                    transaction_id: ex.transaction_id.clone(),
                    date: ex.date.clone(),
                    description: ex.description.clone(),
                    amount: ex.amount,
                }
            };
            let status = match status {
                MatchStatus::New => RowStatus::New,
                MatchStatus::Duplicate { existing } => RowStatus::Duplicate(matched(existing)),
                MatchStatus::Uncertain { existing } => RowStatus::Uncertain(matched(existing)),
            };
            let suggestion = suggest(&row, &rules, &names);
            PreviewRow {
                row,
                status,
                suggestion,
            }
        })
        .collect())
}

/// Rules whose account is active and not archived, so a suggestion can be
/// posted to.
fn usable_rules(conn: &Connection) -> Result<Vec<ImportRule>, StorageError> {
    let usable: std::collections::HashSet<String> = conn
        .prepare("SELECT id FROM accounts WHERE deleted = 0 AND archived = 0")?
        .query_map([], |r| r.get(0))?
        .collect::<Result<_, _>>()?;
    Ok(import_rules::list_rules(conn)?
        .into_iter()
        .map(|r| r.rule)
        .filter(|r| usable.contains(&r.account_id))
        .collect())
}

/// Active account names → ids (archived included: an archived Unknown
/// account is reported at commit rather than duplicated).
fn account_names(conn: &Connection) -> Result<HashMap<String, String>, StorageError> {
    Ok(accounts::list_accounts(conn, &ListOptions::default())?
        .into_iter()
        .map(|a| (a.name, a.id))
        .collect())
}

fn suggest(
    row: &StatementRow,
    rules: &[ImportRule],
    names: &HashMap<String, String>,
) -> Suggestion {
    if let Some(rule) = find_rule(&row.description, rules) {
        let name = names
            .iter()
            .find(|(_, id)| **id == rule.account_id)
            .map(|(n, _)| n.clone())
            .unwrap_or_default();
        return Suggestion {
            account_id: Some(rule.account_id.clone()),
            account_name: name,
            rule_id: Some(rule.id.clone()),
        };
    }
    let name = if row.amount.is_sign_negative() {
        UNKNOWN_EXPENSE
    } else {
        UNKNOWN_INCOME
    };
    Suggestion {
        account_id: names.get(name).cloned(),
        account_name: name.to_string(),
        rule_id: None,
    }
}

/// Postings to `account_id` in `commodity` dated within the rows' range
/// (widened by the uncertain window), with inferred amounts resolved.
fn existing_postings(
    conn: &Connection,
    rows: &[StatementRow],
    account_id: &str,
    commodity: &str,
) -> Result<Vec<ExistingPosting>, StorageError> {
    let (Some(first), Some(last)) = (
        rows.iter().map(|r| r.date.as_str()).min(),
        rows.iter().map(|r| r.date.as_str()).max(),
    ) else {
        return Ok(Vec::new());
    };
    let shift = |date: &str, days: i64| {
        chrono::NaiveDate::parse_from_str(date, "%Y-%m-%d")
            .ok()
            .and_then(|d| d.checked_add_signed(chrono::Duration::days(days)))
            .map_or_else(|| date.to_string(), |d| d.format("%Y-%m-%d").to_string())
    };
    let (from, to) = (shift(first, -UNCERTAIN_DAYS), shift(last, UNCERTAIN_DAYS));
    let headers: Vec<(String, String, String, Option<String>)> = conn
        .prepare(
            "SELECT t.id, t.date, t.description, t.code FROM transactions t
             WHERE t.deleted = 0 AND t.date >= ?2 AND t.date <= ?3
               AND EXISTS (SELECT 1 FROM postings p
                           WHERE p.transaction_id = t.id AND p.account_id = ?1)
             ORDER BY t.date, t.id",
        )?
        .query_map(rusqlite::params![account_id, from, to], |r| {
            Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?))
        })?
        .collect::<Result<_, _>>()?;
    let mut postings_of = conn.prepare(
        "SELECT account_id, amount_quantity, amount_commodity FROM postings
         WHERE transaction_id = ?1 ORDER BY posting_order",
    )?;
    let mut existing = Vec::new();
    for (id, date, description, code) in headers {
        let postings: Vec<(String, Option<String>, Option<String>)> = postings_of
            .query_map([&id], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))?
            .collect::<Result<_, _>>()?;
        let mut quantities = Vec::with_capacity(postings.len());
        for (_, q, _) in &postings {
            match q.as_deref().map(quantity::parse_exact) {
                Some(Ok(q)) => quantities.push(Some(q)),
                None => quantities.push(None),
                // An unreadable stored amount: leave this transaction out.
                Some(Err(_)) => break,
            }
        }
        if quantities.len() != postings.len() {
            continue;
        }
        let amounts: Vec<PostingAmount<'_>> = postings
            .iter()
            .zip(&quantities)
            .map(|((_, _, c), q)| PostingAmount {
                quantity: *q,
                commodity: c.as_deref().unwrap_or(""),
            })
            .collect();
        let resolved = balancing::resolve_lenient(&amounts);
        for ((posting_account, _, _), amount) in postings.iter().zip(resolved) {
            if let Some(amount) = amount
                && posting_account == account_id
                && amount.commodity == commodity
            {
                existing.push(ExistingPosting {
                    transaction_id: id.clone(),
                    date: date.clone(),
                    description: description.clone(),
                    amount: amount.quantity,
                    code: code.clone(),
                });
            }
        }
    }
    Ok(existing)
}

/// Import `rows` into `account_id` in `commodity` with the user's
/// `decisions` (one per row, in order), inside the caller's transaction.
///
/// # Errors
///
/// `Conflict` when the vault changed since the preview (re-preview and ask
/// again), `InvalidInput` for an undecided uncertain row, a decision count
/// that doesn't match, or a counter-account that's the import account, and
/// as [`check_target`] and transaction creation.
pub fn commit_in(
    db_tx: &rusqlite::Transaction<'_>,
    rows: Vec<StatementRow>,
    account_id: &str,
    commodity: Option<&str>,
    decisions: &[RowDecision],
) -> Result<CommitSummary, StorageError> {
    if decisions.len() != rows.len() {
        return Err(StorageError::Conflict(
            "the statement changed since the preview; review the import again".into(),
        ));
    }
    let previewed = preview(db_tx, rows, account_id, commodity)?;
    if previewed
        .iter()
        .zip(decisions)
        .any(|(p, d)| p.status.key() != d.seen)
    {
        return Err(StorageError::Conflict(
            "the ledger changed since the preview; review the import again".into(),
        ));
    }

    let mut summary = CommitSummary::default();
    let mut created: HashMap<String, String> = HashMap::new();
    for (p, decision) in previewed.into_iter().zip(decisions) {
        let import = match (decision.action, &p.status) {
            (RowAction::Import, _) | (RowAction::Default, RowStatus::New) => true,
            (RowAction::Skip, _) | (RowAction::Default, RowStatus::Duplicate(_)) => false,
            (RowAction::Default, RowStatus::Uncertain(_)) => {
                return Err(StorageError::InvalidInput(format!(
                    "line {}: choose whether to import this possible duplicate",
                    p.row.line
                )));
            }
        };
        if !import {
            summary.skipped += 1;
            continue;
        }
        let counter = if let Some(account) = &decision.counter_account {
            resolve_account(db_tx, account)?
        } else if let Some(id) = &p.suggestion.account_id {
            id.clone()
        } else {
            let name = p.suggestion.account_name.clone();
            if let Some(id) = created.get(&name) {
                id.clone()
            } else {
                let id = create_unknown(db_tx, &name)?;
                summary.accounts_created += 1;
                created.insert(name, id.clone());
                id
            }
        };
        if counter == account_id {
            return Err(StorageError::InvalidInput(format!(
                "line {}: the other account can't be the import account",
                p.row.line
            )));
        }
        let commodity = commodity.map(str::to_string);
        let input = NewTransaction {
            date: p.row.date,
            status: TransactionStatus::Cleared,
            code: p.row.code,
            description: p.row.description,
            comment: None,
            postings: vec![
                NewPosting {
                    account_id: account_id.to_string(),
                    amount_quantity: Some(p.row.amount.to_string()),
                    amount_commodity: commodity.clone(),
                    balance_assertion_quantity: None,
                    balance_assertion_commodity: None,
                },
                NewPosting {
                    account_id: counter,
                    amount_quantity: Some(negate(p.row.amount).to_string()),
                    amount_commodity: commodity,
                    balance_assertion_quantity: None,
                    balance_assertion_commodity: None,
                },
            ],
            tags: Vec::new(),
        };
        transactions::create_transaction_with_sync_in(db_tx, &input, &next_context(db_tx)?)?;
        summary.imported += 1;
    }
    Ok(summary)
}

fn negate(amount: Decimal) -> Decimal {
    if amount.is_zero() {
        Decimal::ZERO
    } else {
        -amount
    }
}

fn resolve_account(conn: &Connection, id_or_name: &str) -> Result<String, StorageError> {
    if let Some(a) =
        accounts::get_account(conn, id_or_name, &ListOptions::default())?.filter(|a| !a.deleted)
    {
        return Ok(a.id);
    }
    accounts::get_account_by_name(conn, id_or_name)?
        .map(|a| a.id)
        .ok_or_else(|| StorageError::NotFound("a chosen account doesn't exist".into()))
}

fn create_unknown(db_tx: &rusqlite::Transaction<'_>, name: &str) -> Result<String, StorageError> {
    let account_type = if name == UNKNOWN_INCOME {
        AccountType::Income
    } else {
        AccountType::Expense
    };
    accounts::validate_account_name(name, account_type)?;
    accounts::ensure_account_name_free(db_tx, name, None)?;
    let account = accounts::create_account_with_sync_in(
        db_tx,
        &NewAccount {
            name: name.to_string(),
            account_type,
            commodity: None,
            parent_id: None,
            note: None,
        },
        &next_context(db_tx)?,
    )?;
    Ok(account.id)
}

fn next_context(conn: &Connection) -> Result<SyncContext, StorageError> {
    Ok(SyncContext {
        device_id: sync::device_id(conn)?,
        lamport_clock: sync::tick_lamport(conn)?,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::import::rules::MatchType;
    use crate::storage::schema::initialize;

    fn setup() -> (Connection, String) {
        let mut conn = Connection::open_in_memory().unwrap();
        initialize(&mut conn).unwrap();
        let ctx = next_context(&conn).unwrap();
        let checking = accounts::create_account_with_sync(
            &conn,
            &NewAccount {
                name: "Assets:Checking".into(),
                account_type: AccountType::Asset,
                commodity: Some("USD".into()),
                parent_id: None,
                note: None,
            },
            &ctx,
        )
        .unwrap()
        .id;
        (conn, checking)
    }

    fn row(
        line: usize,
        date: &str,
        description: &str,
        amount: &str,
        code: Option<&str>,
    ) -> StatementRow {
        StatementRow {
            line,
            date: date.into(),
            description: description.into(),
            amount: amount.parse().unwrap(),
            code: code.map(String::from),
        }
    }

    fn statement() -> Vec<StatementRow> {
        vec![
            row(2, "2024-01-15", "WHOLE FOODS", "-42.50", Some("F1")),
            row(3, "2024-01-16", "PAYROLL", "2500.00", Some("F2")),
            row(4, "2024-01-16", "COFFEE", "-4.50", None),
        ]
    }

    fn defaults(preview: &[PreviewRow]) -> Vec<RowDecision> {
        preview
            .iter()
            .map(|p| RowDecision {
                action: RowAction::Default,
                counter_account: None,
                seen: p.status.key(),
            })
            .collect()
    }

    fn commit(
        conn: &Connection,
        rows: Vec<StatementRow>,
        account: &str,
        decisions: &[RowDecision],
    ) -> Result<CommitSummary, StorageError> {
        let tx = conn.unchecked_transaction().unwrap();
        let summary = commit_in(&tx, rows, account, Some("USD"), decisions)?;
        tx.commit().unwrap();
        Ok(summary)
    }

    fn transaction_count(conn: &Connection) -> usize {
        transactions::list_transactions(conn, &ListOptions::default())
            .unwrap()
            .len()
    }

    #[test]
    fn first_import_creates_balanced_cleared_transactions_and_unknown_accounts() {
        let (conn, checking) = setup();
        let p = preview(&conn, statement(), &checking, Some("USD")).unwrap();
        assert!(p.iter().all(|r| r.status == RowStatus::New));
        assert_eq!(p[0].suggestion.account_name, UNKNOWN_EXPENSE);
        assert_eq!(p[1].suggestion.account_name, UNKNOWN_INCOME);
        let summary = commit(&conn, statement(), &checking, &defaults(&p)).unwrap();
        assert_eq!(
            summary,
            CommitSummary {
                imported: 3,
                skipped: 0,
                accounts_created: 2
            }
        );
        let txns = transactions::list_transactions(&conn, &ListOptions::default()).unwrap();
        let wf = txns
            .iter()
            .find(|t| t.description == "WHOLE FOODS")
            .unwrap();
        assert_eq!(wf.code.as_deref(), Some("F1"));
        assert_eq!(wf.status, TransactionStatus::Cleared);
        assert_eq!(wf.postings[0].amount_quantity.as_deref(), Some("-42.50"));
        assert_eq!(wf.postings[1].amount_quantity.as_deref(), Some("42.50"));
        assert_eq!(wf.postings[1].amount_commodity.as_deref(), Some("USD"));
    }

    #[test]
    fn reimporting_the_same_statement_creates_nothing() {
        let (conn, checking) = setup();
        let p = preview(&conn, statement(), &checking, Some("USD")).unwrap();
        commit(&conn, statement(), &checking, &defaults(&p)).unwrap();
        let again = preview(&conn, statement(), &checking, Some("USD")).unwrap();
        assert!(
            again
                .iter()
                .all(|r| matches!(r.status, RowStatus::Duplicate(_)))
        );
        let summary = commit(&conn, statement(), &checking, &defaults(&again)).unwrap();
        assert_eq!(summary.imported, 0);
        assert_eq!(summary.skipped, 3);
        assert_eq!(transaction_count(&conn), 3);
    }

    #[test]
    fn duplicates_are_scoped_to_account_and_commodity() {
        let (conn, checking) = setup();
        let p = preview(&conn, statement(), &checking, Some("USD")).unwrap();
        commit(&conn, statement(), &checking, &defaults(&p)).unwrap();
        let ctx = next_context(&conn).unwrap();
        let savings = accounts::create_account_with_sync(
            &conn,
            &NewAccount {
                name: "Assets:Savings".into(),
                account_type: AccountType::Asset,
                commodity: None,
                parent_id: None,
                note: None,
            },
            &ctx,
        )
        .unwrap()
        .id;
        let other_account = preview(&conn, statement(), &savings, Some("USD")).unwrap();
        assert!(other_account.iter().all(|r| r.status == RowStatus::New));
        let other_commodity = preview(&conn, statement(), &savings, Some("EUR")).unwrap();
        assert!(other_commodity.iter().all(|r| r.status == RowStatus::New));
    }

    #[test]
    fn uncertain_rows_need_a_choice_and_a_choice_is_honoured() {
        let (conn, checking) = setup();
        let first = vec![row(2, "2024-01-15", "STORE", "-10.00", None)];
        let p = preview(&conn, first.clone(), &checking, Some("USD")).unwrap();
        commit(&conn, first, &checking, &defaults(&p)).unwrap();

        let second = vec![row(2, "2024-01-17", "SHOP", "-10.00", None)];
        let p = preview(&conn, second.clone(), &checking, Some("USD")).unwrap();
        assert!(matches!(p[0].status, RowStatus::Uncertain(_)));
        assert!(matches!(
            commit(&conn, second.clone(), &checking, &defaults(&p)),
            Err(StorageError::InvalidInput(_))
        ));
        let mut decisions = defaults(&p);
        decisions[0].action = RowAction::Import;
        assert_eq!(
            commit(&conn, second, &checking, &decisions)
                .unwrap()
                .imported,
            1
        );
        assert_eq!(transaction_count(&conn), 2);
    }

    #[test]
    fn a_stale_preview_is_refused_and_writes_nothing() {
        let (conn, checking) = setup();
        let p = preview(&conn, statement(), &checking, Some("USD")).unwrap();
        let stale = defaults(&p);
        commit(&conn, statement(), &checking, &stale).unwrap();
        assert!(matches!(
            commit(&conn, statement(), &checking, &stale),
            Err(StorageError::Conflict(_))
        ));
        assert_eq!(transaction_count(&conn), 3);
    }

    #[test]
    fn rules_suggest_and_the_users_choice_wins() {
        let (conn, checking) = setup();
        let ctx = next_context(&conn).unwrap();
        let groceries = accounts::create_account_with_sync(
            &conn,
            &NewAccount {
                name: "Expenses:Groceries".into(),
                account_type: AccountType::Expense,
                commodity: None,
                parent_id: None,
                note: None,
            },
            &ctx,
        )
        .unwrap()
        .id;
        let tx = conn.unchecked_transaction().unwrap();
        import_rules::create_rule_with_sync_in(
            &tx,
            "whole foods",
            MatchType::Contains,
            &groceries,
            &next_context(&tx).unwrap(),
        )
        .unwrap();
        tx.commit().unwrap();
        let p = preview(&conn, statement(), &checking, Some("USD")).unwrap();
        assert_eq!(
            p[0].suggestion.account_id.as_deref(),
            Some(groceries.as_str())
        );
        assert!(p[0].suggestion.rule_id.is_some());

        let mut decisions = defaults(&p);
        decisions[2].counter_account = Some("Expenses:Groceries".into());
        commit(&conn, statement(), &checking, &decisions).unwrap();
        let txns = transactions::list_transactions(&conn, &ListOptions::default()).unwrap();
        for d in ["WHOLE FOODS", "COFFEE"] {
            let t = txns.iter().find(|t| t.description == d).unwrap();
            assert_eq!(t.postings[1].account_id, groceries, "{d}");
        }
    }

    #[test]
    fn the_target_must_be_usable() {
        let (conn, checking) = setup();
        assert!(matches!(
            preview(&conn, statement(), &checking, Some("EUR")),
            Err(StorageError::InvalidInput(_))
        ));
        assert!(matches!(
            preview(&conn, statement(), "nope", Some("USD")),
            Err(StorageError::NotFound(_))
        ));
        let p = preview(&conn, statement(), &checking, Some("USD")).unwrap();
        let mut decisions = defaults(&p);
        decisions[0].counter_account = Some(checking.clone());
        assert!(matches!(
            commit(&conn, statement(), &checking, &decisions),
            Err(StorageError::InvalidInput(_))
        ));
        assert_eq!(transaction_count(&conn), 0);
    }

    #[test]
    fn inferred_amounts_on_existing_transactions_are_matched() {
        let (conn, checking) = setup();
        let ctx = next_context(&conn).unwrap();
        let food = accounts::create_account_with_sync(
            &conn,
            &NewAccount {
                name: "Expenses:Food".into(),
                account_type: AccountType::Expense,
                commodity: None,
                parent_id: None,
                note: None,
            },
            &ctx,
        )
        .unwrap()
        .id;
        transactions::create_transaction_with_sync(
            &conn,
            &NewTransaction {
                date: "2024-01-16".into(),
                status: TransactionStatus::Unmarked,
                code: None,
                description: "coffee".into(),
                comment: None,
                postings: vec![
                    NewPosting {
                        account_id: food,
                        amount_quantity: Some("4.5".into()),
                        amount_commodity: Some("USD".into()),
                        balance_assertion_quantity: None,
                        balance_assertion_commodity: None,
                    },
                    NewPosting {
                        account_id: checking.clone(),
                        amount_quantity: None,
                        amount_commodity: None,
                        balance_assertion_quantity: None,
                        balance_assertion_commodity: None,
                    },
                ],
                tags: Vec::new(),
            },
            &next_context(&conn).unwrap(),
        )
        .unwrap();
        let p = preview(&conn, statement(), &checking, Some("USD")).unwrap();
        assert!(matches!(p[2].status, RowStatus::Duplicate(_)));
    }
}
