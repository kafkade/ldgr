//! Balance and register report computation.
//!
//! Pure functions that take transactions and produce structured report data.
//! No I/O — the CLI handles database queries and output formatting.

use std::collections::BTreeMap;

use rust_decimal::Decimal;
use serde::Serialize;

use crate::accounting::types::{Posting, Transaction};

// ── Balance Report ─────────────────────────────────────────────────────────────

/// A single account's balance across one or more commodities.
#[derive(Debug, Clone, Serialize)]
pub struct AccountBalance {
    pub account: String,
    /// Balance per commodity (e.g., {"USD": 1500.00, "EUR": 200.00}).
    pub balances: BTreeMap<String, Decimal>,
    /// Nesting depth for display indentation (0 = top-level).
    pub depth: usize,
}

/// Computed balance report: account balances with totals.
#[derive(Debug, Clone, Serialize)]
pub struct BalanceReport {
    pub accounts: Vec<AccountBalance>,
    pub totals: BTreeMap<String, Decimal>,
}

/// Compute account balances from a list of transactions.
///
/// Optionally filters by account name substring and/or date range. Sums use
/// plain `Decimal` addition (panics on overflow, rounds when a total doesn't
/// fit exactly); the shipped app uses [`try_compute_balance`].
pub fn compute_balance(
    transactions: &[Transaction],
    account_filter: Option<&str>,
    begin: Option<&str>,
    end: Option<&str>,
) -> BalanceReport {
    balance_with(transactions, account_filter, begin, end, |a, b| Some(a + b))
        .expect("plain addition never reports failure")
}

/// A balance that can't be totalled exactly: an account or commodity total
/// doesn't fit `rust_decimal` exactly (a 96-bit coefficient with at most 28
/// decimal places).
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
#[error("balances can't be totalled exactly (amounts too large or too precise)")]
pub struct InexactBalance;

/// Like [`compute_balance`], but every sum is exact: overflow or rounding is an
/// error instead of a panic or a silently rounded total (release-alpha N-08).
///
/// # Errors
///
/// [`InexactBalance`] when any total can't be represented exactly.
pub fn try_compute_balance(
    transactions: &[Transaction],
    account_filter: Option<&str>,
    begin: Option<&str>,
    end: Option<&str>,
) -> Result<BalanceReport, InexactBalance> {
    balance_with(
        transactions,
        account_filter,
        begin,
        end,
        crate::accounting::quantity::checked_exact_add,
    )
    .ok_or(InexactBalance)
}

fn balance_with(
    transactions: &[Transaction],
    account_filter: Option<&str>,
    begin: Option<&str>,
    end: Option<&str>,
    add: impl Fn(Decimal, Decimal) -> Option<Decimal>,
) -> Option<BalanceReport> {
    let mut balances: BTreeMap<String, BTreeMap<String, Decimal>> = BTreeMap::new();

    for txn in transactions {
        if !date_in_range(&txn.date, begin, end) {
            continue;
        }

        for posting in &txn.postings {
            if let Some(filter) = account_filter
                && !posting
                    .account
                    .to_lowercase()
                    .contains(&filter.to_lowercase())
            {
                continue;
            }

            let (qty, commodity) = parse_posting_amount(posting);
            let total = balances
                .entry(posting.account.clone())
                .or_default()
                .entry(commodity)
                .or_insert(Decimal::ZERO);
            *total = add(*total, qty)?;
        }
    }

    // Build sorted account list with depth
    let accounts: Vec<AccountBalance> = balances
        .into_iter()
        .map(|(account, bals)| {
            let depth = account.matches(':').count();
            AccountBalance {
                account,
                balances: bals,
                depth,
            }
        })
        .collect();

    // Compute totals
    let mut totals: BTreeMap<String, Decimal> = BTreeMap::new();
    for ab in &accounts {
        for (commodity, qty) in &ab.balances {
            let total = totals.entry(commodity.clone()).or_insert(Decimal::ZERO);
            *total = add(*total, *qty)?;
        }
    }

    Some(BalanceReport { accounts, totals })
}

