//! The Dashboard's figures (spec 008): where the owner stands at a civil
//! date, read from one snapshot of the store.
//!
//! Design: `specs/008-departure-board-dashboard/` (research R2–R6, data
//! model).
//!
//! # Semantics
//!
//! - **Reading.** One ordered [`scan`] of every transaction dated on or before
//!   `today`, folded exactly as the balance sheet folds it, so net worth here
//!   equals [`reports::balance_sheet`]'s at the same date, flags included.
//!   Nothing dated after `today` is read, except for [`Dashboard::recent`].
//! - **Change.** Per commodity, net worth at `today` minus net worth at the
//!   end of the previous month, over the union of their commodities (a
//!   missing side counts as zero). A commodity inexact or incomplete on either
//!   side has no amount and keeps the flag. Zero changes are kept.
//! - **Followed account.** The first active asset account, in listing order,
//!   whose last segment is "checking" ignoring case. Nothing is stored.
//! - **Month line.** The followed account's balance in one commodity: its
//!   declared commodity; without one, the commodity with the most postings on
//!   the account this month, then the opening balance's commodity, then the
//!   first by symbol. The opening is the balance at the end of the previous
//!   month; each day from the 1st to `today` has its end-of-day balance. From
//!   the first amount that can't be read or inferred, no later day has one.
//!   The lowest day is the minimum, the earliest on a tie; the opening doesn't
//!   count.
//! - **Tiles.** Active asset and liability accounts with an own balance or a
//!   flag at `today`, in listing order, in ledger signs (liabilities
//!   negative), as the Accounts screen shows them.
//! - **Recent.** The five most recent non-deleted transactions by
//!   `(date, id)`, newest first, whatever their date.
//! - **Privacy.** `Debug` output omits names and amounts.

use std::collections::{BTreeMap, HashMap};

use chrono::{Datelike, NaiveDate};
use rusqlite::Connection;
use rust_decimal::Decimal;

use super::accounts::{Account, AccountType, ListOptions};
use super::error::StorageError;
use super::reports::{self, Acc, ReportValue, SectionKind};
use super::scan::{DateFilter, check, parse_civil, read_snapshot, scan};
use super::transactions::{self, Transaction};
use crate::accounting::quantity;

/// How many transactions [`Dashboard::recent`] lists.
pub const RECENT: usize = 5;

/// Everything the Dashboard shows at one date.
#[derive(Clone)]
pub struct Dashboard {
    pub today: String,
    /// The first day of `today`'s month.
    pub month_begin: String,
    /// The last day of `today`'s month.
    pub month_end: String,
    /// Net worth at `today`, with no conversion.
    pub net_worth: ReportValue,
    /// Net worth at `today` minus net worth at the end of the previous month.
    pub change: ReportValue,
    /// The followed account's month; `None` when no account is followed.
    pub month: Option<MonthLine>,
    pub tiles: Vec<Tile>,
    /// Newest first; at most [`RECENT`].
    pub recent: Vec<Transaction>,
    /// Whether any account exists, archived ones included.
    pub has_accounts: bool,
}

/// The followed account's balance through the month.
#[derive(Clone, PartialEq, Eq)]
pub struct MonthLine {
    pub account_id: String,
    pub account_name: String,
    /// The commodity drawn; empty when the account has never held one.
    pub commodity: String,
    /// Other commodities the account holds at `today`, sorted.
    pub other_commodities: Vec<String>,
    /// The balance at the end of the previous month; `None` when unknown.
    pub opening: Option<Decimal>,
    /// One per day from the first of the month to `today`.
    pub days: Vec<Day>,
    /// The lowest of `days`, the earliest on a tie.
    pub lowest: Option<Day>,
    /// Some balance is unknown because an amount can't be read.
    pub incomplete: bool,
}

/// An end-of-day balance.
#[derive(Clone, PartialEq, Eq)]
pub struct Day {
    pub date: String,
    /// `None` when an amount up to that day can't be read.
    pub balance: Option<Decimal>,
}

