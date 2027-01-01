//! Dashboard tests (spec 008). Every expected value is hand-computed from the
//! journal it names; the demo ledger is the app's `demoJournal` fixture.

use std::fmt::Write as _;

use super::*;
use crate::accounting::parser::parse_journal;
use crate::storage::journal_import;
use crate::storage::schema::initialize;

const DEMO: &str = "commodity USD

account Assets:Bank:Checking
account Assets:Bank:Savings
account Assets:Investments:Brokerage
account Liabilities:Visa
account Equity:Opening Balances
account Income:Salary
account Expenses:Housing
account Expenses:Groceries

2026-11-01 * Opening balances
    Assets:Bank:Checking            3358.15 USD
    Assets:Bank:Savings            18400.00 USD
    Assets:Investments:Brokerage   31962.48 USD
    Liabilities:Visa               -1197.91 USD
    Equity:Opening Balances

2026-12-01 * Payroll Acme Co
    Assets:Bank:Checking            3412.00 USD
    Income:Salary

2026-12-01 * Rent
    Expenses:Housing                1950.00 USD
    Assets:Bank:Checking

2026-12-05 * Trader Joe's
    Expenses:Groceries                86.42 USD
    Liabilities:Visa
";

fn store(journal: &str) -> Connection {
    let mut conn = Connection::open_in_memory().unwrap();
    initialize(&mut conn).unwrap();
    let parsed = parse_journal(journal).unwrap();
    journal_import::import_journal(&conn, &parsed).unwrap();
    conn
}

fn never() -> bool {
    false
}

fn at(conn: &Connection, today: &str) -> Dashboard {
    dashboard(conn, today, &never).unwrap()
}

fn amounts(v: &ReportValue) -> String {
    let mut parts: Vec<String> = v.amounts.iter().map(|(c, q)| format!("{q} {c}")).collect();
    parts.extend(v.inexact.iter().map(|c| format!("[inexact {c}]")));
    parts.extend(v.incomplete.iter().map(|c| format!("[incomplete {c}]")));
    if v.incomplete_unknown {
        parts.push("[incomplete ?]".into());
    }
    parts.join(", ")
}

fn days(m: &MonthLine) -> Vec<String> {
    m.days
        .iter()
        .map(|d| {
            let b = d.balance.map_or("-".into(), |b| b.to_string());
            format!("{} {b}", &d.date[8..])
        })
        .collect()
}

fn run(conn: &Connection, sql: &str) {
    conn.execute(sql, []).unwrap();
}

// ── Foundational (T004) ────────────────────────────────────────────────────────

#[test]
fn net_worth_equals_the_balance_sheet() {
    let conn = store(DEMO);
    let d = at(&conn, "2026-12-05");
    let sheet = reports::balance_sheet(&conn, "2026-12-05", None, &never).unwrap();
    assert_eq!(d.net_worth, sheet.net_worth);
    assert_eq!(amounts(&d.net_worth), "53898.30 USD");
    assert_eq!(
        (
            d.today.as_str(),
            d.month_begin.as_str(),
            d.month_end.as_str()
        ),
        ("2026-12-05", "2026-12-01", "2026-12-31")
    );
    assert!(d.has_accounts);
}

#[test]
fn a_malformed_date_is_invalid_input() {
    let conn = store(DEMO);
    for bad in ["2026-12-5", "2026-02-30", "yesterday", ""] {
        assert!(matches!(
            dashboard(&conn, bad, &never),
            Err(StorageError::InvalidInput(_))
        ));
    }
}

#[test]
fn an_empty_store_has_nothing() {
    let mut conn = Connection::open_in_memory().unwrap();
    initialize(&mut conn).unwrap();
    let d = at(&conn, "2026-12-05");
    assert!(!d.has_accounts);
    assert_eq!(amounts(&d.net_worth), "");
    assert_eq!(amounts(&d.change), "");
    assert!(d.month.is_none());
    assert_eq!(d.tiles, []);
    assert!(d.recent.is_empty());
}

#[test]
fn a_cancelled_read_stops() {
    let conn = store(DEMO);
    assert!(matches!(
        dashboard(&conn, "2026-12-05", &|| true),
        Err(StorageError::Conflict(_))
    ));
}

// ── Change (T010) ──────────────────────────────────────────────────────────────