// ── Register Report ────────────────────────────────────────────────────────────

/// A single entry in the register report.
#[derive(Debug, Clone, Serialize)]
pub struct RegisterEntry {
    pub date: String,
    pub description: String,
    pub account: String,
    pub amount: Decimal,
    pub commodity: String,
    pub running_balance: Decimal,
}

/// Computed register report: chronological posting list with running balance.
#[derive(Debug, Clone, Serialize)]
pub struct RegisterReport {
    pub entries: Vec<RegisterEntry>,
}

/// Compute the register report from a list of transactions.
///
/// Transactions are sorted by date. Each posting becomes a register entry
/// with a running balance (per commodity — the running balance tracks
/// the primary commodity, defaulting to the first one seen).
pub fn compute_register(
    transactions: &[Transaction],
    account_filter: Option<&str>,
    begin: Option<&str>,
    end: Option<&str>,
) -> RegisterReport {
    // Sort by date ascending
    let mut sorted: Vec<&Transaction> = transactions.iter().collect();
    sorted.sort_by(|a, b| a.date.cmp(&b.date));

    let mut entries = Vec::new();
    let mut running: BTreeMap<String, Decimal> = BTreeMap::new();

    for txn in &sorted {
        if !date_in_range(&txn.date, begin, end) {
            continue;
        }

        for posting in &txn.postings {
            if let Some(filter) = account_filter
                && !posting
                    .account
                    .to_lowercase()
                    .contains(&filter.to_lowercase())
            {
                continue;
            }

            let (qty, commodity) = parse_posting_amount(posting);
            let balance = running.entry(commodity.clone()).or_insert(Decimal::ZERO);
            *balance += qty;

            entries.push(RegisterEntry {
                date: txn.date.clone(),
                description: txn.description.clone(),
                account: posting.account.clone(),
                amount: qty,
                commodity,
                running_balance: *balance,
            });
        }
    }

    RegisterReport { entries }
}

// ── Helpers ────────────────────────────────────────────────────────────────────

fn parse_posting_amount(posting: &Posting) -> (Decimal, String) {
    match &posting.amount {
        Some(amt) => (amt.quantity, amt.commodity.clone()),
        None => (Decimal::ZERO, String::new()),
    }
}

fn date_in_range(date: &str, begin: Option<&str>, end: Option<&str>) -> bool {
    if let Some(b) = begin
        && date < b
    {
        return false;
    }
    if let Some(e) = end
        && date > e
    {
        return false;
    }
    true
}

// ── Income Statement ───────────────────────────────────────────────────────────

/// Income statement: Revenue minus Expenses for a period.
#[derive(Debug, Clone, Serialize)]
pub struct IncomeStatement {
    pub income: Vec<AccountBalance>,
    pub expenses: Vec<AccountBalance>,
    pub income_totals: BTreeMap<String, Decimal>,
    pub expense_totals: BTreeMap<String, Decimal>,
    pub net_income: BTreeMap<String, Decimal>,
}

/// Compute an income statement for the given transactions.
pub fn compute_income_statement(
    transactions: &[Transaction],
    query: &super::query::Query,
) -> IncomeStatement {
    let income_report = compute_filtered(transactions, query, |acct| {
        let top = acct.split(':').next().unwrap_or("").to_lowercase();
        top == "income" || top == "revenue" || top == "revenues"
    });
    let expense_report = compute_filtered(transactions, query, |acct| {
        let top = acct.split(':').next().unwrap_or("").to_lowercase();
        top == "expenses" || top == "expense"
    });

    let mut net_income = BTreeMap::new();
    for (commodity, qty) in &income_report.totals {
        *net_income.entry(commodity.clone()).or_insert(Decimal::ZERO) += qty;
    }
    for (commodity, qty) in &expense_report.totals {
        *net_income.entry(commodity.clone()).or_insert(Decimal::ZERO) += qty;
    }

    IncomeStatement {
        income: income_report.accounts,
        expenses: expense_report.accounts,
        income_totals: income_report.totals,
        expense_totals: expense_report.totals,
        net_income,
    }
}

