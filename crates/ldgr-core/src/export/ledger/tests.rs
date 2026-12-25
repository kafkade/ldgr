//! Renderer tests (spec `specs/002-export`, `contracts/export-formats.md`).

use std::str::FromStr;

use super::*;

fn amount(q: &str, c: &str) -> Amount {
    Amount {
        quantity: Decimal::from_str(q).unwrap(),
        commodity: c.into(),
    }
}

fn posting(account: &str, a: Option<Amount>) -> EntryPosting {
    EntryPosting {
        account: account.into(),
        resolved: a.clone(),
        amount: a,
        inferred: false,
        assertion: None,
        assertion_as_comment: false,
        counterpart: false,
    }
}

fn entry(kind: EntryKind, description: &str, postings: Vec<EntryPosting>) -> Entry {
    Entry {
        kind,
        id: if kind == EntryKind::Transaction {
            "0193-a".into()
        } else {
            String::new()
        },
        date: "2026-12-07".into(),
        status: Status::Unmarked,
        code: None,
        description: description.into(),
        note: None,
        tags: Vec::new(),
        postings,
    }
}

fn doc(entries: Vec<Entry>, selection: Option<&str>) -> Document {
    Document {
        header: Header {
            version: "9.9.9".into(),
            export_date: "2026-12-22".into(),
            selection: selection.map(Into::into),
        },
        commodities: vec![
            CommodityDecl {
                symbol: "USD".into(),
                decimal_places: Some(2),
            },
            CommodityDecl {
                symbol: "JPY".into(),
                decimal_places: Some(0),
            },
            CommodityDecl {
                symbol: "BTC".into(),
                decimal_places: None,
            },
        ],
        accounts: vec![
            AccountDecl {
                name: "Assets:Bank".into(),
                archived: false,
            },
            AccountDecl {
                name: "Assets:Old".into(),
                archived: true,
            },
        ],
        prices: vec![PriceLine {
            date: "2026-12-01".into(),
            commodity: "EUR".into(),
            price: Decimal::from_str("1.08").unwrap(),
            currency: "USD".into(),
        }],
        entries,
    }
}

fn groceries() -> Entry {
    let mut e = entry(
        EntryKind::Transaction,
        "Whole Foods",
        vec![
            posting("Expenses:Food", Some(amount("62.18", "USD"))),
            EntryPosting {
                inferred: true,
                resolved: Some(amount("-62.18", "USD")),
                ..posting("Assets:Bank", None)
            },
        ],
    );
    e.status = Status::Cleared;
    e.code = Some("FITID-1".into());
    e.note = Some("weekly shop".into());
    e.tags = vec![Tag {
        key: "trip".into(),
        value: "lisbon".into(),
    }];
    e
}

fn csv_text(d: &Document) -> String {
    String::from_utf8(render_csv(d)).unwrap()
}

// ── Journal ─────────────────────────────────────────────────────────────────────

#[test]
fn journal_header_lists_what_is_not_preserved() {
    let j = render_journal(&doc(vec![], None));
    assert!(j.starts_with("; Exported from ldgr 9.9.9 on 2026-12-22. Whole ledger.\n"));
    for part in [
        "This file is not encrypted",
        "archived flags",
        "commodity names",
        "price sources",
        "payee rules",
        "CSV import profiles",
        "sync state",
        "version history",
        "balance assertions written",
    ] {
        assert!(j.contains(part), "{part}");
    }
    assert!(j.lines().take(5).all(|l| l.starts_with("; ")));
}

#[test]
fn journal_header_states_selection() {
    let j = render_journal(&doc(
        vec![],
        Some("2026-01-01 to 2026-12-31; accounts: Assets:Bank (with subaccounts)"),
    ));
    assert!(j.starts_with("; Exported from ldgr 9.9.9 on 2026-12-22.\n"));
    assert!(j.contains(
        "; Selection: 2026-01-01 to 2026-12-31; accounts: Assets:Bank (with subaccounts).\n"
    ));
    assert!(j.contains("other accounts show only the postings of the transactions"));
    assert!(!j.contains("Whole ledger"));
}

#[test]
fn journal_declarations() {
    let j = render_journal(&doc(vec![], None));
    assert!(j.contains("\ncommodity 1.00 USD\ncommodity 1. JPY\ncommodity BTC\n"));
    assert!(j.contains("\naccount Assets:Bank\naccount Assets:Old  ; archived in ldgr\n"));
    assert!(j.contains("\nP 2026-12-01 EUR 1.08 USD\n"));
    let parsed = parse_journal(&j).unwrap();
    let places: Vec<_> = parsed
        .commodity_declarations
        .iter()
        .map(|c| (c.symbol.as_str(), c.precision))
        .collect();
    assert_eq!(
        places,
        vec![("USD", Some(2)), ("JPY", Some(0)), ("BTC", None)]
    );
    assert_eq!(parsed.account_declarations.len(), 2);
    assert_eq!(parsed.price_directives.len(), 1);
}

#[test]
fn journal_transaction_line() {
    let text = render_entry(&groceries());
    assert!(text.starts_with("2026-12-07 * (FITID-1) Whole Foods  ; weekly shop, trip:lisbon\n"));
    let mut pending = groceries();
    pending.status = Status::Pending;
    pending.code = None;
    pending.note = None;
    pending.tags.clear();
    assert!(render_entry(&pending).starts_with("2026-12-07 ! Whole Foods\n"));
}