#[test]
fn the_demo_change_is_this_months_movement() {
    // 53898.30 − 52522.72 (3358.15 + 18400.00 + 31962.48 − 1197.91).
    let d = at(&store(DEMO), "2026-12-05");
    assert_eq!(amounts(&d.change), "1375.58 USD");
}

#[test]
fn the_change_covers_both_sides_and_keeps_zeros() {
    let conn = store(
        "2026-11-01 Opening
    Assets:Checking   100 USD
    Assets:Old         7 CHF
    Equity:Opening    -100 USD
    Equity:Opening      -7 CHF

2026-11-20 Close the old account
    Equity:Opening     7 CHF
    Assets:Old

2026-12-02 Euros arrive
    Assets:Euro   5 EUR
    Equity:Opening
",
    );
    // USD unchanged (kept as 0); EUR new this month (+5). CHF was zero at
    // both dates, so it isn't listed.
    let d = at(&conn, "2026-12-05");
    assert_eq!(amounts(&d.change), "5 EUR, 0 USD");
    // A commodity that leaves this month counts to zero.
    let conn = store(
        "2026-11-01 Opening
    Assets:Old   7 CHF
    Equity:Opening

2026-12-02 Close
    Equity:Opening   7 CHF
    Assets:Old
",
    );
    assert_eq!(amounts(&at(&conn, "2026-12-05").change), "-7 CHF");
}

#[test]
fn a_flag_on_either_side_has_no_change_amount() {
    let conn = store(DEMO);
    // The opening balances' Savings amount becomes unreadable: nothing in
    // that transaction is inferred, so USD is incomplete at both dates.
    run(
        &conn,
        "UPDATE postings SET amount_quantity = '18400.0O' WHERE amount_quantity = '18400.00'",
    );
    let d = at(&conn, "2026-12-05");
    // Equity's inferred amount is unknown too, but net worth is assets and
    // liabilities only.
    assert_eq!(amounts(&d.change), "[incomplete USD]");
    assert!(!d.change.incomplete_unknown);
}

#[test]
fn an_inexact_sum_has_no_change_amount() {
    let conn = store(
        "2026-11-01 Big
    Assets:Big   79228162514264337593543950335 USD
    Equity:Opening

2026-12-02 Bigger
    Assets:Big   1 USD
    Equity:Opening
",
    );
    let d = at(&conn, "2026-12-05");
    assert_eq!(d.change.inexact, ["USD"]);
    assert_eq!(d.change.amounts, []);
}

// ── Followed account and month line (T011) ─────────────────────────────────────

#[test]
fn the_demo_month_line() {
    let d = at(&store(DEMO), "2026-12-05");
    let m = d.month.expect("Checking is followed");
    assert_eq!(m.account_name, "Assets:Bank:Checking");
    assert_eq!(m.commodity, "USD");
    assert_eq!(m.other_commodities, Vec::<String>::new());
    assert_eq!(m.opening.unwrap().to_string(), "3358.15");
    assert_eq!(
        days(&m),
        [
            "01 4820.15",
            "02 4820.15",
            "03 4820.15",
            "04 4820.15",
            "05 4820.15"
        ]
    );
    let lowest = m.lowest.unwrap();
    assert_eq!(
        (lowest.date.as_str(), lowest.balance.unwrap().to_string()),
        ("2026-12-01", "4820.15".to_string())
    );
    assert!(!m.incomplete);
}

#[test]
fn the_followed_account_is_the_first_active_asset_named_checking() {
    let journal = "account Assets:b:Checking
account Assets:A:CHECKING
account Liabilities:Checking
account Assets:Checking account

2026-12-01 Open
    Assets:b:Checking   1 USD
    Assets:A:CHECKING   2 USD
    Liabilities:Checking   -3 USD
";
    let conn = store(journal);
    // Case-insensitive on the last segment; listing order ignores case first.
    let m = at(&conn, "2026-12-05").month.unwrap();
    assert_eq!(m.account_name, "Assets:A:CHECKING");
    // An archived account is skipped.
    run(
        &conn,
        "UPDATE accounts SET archived = 1 WHERE name = 'Assets:A:CHECKING'",
    );
    let m = at(&conn, "2026-12-05").month.unwrap();
    assert_eq!(m.account_name, "Assets:b:Checking");
    // A liability, or a segment that only contains the word, is never followed.
    run(
        &conn,
        "UPDATE accounts SET archived = 1 WHERE name = 'Assets:b:Checking'",
    );
    assert!(at(&conn, "2026-12-05").month.is_none());
}

