//! Export tests (spec `specs/002-export`) against the fixtures in
//! `tests/export/`. Expected figures are hand-computed from the journals (see
//! their header comments) and, for reconciliation, checked against the
//! register.

use std::collections::BTreeMap;
use std::str::FromStr;

use proptest::prelude::*;

use super::*;
use crate::accounting::parser::parse_journal;
use crate::storage::journal_import;
use crate::storage::register::{self, RegisterQuery};
use crate::storage::schema::initialize;
use crate::storage::transactions;

const WHOLE: &str = include_str!("../../../../../tests/export/whole.journal");
const SELECTION: &str = include_str!("../../../../../tests/export/selection.journal");

// ── Harness ─────────────────────────────────────────────────────────────────────

fn empty_store() -> Connection {
    let mut conn = Connection::open_in_memory().unwrap();
    initialize(&mut conn).unwrap();
    conn
}

fn store(journal: &str) -> Connection {
    let conn = empty_store();
    journal_import::import_journal(&conn, &parse_journal(journal).unwrap()).unwrap();
    conn
}

fn never() -> bool {
    false
}

fn request(format: ExportFormat) -> ExportRequest {
    ExportRequest {
        format,
        begin_date: None,
        end_date: None,
        accounts: Vec::new(),
        export_date: "2026-12-22".into(),
    }
}

fn selection(
    begin: Option<&str>,
    end: Option<&str>,
    accounts: Vec<ExportAccount>,
) -> ExportRequest {
    ExportRequest {
        begin_date: begin.map(Into::into),
        end_date: end.map(Into::into),
        accounts,
        ..request(ExportFormat::Journal)
    }
}

fn run(conn: &Connection, request: &ExportRequest) -> ExportResult {
    export_ledger(conn, request, &never).unwrap()
}

fn text(result: &ExportResult) -> String {
    assert!(
        result.problems.is_empty(),
        "unexpected problems: {:?}",
        result.problems
    );
    String::from_utf8(result.content.clone().expect("content")).unwrap()
}

/// Import an exported journal into a new vault; it must import cleanly.
fn reimport(journal: &str) -> Connection {
    let conn = empty_store();
    let parsed = parse_journal(journal).unwrap_or_else(|e| panic!("parse: {e:?}\n{journal}"));
    journal_import::import_journal(&conn, &parsed)
        .unwrap_or_else(|e| panic!("import: {e:?}\n{journal}"));
    conn
}

fn id(conn: &Connection, name: &str) -> String {
    conn.query_row(
        "SELECT id FROM accounts WHERE name = ?1 AND deleted = 0",
        [name],
        |r| r.get(0),
    )
    .unwrap()
}

fn account(conn: &Connection, name: &str, subaccounts: bool) -> ExportAccount {
    ExportAccount {
        account_id: id(conn, name),
        include_subaccounts: subaccounts,
    }
}

fn d(s: &str) -> Decimal {
    Decimal::from_str(s).unwrap()
}

/// The vault as comparable lines: accounts, defined commodities, prices and
/// transactions (postings with exact amounts, omitted ones as `_`).
fn describe(conn: &Connection) -> Vec<String> {
    let mut out = Vec::new();
    let accounts = accounts::list_accounts(conn, &ListOptions::default()).unwrap();
    let names: HashMap<String, String> = accounts
        .iter()
        .map(|a| (a.id.clone(), a.name.clone()))
        .collect();
    let mut acc: Vec<String> = accounts
        .iter()
        .map(|a| format!("account {} {:?}", a.name, a.account_type))
        .collect();
    acc.sort();
    out.extend(acc);
    for c in commodities::list_commodities(conn).unwrap() {
        if let Some(def) = c.definition {
            out.push(format!("commodity {} {}", c.symbol, def.decimal_places));
        }
    }
    let mut prices: Vec<String> = read_prices(conn)
        .unwrap()
        .into_iter()
        .map(|p| format!("P {} {} {:?} {}", p.date, p.commodity, p.price, p.currency))
        .collect();
    prices.sort();
    out.extend(prices);
    let mut txns: Vec<String> = transactions::list_transactions(conn, &ListOptions::default())
        .unwrap()
        .into_iter()
        .map(|t| {
            let postings: Vec<String> = t
                .postings
                .iter()
                .map(|p| {
                    let amount = p
                        .amount_quantity
                        .as_deref()
                        .map_or("_".to_string(), |q| d(q).normalize().to_string());
                    let assertion = p
                        .balance_assertion_quantity
                        .as_deref()
                        .map(|q| format!(" = {}", d(q).normalize()))
                        .unwrap_or_default();
                    format!(
                        "{} {} {}{}",
                        names[&p.account_id],
                        amount,
                        p.amount_commodity.as_deref().unwrap_or(""),
                        assertion
                    )
                })
                .collect();
            let tags: Vec<String> = t
                .tags
                .iter()
                .map(|t| format!("{}:{}", t.key, t.value))
                .collect();
            format!(
                "txn {} {} {:?} {} | note {:?} | tags {} | {}",
                t.date,
                t.status.as_str(),
                t.code,
                t.description,
                t.comment,
                tags.join(","),
                postings.join("; ")
            )
        })
        .collect();
    txns.sort();
    out.extend(txns);
    out
}

