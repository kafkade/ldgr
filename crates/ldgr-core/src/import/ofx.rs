//! OFX/QFX statement reader (release-alpha R-07).
//!
//! Reads OFX 1.x (SGML, where leaf elements have no closing tag) and 2.x
//! (XML) bank and credit-card statements. Each `STMTTRN` becomes a
//! [`StatementRow`] whose code is its `FITID`, the bank's id for the
//! transaction, so re-importing the same download finds every row exactly.
//! The statement currency (`CURDEF`) is reported. A file with statements for
//! more than one account is refused: import one account at a time.

use super::amount::{DecimalSeparator, parse_bank_amount};
use super::profile::{RowError, Statement, StatementRow, clean_code, clean_text};

/// Read an OFX/QFX document.
///
/// # Errors
///
/// A message when the text isn't OFX or holds more than one account's
/// statement. Transactions that can't be read are listed in
/// [`Statement::errors`] with their line.
pub fn read_ofx_statement(text: &str) -> Result<Statement, String> {
    // ASCII lowercasing keeps byte offsets valid in `text`.
    let lower = text.to_ascii_lowercase();
    if !lower.contains("<ofx>") {
        return Err("this isn't an OFX or QFX file (there's no <OFX> element)".into());
    }
    let mut accounts: Vec<String> = Vec::new();
    let mut from = 0;
    while let Some(pos) = lower[from..].find("<acctid>") {
        from += pos + "<acctid>".len();
        if let Some(id) = leaf_value(text, from)
            && !accounts.contains(&id)
        {
            accounts.push(id);
        }
    }
    if accounts.len() > 1 {
        return Err(format!(
            "this file has statements for {} accounts; download one account at a time",
            accounts.len()
        ));
    }

    let mut statement = Statement {
        currency: value_of(text, &lower, 0, text.len(), "curdef")
            .map(|c| c.to_ascii_uppercase())
            .filter(|c| c.len() == 3 && c.bytes().all(|b| b.is_ascii_alphabetic())),
        ..Statement::default()
    };
    let mut from = 0;
    while let Some(pos) = lower[from..].find("<stmttrn>") {
        let start = from + pos;
        let body = start + "<stmttrn>".len();
        let end = lower[body..]
            .find("</stmttrn>")
            .map_or_else(|| next_stmttrn_or_end(&lower, body), |e| body + e);
        let line = text[..start].bytes().filter(|b| *b == b'\n').count() + 1;
        match read_transaction(text, &lower, body, end, line) {
            Ok(row) => statement.rows.push(row),
            Err(message) => statement.errors.push(RowError { line, message }),
        }
        from = end;
    }
    Ok(statement)
}

/// Without closing tags, a transaction ends where the next one (or its list) starts.
fn next_stmttrn_or_end(lower: &str, from: usize) -> usize {
    ["<stmttrn>", "</banktranlist>"]
        .iter()
        .filter_map(|t| lower[from..].find(t).map(|p| from + p))
        .min()
        .unwrap_or(lower.len())
}

fn read_transaction(
    text: &str,
    lower: &str,
    start: usize,
    end: usize,
    line: usize,
) -> Result<StatementRow, String> {
    let value = |tag: &str| value_of(text, lower, start, end, tag);
    let posted = value("dtposted").ok_or("the transaction has no date (DTPOSTED)")?;
    let date = parse_ofx_date(&posted).ok_or("the transaction's date isn't a real date")?;
    let raw = value("trnamt").ok_or("the transaction has no amount (TRNAMT)")?;
    // OFX amounts use '.', but some banks write a decimal comma.
    let separator = if raw.contains(',') && !raw.contains('.') {
        DecimalSeparator::Comma
    } else {
        DecimalSeparator::Point
    };
    let amount = parse_bank_amount(&raw, separator)
        .map_err(|e| e.to_string())?
        .ok_or("the amount is blank")?;
    let name = value("name").map(|n| clean_text(&n)).unwrap_or_default();
    let memo = value("memo").map(|m| clean_text(&m)).unwrap_or_default();
    let description = match (name.is_empty(), memo.is_empty()) {
        (_, true) => name,
        (true, false) => memo,
        (false, false) if memo == name || memo.starts_with(&name) => memo,
        (false, false) => format!("{name} — {memo}"),
    };
    Ok(StatementRow {
        line,
        date,
        description,
        amount,
        code: value("fitid").and_then(|f| clean_code(&f)),
    })
}

/// The text of the first `<tag>` element in `text[start..end]`.
fn value_of(text: &str, lower: &str, start: usize, end: usize, tag: &str) -> Option<String> {
    let open = format!("<{tag}>");
    let pos = lower[start..end].find(&open)?;
    leaf_value(&text[..end], start + pos + open.len())
}