#[test]
fn journal_postings() {
    let mut e = groceries();
    e.postings[0].assertion = Some(amount("100.00", "USD"));
    e.postings[1].assertion = Some(amount("95", ""));
    e.postings
        .push(posting("Assets:Cash", Some(amount("-1", ""))));
    e.postings.push(EntryPosting {
        assertion: Some(amount("3", "JPY")),
        assertion_as_comment: true,
        ..posting("Assets:Old", Some(amount("1", "$")))
    });
    let text = render_entry(&e);
    let lines: Vec<&str> = text.lines().collect();
    assert!(lines[1].starts_with("    Expenses:Food  "));
    assert!(lines[1].ends_with("62.18 USD = 100.00 USD"));
    // An omitted amount stays omitted; its assertion follows two spaces.
    assert_eq!(lines[2], "    Assets:Bank  = 95");
    assert!(lines[3].ends_with("  -1"));
    assert!(lines[4].ends_with("1 $  ; ldgr: balance assertion no longer holds (= 3 JPY)"));
    let parsed = parse_journal(&text).unwrap();
    let p = &parsed.transactions[0].postings;
    assert!(p[1].amount.is_none());
    assert_eq!(p[3].amount.as_ref().unwrap().commodity, "$");
    assert!(p[3].balance_assertion.is_none());
    assert_eq!(check_round_trip(&[e]), vec![]);
}

#[test]
fn round_trip_blames_the_right_field() {
    let mut code = groceries();
    code.code = Some("A)B".into());
    let mut description = groceries();
    description.description = "ACME; REF".into();
    let mut paren = groceries();
    paren.code = None;
    paren.description = "(x) y".into();
    let issues = check_round_trip(&[groceries(), code, description, paren]);
    assert_eq!(
        issues,
        vec![
            (1, RoundTripIssue::Code),
            (2, RoundTripIssue::Description),
            (3, RoundTripIssue::Description)
        ]
    );
}

// ── CSV ─────────────────────────────────────────────────────────────────────────

#[test]
fn csv_columns_rows_and_quoting() {
    let mut e = groceries();
    e.description = "Smith, Jones \"Co\"".into();
    e.note = Some(" leading".into());
    let csv = csv_text(&doc(vec![e], None));
    assert!(csv.starts_with('\u{feff}'));
    assert!(csv.ends_with("\r\n"));
    assert_eq!(csv.matches('\n').count(), csv.matches("\r\n").count());
    let lines: Vec<&str> = csv.trim_start_matches('\u{feff}').split("\r\n").collect();
    assert_eq!(
        lines[0],
        "type,transaction_id,date,status,code,description,note,tags,account,amount,commodity,inferred"
    );
    assert_eq!(
        lines[1],
        "posting,0193-a,2026-12-07,cleared,FITID-1,\"Smith, Jones \"\"Co\"\"\",\" leading\",trip:lisbon,Expenses:Food,62.18,USD,"
    );
}

#[test]
fn csv_inferred_amounts() {
    let csv = csv_text(&doc(vec![groceries()], None));
    assert!(csv.contains(",Assets:Bank,-62.18,USD,true\r\n"));
    assert!(csv.contains(",Expenses:Food,62.18,USD,\r\n"));
}

#[test]
fn csv_formula_guard() {
    let mut e = groceries();
    e.description = "=HYPERLINK(\"x\")".into();
    e.note = Some("+1 note".into());
    e.code = Some("@code".into());
    e.tags = vec![Tag {
        key: "k".into(),
        value: "v".into(),
    }];
    e.postings[0].resolved = Some(amount("-5.00", "USD"));
    let csv = csv_text(&doc(vec![e], None));
    let row = csv.split("\r\n").nth(1).unwrap();
    assert_eq!(
        row,
        "posting,0193-a,2026-12-07,cleared,'@code,\"'=HYPERLINK(\"\"x\"\")\",'+1 note,k:v,Expenses:Food,-5.00,USD,"
    );
    assert_eq!(field("\tx", true), "'\tx");
    assert_eq!(field("\rx", true), "\"'\rx\"");
    assert_eq!(field("-5.00", false), "-5.00");
    assert_eq!(field("-x", true), "'-x");
}

#[test]
fn csv_opening_and_closing_rows() {
    let mut opening = entry(
        EntryKind::Opening,
        "Opening balances (ldgr export)",
        vec![
            posting("Assets:Bank", Some(amount("3000.00", "USD"))),
            EntryPosting {
                counterpart: true,
                ..posting("Equity:Opening Balances", Some(amount("-3000.00", "USD")))
            },
        ],
    );
    opening.date = "2026-01-01".into();
    let mut closing = entry(
        EntryKind::Closing,
        "Closing balances (ldgr export)",
        vec![
            EntryPosting {
                assertion: Some(amount("2987.82", "USD")),
                ..posting("Assets:Bank", Some(amount("0", "USD")))
            },
            EntryPosting {
                counterpart: true,
                ..posting("Assets:Bank", Some(amount("0", "USD")))
            },
        ],
    );
    closing.date = "2026-12-31".into();
    let csv = csv_text(&doc(vec![opening, groceries(), closing], None));
    let rows: Vec<&str> = csv.split("\r\n").collect();
    assert_eq!(rows[1], "opening,,2026-01-01,,,,,,Assets:Bank,3000.00,USD,");
    assert!(rows[2].starts_with("posting,") && rows[3].starts_with("posting,"));
    assert_eq!(rows[4], "closing,,2026-12-31,,,,,,Assets:Bank,2987.82,USD,");
    assert_eq!(rows.len(), 6);
}