// ── Balance Sheet ──────────────────────────────────────────────────────────────

/// Balance sheet: Assets - Liabilities = Equity at a point in time.
#[derive(Debug, Clone, Serialize)]
pub struct BalanceSheet {
    pub assets: Vec<AccountBalance>,
    pub liabilities: Vec<AccountBalance>,
    pub equity: Vec<AccountBalance>,
    pub asset_totals: BTreeMap<String, Decimal>,
    pub liability_totals: BTreeMap<String, Decimal>,
    pub equity_totals: BTreeMap<String, Decimal>,
}

/// Compute a balance sheet from the given transactions.
pub fn compute_balance_sheet(
    transactions: &[Transaction],
    query: &super::query::Query,
) -> BalanceSheet {
    let assets = compute_filtered(transactions, query, |acct| {
        let top = acct.split(':').next().unwrap_or("").to_lowercase();
        top == "assets" || top == "asset"
    });
    let liabilities = compute_filtered(transactions, query, |acct| {
        let top = acct.split(':').next().unwrap_or("").to_lowercase();
        top == "liabilities" || top == "liability"
    });
    let equity_report = compute_filtered(transactions, query, |acct| {
        let top = acct.split(':').next().unwrap_or("").to_lowercase();
        top == "equity"
    });

    BalanceSheet {
        assets: assets.accounts,
        liabilities: liabilities.accounts,
        equity: equity_report.accounts,
        asset_totals: assets.totals,
        liability_totals: liabilities.totals,
        equity_totals: equity_report.totals,
    }
}

// ── Query-aware helpers ────────────────────────────────────────────────────────

fn compute_filtered(
    transactions: &[Transaction],
    query: &super::query::Query,
    account_predicate: impl Fn(&str) -> bool,
) -> BalanceReport {
    let mut balances: BTreeMap<String, BTreeMap<String, Decimal>> = BTreeMap::new();

    for txn in transactions {
        if !query.matches_transaction(txn) {
            continue;
        }
        for posting in &txn.postings {
            if !account_predicate(&posting.account) {
                continue;
            }
            if !query.matches_posting(posting, txn) {
                continue;
            }
            let (qty, commodity) = parse_posting_amount(posting);
            *balances
                .entry(posting.account.clone())
                .or_default()
                .entry(commodity)
                .or_insert(Decimal::ZERO) += qty;
        }
    }

    let accounts: Vec<AccountBalance> = balances
        .into_iter()
        .map(|(account, bals)| {
            let depth = account.matches(':').count();
            AccountBalance {
                account,
                balances: bals,
                depth,
            }
        })
        .collect();

    let mut totals: BTreeMap<String, Decimal> = BTreeMap::new();
    for ab in &accounts {
        for (commodity, qty) in &ab.balances {
            *totals.entry(commodity.clone()).or_insert(Decimal::ZERO) += qty;
        }
    }

    BalanceReport { accounts, totals }
}

/// Compute balances using the query system.
pub fn compute_balance_with_query(
    transactions: &[Transaction],
    query: &super::query::Query,
) -> BalanceReport {
    compute_filtered(transactions, query, |_| true)
}

/// Compute register using the query system.
pub fn compute_register_with_query(
    transactions: &[Transaction],
    query: &super::query::Query,
) -> RegisterReport {
    let mut sorted: Vec<&Transaction> = transactions
        .iter()
        .filter(|txn| query.matches_transaction(txn))
        .collect();
    sorted.sort_by(|a, b| a.date.cmp(&b.date));

    let mut entries = Vec::new();
    let mut running: BTreeMap<String, Decimal> = BTreeMap::new();

    for txn in &sorted {
        for posting in &txn.postings {
            if !query.matches_posting(posting, txn) {
                continue;
            }
            let (qty, commodity) = parse_posting_amount(posting);
            let balance = running.entry(commodity.clone()).or_insert(Decimal::ZERO);
            *balance += qty;
            entries.push(RegisterEntry {
                date: txn.date.clone(),
                description: txn.description.clone(),
                account: posting.account.clone(),
                amount: qty,
                commodity,
                running_balance: *balance,
            });
        }
    }

    RegisterReport { entries }
}

