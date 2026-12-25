//! Ordered reads of stored transactions shared by reports and exports: one
//! read snapshot, register order `(date, id, posting_order)`, amounts resolved
//! as in the register, and cancellation polled while reading.

use chrono::NaiveDate;
use rusqlite::Connection;

use super::error::StorageError;
use super::register::{StoredPosting, resolve_postings, text};
use crate::accounting::balancing::ResolvedAmount;

const CANCELLED: &str = "cancelled because the vault was locked";

pub(crate) enum DateFilter<'a> {
    UpTo(&'a str),
    Between(&'a str, &'a str),
}

/// Call `f` with each non-deleted transaction's date, postings and resolved
/// amounts, in register order.
pub(crate) fn scan(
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

/// A stored balance assertion: its quantity text (`None` when unreadable
/// as exact decimal text) and commodity.
pub(crate) struct StoredAssertion {
    pub(crate) quantity: Option<rust_decimal::Decimal>,
    pub(crate) commodity: String,
}

/// A non-deleted transaction with everything an export writes.
pub(crate) struct FullTransaction {
    pub(crate) id: String,
    pub(crate) date: String,
    pub(crate) status: String,
    pub(crate) code: Option<String>,
    pub(crate) description: String,
    pub(crate) comment: Option<String>,
    pub(crate) postings: Vec<StoredPosting>,
    /// One per posting.
    pub(crate) assertions: Vec<Option<StoredAssertion>>,
    /// One per posting, as the register resolves them.
    pub(crate) resolved: Vec<Option<ResolvedAmount>>,
}

/// Call `f` with every non-deleted transaction that has postings, whole, in
/// register order.
pub(crate) fn scan_full(
    conn: &Connection,
    cancelled: &dyn Fn() -> bool,
    mut f: impl FnMut(FullTransaction) -> Result<(), StorageError>,
) -> Result<(), StorageError> {
    let mut stmt = conn.prepare(
        "SELECT t.id, t.date, t.status, t.code, t.description,
                p.id, p.account_id, p.amount_quantity, p.amount_commodity,
                t.comment, p.balance_assertion_quantity, p.balance_assertion_commodity
         FROM transactions t JOIN postings p ON p.transaction_id = t.id
         WHERE t.deleted = 0
         ORDER BY t.date, t.id, p.posting_order",
    )?;
    let mut rows = stmt.query([])?;
    let mut current: Option<FullTransaction> = None;
    let mut read = 0usize;
    loop {
        let row = rows.next()?;
        let same = match (row, &current) {
            (Some(r), Some(t)) => text(r, 0)? == Some(t.id.as_str()),
            _ => false,
        };
        if !same && let Some(mut t) = current.take() {
            t.resolved = resolve_postings(&t.postings);
            f(t)?;
        }
        let Some(row) = row else { break };
        read += 1;
        if read.is_multiple_of(4096) {
            check(cancelled)?;
        }
        if current.is_none() {
            current = Some(FullTransaction {
                id: row.get(0)?,
                date: row.get(1)?,
                status: row.get(2)?,
                code: row.get(3)?,
                description: row.get(4)?,
                comment: row.get(9)?,
                postings: Vec::new(),
                assertions: Vec::new(),
                resolved: Vec::new(),
            });
        }
        let t = current.as_mut().expect("set above");
        t.postings.push(StoredPosting::from_row(row)?);
        let assertion = match (text(row, 10), text(row, 11)) {
            (Ok(None), _) => None,
            (Ok(Some(q)), c) => Some(StoredAssertion {
                quantity: crate::accounting::quantity::parse_exact(q).ok(),
                commodity: c.ok().flatten().unwrap_or_default().to_string(),
            }),
            (Err(_), c) => Some(StoredAssertion {
                quantity: None,
                commodity: c.ok().flatten().unwrap_or_default().to_string(),
            }),
        };
        t.assertions.push(assertion);
    }
    check(cancelled)
}

pub(crate) fn check(cancelled: &dyn Fn() -> bool) -> Result<(), StorageError> {
    if cancelled() {
        Err(StorageError::Conflict(CANCELLED.into()))
    } else {
        Ok(())
    }
}

/// One read transaction for the whole read, so accounts, prices and
/// postings describe the same state. A caller already inside a transaction
/// keeps it (its reads are already consistent).
pub(crate) fn read_snapshot(
    conn: &Connection,
) -> Result<Option<rusqlite::Transaction<'_>>, StorageError> {
    Ok(if conn.is_autocommit() {
        Some(conn.unchecked_transaction()?)
    } else {
        None
    })
}

/// A civil `YYYY-MM-DD` date naming a real day.
pub(crate) fn parse_civil(date: &str) -> Result<NaiveDate, StorageError> {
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
