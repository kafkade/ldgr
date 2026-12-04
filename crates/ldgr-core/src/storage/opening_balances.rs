//! Opening balances (release-alpha R-04).
//!
//! An opening-balance entry is one balanced transaction: a posting per account
//! with its starting amount, plus one offsetting posting per commodity against
//! an equity account (by default `Equity:Opening Balances`, created when
//! missing). Everything is written inside the caller's SQL transaction, so the
//! accounts, the transaction and their outbox events commit together.

use std::collections::BTreeMap;

use rust_decimal::Decimal;

use crate::accounting::quantity::checked_exact_add;

use super::accounts::{self, AccountType, ListOptions, NewAccount};
use super::error::StorageError;
use super::sync::{self, SyncContext};
use super::transactions::{self, NewPosting, NewTransaction, TransactionStatus};

/// The equity account used when the caller doesn't name one.
pub const DEFAULT_OPENING_EQUITY: &str = "Equity:Opening Balances";

/// One account's starting balance.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OpeningBalance {
    /// Account id.
    pub account_id: String,
    /// Exact amount; must not be zero.
    pub amount: Decimal,
    /// Commodity, or `None` for the account's unnamed default.
    pub commodity: Option<String>,
}

/// Record opening balances dated `date` as one balanced transaction and
/// return its id.
///
/// `equity_account` is an account id or name of type equity; `None` uses
/// [`DEFAULT_OPENING_EQUITY`], creating it if it doesn't exist.
///
/// # Errors
///
/// `InvalidInput` when there are no entries, an amount is zero, an account
/// appears twice for the same commodity, an entry targets the equity account,
/// the equity account isn't of type equity, an account is archived, or a total
/// can't be represented exactly. `NotFound` for an unknown account.
pub fn record_opening_balances_in(
    db_tx: &rusqlite::Transaction<'_>,
    date: &str,
    balances: &[OpeningBalance],
    equity_account: Option<&str>,
) -> Result<String, StorageError> {
    let invalid = |why: String| StorageError::InvalidInput(why);
    if balances.is_empty() {
        return Err(invalid("opening balances need at least one account".into()));
    }

    let equity_id = resolve_equity(db_tx, equity_account)?;

    let mut seen = std::collections::BTreeSet::new();
    let mut totals: BTreeMap<Option<String>, Decimal> = BTreeMap::new();
    let mut postings = Vec::with_capacity(balances.len() + 1);
    for b in balances {
        let account = accounts::get_account(db_tx, &b.account_id, &ListOptions::default())?
            .ok_or_else(|| StorageError::NotFound(format!("account '{}'", b.account_id)))?;
        if account.id == equity_id {
            return Err(invalid(format!(
                "'{}' is the equity account the opening balances are posted against",
                account.name
            )));
        }
        if b.amount.is_zero() {
            return Err(invalid(format!(
                "the opening balance of '{}' is zero",
                account.name
            )));
        }
        if !seen.insert((account.id.clone(), b.commodity.clone())) {
            return Err(invalid(format!(
                "'{}' appears more than once for the same commodity",
                account.name
            )));
        }
        let total = totals.entry(b.commodity.clone()).or_insert(Decimal::ZERO);
        *total = checked_exact_add(*total, b.amount)
            .ok_or_else(|| invalid("the opening balances can't be totalled exactly".into()))?;
        postings.push(NewPosting {
            account_id: account.id,
            amount_quantity: Some(b.amount.to_string()),
            amount_commodity: b.commodity.clone(),
            balance_assertion_quantity: None,
            balance_assertion_commodity: None,
        });
    }
    for (commodity, total) in totals {
        if !total.is_zero() {
            postings.push(NewPosting {
                account_id: equity_id.clone(),
                amount_quantity: Some((-total).to_string()),
                amount_commodity: commodity,
                balance_assertion_quantity: None,
                balance_assertion_commodity: None,
            });
        }
    }

    let input = NewTransaction {
        date: date.to_string(),
        status: TransactionStatus::Cleared,
        code: None,
        description: "Opening balances".into(),
        comment: None,
        postings,
    };
    let ctx = next_context(db_tx)?;
    Ok(transactions::create_transaction_with_sync_in(db_tx, &input, &ctx)?.id)
}