/// An account's own balance per commodity at the end of `date`, from the
/// register.
fn register_balance(conn: &Connection, account_id: &str, date: &str) -> BTreeMap<String, Decimal> {
    let page = register::register(
        conn,
        &RegisterQuery {
            account_ids: vec![account_id.into()],
            end: Some(date.into()),
            limit: 50,
            ..RegisterQuery::default()
        },
        &never,
    )
    .unwrap();
    // Newest transaction first; its last posting holds the balance after it.
    let Some(first) = page.rows.first() else {
        return BTreeMap::new();
    };
    page.rows
        .iter()
        .take_while(|r| r.transaction_id == first.transaction_id)
        .last()
        .map(|r| r.account_balance.iter().cloned().collect())
        .unwrap_or_default()
}

/// Seed a transaction the importer would refuse. Postings are
/// `(account, quantity, commodity, assertion)`.
fn seed(
    conn: &Connection,
    id: &str,
    date: &str,
    code: Option<&str>,
    description: &str,
    postings: &[(&str, Option<&str>, &str, Option<&str>)],
) {
    conn.execute(
        "INSERT INTO transactions (id, date, status, code, description, created_at, modified_at)
         VALUES (?1, ?2, 'unmarked', ?3, ?4, 'x', 'x')",
        rusqlite::params![id, date, code, description],
    )
    .unwrap();
    for (i, (name, q, c, a)) in postings.iter().enumerate() {
        let account = conn
            .query_row(
                "SELECT id FROM accounts WHERE name = ?1 ORDER BY deleted",
                [name],
                |r| r.get::<_, String>(0),
            )
            .unwrap();
        conn.execute(
            "INSERT INTO postings (id, transaction_id, account_id, amount_quantity, amount_commodity,
                                   balance_assertion_quantity, balance_assertion_commodity,
                                   posting_order, created_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, 'x')",
            rusqlite::params![
                format!("{id}-{i}"),
                id,
                account,
                q,
                c,
                a,
                a.map(|_| *c),
                i64::try_from(i).unwrap()
            ],
        )
        .unwrap();
    }
}

fn kinds(result: &ExportResult) -> Vec<(ProblemKind, Option<String>)> {
    result
        .problems
        .iter()
        .map(|p| (p.kind, p.transaction_id.clone()))
        .collect()
}

/// Rows of CSV text (RFC 4180 quoting; CRLF or LF line ends).
fn csv_rows(s: &str) -> Vec<Vec<String>> {
    let mut rows = Vec::new();
    let mut row = Vec::new();
    let mut field = String::new();
    let mut quoted = false;
    let mut chars = s.chars().peekable();
    while let Some(c) = chars.next() {
        match (quoted, c) {
            (true, '"') if chars.peek() == Some(&'"') => {
                field.push('"');
                chars.next();
            }
            (true, '"') => quoted = false,
            (false, '"') => quoted = true,
            (false, ',') => row.push(std::mem::take(&mut field)),
            (false, '\r') => {}
            (false, '\n') => {
                row.push(std::mem::take(&mut field));
                rows.push(std::mem::take(&mut row));
            }
            (_, c) => field.push(c),
        }
    }
    rows
}

/// An exported CSV: byte-order mark, CRLF line ends.
fn read_csv(bytes: &[u8]) -> Vec<Vec<String>> {
    let s = std::str::from_utf8(bytes).unwrap();
    let s = s.strip_prefix('\u{feff}').expect("byte-order mark");
    assert_eq!(s.matches('\n').count(), s.matches("\r\n").count(), "CRLF");
    csv_rows(s)
}

/// Runs of two or more spaces after the posting indent collapsed to two.
fn squash(s: &str) -> String {
    s.lines()
        .map(|l| {
            let (indent, rest) = l.split_at(l.len() - l.trim_start().len());
            let mut out = String::from(indent);
            let mut spaces = 0;
            for c in rest.chars() {
                if c == ' ' {
                    spaces += 1;
                } else {
                    out.push_str(if spaces >= 2 {
                        "  "
                    } else if spaces == 1 {
                        " "
                    } else {
                        ""
                    });
                    spaces = 0;
                    out.push(c);
                }
            }
            out + "\n"
        })
        .collect()
}

// ── Request and snapshot ────────────────────────────────────────────────────────