#[test]
fn the_line_draws_the_declared_commodity() {
    let conn = store(
        "2026-12-01 Open
    Assets:Checking   5 EUR
    Assets:Checking   7 EUR
    Assets:Checking   100 USD
    Equity:Opening   -12 EUR
    Equity:Opening   -100 USD
",
    );
    run(
        &conn,
        "UPDATE accounts SET commodity = 'USD' WHERE name = 'Assets:Checking'",
    );
    let m = at(&conn, "2026-12-05").month.unwrap();
    assert_eq!(m.commodity, "USD");
    assert_eq!(m.other_commodities, ["EUR"]);
}

#[test]
fn without_a_declared_commodity_the_busiest_this_month_is_drawn() {
    // Two EUR postings this month against one USD.
    let conn = store(
        "2026-11-01 Open
    Assets:Checking   100 USD
    Equity:Opening

2026-12-01 One
    Assets:Checking   5 EUR
    Equity:Opening

2026-12-02 Two
    Assets:Checking   5 EUR
    Equity:Opening

2026-12-03 Three
    Assets:Checking   1 USD
    Equity:Opening
",
    );
    let m = at(&conn, "2026-12-05").month.unwrap();
    assert_eq!(m.commodity, "EUR");
    assert_eq!(m.opening.unwrap(), Decimal::ZERO);
    assert_eq!(m.other_commodities, ["USD"]);
}

#[test]
fn a_tie_or_a_quiet_month_falls_back_to_the_opening_then_the_symbol() {
    let tie = "2026-11-01 Open
    Assets:Checking   100 USD
    Equity:Opening

2026-12-01 One
    Assets:Checking   5 EUR
    Equity:Opening

2026-12-02 Two
    Assets:Checking   1 USD
    Equity:Opening
";
    // EUR and USD tie with one posting each: the opening holds USD.
    assert_eq!(
        at(&store(tie), "2026-12-05").month.unwrap().commodity,
        "USD"
    );
    // No postings this month: the opening's commodities, first by symbol.
    let quiet = "2026-11-01 Open
    Assets:Checking   100 USD
    Assets:Checking   5 EUR
    Equity:Opening   -100 USD
    Equity:Opening   -5 EUR
";
    let m = at(&store(quiet), "2026-12-05").month.unwrap();
    assert_eq!(m.commodity, "EUR");
    assert_eq!(days(&m), ["01 5", "02 5", "03 5", "04 5", "05 5"]);
    // An account that never held anything.
    let empty = "account Assets:Checking\n";
    let m = at(&store(empty), "2026-12-02").month.unwrap();
    assert_eq!((m.commodity.as_str(), days(&m).len()), ("", 2));
    assert_eq!(m.opening, Some(Decimal::ZERO));
}

#[test]
fn days_carry_forward_and_the_first_of_the_month_has_one_day() {
    let conn = store(DEMO);
    let m = at(&conn, "2026-12-01").month.unwrap();
    assert_eq!(days(&m), ["01 4820.15"]);
    // In November, the month opens at zero and steps up on the 1st.
    let m = at(&conn, "2026-11-03").month.unwrap();
    assert_eq!(m.opening, Some(Decimal::ZERO));
    assert_eq!(days(&m), ["01 3358.15", "02 3358.15", "03 3358.15"]);
}

#[test]
fn postings_after_today_are_left_out_but_listed_as_recent() {
    let later = format!(
        "{DEMO}
2026-12-10 * Landlord refund
    Assets:Bank:Checking   50.00 USD
    Income:Salary
"
    );
    let d = at(&store(&later), "2026-12-05");
    assert_eq!(amounts(&d.net_worth), "53898.30 USD");
    assert_eq!(amounts(&d.change), "1375.58 USD");
    assert_eq!(days(&d.month.unwrap()).last().unwrap(), "05 4820.15");
    assert_eq!(d.recent[0].description, "Landlord refund");
}