// ── Net Worth ──────────────────────────────────────────────────────────────────

/// Net worth snapshot with breakdown by category.
#[derive(Debug, Clone, Serialize)]
pub struct NetWorth {
    pub total: BTreeMap<String, Decimal>,
    pub assets: BTreeMap<String, Decimal>,
    pub liabilities: BTreeMap<String, Decimal>,
    pub liquid: BTreeMap<String, Decimal>,
    pub investments: BTreeMap<String, Decimal>,
}

/// Compute current net worth from transactions.
pub fn compute_net_worth(transactions: &[Transaction], query: &super::query::Query) -> NetWorth {
    let sheet = compute_balance_sheet(transactions, query);

    let mut total: BTreeMap<String, Decimal> = BTreeMap::new();
    let mut liquid: BTreeMap<String, Decimal> = BTreeMap::new();
    let mut investments: BTreeMap<String, Decimal> = BTreeMap::new();

    for ab in &sheet.assets {
        let is_investment = ab.account.to_lowercase().contains("invest")
            || ab.account.to_lowercase().contains("brokerage")
            || ab.account.to_lowercase().contains("retirement");

        for (commodity, qty) in &ab.balances {
            *total.entry(commodity.clone()).or_insert(Decimal::ZERO) += qty;
            if is_investment {
                *investments
                    .entry(commodity.clone())
                    .or_insert(Decimal::ZERO) += qty;
            } else {
                *liquid.entry(commodity.clone()).or_insert(Decimal::ZERO) += qty;
            }
        }
    }

    for ab in &sheet.liabilities {
        for (commodity, qty) in &ab.balances {
            *total.entry(commodity.clone()).or_insert(Decimal::ZERO) += qty;
        }
    }

    NetWorth {
        total,
        assets: sheet.asset_totals,
        liabilities: sheet.liability_totals,
        liquid,
        investments,
    }
}

// ── Cash Flow ──────────────────────────────────────────────────────────────────

/// Cash flow report grouped by operating/investing/financing.
#[derive(Debug, Clone, Serialize)]
pub struct CashFlow {
    pub operating: BTreeMap<String, Decimal>,
    pub investing: BTreeMap<String, Decimal>,
    pub financing: BTreeMap<String, Decimal>,
    pub operating_total: BTreeMap<String, Decimal>,
    pub investing_total: BTreeMap<String, Decimal>,
    pub financing_total: BTreeMap<String, Decimal>,
    pub net_total: BTreeMap<String, Decimal>,
}

/// Compute cash flow from transactions.
pub fn compute_cash_flow(transactions: &[Transaction], query: &super::query::Query) -> CashFlow {
    let mut operating: BTreeMap<String, BTreeMap<String, Decimal>> = BTreeMap::new();
    let mut investing: BTreeMap<String, BTreeMap<String, Decimal>> = BTreeMap::new();
    let mut financing: BTreeMap<String, BTreeMap<String, Decimal>> = BTreeMap::new();

    for txn in transactions {
        if !query.matches_transaction(txn) {
            continue;
        }
        for posting in &txn.postings {
            let (qty, commodity) = parse_posting_amount(posting);
            let map = match classify_cash_flow(&posting.account) {
                CfCategory::Operating => &mut operating,
                CfCategory::Investing => &mut investing,
                CfCategory::Financing => &mut financing,
            };
            *map.entry(posting.account.clone())
                .or_default()
                .entry(commodity)
                .or_insert(Decimal::ZERO) += qty;
        }
    }

    let operating_total = sum_section(&operating);
    let investing_total = sum_section(&investing);
    let financing_total = sum_section(&financing);

    let mut net_total: BTreeMap<String, Decimal> = BTreeMap::new();
    for totals in [&operating_total, &investing_total, &financing_total] {
        for (c, q) in totals {
            *net_total.entry(c.clone()).or_insert(Decimal::ZERO) += q;
        }
    }

    CashFlow {
        operating: flatten_section(&operating),
        investing: flatten_section(&investing),
        financing: flatten_section(&financing),
        operating_total,
        investing_total,
        financing_total,
        net_total,
    }
}