#[test]
fn invalid_request_is_refused() {
    let conn = store(SELECTION);
    let bad = |r: ExportRequest| {
        matches!(
            export_ledger(&conn, &r, &never),
            Err(StorageError::InvalidInput(_))
        )
    };
    assert!(bad(selection(Some("2026-02-30"), None, vec![])));
    assert!(bad(selection(
        Some("2026-12-31"),
        Some("2026-01-01"),
        vec![]
    )));
    assert!(bad(selection(
        None,
        None,
        vec![ExportAccount {
            account_id: "nope".into(),
            include_subaccounts: false
        }]
    )));
    let checking = id(&conn, "Assets:Bank:Checking");
    conn.execute("UPDATE accounts SET deleted = 1 WHERE id = ?1", [&checking])
        .unwrap();
    assert!(bad(selection(
        None,
        None,
        vec![ExportAccount {
            account_id: checking,
            include_subaccounts: false
        }]
    )));
    let mut r = request(ExportFormat::Csv);
    r.export_date = "today".into();
    assert!(bad(r));
    assert!(ExportFormat::parse("pdf").is_err());
    let Err(StorageError::InvalidInput(m)) = export_ledger(
        &conn,
        &selection(Some("2026-12-31"), Some("2026-01-01"), vec![]),
        &never,
    ) else {
        panic!()
    };
    assert!(!m.contains("Bank"));
}

#[test]
fn debug_output_omits_ledger_data() {
    let conn = store(SELECTION);
    let r = selection(
        Some("2026-01-01"),
        Some("2026-12-31"),
        vec![account(&conn, "Assets:Bank", true)],
    );
    let result = run(&conn, &r);
    let shown = format!("{r:?} {result:?} {:?}", result.reconciliation);
    for secret in ["Bank", "5519.75", "Lisbon", "USD", "2026-12-31"] {
        assert!(!shown.contains(secret), "{secret} in {shown}");
    }
}

#[test]
fn export_reads_one_snapshot() {
    let path = std::env::temp_dir().join(format!("ldgr-export-{}.db", uuid::Uuid::now_v7()));
    let mut conn = Connection::open(&path).unwrap();
    initialize(&mut conn).unwrap();
    journal_import::import_journal(&conn, &parse_journal(SELECTION).unwrap()).unwrap();
    let other = Connection::open(&path).unwrap();
    other.busy_timeout(std::time::Duration::ZERO).unwrap();
    let wrote = std::cell::Cell::new(None);
    let between = || {
        if wrote.get().is_none() {
            let r = other.execute_batch(
                "INSERT INTO transactions (id, date, status, description, created_at, modified_at)
                     VALUES ('txn-late', '2026-05-01', 'cleared', 'late', 'x', 'x');",
            );
            wrote.set(Some(r.is_ok()));
        }
        false
    };
    let result = export_ledger(&conn, &request(ExportFormat::Journal), &between).unwrap();
    assert_eq!(wrote.get(), Some(false));
    assert!(!text(&result).contains("late"));
    drop((conn, other));
    let _ = std::fs::remove_file(&path);
}

#[test]
fn cancelled_export_returns_nothing() {
    let conn = store(WHOLE);
    let r = export_ledger(&conn, &request(ExportFormat::Journal), &|| true);
    assert!(matches!(r, Err(StorageError::Conflict(_))));
}

// ── Whole ledger ────────────────────────────────────────────────────────────────

#[test]
fn whole_ledger_contains_everything() {
    let conn = store(WHOLE);
    conn.execute(
        "UPDATE accounts SET archived = 1 WHERE name = 'Assets:Old Savings'",
        [],
    )
    .unwrap();
    let result = run(&conn, &request(ExportFormat::Journal));
    let j = text(&result);
    assert_eq!((result.transactions, result.postings), (9, 24));
    assert_eq!(result.first_date.as_deref(), Some("2026-11-01"));
    assert_eq!(result.last_date.as_deref(), Some("2026-12-27"));
    assert!(result.reconciliation.is_empty() && result.counterpart.is_none());
    assert_eq!(result.notices, vec![]);
    for line in [
        "; Exported from ldgr",
        "on 2026-12-22. Whole ledger.",
        "commodity 1.00 USD",
        "commodity 1.00 EUR",
        "commodity 1. FUND",
        "commodity 1.00 $",
        "account Assets:Old Savings  ; archived in ldgr",
        "account Expenses:Misc",
        "P 2026-11-01 EUR 1.08 USD",
        "P 2026-12-01 FUND 105.25 USD",
        "2026-11-15 * (FITID-20261115-1) Employer payroll  ; November salary, kind:payroll",
        "2026-12-03 ! (FITID-20261203-1) RENT PAYMENT",
        "2026-12-07 Whole Foods Market  ; trip:lisbon",
        "= 6187.82 USD",
        "    Assets:Bank:Checking  = 6142.32 USD",
        "4.50 $",
    ] {
        assert!(j.contains(line), "missing {line:?} in\n{j}");
    }
    // Omitted amounts stay omitted.
    assert!(j.contains("2026-12-03 ! (FITID-20261203-1) RENT PAYMENT\n    Expenses:Housing"));
    assert!(!j.contains("-1950.00 USD"));
}

