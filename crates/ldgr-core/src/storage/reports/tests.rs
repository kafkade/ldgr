//! Report engine tests against fixture journals in `tests/reports/`.
//!
//! Every expected value below is hand-computed from the journal it names, not
//! produced by the engine; the arithmetic is shown where it isn't obvious.

use std::fmt::Write as _;

use super::*;
use crate::accounting::parser::parse_journal;
use crate::storage::journal_import;
use crate::storage::prices::{self, NewPrice};
use crate::storage::schema::initialize;

const SINGLE: &str = include_str!("../../../../../tests/reports/single_commodity.journal");
const VALUATION: &str = include_str!("../../../../../tests/reports/valuation.journal");
const TWO_YEARS: &str = include_str!("../../../../../tests/reports/two_years.journal");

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

fn sheet(conn: &Connection, date: &str, target: Option<&str>) -> BalanceSheet {
    balance_sheet(conn, date, target, &never).unwrap()
}

fn amounts(v: &[(String, Decimal)]) -> String {
    if v.is_empty() {
        return "0".into();
    }
    v.iter()
        .map(|(c, q)| format!("{q} {c}"))
        .collect::<Vec<_>>()
        .join(", ")
}

/// One value as text: native amounts, then conversion and flags.
fn val(v: &ReportValue) -> String {
    let mut s = amounts(&v.amounts);
    if let Some(c) = v.converted {
        let _ = write!(s, " = {c}");
    }
    if !v.not_converted.is_empty() {
        let _ = write!(s, " not converted: {}", amounts(&v.not_converted));
    }
    if v.partial {
        s.push_str(" (partial)");
    }
    if !v.inexact.is_empty() {
        let _ = write!(s, " [inexact {}]", v.inexact.join(","));
    }
    if !v.incomplete.is_empty() {
        let _ = write!(s, " [incomplete {}]", v.incomplete.join(","));
    }
    if v.incomplete_unknown {
        s.push_str(" [incomplete ?]");
    }
    if v.converted_inexact {
        s.push_str(" [conversion inexact]");
    }
    s
}

/// A section as indented lines (subtree totals) and its total.
fn sec(s: &ReportSection) -> Vec<String> {
    let mut out: Vec<String> = s
        .lines
        .iter()
        .map(|l| format!("{}{}: {}", "  ".repeat(l.depth), l.segment, val(&l.total)))
        .collect();
    out.push(format!("total: {}", val(&s.total)));
    out
}

fn line<'a>(s: &'a ReportSection, name: &str) -> &'a ReportLine {
    s.lines
        .iter()
        .find(|l| l.name == name)
        .unwrap_or_else(|| panic!("no line {name}"))
}

// ── Balance sheet (US1) ────────────────────────────────────────────────────────

#[test]
fn balance_sheet_fixtures() {
    let conn = store(SINGLE);

    let s = sheet(&conn, "2026-01-31", None);
    assert_eq!(
        sec(&s.assets),
        [
            "Assets: 4050.00 USD",
            "  Bank: 4000.00 USD",
            "    Checking: 4000.00 USD",
            "  Cash: 50 USD",
            "total: 4050.00 USD",
        ]
    );
    assert_eq!(
        sec(&s.liabilities),
        [
            "Liabilities: 120.50 USD",
            "  Card: 120.50 USD",
            "total: 120.50 USD"
        ]
    );
    // Income 3000 − expenses 120.50 = 2879.50 not closed; equity 1050.00 + 2879.50.
    assert_eq!(val(&s.net_income_not_closed), "2879.50 USD");
    assert_eq!(
        sec(&s.equity),
        [
            "Equity: 1050.00 USD",
            "  Opening: 1050.00 USD",
            "total: 3929.50 USD"
        ]
    );
    assert_eq!(val(&s.net_worth), "3929.50 USD");
    assert_eq!(s.valuations, []);

    // Checking 1000 + 3000 − 1500 − 120.50 + 3000; card −120.50 + 120.50 − 80
    // (exact sums may shed trailing zeros: −80, not −80.00).
    let s = sheet(&conn, "2026-03-31", None);
    assert_eq!(
        val(&line(&s.assets, "Assets:Bank:Checking").total),
        "5379.50 USD"
    );
    assert_eq!(val(&s.assets.total), "5429.50 USD");
    assert_eq!(val(&s.liabilities.total), "80 USD");
    // Income 6000 − expenses 1700.50.
    assert_eq!(val(&s.net_income_not_closed), "4299.50 USD");
    assert_eq!(val(&s.equity.total), "5349.50 USD");
    assert_eq!(val(&s.net_worth), "5349.50 USD");
}