#[test]
fn the_lowest_day_is_the_earliest_minimum_and_ignores_the_opening() {
    let conn = store(
        "2026-11-01 Open
    Assets:Checking   10 USD
    Equity:Opening

2026-12-01 Pay
    Assets:Checking   90 USD
    Equity:Opening

2026-12-02 Down
    Equity:Opening   50 USD
    Assets:Checking

2026-12-03 Up
    Assets:Checking   30 USD
    Equity:Opening

2026-12-04 Down
    Equity:Opening   30 USD
    Assets:Checking

2026-12-05 Up
    Assets:Checking   1 USD
    Equity:Opening
",
    );
    let m = at(&conn, "2026-12-05").month.unwrap();
    assert_eq!(m.opening.unwrap().to_string(), "10");
    assert_eq!(days(&m), ["01 100", "02 50", "03 80", "04 50", "05 51"]);
    // Dec 2 and Dec 4 tie at 50: the earlier wins. The opening (10) is lower
    // but isn't a day of the month.
    let lowest = m.lowest.unwrap();
    assert_eq!(
        (lowest.date.as_str(), lowest.balance.unwrap().to_string()),
        ("2026-12-02", "50".to_string())
    );
}

#[test]
fn an_unreadable_amount_leaves_no_balance_from_its_day_on() {
    let conn = store(DEMO);
    run(
        &conn,
        "UPDATE postings SET amount_quantity = '34I2.00' WHERE amount_quantity = '3412.00'",
    );
    let m = at(&conn, "2026-12-05").month.unwrap();
    assert!(m.incomplete);
    assert_eq!(m.opening.unwrap().to_string(), "3358.15");
    assert_eq!(days(&m), ["01 -", "02 -", "03 -", "04 -", "05 -"]);
    assert!(m.lowest.is_none());
}

// ── Tiles and Recent (T017) ────────────────────────────────────────────────────

#[test]
fn the_demo_tiles_are_in_listing_order_and_ledger_signs() {
    let d = at(&store(DEMO), "2026-12-05");
    let tiles: Vec<String> = d
        .tiles
        .iter()
        .map(|t| format!("{} {}", t.name, amounts(&t.balance)))
        .collect();
    assert_eq!(
        tiles,
        [
            "Assets:Bank:Checking 4820.15 USD",
            "Assets:Bank:Savings 18400.00 USD",
            "Assets:Investments:Brokerage 31962.48 USD",
            "Liabilities:Visa -1284.33 USD",
        ]
    );
    assert_eq!(d.tiles[3].account_type, AccountType::Liability);
}

#[test]
fn tiles_leave_out_archived_and_zero_accounts_but_keep_flagged_ones() {
    let conn = store(&format!(
        "{DEMO}
2026-12-02 * Empty the savings
    Assets:Bank:Checking   18400.00 USD
    Assets:Bank:Savings
"
    ));
    run(
        &conn,
        "UPDATE accounts SET archived = 1 WHERE name = 'Assets:Investments:Brokerage'",
    );
    run(
        &conn,
        "UPDATE postings SET amount_quantity = '-1197.9l' WHERE amount_quantity = '-1197.91'",
    );
    let names: Vec<String> = at(&conn, "2026-12-05")
        .tiles
        .iter()
        .map(|t| format!("{} {}", t.name, amounts(&t.balance)))
        .collect();
    // Savings is zero, Brokerage archived; Visa's opening can't be read
    // (3358.15 + 3412.00 − 1950.00 + 18400.00 for Checking).
    assert_eq!(
        names,
        [
            "Assets:Bank:Checking 23220.15 USD",
            "Liabilities:Visa -86.42 USD, [incomplete USD]",
        ]
    );
}

#[test]
fn recent_lists_five_newest_and_skips_deleted() {
    let mut journal = DEMO.to_string();
    for day in 6..=9 {
        let _ = write!(
            journal,
            "\n2026-12-0{day} * Coffee {day}\n    Expenses:Groceries   3.00 USD\n    Liabilities:Visa\n"
        );
    }
    let conn = store(&journal);
    run(
        &conn,
        "UPDATE transactions SET deleted = 1 WHERE description = 'Coffee 9'",
    );
    let recent: Vec<String> = at(&conn, "2026-12-05")
        .recent
        .into_iter()
        .map(|t| t.description)
        .collect();
    assert_eq!(recent.len(), RECENT);
    assert_eq!(
        recent[..4],
        ["Coffee 8", "Coffee 7", "Coffee 6", "Trader Joe's"]
    );
    // The fifth is one of the two on Dec 1, whichever was created last.
    assert!(["Rent", "Payroll Acme Co"].contains(&recent[4].as_str()));
}