#[test]
fn round_trip_fixtures() {
    for fixture in [WHOLE, SELECTION] {
        let conn = store(fixture);
        let back = reimport(&text(&run(&conn, &request(ExportFormat::Journal))));
        assert_eq!(describe(&back), describe(&conn));
    }
}

#[test]
fn round_trip_selection_gives_the_closing_balances() {
    let conn = store(SELECTION);
    for r in [
        selection(
            Some("2026-01-01"),
            Some("2026-12-31"),
            vec![account(&conn, "Assets:Bank", true)],
        ),
        selection(Some("2026-01-01"), Some("2026-12-31"), vec![]),
        selection(None, None, vec![account(&conn, "Liabilities:Card", false)]),
        selection(
            Some("2026-01-01"),
            None,
            vec![account(&conn, "Equity:Opening Balances", false)],
        ),
    ] {
        let result = run(&conn, &r);
        let back = reimport(&text(&result));
        for line in &result.reconciliation {
            let Some(c) = &line.commodity else { continue };
            let got = register_balance(&back, &id(&back, &line.account_name), "2099-12-31")
                .get(c)
                .copied()
                .unwrap_or_default();
            assert_eq!(got, line.closing, "{} {c}", line.account_name);
        }
    }
}

// ── Problems ────────────────────────────────────────────────────────────────────

#[test]
fn descriptions_that_cannot_be_written_are_problems() {
    let conn = store(WHOLE);
    let cases = [
        ("t-semicolon", "ACME; REF 4471"),
        ("t-newline", "line\nbreak"),
        ("t-space", " padded"),
        ("t-empty", ""),
        ("t-star", "*starred"),
        ("t-bang", "!bang"),
        ("t-paren", "(x) parenthesised"),
    ];
    for (id, description) in cases {
        seed(
            &conn,
            id,
            "2026-12-28",
            None,
            description,
            &[
                ("Expenses:Food", Some("1.00"), "USD", None),
                ("Assets:Bank:Checking", Some("-1.00"), "USD", None),
            ],
        );
    }
    let result = run(&conn, &request(ExportFormat::Journal));
    assert!(result.content.is_none());
    let got: BTreeSet<_> = kinds(&result).into_iter().collect();
    for (id, _) in cases {
        assert!(
            got.contains(&(ProblemKind::Description, Some(id.into()))),
            "{id}: {got:?}"
        );
    }
    assert_eq!(got.len(), cases.len());
    let p = &result.problems[0];
    assert_eq!(p.date.as_deref(), Some("2026-12-28"));
    assert!(p.description.is_some());
    // CSV can hold them.
    assert!(run(&conn, &request(ExportFormat::Csv)).content.is_some());
}

#[test]
fn codes_that_cannot_be_written_are_problems() {
    let conn = store(WHOLE);
    for (id, code) in [("t-close", "FIT)1"), ("t-control", "FIT\n2")] {
        seed(
            &conn,
            id,
            "2026-12-28",
            Some(code),
            "Card refund",
            &[
                ("Expenses:Food", Some("-1.00"), "USD", None),
                ("Assets:Bank:Checking", None, "USD", None),
            ],
        );
    }
    let result = run(&conn, &request(ExportFormat::Journal));
    assert_eq!(
        kinds(&result),
        vec![
            (ProblemKind::Code, Some("t-close".into())),
            (ProblemKind::Code, Some("t-control".into()))
        ]
    );
}

#[test]
fn amounts_that_cannot_be_written_are_problems() {
    let conn = store(WHOLE);
    seed(
        &conn,
        "t-unreadable",
        "2026-12-28",
        None,
        "Unreadable",
        &[
            ("Expenses:Food", Some("12,50"), "USD", None),
            ("Assets:Bank:Checking", None, "USD", None),
        ],
    );
    seed(
        &conn,
        "t-unbalanced",
        "2026-12-28",
        None,
        "Unbalanced",
        &[
            ("Expenses:Food", Some("10.00"), "USD", None),
            ("Assets:Bank:Checking", Some("-9.00"), "USD", None),
        ],
    );
    seed(
        &conn,
        "t-uninferable",
        "2026-12-28",
        None,
        "Two omitted",
        &[
            ("Expenses:Food", Some("10.00"), "USD", None),
            ("Assets:Bank:Checking", None, "USD", None),
            ("Assets:Cash", None, "USD", None),
        ],
    );
    conn.execute(
        "INSERT INTO transactions (id, date, status, description, created_at, modified_at)
         VALUES ('t-empty', '2026-12-28', 'unmarked', 'No postings', 'x', 'x')",
        [],
    )
    .unwrap();
    let journal = run(&conn, &request(ExportFormat::Journal));
    let got: BTreeSet<_> = kinds(&journal).into_iter().collect();
    for id in ["t-unreadable", "t-unbalanced", "t-uninferable", "t-empty"] {
        assert!(
            got.contains(&(ProblemKind::Amount, Some(id.into()))),
            "{id}"
        );
    }
    // The CSV writes explicit amounts that don't balance, but not unresolved ones.
    let csv: BTreeSet<_> = kinds(&run(&conn, &request(ExportFormat::Csv)))
        .into_iter()
        .collect();
    assert!(!csv.contains(&(ProblemKind::Amount, Some("t-unbalanced".into()))));
    assert!(csv.contains(&(ProblemKind::Amount, Some("t-unreadable".into()))));
    assert!(csv.contains(&(ProblemKind::Amount, Some("t-uninferable".into()))));
}