enum CfCategory {
    Operating,
    Investing,
    Financing,
}

fn classify_cash_flow(account: &str) -> CfCategory {
    let top = account.split(':').next().unwrap_or("").to_lowercase();
    match top.as_str() {
        "income" | "revenue" | "revenues" | "expenses" | "expense" => CfCategory::Operating,
        "equity" => CfCategory::Financing,
        _ => {
            let lower = account.to_lowercase();
            if lower.contains("invest") || lower.contains("brokerage") {
                CfCategory::Investing
            } else if lower.contains("loan") || lower.contains("mortgage") {
                CfCategory::Financing
            } else {
                CfCategory::Operating
            }
        }
    }
}

fn sum_section(section: &BTreeMap<String, BTreeMap<String, Decimal>>) -> BTreeMap<String, Decimal> {
    let mut totals: BTreeMap<String, Decimal> = BTreeMap::new();
    for balances in section.values() {
        for (commodity, qty) in balances {
            *totals.entry(commodity.clone()).or_insert(Decimal::ZERO) += qty;
        }
    }
    totals
}

fn flatten_section(
    section: &BTreeMap<String, BTreeMap<String, Decimal>>,
) -> BTreeMap<String, Decimal> {
    let mut flat: BTreeMap<String, Decimal> = BTreeMap::new();
    for (account, balances) in section {
        for (commodity, qty) in balances {
            let key = if commodity.is_empty() {
                account.clone()
            } else {
                format!("{account} ({commodity})")
            };
            *flat.entry(key).or_insert(Decimal::ZERO) += qty;
        }
    }
    flat
}

// ── Trial Balance ──────────────────────────────────────────────────────────────

/// Trial balance entry.
#[derive(Debug, Clone, Serialize)]
pub struct TrialBalanceEntry {
    pub account: String,
    pub debit: Decimal,
    pub credit: Decimal,
}

/// Trial balance: all accounts with debit/credit totals.
#[derive(Debug, Clone, Serialize)]
pub struct TrialBalance {
    pub entries: Vec<TrialBalanceEntry>,
    pub total_debit: Decimal,
    pub total_credit: Decimal,
    /// Should be zero if books are balanced.
    pub difference: Decimal,
}