#[test]
fn balance_sheet_excludes_later_transactions_and_hides_zero_lines() {
    let conn = store(SINGLE);
    // On 2026-02-28 the card is paid off: zero, so not listed.
    let s = sheet(&conn, "2026-02-28", None);
    assert_eq!(s.liabilities.lines, []);
    assert_eq!(val(&s.liabilities.total), "0");
    // 1000 + 3000 − 1500 − 120.50; the March salary isn't counted yet.
    assert_eq!(
        val(&line(&s.assets, "Assets:Bank:Checking").total),
        "2379.50 USD"
    );
    // Before the first transaction: nothing to report.
    let s = sheet(&conn, "2025-12-31", None);
    assert!(s.assets.lines.is_empty() && s.equity.lines.is_empty());
    assert_eq!(val(&s.net_worth), "0");
}

#[test]
fn inferred_amounts_count_like_the_register() {
    let conn = store(SINGLE);
    let s = sheet(&conn, "2026-01-31", None);
    // Equity:Opening's amount is omitted in the journal and inferred as −1050.00.
    let opening = line(&s.equity, "Equity:Opening");
    assert_eq!(val(&opening.own), "1050.00 USD");
    assert!(opening.account_id.is_some());
    assert!(line(&s.equity, "Equity").account_id.is_none());
}

#[test]
fn classifies_by_stored_type() {
    let conn = store(SINGLE);
    // Legacy or synced data: a name that disagrees with its stored type.
    conn.execute(
        "UPDATE accounts SET type = 'expense' WHERE name = 'Assets:Cash'",
        [],
    )
    .unwrap();
    // And a liability whose name sits inside the assets hierarchy.
    conn.execute_batch(
        "INSERT INTO accounts (id, name, type, created_at, modified_at)
             VALUES ('acct-mixed', 'Assets:Bank', 'liability', 'x', 'x');
         INSERT INTO transactions (id, date, status, description, created_at, modified_at)
             VALUES ('txn-mixed', '2026-01-02', 'cleared', 'x', 'x', 'x');
         INSERT INTO postings (id, transaction_id, account_id, amount_quantity,
                               amount_commodity, posting_order, created_at)
             SELECT 'p-mixed-1', 'txn-mixed', 'acct-mixed', '-7', 'USD', 0, 'x';
         INSERT INTO postings (id, transaction_id, account_id, amount_quantity,
                               amount_commodity, posting_order, created_at)
             SELECT 'p-mixed-2', 'txn-mixed', id, '7', 'USD', 1, 'x'
             FROM accounts WHERE name = 'Expenses:Rent';",
    )
    .unwrap();
    let s = sheet(&conn, "2026-01-31", None);
    // Cash left assets; the liability named Assets:Bank isn't merged into assets.
    assert_eq!(val(&s.assets.total), "4000.00 USD");
    assert!(line(&s.assets, "Assets:Bank").account_id.is_none());
    assert_eq!(val(&line(&s.liabilities, "Assets:Bank").total), "7 USD");
    assert_eq!(val(&s.liabilities.total), "127.50 USD");
    // Expenses now include cash and the 7: 3000 − 120.50 − 50 − 7.
    assert_eq!(val(&s.net_income_not_closed), "2822.50 USD");
    assert_eq!(val(&s.equity.total), "3872.50 USD");
    assert_balances(&s);
}

#[test]
fn archived_accounts_count_and_deleted_transactions_do_not() {
    let conn = store(SINGLE);
    conn.execute(
        "UPDATE accounts SET archived = 1 WHERE name = 'Assets:Cash'",
        [],
    )
    .unwrap();
    conn.execute(
        "UPDATE transactions SET deleted = 1 WHERE description = 'Rent'",
        [],
    )
    .unwrap();
    let s = sheet(&conn, "2026-02-28", None);
    let cash = line(&s.assets, "Assets:Cash");
    assert!(cash.archived);
    assert_eq!(val(&cash.total), "50 USD");
    // 1000 + 3000 − 120.50, without the deleted rent.
    assert_eq!(
        val(&line(&s.assets, "Assets:Bank:Checking").total),
        "3879.50 USD"
    );
}

/// Assets − liabilities − equity (incl. D8) = 0 per complete commodity, as
/// displayed by the returned report.
fn assert_balances(s: &BalanceSheet) {
    let mut sum: BTreeMap<String, Decimal> = BTreeMap::new();
    for (section, sign) in [(&s.assets, 1), (&s.liabilities, -1), (&s.equity, -1)] {
        for (c, q) in &section.total.amounts {
            *sum.entry(c.clone()).or_default() += Decimal::from(sign) * q;
        }
    }
    let flagged: BTreeSet<&String> = [&s.assets.total, &s.liabilities.total, &s.equity.total]
        .iter()
        .flat_map(|v| v.inexact.iter().chain(&v.incomplete))
        .collect();
    for (c, q) in sum {
        if !flagged.contains(&c) {
            assert!(q.is_zero(), "{c} off by {q} on {}", s.date);
        }
    }
}