#[test]
fn account_names_that_would_merge_or_change_type_are_problems() {
    let conn = store(WHOLE);
    conn.execute(
        "INSERT INTO accounts (id, name, type, created_at, modified_at, deleted)
         VALUES ('acc-old', 'assets:bank:checking', 'asset', 'x', 'x', 1)",
        [],
    )
    .unwrap();
    seed(
        &conn,
        "t-old",
        "2026-12-28",
        None,
        "Old account",
        &[
            ("assets:bank:checking", Some("1.00"), "USD", None),
            ("Expenses:Food", Some("-1.00"), "USD", None),
        ],
    );
    conn.execute(
        "UPDATE accounts SET type = 'liability' WHERE name = 'Expenses:Misc'",
        [],
    )
    .unwrap();
    let result = run(&conn, &request(ExportFormat::Journal));
    let names: BTreeSet<_> = result
        .problems
        .iter()
        .filter(|p| p.kind == ProblemKind::AccountName)
        .filter_map(|p| p.account_name.clone())
        .collect();
    assert_eq!(
        names,
        [
            "Assets:Bank:Checking",
            "Expenses:Misc",
            "assets:bank:checking"
        ]
        .into_iter()
        .map(String::from)
        .collect()
    );
}

#[test]
fn prices_that_cannot_be_written_are_problems() {
    let conn = store(WHOLE);
    conn.execute_batch(
        "INSERT INTO prices (id, commodity, currency, price, date, created_at, modified_at)
             VALUES ('p-bad', 'EUR', 'USD', 'abc', '2026-12-05', 'x', 'x');
         INSERT INTO prices (id, commodity, currency, price, date, created_at, modified_at)
             VALUES ('p-dup', 'EUR', 'USD', '1.09', '2026-12-01', 'x', 'x');",
    )
    .unwrap();
    let result = run(&conn, &request(ExportFormat::Journal));
    let got: Vec<_> = result
        .problems
        .iter()
        .map(|p| (p.kind, p.date.clone(), p.commodity.clone()))
        .collect();
    assert_eq!(
        got,
        vec![
            (
                ProblemKind::Price,
                Some("2026-12-01".into()),
                Some("EUR".into())
            ),
            (
                ProblemKind::Price,
                Some("2026-12-05".into()),
                Some("EUR".into())
            ),
        ]
    );
}

#[test]
fn stale_assertion_becomes_comment() {
    let conn = store(WHOLE);
    // The rent was 1900.00, edited after the import checked the assertions.
    conn.execute(
        "UPDATE postings SET amount_quantity = '1900.00' WHERE amount_quantity = '1950.00'",
        [],
    )
    .unwrap();
    let result = run(&conn, &request(ExportFormat::Journal));
    let j = text(&result);
    assert_eq!(
        result.notices,
        vec![ExportNotice {
            kind: NoticeKind::StaleAssertion,
            count: 2
        }]
    );
    assert!(j.contains("  ; ldgr: balance assertion no longer holds (= 6187.82 USD)"));
    assert!(j.contains("  ; ldgr: balance assertion no longer holds (= 6142.32 USD)"));
    // The file still imports: the assertions are comments.
    reimport(&j);
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]
    #[test]
    fn random_text_round_trips_or_is_a_problem(
        description in "[a-z;()*! \\n\\t]{0,12}",
        code in proptest::option::of("[a-z0-9();\\t ]{0,6}"),
    ) {
        let conn = store("account Assets:Cash\naccount Expenses:Food\n");
        seed(
            &conn,
            "t",
            "2026-01-01",
            code.as_deref(),
            &description,
            &[
                ("Expenses:Food", Some("1"), "USD", None),
                ("Assets:Cash", Some("-1"), "USD", None),
            ],
        );
        let result = run(&conn, &request(ExportFormat::Journal));
        match &result.content {
            Some(bytes) => {
                let back = reimport(std::str::from_utf8(bytes).unwrap());
                let t = &transactions::list_transactions(&back, &ListOptions::default()).unwrap()[0];
                prop_assert_eq!(&t.description, &description);
                prop_assert_eq!(&t.code, &code);
            }
            None => {
                prop_assert!(result.problems.iter().all(|p| matches!(
                    p.kind,
                    ProblemKind::Description | ProblemKind::Code
                )));
            }
        }
    }
}

// ── CSV ─────────────────────────────────────────────────────────────────────────