/// Compute trial balance from transactions.
pub fn compute_trial_balance(
    transactions: &[Transaction],
    query: &super::query::Query,
) -> TrialBalance {
    let mut debits: BTreeMap<String, Decimal> = BTreeMap::new();
    let mut credits: BTreeMap<String, Decimal> = BTreeMap::new();

    for txn in transactions {
        if !query.matches_transaction(txn) {
            continue;
        }
        for posting in &txn.postings {
            let (qty, _) = parse_posting_amount(posting);
            if qty > Decimal::ZERO {
                *debits
                    .entry(posting.account.clone())
                    .or_insert(Decimal::ZERO) += qty;
            } else if qty < Decimal::ZERO {
                *credits
                    .entry(posting.account.clone())
                    .or_insert(Decimal::ZERO) += qty.abs();
            }
        }
    }

    let mut all_accounts: std::collections::BTreeSet<String> = std::collections::BTreeSet::new();
    all_accounts.extend(debits.keys().cloned());
    all_accounts.extend(credits.keys().cloned());

    let entries: Vec<TrialBalanceEntry> = all_accounts
        .into_iter()
        .map(|account| {
            let debit = debits.get(&account).copied().unwrap_or(Decimal::ZERO);
            let credit = credits.get(&account).copied().unwrap_or(Decimal::ZERO);
            TrialBalanceEntry {
                account,
                debit,
                credit,
            }
        })
        .collect();

    let total_debit: Decimal = entries.iter().map(|e| e.debit).sum();
    let total_credit: Decimal = entries.iter().map(|e| e.credit).sum();

    TrialBalance {
        entries,
        total_debit,
        total_credit,
        difference: total_debit - total_credit,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::accounting::types::{Amount, Posting, Status, Transaction};
    use std::collections::HashMap;

    fn make_txn(date: &str, desc: &str, postings: Vec<(&str, &str, &str)>) -> Transaction {
        Transaction {
            date: date.into(),
            status: Status::Cleared,
            code: None,
            description: desc.into(),
            comment: None,
            tags: HashMap::new(),
            source_line: 0,
            postings: postings
                .into_iter()
                .map(|(acct, qty, comm)| Posting {
                    account: acct.into(),
                    amount: Some(Amount {
                        quantity: qty.parse().unwrap(),
                        commodity: comm.into(),
                    }),
                    balance_assertion: None,
                    status: Status::Unmarked,
                    comment: None,
                    tags: HashMap::new(),
                    source_line: 0,
                })
                .collect(),
        }
    }

    // --- Balance report ---

    #[test]
    fn try_balance_matches_compute_balance_when_exact() {
        let txns = vec![
            make_txn(
                "2024-01-01",
                "a",
                vec![("Assets:Cash", "0.1", "USD"), ("Income", "-0.1", "USD")],
            ),
            make_txn(
                "2024-01-02",
                "b",
                vec![("Assets:Cash", "0.2", "USD"), ("Income", "-0.2", "USD")],
            ),
        ];
        let exact = try_compute_balance(&txns, None, None, None).unwrap();
        let cash = &exact.accounts[0];
        assert_eq!(cash.account, "Assets:Cash");
        assert_eq!(cash.balances["USD"].to_string(), "0.3");
        assert_eq!(
            exact.totals,
            compute_balance(&txns, None, None, None).totals
        );
    }

    #[test]
    fn try_balance_rejects_overflow_and_rounding() {
        let max = "79228162514264337593543950335";
        let overflow = vec![
            make_txn(
                "2024-01-01",
                "a",
                vec![("Assets:A", max, "X"), ("Equity", "-1", "X")],
            ),
            make_txn(
                "2024-01-02",
                "b",
                vec![("Assets:A", "1", "X"), ("Equity", "-1", "X")],
            ),
        ];
        assert_eq!(
            try_compute_balance(&overflow, None, None, None).unwrap_err(),
            InexactBalance
        );
        let rounding = vec![
            make_txn(
                "2024-01-01",
                "a",
                vec![("Assets:A", "10", "X"), ("Equity", "-10", "X")],
            ),
            make_txn(
                "2024-01-02",
                "b",
                vec![
                    ("Assets:A", "0.0000000000000000000000000001", "X"),
                    ("Equity", "-0.0000000000000000000000000001", "X"),
                ],
            ),
        ];
        assert!(try_compute_balance(&rounding, None, None, None).is_err());
    }

    #[test]
    fn balance_sums_across_transactions() {
        let txns = vec![
            make_txn(
                "2024-01-15",
                "Groceries",
                vec![
                    ("Expenses:Food", "42.50", "USD"),
                    ("Assets:Checking", "-42.50", "USD"),
                ],
            ),
            make_txn(
                "2024-01-16",
                "Gas",
                vec![
                    ("Expenses:Transport", "35.00", "USD"),
                    ("Assets:Checking", "-35.00", "USD"),
                ],
            ),
        ];

        let report = compute_balance(&txns, None, None, None);

        let checking = report
            .accounts
            .iter()
            .find(|a| a.account == "Assets:Checking")
            .unwrap();
        assert_eq!(checking.balances["USD"], Decimal::new(-7750, 2));

        let food = report
            .accounts
            .iter()
            .find(|a| a.account == "Expenses:Food")
            .unwrap();
        assert_eq!(food.balances["USD"], Decimal::new(4250, 2));
    }

    #[test]
    fn balance_filters_by_account() {
        let txns = vec![make_txn(
            "2024-01-15",
            "Test",
            vec![
                ("Expenses:Food", "42.50", "USD"),
                ("Assets:Checking", "-42.50", "USD"),
            ],
        )];

        let report = compute_balance(&txns, Some("Expenses"), None, None);
        assert_eq!(report.accounts.len(), 1);
        assert_eq!(report.accounts[0].account, "Expenses:Food");
    }

    #[test]
    fn balance_filters_by_date_range() {
        let txns = vec![
            make_txn(
                "2024-01-10",
                "Early",
                vec![
                    ("Expenses:Food", "10", "USD"),
                    ("Assets:Cash", "-10", "USD"),
                ],
            ),
            make_txn(
                "2024-01-20",
                "Mid",
                vec![
                    ("Expenses:Food", "20", "USD"),
                    ("Assets:Cash", "-20", "USD"),
                ],
            ),
            make_txn(
                "2024-01-30",
                "Late",
                vec![
                    ("Expenses:Food", "30", "USD"),
                    ("Assets:Cash", "-30", "USD"),
                ],
            ),
        ];

        let report = compute_balance(
            &txns,
            Some("Expenses"),
            Some("2024-01-15"),
            Some("2024-01-25"),
        );
        assert_eq!(report.accounts.len(), 1);
        assert_eq!(report.accounts[0].balances["USD"], Decimal::new(20, 0));
    }

    #[test]
    fn balance_multi_commodity() {
        let txns = vec![
            make_txn(
                "2024-01-15",
                "USD Buy",
                vec![
                    ("Expenses:Food", "42.50", "USD"),
                    ("Assets:Checking", "-42.50", "USD"),
                ],
            ),
            make_txn(
                "2024-01-16",
                "EUR Buy",
                vec![
                    ("Expenses:Food", "38.00", "EUR"),
                    ("Assets:Checking", "-38.00", "EUR"),
                ],
            ),
        ];

        let report = compute_balance(&txns, Some("Expenses:Food"), None, None);
        let food = &report.accounts[0];
        assert_eq!(food.balances["USD"], Decimal::new(4250, 2));
        assert_eq!(food.balances["EUR"], Decimal::new(38, 0));
    }

    #[test]
    fn balance_totals_correct() {
        let txns = vec![make_txn(
            "2024-01-15",
            "Test",
            vec![
                ("Expenses:Food", "42.50", "USD"),
                ("Assets:Checking", "-42.50", "USD"),
            ],
        )];

        let report = compute_balance(&txns, None, None, None);
        // Total should be zero (balanced transaction)
        assert_eq!(report.totals["USD"], Decimal::ZERO);
    }

    #[test]
    fn balance_depth_correct() {
        let txns = vec![make_txn(
            "2024-01-15",
            "Test",
            vec![
                ("Expenses:Food:Groceries", "10", "USD"),
                ("Assets:Checking", "-10", "USD"),
            ],
        )];

        let report = compute_balance(&txns, None, None, None);
        let groceries = report
            .accounts
            .iter()
            .find(|a| a.account == "Expenses:Food:Groceries")
            .unwrap();
        assert_eq!(groceries.depth, 2);

        let checking = report
            .accounts
            .iter()
            .find(|a| a.account == "Assets:Checking")
            .unwrap();
        assert_eq!(checking.depth, 1);
    }

    // --- Register report ---

    #[test]
    fn register_chronological_order() {
        let txns = vec![
            make_txn(
                "2024-01-20",
                "Later",
                vec![
                    ("Expenses:Food", "20", "USD"),
                    ("Assets:Cash", "-20", "USD"),
                ],
            ),
            make_txn(
                "2024-01-10",
                "Earlier",
                vec![
                    ("Expenses:Food", "10", "USD"),
                    ("Assets:Cash", "-10", "USD"),
                ],
            ),
        ];

        let report = compute_register(&txns, Some("Expenses"), None, None);
        assert_eq!(report.entries.len(), 2);
        assert_eq!(report.entries[0].date, "2024-01-10");
        assert_eq!(report.entries[1].date, "2024-01-20");
    }

    #[test]
    fn register_running_balance() {
        let txns = vec![
            make_txn(
                "2024-01-10",
                "First",
                vec![
                    ("Expenses:Food", "10", "USD"),
                    ("Assets:Cash", "-10", "USD"),
                ],
            ),
            make_txn(
                "2024-01-20",
                "Second",
                vec![
                    ("Expenses:Food", "25", "USD"),
                    ("Assets:Cash", "-25", "USD"),
                ],
            ),
        ];

        let report = compute_register(&txns, Some("Expenses"), None, None);
        assert_eq!(report.entries[0].running_balance, Decimal::new(10, 0));
        assert_eq!(report.entries[1].running_balance, Decimal::new(35, 0));
    }

    #[test]
    fn register_filters_by_account() {
        let txns = vec![make_txn(
            "2024-01-15",
            "Test",
            vec![
                ("Expenses:Food", "42.50", "USD"),
                ("Assets:Checking", "-42.50", "USD"),
            ],
        )];

        let report = compute_register(&txns, Some("Assets"), None, None);
        assert_eq!(report.entries.len(), 1);
        assert_eq!(report.entries[0].account, "Assets:Checking");
    }

    #[test]
    fn register_empty_transactions() {
        let report = compute_register(&[], None, None, None);
        assert!(report.entries.is_empty());
    }

    // --- Net Worth ---

    #[test]
    fn net_worth_assets_minus_liabilities() {
        let txns = vec![
            make_txn(
                "2024-01-15",
                "Income",
                vec![
                    ("Assets:Checking", "5000", "USD"),
                    ("Income:Salary", "-5000", "USD"),
                ],
            ),
            make_txn(
                "2024-01-16",
                "Loan",
                vec![
                    ("Assets:Checking", "10000", "USD"),
                    ("Liabilities:Mortgage", "-10000", "USD"),
                ],
            ),
        ];

        let query = crate::accounting::query::Query::default();
        let nw = compute_net_worth(&txns, &query);
        // Assets: 15000, Liabilities: -10000, Net: 5000
        assert_eq!(nw.total["USD"], Decimal::new(5000, 0));
        assert_eq!(nw.assets["USD"], Decimal::new(15000, 0));
    }

    // --- Trial Balance ---

    #[test]
    fn trial_balance_debits_equal_credits() {
        let txns = vec![
            make_txn(
                "2024-01-15",
                "Test",
                vec![
                    ("Expenses:Food", "42.50", "USD"),
                    ("Assets:Checking", "-42.50", "USD"),
                ],
            ),
            make_txn(
                "2024-01-16",
                "Income",
                vec![
                    ("Assets:Checking", "5000", "USD"),
                    ("Income:Salary", "-5000", "USD"),
                ],
            ),
        ];

        let query = crate::accounting::query::Query::default();
        let tb = compute_trial_balance(&txns, &query);
        assert_eq!(tb.difference, Decimal::ZERO, "debits must equal credits");
        assert!(tb.total_debit > Decimal::ZERO);
    }

    // --- Cash Flow ---

    #[test]
    fn cash_flow_categorization() {
        let txns = vec![
            make_txn(
                "2024-01-15",
                "Salary",
                vec![
                    ("Assets:Checking", "5000", "USD"),
                    ("Income:Salary", "-5000", "USD"),
                ],
            ),
            make_txn(
                "2024-01-16",
                "Food",
                vec![
                    ("Expenses:Food", "42.50", "USD"),
                    ("Assets:Checking", "-42.50", "USD"),
                ],
            ),
        ];

        let query = crate::accounting::query::Query::default();
        let cf = compute_cash_flow(&txns, &query);
        // Income and expenses are operating
        assert!(!cf.operating.is_empty());
    }
}