#[test]
fn balance_sheet_invariant() {
    let single = [
        "2025-12-31",
        "2026-01-15",
        "2026-01-31",
        "2026-02-28",
        "2026-03-31",
    ];
    for (journal, dates) in [
        (SINGLE, &single[..]),
        (VALUATION, &["2026-01-01", "2026-02-15", "2026-12-31"][..]),
        (TWO_YEARS, &["2025-01-01", "2025-07-31", "2026-12-31"][..]),
    ] {
        let conn = store(journal);
        for date in dates {
            assert_balances(&sheet(&conn, date, None));
            assert_balances(&sheet(&conn, date, Some("USD")));
        }
    }
}

// ── Income statement (US2) ─────────────────────────────────────────────────────

#[test]
fn income_statement_inclusive_bounds() {
    let conn = store(SINGLE);
    // Transactions on 1 March and 31 March are both included.
    let s = income_statement(&conn, "2026-03-01", "2026-03-31", None, &never).unwrap();
    assert_eq!(
        sec(&s.income),
        ["Income: 3000 USD", "  Salary: 3000 USD", "total: 3000 USD"]
    );
    assert_eq!(
        sec(&s.expenses),
        [
            "Expenses: 80 USD",
            "  Food: 80 USD",
            "    Groceries: 80 USD",
            "total: 80 USD"
        ]
    );
    assert_eq!(val(&s.net_income), "2920 USD");

    let s = income_statement(&conn, "2026-02-01", "2026-02-28", None, &never).unwrap();
    assert_eq!(s.income.lines, []);
    assert_eq!(val(&s.net_income), "-1500 USD");
}

#[test]
fn income_statement_empty_period_and_reversed_range() {
    let conn = store(SINGLE);
    let s = income_statement(&conn, "2027-01-01", "2027-12-31", None, &never).unwrap();
    assert!(s.income.lines.is_empty() && s.expenses.lines.is_empty());
    assert_eq!(val(&s.net_income), "0");
    assert!(matches!(
        income_statement(&conn, "2026-03-31", "2026-03-01", None, &never),
        Err(StorageError::InvalidInput(_))
    ));
}

// ── Valuation (US3) ────────────────────────────────────────────────────────────

#[test]
fn valuation_latest_on_or_before_and_missing_prices() {
    let conn = store(VALUATION);
    let s = sheet(&conn, "2026-02-15", Some("USD"));
    // EUR at 1.08 (2026-02-01; the 1.20 of March is later): 474.50 × 1.08.
    assert_eq!(
        val(&line(&s.assets, "Assets:Bank:EUR").total),
        "474.50 EUR = 512.46"
    );
    // GBP has only a USD → GBP price, which isn't inverted.
    assert_eq!(
        val(&line(&s.assets, "Assets:Bank:GBP").total),
        "100 GBP not converted: 100 GBP (partial)"
    );
    assert_eq!(
        val(&line(&s.assets, "Assets:Bank:USD").total),
        "1000 USD = 1000"
    );
    assert_eq!(
        val(&s.assets.total),
        "474.50 EUR, 10 FUND, 100 GBP, 1000 USD = 1512.46 not converted: 10 FUND, 100 GBP (partial)"
    );
    let used: Vec<String> = s
        .valuations
        .iter()
        .map(|v| format!("{} {} {} {}", v.commodity, v.price, v.target, v.price_date))
        .collect();
    assert_eq!(used, ["EUR 1.08 USD 2026-02-01"]);
}

#[test]
fn valuation_before_the_first_price_is_not_converted() {
    let conn = store(VALUATION);
    let s = sheet(&conn, "2026-01-01", Some("USD"));
    // The first EUR price is dated 2026-01-01 itself: on or before counts.
    assert_eq!(
        val(&line(&s.assets, "Assets:Bank:EUR").total),
        "500.00 EUR = 550"
    );
    // Valued in EUR: USD → EUR exists from 2026-01-10 only.
    let s = sheet(&conn, "2026-01-05", Some("EUR"));
    assert_eq!(
        val(&line(&s.assets, "Assets:Bank:USD").total),
        "1000 USD not converted: 1000 USD (partial)"
    );
    let s = sheet(&conn, "2026-01-10", Some("EUR"));
    assert_eq!(
        val(&line(&s.assets, "Assets:Bank:USD").total),
        "1000 USD = 900"
    );
}

#[test]
fn valuation_same_day_tie_and_deleted_prices() {
    let conn = store(VALUATION);
    commodities::ensure_symbol_row(&conn, "FUND").unwrap();
    let add = |price: &str| {
        prices::create_price(
            &conn,
            &NewPrice {
                commodity: "FUND".into(),
                currency: "USD".into(),
                price: quantity::parse_exact(price).unwrap(),
                date: "2026-02-01".into(),
                source: None,
            },
        )
        .unwrap()
        .id
    };
    let older = add("20");
    let newer = add("21");
    let deleted = add("99");
    let set = |id: &str, at: &str, del: i64| {
        conn.execute(
            "UPDATE prices SET modified_at = ?2, deleted = ?3 WHERE id = ?1",
            rusqlite::params![id, at, del],
        )
        .unwrap();
    };
    set(&newer, "2026-02-01T10:00:00Z", 0);
    set(&older, "2026-02-01T09:00:00Z", 0);
    set(&deleted, "2026-02-01T11:00:00Z", 1);
    let s = sheet(&conn, "2026-02-15", Some("USD"));
    // The most recently modified non-deleted price wins: 10 × 21.
    assert_eq!(
        val(&line(&s.assets, "Assets:Broker").total),
        "10 FUND = 210"
    );
}