#[test]
fn csv_matches_postings() {
    let conn = store(WHOLE);
    let result = run(&conn, &request(ExportFormat::Csv));
    let rows = read_csv(result.content.as_ref().unwrap());
    assert_eq!(rows[0].len(), 12);
    let body = &rows[1..];
    assert_eq!(body.len(), 24);
    assert!(body.iter().all(|r| r.len() == 12 && r[0] == "posting"));
    let mut explicit = 0;
    for t in transactions::list_transactions(&conn, &ListOptions::default()).unwrap() {
        let rows: Vec<&Vec<String>> = body.iter().filter(|r| r[1] == t.id).collect();
        assert_eq!(rows.len(), t.postings.len(), "{}", t.description);
        for (p, row) in t.postings.iter().zip(rows) {
            if let Some(q) = &p.amount_quantity {
                assert_eq!(row[10], p.amount_commodity.clone().unwrap_or_default());
                assert_eq!(&row[9], q, "exact text");
                assert_eq!(row[11], "");
                explicit += 1;
            } else {
                assert_eq!(row[11], "true");
                assert_ne!(row[9], "");
            }
        }
    }
    assert_eq!(explicit, 18);
    assert!(
        body.iter()
            .any(|r| r[5] == "RENT PAYMENT" && r[9] == "-1950.00" && r[11] == "true")
    );
    assert!(body.iter().any(|r| r[4] == "FITID-20261115-1"
        && r[6] == "November salary"
        && r[7] == "kind:payroll"));
}

// ── Selection ───────────────────────────────────────────────────────────────────

fn line<'a>(r: &'a ExportResult, name: &str, commodity: Option<&str>) -> &'a ReconciliationLine {
    r.reconciliation
        .iter()
        .find(|l| l.account_name == name && l.commodity.as_deref() == commodity)
        .unwrap_or_else(|| panic!("no line {name} {commodity:?}"))
}

fn figures(l: &ReconciliationLine) -> [Decimal; 4] {
    [l.opening, l.increases, l.decreases, l.closing]
}

#[test]
fn selection_by_range_accounts_and_subaccounts() {
    let conn = store(SELECTION);
    let r = run(
        &conn,
        &selection(
            Some("2026-01-01"),
            Some("2026-12-31"),
            vec![account(&conn, "Assets:Bank", true)],
        ),
    );
    let names: Vec<_> = r
        .reconciliation
        .iter()
        .map(|l| (l.account_name.as_str(), l.commodity.as_deref()))
        .collect();
    assert_eq!(
        names,
        vec![
            ("Assets:Bank", None),
            ("Assets:Bank:Checking", Some("USD")),
            ("Assets:Bank:Euro", Some("EUR")),
            ("Assets:Bank:Savings", Some("USD")),
        ]
    );
    assert_eq!(
        figures(line(&r, "Assets:Bank:Checking", Some("USD"))),
        [d("3000.00"), d("2600.00"), d("80.25"), d("5519.75")]
    );
    assert_eq!(
        figures(line(&r, "Assets:Bank:Euro", Some("EUR"))),
        [d("200.00"), d("0"), d("150.00"), d("50.00")]
    );
    assert_eq!(
        figures(line(&r, "Assets:Bank:Savings", Some("USD"))),
        [d("500.00"), d("1.25"), d("0"), d("501.25")]
    );
    assert_eq!((r.transactions, r.postings), (4, 8));
    assert_eq!(r.counterpart.as_deref(), Some("Equity:Opening Balances"));

    // Without subaccounts: only the parent, which has no postings.
    let parent = run(
        &conn,
        &selection(
            Some("2026-01-01"),
            Some("2026-12-31"),
            vec![account(&conn, "Assets:Bank", false)],
        ),
    );
    assert_eq!(parent.reconciliation.len(), 1);
    assert_eq!(parent.transactions, 0);

    // Accounts only: every date; the card's opening is zero.
    let card = run(
        &conn,
        &selection(None, None, vec![account(&conn, "Liabilities:Card", false)]),
    );
    assert_eq!(
        figures(line(&card, "Liabilities:Card", Some("USD"))),
        [d("0"), d("80.25"), d("122.35"), d("-42.10")]
    );
    assert_eq!(card.transactions, 3);
    assert!(card.counterpart.is_none());

    // A range only: every account with figures.
    let year = run(
        &conn,
        &selection(Some("2026-01-01"), Some("2026-12-31"), vec![]),
    );
    assert!(
        year.reconciliation
            .iter()
            .any(|l| l.account_name == "Income:Interest")
    );
    assert_eq!(year.transactions, 5);
}