/// One account's balance at `today`, in ledger signs.
#[derive(Clone, PartialEq, Eq)]
pub struct Tile {
    pub account_id: String,
    pub name: String,
    pub account_type: AccountType,
    pub balance: ReportValue,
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
redacted_debug!(Dashboard, MonthLine, Day, Tile);

/// The Dashboard at `today` (civil `YYYY-MM-DD`).
///
/// # Errors
///
/// [`StorageError::InvalidInput`] for a malformed date,
/// [`StorageError::Conflict`] when `cancelled` returns `true`, and database
/// errors. Ledger data never fails it.
pub fn dashboard(
    conn: &Connection,
    today: &str,
    cancelled: &dyn Fn() -> bool,
) -> Result<Dashboard, StorageError> {
    let day = parse_civil(today)?;
    let begin = day.with_day(1).ok_or_else(|| invalid(today))?;
    let end = last_of_month(day).ok_or_else(|| invalid(today))?;
    let begin_s = civil(begin);

    let snapshot = read_snapshot(conn)?;
    let read: &Connection = snapshot.as_deref().unwrap_or(conn);
    let accounts = reports::all_accounts(read)?;
    let followed = followed_account(&accounts).map(|a| (a.id.clone(), a));
    let followed_id = followed.as_ref().map(|(id, _)| id.as_str());

    let mut own: HashMap<String, Acc> = HashMap::new();
    // Net worth and the followed account at the end of the previous month,
    // taken when the scan first reaches this month.
    let mut before: Option<(Acc, Acc)> = None;
    // The followed account after each day of this month with postings to it.
    let mut days_seen: BTreeMap<String, Acc> = BTreeMap::new();
    let mut counts: BTreeMap<String, usize> = BTreeMap::new();
    scan(
        read,
        &DateFilter::UpTo(today),
        cancelled,
        |date, postings, resolved| {
            let this_month = date >= begin_s.as_str();
            if this_month && before.is_none() {
                before = Some(snapshot_of(&accounts, &own, followed_id));
            }
            let touches =
                followed_id.filter(|f| this_month && postings.iter().any(|p| p.account_id == *f));
            if let Some(f) = touches {
                for (p, r) in postings.iter().zip(&resolved) {
                    if p.account_id != f {
                        continue;
                    }
                    let commodity = r.as_ref().map_or(p.commodity.as_str(), |r| &r.commodity);
                    if !commodity.is_empty() {
                        *counts.entry(commodity.to_string()).or_default() += 1;
                    }
                }
            }
            reports::fold(&mut own, postings, resolved);
            if let Some(f) = touches {
                days_seen.insert(date.to_string(), own.get(f).cloned().unwrap_or_default());
            }
            Ok(())
        },
    )?;
    let (net_before, opening) = before.unwrap_or_else(|| snapshot_of(&accounts, &own, followed_id));
    let net_now = reports::net_worth_acc(&accounts, &own);

    let month = followed.map(|(id, account)| {
        let now = own.get(&id).cloned().unwrap_or_default();
        month_line(account, &opening, &now, &days_seen, &counts, begin, day)
    });

    let mut tiles = Vec::new();
    for (kind, account_type) in [
        (SectionKind::Assets, AccountType::Asset),
        (SectionKind::Liabilities, AccountType::Liability),
    ] {
        for b in reports::own_balances(kind, &accounts, &own) {
            if b.archived || (b.value.amounts.is_empty() && !b.value.is_flagged()) {
                continue;
            }
            tiles.push(Tile {
                account_id: b.account_id,
                name: b.name,
                account_type,
                balance: b.value,
            });
        }
    }

    let recent = recent_transactions(read)?;
    check(cancelled)?;
    Ok(Dashboard {
        today: today.to_string(),
        month_begin: begin_s,
        month_end: civil(end),
        net_worth: reports::value(&net_now, false, None),
        change: change(&net_now, &net_before),
        month,
        tiles,
        recent,
        has_accounts: accounts.iter().any(|a| !a.deleted),
    })
}

/// Net worth, and the followed account's accumulation, as they stand.
fn snapshot_of(
    accounts: &[Account],
    own: &HashMap<String, Acc>,
    followed: Option<&str>,
) -> (Acc, Acc) {
    (
        reports::net_worth_acc(accounts, own),
        followed
            .and_then(|f| own.get(f).cloned())
            .unwrap_or_default(),
    )
}

fn followed_account(accounts: &[Account]) -> Option<&Account> {
    accounts
        .iter()
        .filter(|a| {
            !a.deleted
                && !a.archived
                && a.account_type == AccountType::Asset
                && a.name
                    .rsplit(':')
                    .next()
                    .is_some_and(|leaf| leaf.eq_ignore_ascii_case("checking"))
        })
        .min_by_key(|a| reports::name_order(&a.name))
}

/// `now − before` per commodity (see the module docs).
fn change(now: &Acc, before: &Acc) -> ReportValue {
    let now = reports::value(now, false, None);
    let before = reports::value(before, false, None);
    let mut commodities: Vec<&String> = [&now, &before]
        .iter()
        .flat_map(|v| {
            v.amounts
                .iter()
                .map(|(c, _)| c)
                .chain(&v.inexact)
                .chain(&v.incomplete)
        })
        .collect();
    commodities.sort();
    commodities.dedup();
    let amount = |v: &ReportValue, c: &str| {
        v.amounts
            .iter()
            .find(|(k, _)| k == c)
            .map_or(Decimal::ZERO, |(_, q)| *q)
    };
    let mut out = ReportValue {
        incomplete_unknown: now.incomplete_unknown || before.incomplete_unknown,
        ..ReportValue::default()
    };
    for c in commodities {
        if now.inexact.contains(c) || before.inexact.contains(c) {
            out.inexact.push(c.clone());
        } else if now.incomplete.contains(c) || before.incomplete.contains(c) {
            out.incomplete.push(c.clone());
        } else {
            match quantity::checked_exact_add(amount(&now, c), -amount(&before, c)) {
                Some(d) => out.amounts.push((c.clone(), d)),
                None => out.inexact.push(c.clone()),
            }
        }
    }
    out
}

fn month_line(
    account: &Account,
    opening: &Acc,
    now: &Acc,
    days_seen: &BTreeMap<String, Acc>,
    counts: &BTreeMap<String, usize>,
    begin: NaiveDate,
    today: NaiveDate,
) -> MonthLine {
    let commodity = line_commodity(account, opening, counts);
    let opening_balance = balance_in(opening, &commodity);
    let mut days = Vec::new();
    let mut date = begin;
    while date <= today {
        let key = civil(date);
        let balance = days_seen
            .range(..=key.clone())
            .next_back()
            .map_or(opening_balance, |(_, acc)| balance_in(acc, &commodity));
        days.push(Day { date: key, balance });
        let Some(next) = date.succ_opt() else { break };
        date = next;
    }
    let mut lowest: Option<Day> = None;
    for d in &days {
        if let Some(b) = d.balance
            && lowest
                .as_ref()
                .and_then(|l| l.balance)
                .is_none_or(|low| b < low)
        {
            lowest = Some(d.clone());
        }
    }
    let other_commodities = held(now).into_iter().filter(|c| *c != commodity).collect();
    MonthLine {
        account_id: account.id.clone(),
        account_name: account.name.clone(),
        incomplete: opening_balance.is_none() || days.iter().any(|d| d.balance.is_none()),
        commodity,
        other_commodities,
        opening: opening_balance,
        days,
        lowest,
    }
}

/// The commodity the month line draws (see the module docs).
fn line_commodity(account: &Account, opening: &Acc, counts: &BTreeMap<String, usize>) -> String {
    if let Some(c) = account.commodity.as_deref().filter(|c| !c.is_empty()) {
        return c.to_string();
    }
    let opening_held = held(opening);
    let most = counts.values().copied().max().unwrap_or(0);
    let candidates: Vec<&String> = counts
        .iter()
        .filter(|(_, n)| **n == most && most > 0)
        .map(|(c, _)| c)
        .collect();
    if let [only] = candidates.as_slice() {
        return (*only).clone();
    }
    if let Some(c) = opening_held
        .iter()
        .find(|c| candidates.is_empty() || candidates.contains(c))
    {
        return c.clone();
    }
    candidates
        .first()
        .map(|c| (*c).clone())
        .or_else(|| opening_held.first().cloned())
        .unwrap_or_default()
}

/// Commodities an accumulation holds: non-zero, inexact or incomplete.
fn held(acc: &Acc) -> Vec<String> {
    let mut out: Vec<String> = acc
        .totals
        .nonzero()
        .into_iter()
        .map(|(c, _)| c)
        .chain(acc.totals.unavailable())
        .chain(acc.incomplete.iter().cloned())
        .collect();
    out.sort();
    out.dedup();
    out
}

/// The exact balance in `commodity`, or `None` when it can't be known.
fn balance_in(acc: &Acc, commodity: &str) -> Option<Decimal> {
    if acc.unknown
        || acc.incomplete.contains(commodity)
        || acc.totals.unavailable().iter().any(|c| c == commodity)
    {
        return None;
    }
    Some(
        acc.totals
            .nonzero()
            .into_iter()
            .find(|(c, _)| c == commodity)
            .map_or(Decimal::ZERO, |(_, q)| q),
    )
}

fn recent_transactions(conn: &Connection) -> Result<Vec<Transaction>, StorageError> {
    let mut stmt = conn.prepare(
        "SELECT id FROM transactions WHERE deleted = 0 ORDER BY date DESC, id DESC LIMIT ?1",
    )?;
    let limit = i64::try_from(RECENT).unwrap_or(i64::MAX);
    let ids = stmt
        .query_map([limit], |r| r.get::<_, String>(0))?
        .collect::<Result<Vec<_>, _>>()?;
    let mut out = Vec::with_capacity(ids.len());
    for id in ids {
        if let Some(t) = transactions::get_transaction(conn, &id, &ListOptions::default())? {
            out.push(t);
        }
    }
    Ok(out)
}

fn last_of_month(day: NaiveDate) -> Option<NaiveDate> {
    let (y, m) = if day.month() == 12 {
        (day.year() + 1, 1)
    } else {
        (day.year(), day.month() + 1)
    };
    NaiveDate::from_ymd_opt(y, m, 1)?.pred_opt()
}

fn civil(d: NaiveDate) -> String {
    d.format("%Y-%m-%d").to_string()
}

fn invalid(today: &str) -> StorageError {
    StorageError::InvalidInput(format!("invalid date: {today}"))
}

#[cfg(test)]
mod tests;