#[test]
fn valuation_income_statement_uses_period_end() {
    let conn = store(VALUATION);
    let s = income_statement(&conn, "2026-02-01", "2026-02-28", Some("USD"), &never).unwrap();
    // 25.50 × 1.08.
    assert_eq!(val(&s.expenses.total), "25.50 EUR = 27.54");
    assert_eq!(val(&s.net_income), "-25.50 EUR = -27.54");
}

#[test]
fn valuation_inexact_product_is_flagged() {
    let conn = store(VALUATION);
    commodities::ensure_symbol_row(&conn, "FUND").unwrap();
    prices::create_price(
        &conn,
        &NewPrice {
            commodity: "FUND".into(),
            currency: "USD".into(),
            price: quantity::parse_exact("1234567890123456789.123456789").unwrap(),
            date: "2026-01-01".into(),
            source: None,
        },
    )
    .unwrap();
    conn.execute(
        "UPDATE postings SET amount_quantity = '12345678.123456789'
         WHERE amount_commodity = 'FUND'",
        [],
    )
    .unwrap();
    let s = sheet(&conn, "2026-02-15", Some("USD"));
    let broker = &line(&s.assets, "Assets:Broker").total;
    assert!(broker.converted_inexact && broker.partial);
    assert_eq!(broker.converted, None);
}

// ── Net worth over time (US4) ──────────────────────────────────────────────────

#[test]
fn net_worth_series_fixtures() {
    let conn = store(VALUATION);
    let s = net_worth_series(
        &conn,
        "2026-01-01",
        "2026-03-15",
        Interval::Month,
        Some("USD"),
        &never,
    )
    .unwrap();
    let got: Vec<String> = s
        .points
        .iter()
        .map(|p| format!("{} {}", p.date, val(&p.value)))
        .collect();
    let rest = "10 FUND, 100 GBP, 1000 USD";
    let missing = "not converted: 10 FUND, 100 GBP (partial)";
    // 500 × 1.10; then 474.50 × 1.08; then 474.50 × 1.20.
    assert_eq!(
        got,
        [
            format!("2026-01-31 500.00 EUR, {rest} = 1550 {missing}"),
            format!("2026-02-28 474.50 EUR, {rest} = 1512.46 {missing}"),
            format!("2026-03-15 474.50 EUR, {rest} = 1569.4 {missing}"),
        ]
    );
}