#[test]
fn reconciliation_matches_register() {
    let conn = store(SELECTION);
    let ranges = [
        (Some("2026-01-01"), "2026-12-31"),
        (Some("2025-07-01"), "2026-03-10"),
        (Some("2024-01-01"), "2026-06-15"),
        (None, "2025-12-31"),
    ];
    for (begin, end) in ranges {
        let r = run(&conn, &selection(begin, Some(end), vec![]));
        assert_ne!(r.reconciliation.len(), 0);
        for l in &r.reconciliation {
            let Some(c) = &l.commodity else { continue };
            let before = begin.map_or(Decimal::ZERO, |b| {
                let day = parse_civil(b).unwrap().pred_opt().unwrap().to_string();
                register_balance(&conn, &l.account_id, &day)
                    .get(c)
                    .copied()
                    .unwrap_or_default()
            });
            let after = register_balance(&conn, &l.account_id, end)
                .get(c)
                .copied()
                .unwrap_or_default();
            assert_eq!(l.opening, before, "{} {c} {begin:?}", l.account_name);
            assert_eq!(l.closing, after, "{} {c} {end}", l.account_name);
            assert_eq!(l.opening + l.increases - l.decreases, l.closing);
        }
    }
}

#[test]
fn selected_journal_shape() {
    let conn = store(SELECTION);
    let r = run(
        &conn,
        &selection(
            Some("2026-01-01"),
            Some("2026-12-31"),
            vec![account(&conn, "Assets:Bank", true)],
        ),
    );
    let j = text(&r);
    let j = squash(&j);
    let opening = "2026-01-01 Opening balances (ldgr export)\n\
                   \x20   Assets:Bank:Checking  3000.00 USD\n\
                   \x20   Assets:Bank:Euro  200.00 EUR\n\
                   \x20   Assets:Bank:Savings  500.00 USD\n\
                   \x20   Equity:Opening Balances  -200.00 EUR\n\
                   \x20   Equity:Opening Balances  -3500.00 USD\n";
    assert!(j.contains(opening), "{j}");
    let closing = "2026-12-31 Closing balances (ldgr export)\n\
                   \x20   Assets:Bank:Checking  0 USD = 5519.75 USD\n\
                   \x20   Assets:Bank:Euro  0 EUR = 50.00 EUR\n\
                   \x20   Assets:Bank:Savings  0 USD = 501.25 USD\n";
    assert!(j.ends_with(closing), "{j}");
    assert!(j.contains("P 2025-12-15 EUR 1.07 USD\nP 2026-03-01 EUR 1.09 USD\n"));
    assert!(!j.contains("1.05 USD") && !j.contains("1.11 USD"));
    assert!(j.find("Opening balances (ldgr export)") < j.find("Card payment"));
    assert!(!j.contains("Groceries on the card"));
    assert!(j.contains(
        "; Selection: 2026-01-01 to 2026-12-31; accounts: Assets:Bank (with subaccounts)."
    ));
    assert!(j.contains("account Liabilities:Card") && !j.contains("account Expenses:Food"));
}

#[test]
fn assertion_outside_selection_notice() {
    let conn = store(SELECTION);
    let r = run(
        &conn,
        &selection(
            Some("2026-01-01"),
            Some("2026-12-31"),
            vec![account(&conn, "Assets:Bank", true)],
        ),
    );
    assert_eq!(
        r.notices,
        vec![ExportNotice {
            kind: NoticeKind::AssertionOutsideSelection,
            count: 1
        }]
    );
    let j = text(&r);
    assert!(j.contains("80.25 USD  ; ldgr: balance assertion no longer holds (= 0.00 USD)"));
    assert!(j.contains("-80.25 USD = 2919.75 USD"));
}

#[test]
fn counterpart_when_selected() {
    let conn = store(SELECTION);
    let r = run(
        &conn,
        &selection(
            Some("2026-01-01"),
            Some("2026-12-31"),
            vec![account(&conn, "Equity:Opening Balances", false)],
        ),
    );
    assert_eq!(
        r.counterpart.as_deref(),
        Some("Equity:Opening Balances (export)")
    );
    let j = text(&r);
    assert!(j.contains("account Equity:Opening Balances (export)"));
    let back = reimport(&j);
    assert_eq!(
        register_balance(&back, &id(&back, "Equity:Opening Balances"), "2026-12-31"),
        BTreeMap::from([
            ("EUR".to_string(), d("-200.00")),
            ("USD".to_string(), d("-1000.00"))
        ])
    );

    // A name already in use moves to the next one.
    conn.execute_batch(
        "INSERT INTO accounts (id, name, type, created_at, modified_at)
         VALUES ('acc-x', 'Equity:Opening Balances (export)', 'equity', 'x', 'x')",
    )
    .unwrap();
    let r = run(
        &conn,
        &selection(Some("2026-01-01"), Some("2026-12-31"), vec![]),
    );
    assert_eq!(
        r.counterpart.as_deref(),
        Some("Equity:Opening Balances (export) 2")
    );
}

#[test]
fn range_before_first_transaction() {
    let conn = store(SELECTION);
    let r = run(
        &conn,
        &selection(
            Some("2024-01-01"),
            Some("2024-12-31"),
            vec![account(&conn, "Assets:Bank:Checking", false)],
        ),
    );
    let j = text(&r);
    assert!(!j.contains("(ldgr export)\n"));
    assert_eq!(r.transactions, 0);
    assert_eq!(r.reconciliation.len(), 1);
    assert!(r.reconciliation[0].commodity.is_none());
    reimport(&j);
}