/// The equity account's id: the named one (which must be of type equity), or
/// the default one, created if missing.
fn resolve_equity(
    db_tx: &rusqlite::Transaction<'_>,
    equity_account: Option<&str>,
) -> Result<String, StorageError> {
    let wanted = equity_account.unwrap_or(DEFAULT_OPENING_EQUITY);
    let existing = match accounts::get_account(db_tx, wanted, &ListOptions::default())? {
        Some(a) => Some(a),
        None => accounts::get_account_by_name(db_tx, wanted)?,
    };
    match existing {
        Some(a) if a.account_type != AccountType::Equity => Err(StorageError::InvalidInput(
            format!("'{}' is not an equity account", a.name),
        )),
        Some(a) => Ok(a.id),
        None if equity_account.is_some() => {
            Err(StorageError::NotFound(format!("account '{wanted}'")))
        }
        None => {
            accounts::ensure_account_name_free(db_tx, DEFAULT_OPENING_EQUITY, None)?;
            let ctx = next_context(db_tx)?;
            Ok(accounts::create_account_with_sync_in(
                db_tx,
                &NewAccount {
                    name: DEFAULT_OPENING_EQUITY.into(),
                    account_type: AccountType::Equity,
                    commodity: None,
                    parent_id: None,
                    note: None,
                },
                &ctx,
            )?
            .id)
        }
    }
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
    use crate::accounting::quantity::parse_exact;
    use crate::storage::schema;

    fn setup() -> rusqlite::Connection {
        let conn = rusqlite::Connection::open_in_memory().unwrap();
        schema::initialize(&conn).unwrap();
        conn
    }

    fn account(tx: &rusqlite::Transaction<'_>, name: &str, account_type: AccountType) -> String {
        let ctx = next_context(tx).unwrap();
        accounts::create_account_with_sync_in(
            tx,
            &NewAccount {
                name: name.into(),
                account_type,
                commodity: None,
                parent_id: None,
                note: None,
            },
            &ctx,
        )
        .unwrap()
        .id
    }

    fn balance(account_id: &str, amount: &str, commodity: &str) -> OpeningBalance {
        OpeningBalance {
            account_id: account_id.into(),
            amount: parse_exact(amount).unwrap(),
            commodity: Some(commodity.into()),
        }
    }

    #[test]
    fn posts_one_balanced_transaction_per_commodity_against_default_equity() {
        let conn = setup();
        let tx = conn.unchecked_transaction().unwrap();
        let cash = account(&tx, "Assets:Cash", AccountType::Asset);
        let card = account(&tx, "Liabilities:Card", AccountType::Liability);
        let eur = account(&tx, "Assets:Euro", AccountType::Asset);
        let id = record_opening_balances_in(
            &tx,
            "2024-01-01",
            &[
                balance(&cash, "100.50", "USD"),
                balance(&card, "-20", "USD"),
                balance(&eur, "5", "EUR"),
            ],
            None,
        )
        .unwrap();
        tx.commit().unwrap();

        let txn = transactions::get_transaction(&conn, &id, &ListOptions::default())
            .unwrap()
            .unwrap();
        assert_eq!(txn.description, "Opening balances");
        let equity = accounts::get_account_by_name(&conn, DEFAULT_OPENING_EQUITY)
            .unwrap()
            .unwrap();
        assert_eq!(equity.account_type, AccountType::Equity);
        let offsets: Vec<_> = txn
            .postings
            .iter()
            .filter(|p| p.account_id == equity.id)
            .map(|p| {
                (
                    p.amount_commodity.clone().unwrap(),
                    p.amount_quantity.clone().unwrap(),
                )
            })
            .collect();
        assert_eq!(
            offsets,
            [("EUR".into(), "-5".into()), ("USD".into(), "-80.50".into())]
        );
    }

    #[test]
    fn rejects_bad_entries_and_writes_nothing() {
        let conn = setup();
        let tx = conn.unchecked_transaction().unwrap();
        let cash = account(&tx, "Assets:Cash", AccountType::Asset);
        let food = account(&tx, "Expenses:Food", AccountType::Expense);
        tx.commit().unwrap();

        for (entries, equity) in [
            (vec![], None),
            (vec![balance(&cash, "0", "USD")], None),
            (
                vec![balance(&cash, "1", "USD"), balance(&cash, "2", "USD")],
                None,
            ),
            (vec![balance(&cash, "1", "USD")], Some(food.as_str())),
            (vec![balance("missing", "1", "USD")], None),
        ] {
            let tx = conn.unchecked_transaction().unwrap();
            assert!(record_opening_balances_in(&tx, "2024-01-01", &entries, equity).is_err());
            drop(tx);
        }
        assert!(
            transactions::list_transactions(&conn, &ListOptions::default())
                .unwrap()
                .is_empty()
        );
        assert!(
            accounts::get_account_by_name(&conn, DEFAULT_OPENING_EQUITY)
                .unwrap()
                .is_none()
        );
    }

    #[test]
    fn refuses_an_archived_account() {
        let conn = setup();
        let tx = conn.unchecked_transaction().unwrap();
        let cash = account(&tx, "Assets:Cash", AccountType::Asset);
        let ctx = next_context(&tx).unwrap();
        accounts::set_account_archived_with_sync_in(&tx, &cash, true, &ctx).unwrap();
        let err =
            record_opening_balances_in(&tx, "2024-01-01", &[balance(&cash, "1", "USD")], None)
                .unwrap_err();
        assert!(err.to_string().contains("archived"), "{err}");
    }
}