/// T044: 24 month ends; EUR has a price every month but July 2025, whose
/// point carries June's 1.06 forward. Net worth at month k: USD 500 + 400k,
/// EUR 200 + 50k (independently computed and cross-checked with hledger).
#[test]
fn net_worth_two_years_monthly() {
    let expected = [
        ("2025-01-31", "250 EUR, 900 USD", "1152.5", "2025-01-01"),
        ("2025-02-28", "300 EUR, 1300 USD", "1606", "2025-02-01"),
        ("2025-03-31", "350 EUR, 1700 USD", "2060.5", "2025-03-01"),
        ("2025-04-30", "400 EUR, 2100 USD", "2516", "2025-04-01"),
        ("2025-05-31", "450 EUR, 2500 USD", "2972.5", "2025-05-01"),
        ("2025-06-30", "500 EUR, 2900 USD", "3430", "2025-06-01"),
        ("2025-07-31", "550 EUR, 3300 USD", "3883", "2025-06-01"),
        ("2025-08-31", "600 EUR, 3700 USD", "4348", "2025-08-01"),
        ("2025-09-30", "650 EUR, 4100 USD", "4808.5", "2025-09-01"),
        ("2025-10-31", "700 EUR, 4500 USD", "5270", "2025-10-01"),
        ("2025-11-30", "750 EUR, 4900 USD", "5732.5", "2025-11-01"),
        ("2025-12-31", "800 EUR, 5300 USD", "6196", "2025-12-01"),
        ("2026-01-31", "850 EUR, 5700 USD", "6660.5", "2026-01-01"),
        ("2026-02-28", "900 EUR, 6100 USD", "7126", "2026-02-01"),
        ("2026-03-31", "950 EUR, 6500 USD", "7592.5", "2026-03-01"),
        ("2026-04-30", "1000 EUR, 6900 USD", "8060", "2026-04-01"),
        ("2026-05-31", "1050 EUR, 7300 USD", "8528.5", "2026-05-01"),
        ("2026-06-30", "1100 EUR, 7700 USD", "8998", "2026-06-01"),
        ("2026-07-31", "1150 EUR, 8100 USD", "9468.5", "2026-07-01"),
        ("2026-08-31", "1200 EUR, 8500 USD", "9940", "2026-08-01"),
        ("2026-09-30", "1250 EUR, 8900 USD", "10412.5", "2026-09-01"),
        ("2026-10-31", "1300 EUR, 9300 USD", "10886", "2026-10-01"),
        ("2026-11-30", "1350 EUR, 9700 USD", "11360.5", "2026-11-01"),
        ("2026-12-31", "1400 EUR, 10100 USD", "11836", "2026-12-01"),
    ];
    let conn = store(TWO_YEARS);
    let native = |p: &NetWorthPoint| format!("{} {}", p.date, val(&p.value));
    let s = net_worth_series(
        &conn,
        "2025-01-01",
        "2026-12-31",
        Interval::Month,
        None,
        &never,
    )
    .unwrap();
    let want: Vec<String> = expected
        .iter()
        .map(|e| format!("{} {}", e.0, e.1))
        .collect();
    assert_eq!(s.points.iter().map(native).collect::<Vec<_>>(), want);

    let s = net_worth_series(
        &conn,
        "2025-01-01",
        "2026-12-31",
        Interval::Month,
        Some("USD"),
        &never,
    )
    .unwrap();
    let want: Vec<String> = expected
        .iter()
        .map(|e| format!("{} {} = {}", e.0, e.1, e.2))
        .collect();
    assert_eq!(s.points.iter().map(native).collect::<Vec<_>>(), want);
    for (p, e) in s.points.iter().zip(expected) {
        let used: Vec<(&str, &str)> = p
            .valuations
            .iter()
            .map(|v| (v.commodity.as_str(), v.price_date.as_str()))
            .collect();
        assert_eq!(used, [("EUR", e.3)], "{}", p.date);
    }
}

#[test]
fn net_worth_point_equals_balance_sheet() {
    for (journal, begin, end, count) in [
        (SINGLE, "2025-11-01", "2026-04-10", 6),
        (VALUATION, "2025-11-01", "2026-04-10", 6),
        (TWO_YEARS, "2024-12-01", "2027-01-10", 26),
    ] {
        let conn = store(journal);
        for target in [None, Some("USD")] {
            let s = net_worth_series(&conn, begin, end, Interval::Month, target, &never).unwrap();
            assert_eq!(s.points.len(), count);
            for p in &s.points {
                let b = sheet(&conn, &p.date, target);
                assert_eq!(p.value, b.net_worth, "{}", p.date);
                // A point's prices are those its net worth used, each the
                // same record the balance sheet used on that date.
                for v in &p.valuations {
                    assert!(b.valuations.contains(v), "{}", p.date);
                }
            }
        }
    }
}

#[test]
fn net_worth_points_follow_the_interval() {
    let d = |s: &str| parse_civil(s).unwrap();
    assert_eq!(
        points(d("2026-01-15"), d("2026-03-31"), Interval::Month).unwrap(),
        ["2026-01-31", "2026-02-28", "2026-03-31"]
    );
    assert_eq!(
        points(d("2024-02-01"), d("2024-02-29"), Interval::Month).unwrap(),
        ["2024-02-29"]
    );
    assert_eq!(
        points(d("2026-02-10"), d("2026-11-15"), Interval::Quarter).unwrap(),
        ["2026-03-31", "2026-06-30", "2026-09-30", "2026-11-15"]
    );
    assert_eq!(
        points(d("2025-06-01"), d("2027-01-01"), Interval::Year).unwrap(),
        ["2025-12-31", "2026-12-31", "2027-01-01"]
    );
    assert_eq!(
        points(d("2026-05-05"), d("2026-05-05"), Interval::Year).unwrap(),
        ["2026-05-05"]
    );
    // 100 years of months is the limit.
    assert_eq!(
        points(d("1926-01-01"), d("2025-12-31"), Interval::Month)
            .unwrap()
            .len(),
        MAX_POINTS
    );
    assert!(matches!(
        points(d("1926-01-01"), d("2026-01-31"), Interval::Month),
        Err(StorageError::InvalidInput(_))
    ));
}

#[test]
fn first_transaction_date_ignores_deleted() {
    let conn = store(SINGLE);
    assert_eq!(
        first_transaction_date(&conn).unwrap().as_deref(),
        Some("2026-01-01")
    );
    conn.execute(
        "UPDATE transactions SET deleted = 1 WHERE date = '2026-01-01'",
        [],
    )
    .unwrap();
    assert_eq!(
        first_transaction_date(&conn).unwrap().as_deref(),
        Some("2026-01-15")
    );
    let mut empty = Connection::open_in_memory().unwrap();
    initialize(&mut empty).unwrap();
    assert_eq!(first_transaction_date(&empty).unwrap(), None);
}