#[test]
fn inexact_total_is_a_problem() {
    let conn = store(SELECTION);
    let max = Decimal::MAX.to_string();
    let neg = (-Decimal::MAX).to_string();
    for id in ["t-big-1", "t-big-2"] {
        seed(
            &conn,
            id,
            "2026-05-01",
            None,
            "Huge",
            &[
                ("Assets:Bank:Checking", Some(&max), "USD", None),
                ("Expenses:Food", Some(&neg), "USD", None),
            ],
        );
    }
    let r = run(
        &conn,
        &selection(
            Some("2026-01-01"),
            Some("2026-12-31"),
            vec![account(&conn, "Assets:Bank:Checking", false)],
        ),
    );
    assert!(r.content.is_none());
    assert!(r.problems.iter().any(|p| p.kind == ProblemKind::Total
        && p.account_name.as_deref() == Some("Assets:Bank:Checking")
        && p.commodity.as_deref() == Some("USD")));
}

// ── hledger ─────────────────────────────────────────────────────────────────────

/// `hledger balance` (flat: each account's own balance) as account →
/// commodity → amount.
fn hledger_balances(file: &std::path::Path) -> BTreeMap<String, BTreeMap<String, Decimal>> {
    let out = std::process::Command::new("hledger")
        .arg("-f")
        .arg(file)
        .args(["balance", "--flat", "--no-total", "-O", "csv"])
        .output()
        .expect("hledger on PATH");
    assert!(
        out.status.success(),
        "hledger balance failed: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    let mut map = BTreeMap::new();
    for row in csv_rows(&String::from_utf8(out.stdout).unwrap())
        .into_iter()
        .skip(1)
    {
        let mut amounts = BTreeMap::new();
        for part in row[1].split(", ") {
            let part = part.trim();
            if part.is_empty() || part == "0" {
                continue;
            }
            let (q, c) = match part.split_once(' ') {
                Some((q, c)) if quantity::parse_exact(q).is_ok() => (q, c),
                Some((c, q)) => (q, c),
                None => (part, ""),
            };
            amounts.insert(c.to_string(), d(q));
        }
        map.insert(row[0].clone(), amounts);
    }
    map
}

#[test]
#[ignore = "needs hledger on PATH (1.52 used for spec 002)"]
fn hledger_cross_check() {
    let conn = store(SELECTION);
    let whole = store(WHOLE);
    let cases: Vec<(&str, &Connection, ExportRequest)> = vec![
        ("whole", &whole, request(ExportFormat::Journal)),
        ("selection-whole", &conn, request(ExportFormat::Journal)),
        (
            "bank-2026",
            &conn,
            selection(
                Some("2026-01-01"),
                Some("2026-12-31"),
                vec![account(&conn, "Assets:Bank", true)],
            ),
        ),
        (
            "all-2026",
            &conn,
            selection(Some("2026-01-01"), Some("2026-12-31"), vec![]),
        ),
        (
            "card",
            &conn,
            selection(None, None, vec![account(&conn, "Liabilities:Card", false)]),
        ),
        (
            "equity-2026",
            &conn,
            selection(
                Some("2026-01-01"),
                Some("2026-12-31"),
                vec![account(&conn, "Equity:Opening Balances", false)],
            ),
        ),
    ];
    let dir = std::env::temp_dir().join(format!("ldgr-hledger-{}", uuid::Uuid::now_v7()));
    std::fs::create_dir_all(&dir).unwrap();
    for (name, conn, r) in cases {
        let result = run(conn, &r);
        let file = dir.join(format!("{name}.journal"));
        std::fs::write(&file, text(&result)).unwrap();
        let check = std::process::Command::new("hledger")
            .arg("-f")
            .arg(&file)
            .args(["check", "assertions"])
            .output()
            .expect("hledger on PATH");
        assert!(
            check.status.success(),
            "{name}: {}",
            String::from_utf8_lossy(&check.stderr)
        );
        let balances = hledger_balances(&file);
        let end = r.end_date.clone().unwrap_or_else(|| "2099-12-31".into());
        let expected: Vec<(String, String)> = if r.is_selection() {
            result
                .reconciliation
                .iter()
                .map(|l| (l.account_id.clone(), l.account_name.clone()))
                .collect()
        } else {
            accounts::list_accounts(conn, &ListOptions::default())
                .unwrap()
                .into_iter()
                .map(|a| (a.id, a.name))
                .collect()
        };
        for (account_id, account_name) in expected {
            let ours: BTreeMap<String, Decimal> = register_balance(conn, &account_id, &end)
                .into_iter()
                .filter(|(_, q)| !q.is_zero())
                .collect();
            let theirs = balances.get(&account_name).cloned().unwrap_or_default();
            assert_eq!(theirs, ours, "{name}: {account_name}");
        }
        println!("hledger OK {name}");
    }
    let _ = std::fs::remove_dir_all(&dir);
}