/// A leaf element's text: up to the next tag (OFX 1.x has no closing tag),
/// with XML entities decoded.
fn leaf_value(text: &str, from: usize) -> Option<String> {
    let rest = &text[from..];
    let value = rest[..rest.find('<').unwrap_or(rest.len())].trim();
    (!value.is_empty()).then(|| decode_entities(value))
}

fn decode_entities(s: &str) -> String {
    s.replace("&lt;", "<")
        .replace("&gt;", ">")
        .replace("&quot;", "\"")
        .replace("&apos;", "'")
        .replace("&amp;", "&")
}

/// `YYYYMMDD[HHMMSS[.XXX]][[TZ]]` to a civil `YYYY-MM-DD` date, checked.
fn parse_ofx_date(s: &str) -> Option<String> {
    let digits = s.get(..8)?;
    if !digits.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    chrono::NaiveDate::parse_from_str(digits, "%Y%m%d")
        .ok()
        .map(|d| d.format("%Y-%m-%d").to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    const SGML: &str = "OFXHEADER:100\nDATA:OFXSGML\n\n<OFX>\n<BANKMSGSRSV1>\n<STMTTRNRS>\n<STMTRS>\n\
<CURDEF>usd\n<BANKACCTFROM>\n<BANKID>1\n<ACCTID>12345678\n</BANKACCTFROM>\n<BANKTRANLIST>\n\
<STMTTRN>\n<TRNTYPE>DEBIT\n<DTPOSTED>20240115\n<TRNAMT>-42.50\n<FITID>20240115001\n<NAME>WHOLE FOODS\n<MEMO>WHOLE FOODS #10234\n</STMTTRN>\n\
<STMTTRN>\n<TRNTYPE>CREDIT\n<DTPOSTED>20240116120000[-5:EST]\n<TRNAMT>2500.00\n<FITID>20240116001\n<NAME>DIRECT DEPOSIT\n</STMTTRN>\n\
<STMTTRN>\n<DTPOSTED>20240230\n<TRNAMT>-1\n<FITID>X\n</STMTTRN>\n\
</BANKTRANLIST>\n</STMTRS>\n</STMTTRNRS>\n</BANKMSGSRSV1>\n</OFX>\n";

    #[test]
    fn reads_transactions_currency_and_codes() {
        let s = read_ofx_statement(SGML).unwrap();
        assert_eq!(s.currency.as_deref(), Some("USD"));
        assert_eq!(s.rows.len(), 2);
        assert_eq!(s.rows[0].date, "2024-01-15");
        assert_eq!(s.rows[0].amount.to_string(), "-42.50");
        assert_eq!(s.rows[0].code.as_deref(), Some("20240115001"));
        assert_eq!(s.rows[0].description, "WHOLE FOODS #10234");
        assert_eq!(s.rows[1].date, "2024-01-16");
        assert_eq!(s.rows[1].description, "DIRECT DEPOSIT");
        assert_eq!(s.errors.len(), 1);
        assert!(s.errors[0].message.contains("real date"));
        assert_eq!(s.rows[0].line, 14);
    }

    #[test]
    fn reads_xml_without_closing_leaf_tags_mixed_and_entities() {
        let xml = "<?xml version=\"1.0\"?><OFX><CREDITCARDMSGSRSV1><CCSTMTTRNRS><CCSTMTRS><CURDEF>EUR</CURDEF>\
<BANKTRANLIST><STMTTRN><DTPOSTED>20240301</DTPOSTED><TRNAMT>-12,30</TRNAMT><FITID>A1</FITID>\
<NAME>Caf&amp;e</NAME><MEMO>Lunch</MEMO></STMTTRN></BANKTRANLIST></CCSTMTRS></CCSTMTTRNRS></CREDITCARDMSGSRSV1></OFX>";
        let s = read_ofx_statement(xml).unwrap();
        assert_eq!(s.currency.as_deref(), Some("EUR"));
        assert_eq!(s.rows[0].amount.to_string(), "-12.30");
        assert_eq!(s.rows[0].description, "Caf&e — Lunch");
    }

    #[test]
    fn refuses_non_ofx_and_multi_account_files() {
        assert!(read_ofx_statement("Date,Amount\n").is_err());
        let two = "<OFX><ACCTID>1\n<ACCTID>2\n</OFX>";
        assert!(read_ofx_statement(two).unwrap_err().contains("2 accounts"));
    }

    #[test]
    fn non_ascii_text_never_breaks_offsets() {
        let text =
            "<OFX>İİİ<STMTTRN><DTPOSTED>20240101<TRNAMT>1<FITID>Ω<NAME>İstanbul</STMTTRN></OFX>";
        let s = read_ofx_statement(text).unwrap();
        assert_eq!(s.rows[0].description, "İstanbul");
        assert_eq!(s.rows[0].code.as_deref(), Some("Ω"));
    }
}