// ── Imperfect data (US5) ───────────────────────────────────────────────────────

#[test]
fn unreadable_amount_flags_its_commodity_and_unknown_inference() {
    let conn = store(SINGLE);
    // Cash's stored amount becomes unreadable: nothing in that transaction is
    // inferred, so Equity:Opening's omitted amount is missing too.
    conn.execute(
        "UPDATE postings SET amount_quantity = '5O' WHERE amount_quantity = '50'",
        [],
    )
    .unwrap();
    let s = sheet(&conn, "2026-01-31", None);
    assert_eq!(
        val(&line(&s.assets, "Assets:Cash").total),
        "0 [incomplete USD]"
    );
    assert_eq!(val(&line(&s.assets, "Assets:Bank").total), "4000.00 USD");
    assert_eq!(val(&s.assets.total), "4000.00 USD [incomplete USD]");
    assert_eq!(
        val(&line(&s.equity, "Equity:Opening").total),
        "0 [incomplete ?]"
    );
    assert!(s.equity.total.incomplete_unknown);
    assert!(s.net_worth.incomplete.contains(&"USD".to_string()));
}

#[test]
fn uninferable_amount_flags_the_line() {
    let conn = store(SINGLE);
    // Two omitted amounts in the January salary: neither can be inferred.
    conn.execute(
        "UPDATE postings SET amount_quantity = NULL, amount_commodity = NULL
         WHERE amount_quantity = '3000' AND transaction_id IN
           (SELECT id FROM transactions WHERE date = '2026-01-15')",
        [],
    )
    .unwrap();
    let s = sheet(&conn, "2026-01-31", None);
    assert_eq!(
        val(&line(&s.assets, "Assets:Bank:Checking").total),
        "1000.00 USD [incomplete ?]"
    );
    let s = income_statement(&conn, "2026-01-01", "2026-01-31", Some("USD"), &never).unwrap();
    // Nothing could be converted: no converted figure, never a zero.
    assert_eq!(val(&s.income.total), "0 (partial) [incomplete ?]");
    // Other sections are unaffected.
    assert_eq!(val(&s.expenses.total), "120.50 USD = 120.5");
}

#[test]
fn inexact_total_flags_only_that_commodity() {
    let conn = store(
        "2026-01-01 Big
    Assets:Big   79228162514264337593543950335 USD
    Equity:Opening

2026-01-02 Bigger
    Assets:Big   1 USD
    Equity:Opening

2026-01-03 Euros
    Assets:Euro   5 EUR
    Equity:Opening
",
    );
    for target in [None, Some("EUR")] {
        let s = sheet(&conn, "2026-01-31", target);
        let big = &line(&s.assets, "Assets:Big").total;
        assert_eq!(big.inexact, ["USD"]);
        assert_eq!(big.amounts, []);
        assert_eq!(amounts(&s.assets.total.amounts), "5 EUR");
        assert_eq!(s.assets.total.inexact, ["USD"]);
        assert_eq!(s.assets.total.partial, target.is_some());
        let series = net_worth_series(
            &conn,
            "2026-01-01",
            "2026-01-31",
            Interval::Month,
            target,
            &never,
        )
        .unwrap();
        assert_eq!(series.points.len(), 1);
        assert_eq!(series.points[0].value, s.net_worth);
    }
}

// ── Input and cancellation ─────────────────────────────────────────────────────

#[test]
fn invalid_input_is_refused() {
    let conn = store(SINGLE);
    for date in ["2026-02-30", "2026-1-01", "20260101", ""] {
        assert!(matches!(
            balance_sheet(&conn, date, None, &never),
            Err(StorageError::InvalidInput(_))
        ));
    }
    for target in ["", "1USD", "U S"] {
        assert!(matches!(
            balance_sheet(&conn, "2026-01-01", Some(target), &never),
            Err(StorageError::InvalidInput(_))
        ));
    }
    assert!(Interval::parse("week").is_err());
    assert_eq!(Interval::parse("quarter").unwrap(), Interval::Quarter);
}

#[test]
fn cancelled_reports_return_nothing() {
    let conn = store(SINGLE);
    let yes = || true;
    assert!(matches!(
        balance_sheet(&conn, "2026-03-31", None, &yes),
        Err(StorageError::Conflict(_))
    ));
    assert!(matches!(
        income_statement(&conn, "2026-01-01", "2026-03-31", None, &yes),
        Err(StorageError::Conflict(_))
    ));
    assert!(matches!(
        net_worth_series(
            &conn,
            "2026-01-01",
            "2026-03-31",
            Interval::Month,
            None,
            &yes
        ),
        Err(StorageError::Conflict(_))
    ));
}

#[test]
fn debug_output_omits_ledger_data() {
    let conn = store(SINGLE);
    let text = format!("{:?}", sheet(&conn, "2026-03-31", Some("USD")));
    for marker in ["Checking", "5379", "USD"] {
        assert!(!text.contains(marker), "{text}");
    }
}

#[test]
fn deleted_account_with_live_postings_still_counts() {
    let conn = store(SINGLE);
    // A tombstoned account whose transaction is still live (remote delete).
    conn.execute(
        "UPDATE accounts SET deleted = 1 WHERE name = 'Assets:Cash'",
        [],
    )
    .unwrap();
    let s = sheet(&conn, "2026-01-31", None);
    assert_eq!(
        val(&line(&s.assets, "Assets:Cash (deleted)").total),
        "50 USD"
    );
    assert_eq!(val(&s.assets.total), "4050.00 USD");
    assert_balances(&s);
    // An unused deleted account isn't listed.
    conn.execute_batch(
        "INSERT INTO accounts (id, name, type, created_at, modified_at, deleted)
             VALUES ('acct-gone', 'Assets:Gone', 'asset', 'x', 'x', 1);",
    )
    .unwrap();
    let s = sheet(&conn, "2026-01-31", None);
    assert!(s.assets.lines.iter().all(|l| !l.name.contains("Gone")));
}

#[test]
fn a_report_is_one_consistent_read() {
    let path = std::env::temp_dir().join(format!("ldgr-report-{}.db", uuid::Uuid::now_v7()));
    let mut conn = Connection::open(&path).unwrap();
    initialize(&mut conn).unwrap();
    journal_import::import_journal(&conn, &parse_journal(SINGLE).unwrap()).unwrap();
    let other = Connection::open(&path).unwrap();
    other.busy_timeout(std::time::Duration::ZERO).unwrap();
    let wrote = std::cell::Cell::new(None);
    // Polled after accounts and prices are read, before the postings: another
    // connection tries to add a transaction in between.
    let between = || {
        if wrote.get().is_none() {
            let r = other.execute_batch(
                "INSERT INTO transactions (id, date, status, description, created_at, modified_at)
                     VALUES ('txn-late', '2026-01-02', 'cleared', 'late', 'x', 'x');
                 INSERT INTO postings (id, transaction_id, account_id, amount_quantity,
                                       amount_commodity, posting_order, created_at)
                     SELECT 'p-late', 'txn-late', id, '999', 'USD', 0, 'x'
                     FROM accounts WHERE name = 'Assets:Cash';",
            );
            wrote.set(Some(r.is_ok()));
        }
        false
    };
    let s = balance_sheet(&conn, "2026-01-31", Some("USD"), &between).unwrap();
    // The writer is blocked while the report reads; either way the report
    // shows the ledger as it was when it started.
    assert_eq!(wrote.get(), Some(false));
    assert_eq!(val(&line(&s.assets, "Assets:Cash").total), "50 USD = 50");
    drop((conn, other));
    let _ = std::fs::remove_file(&path);
}

#[test]
fn price_ties_use_instants_and_unusable_rows_are_skipped() {
    let conn = store(VALUATION);
    commodities::ensure_symbol_row(&conn, "FUND").unwrap();
    let insert = |id: &str, price: &str, date: &str, modified: &str| {
        conn.execute(
            "INSERT INTO prices (id, commodity, currency, price, date, created_at, modified_at)
             VALUES (?1, 'FUND', 'USD', ?2, ?3, 'x', ?4)",
            rusqlite::params![id, price, date, modified],
        )
        .unwrap();
    };
    // The same instant spelled two ways: the greater id wins.
    insert("p-b", "30", "2026-02-01", "2026-02-01T10:00:00+00:00");
    insert("p-a", "31", "2026-02-01", "2026-02-01T10:00:00Z");
    // A malformed timestamp loses to any valid one on the same day.
    insert("p-z", "32", "2026-02-01", "yesterday");
    // Unusable rows never count, so the 30 above still applies.
    insert("p-zero", "0", "2026-02-05", "2026-02-05T00:00:00Z");
    insert("p-neg", "-5", "2026-02-06", "2026-02-06T00:00:00Z");
    insert("p-text", "abc", "2026-02-07", "2026-02-07T00:00:00Z");
    insert("p-date", "40", "2026-02-3", "2026-02-08T00:00:00Z");
    let s = sheet(&conn, "2026-02-15", Some("USD"));
    assert_eq!(
        val(&line(&s.assets, "Assets:Broker").total),
        "10 FUND = 300"
    );
    // A valid instant far from today still orders correctly (no nanosecond
    // range limit).
    insert("p-far", "33", "2026-02-01", "2300-01-01T00:00:00Z");
    let s = sheet(&conn, "2026-02-15", Some("USD"));
    assert_eq!(
        val(&line(&s.assets, "Assets:Broker").total),
        "10 FUND = 330"
    );
}

#[test]
fn historical_accounts_with_one_name_stay_distinct() {
    let conn = store(SINGLE);
    // Two deleted accounts that reused a name, and a live account whose name
    // looks like a historical one's display name.
    conn.execute_batch(
        "INSERT INTO accounts (id, name, type, created_at, modified_at, deleted) VALUES
             ('old-1', 'Assets:Old', 'asset', 'x', 'x', 1),
             ('old-2', 'Assets:Old', 'asset', 'x', 'x', 1),
             ('old-3', 'Assets:Old (deleted)', 'asset', 'x', 'x', 0);
         INSERT INTO transactions (id, date, status, description, created_at, modified_at)
             VALUES ('txn-old', '2026-01-03', 'cleared', 'x', 'x', 'x');
         INSERT INTO postings (id, transaction_id, account_id, amount_quantity,
                               amount_commodity, posting_order, created_at) VALUES
             ('po-1', 'txn-old', 'old-1', '1', 'USD', 0, 'x'),
             ('po-2', 'txn-old', 'old-2', '2', 'USD', 1, 'x'),
             ('po-3', 'txn-old', 'old-3', '4', 'USD', 2, 'x');
         INSERT INTO postings (id, transaction_id, account_id, amount_quantity,
                               amount_commodity, posting_order, created_at)
             SELECT 'po-4', 'txn-old', id, '-7', 'USD', 3, 'x'
             FROM accounts WHERE name = 'Equity:Opening';",
    )
    .unwrap();
    let s = sheet(&conn, "2026-01-31", None);
    let mut old: Vec<(String, String)> = s
        .assets
        .lines
        .iter()
        .filter(|l| l.name == "Assets:Old (deleted)")
        .map(|l| (l.account_id.clone().unwrap(), val(&l.own)))
        .collect();
    old.sort();
    assert_eq!(
        old,
        [
            ("old-1".to_string(), "1 USD".to_string()),
            ("old-2".to_string(), "2 USD".to_string()),
            ("old-3".to_string(), "4 USD".to_string()),
        ]
    );
    assert_eq!(val(&s.assets.total), "4057.00 USD");
    assert_balances(&s);
}

#[test]
fn synced_names_never_collide_with_historical_accounts() {
    use crate::sync::payload::AccountPayload;
    let conn = store(SINGLE);
    conn.execute(
        "UPDATE accounts SET deleted = 1 WHERE name = 'Assets:Cash'",
        [],
    )
    .unwrap();
    let cash_id: String = conn
        .query_row(
            "SELECT id FROM accounts WHERE name = 'Assets:Cash'",
            [],
            |r| r.get(0),
        )
        .unwrap();
    // Remote apply stores names verbatim, control characters included.
    let payload = AccountPayload {
        id: "remote-1".into(),
        name: format!("Assets:Cash (deleted)\u{1f}{cash_id}"),
        account_type: "asset".into(),
        commodity: None,
        parent_id: None,
        note: None,
        created_at: "x".into(),
        modified_at: "x".into(),
        archived: false,
    };
    accounts::apply_remote_account(&conn, &payload, 1).unwrap();
    conn.execute_batch(
        "INSERT INTO transactions (id, date, status, description, created_at, modified_at)
             VALUES ('txn-r', '2026-01-03', 'cleared', 'x', 'x', 'x');
         INSERT INTO postings (id, transaction_id, account_id, amount_quantity,
                               amount_commodity, posting_order, created_at)
             VALUES ('pr-1', 'txn-r', 'remote-1', '5', 'USD', 0, 'x');
         INSERT INTO postings (id, transaction_id, account_id, amount_quantity,
                               amount_commodity, posting_order, created_at)
             SELECT 'pr-2', 'txn-r', id, '-5', 'USD', 1, 'x'
             FROM accounts WHERE name = 'Equity:Opening';",
    )
    .unwrap();
    let s = sheet(&conn, "2026-01-31", None);
    let cash = s
        .assets
        .lines
        .iter()
        .find(|l| l.account_id.as_deref() == Some(&cash_id))
        .unwrap();
    assert_eq!(val(&cash.own), "50 USD");
    assert_eq!(cash.name, "Assets:Cash (deleted)");
    let remote = s
        .assets
        .lines
        .iter()
        .find(|l| l.account_id.as_deref() == Some("remote-1"))
        .unwrap();
    assert_eq!(val(&remote.own), "5 USD");
    assert_eq!(val(&s.assets.total), "4055.00 USD");
}

#[test]
fn reports_run_inside_a_caller_transaction() {
    let conn = store(SINGLE);
    let tx = conn.unchecked_transaction().unwrap();
    let s = balance_sheet(&tx, "2026-01-31", None, &never).unwrap();
    assert_eq!(val(&s.net_worth), "3929.50 USD");
    income_statement(&tx, "2026-01-01", "2026-01-31", None, &never).unwrap();
    net_worth_series(
        &tx,
        "2026-01-01",
        "2026-01-31",
        Interval::Month,
        None,
        &never,
    )
    .unwrap();
    tx.commit().unwrap();
}
