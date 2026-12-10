//! Amounts as banks write them, read exactly.
//!
//! Statement amounts carry currency signs or codes, thousands grouping
//! (`1,234.56`, `1.234,56`, `1 234,56`, `1'234.56`), and negatives written as
//! `-42.50`, `42.50-` or `(42.50)`. [`parse_bank_amount`] removes the
//! decoration and reads the number exactly through
//! [`crate::accounting::quantity`]; nothing is rounded and anything ambiguous
//! is an error. Errors never echo the value (financial plaintext).

use rust_decimal::Decimal;
use serde::{Deserialize, Serialize};

use crate::accounting::quantity;

/// The character that separates whole units from the fraction.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DecimalSeparator {
    /// `1,234.56`
    Point,
    /// `1.234,56`
    Comma,
}

impl DecimalSeparator {
    fn decimal(self) -> char {
        match self {
            Self::Point => '.',
            Self::Comma => ',',
        }
    }

    fn grouping(self) -> char {
        match self {
            Self::Point => ',',
            Self::Comma => '.',
        }
    }

    /// An example amount in this format, for messages.
    pub fn example(self) -> &'static str {
        match self {
            Self::Point => "1,234.56",
            Self::Comma => "1.234,56",
        }
    }
}

/// Why a statement amount can't be read.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum BankAmountError {
    #[error("the amount isn't a number in the {0} format")]
    Format(&'static str),
    #[error("the amount has more than one sign")]
    Sign,
    #[error("the amount can't be stored exactly: {0}")]
    Exact(quantity::QuantityError),
}

/// Characters that only decorate an amount: currency signs and codes.
fn is_currency(c: char) -> bool {
    c.is_alphabetic()
        || matches!(
            c,
            '$' | '€'
                | '£'
                | '¥'
                | '₹'
                | '₩'
                | '₽'
                | '¢'
                | '₺'
                | '₪'
                | '₫'
                | '฿'
                | '₴'
                | '₦'
                | '₱'
        )
}

/// Spaces, including the no-break spaces locales group digits with.
fn is_space(c: char) -> bool {
    c.is_whitespace() || matches!(c, '\u{00A0}' | '\u{202F}')
}

/// Read a statement amount. Returns `None` for a blank cell.
///
/// # Errors
///
/// [`BankAmountError`] for text that isn't one number in `separator`'s format.
pub fn parse_bank_amount(
    raw: &str,
    separator: DecimalSeparator,
) -> Result<Option<Decimal>, BankAmountError> {
    let format = BankAmountError::Format(separator.example());
    let chars: Vec<char> = raw.chars().collect();
    // Currency only before or after the number, never inside it.
    let first_digit = chars.iter().position(char::is_ascii_digit);
    let last_digit = chars.iter().rposition(char::is_ascii_digit);
    if let (Some(a), Some(b)) = (first_digit, last_digit)
        && chars[a..b].iter().any(|c| is_currency(*c))
    {
        return Err(format);
    }
    let kept: Vec<char> = chars.into_iter().filter(|c| !is_currency(*c)).collect();
    // A space between two digits groups them; any other space is dropped.
    let mut text = String::with_capacity(kept.len());
    for (i, &c) in kept.iter().enumerate() {
        if !is_space(c) {
            text.push(c);
            continue;
        }
        let before = kept[..i].iter().rev().find(|c| !is_space(**c));
        let after = kept[i + 1..].iter().find(|c| !is_space(**c));
        if before.is_some_and(char::is_ascii_digit) && after.is_some_and(char::is_ascii_digit) {
            text.push(' ');
        }
    }
    if text.is_empty() {
        return Ok(None);
    }

    let mut negative = false;
    let mut signs = 0;
    if let Some(inner) = text.strip_prefix('(').and_then(|t| t.strip_suffix(')')) {
        text = inner.to_string();
        negative = true;
        signs += 1;
    }
    for minus in ['-', '\u{2212}'] {
        if let Some(rest) = text.strip_prefix(minus) {
            text = rest.to_string();
            negative = true;
            signs += 1;
        }
        if let Some(rest) = text.strip_suffix(minus) {
            text = rest.to_string();
            negative = true;
            signs += 1;
        }
    }
    if let Some(rest) = text.strip_prefix('+') {
        text = rest.to_string();
        signs += 1;
    }
    if signs > 1 {
        return Err(BankAmountError::Sign);
    }

    let (whole, fraction) = match text.split_once(separator.decimal()) {
        Some((w, f)) => (w, Some(f)),
        None => (text.as_str(), None),
    };
    let fraction = fraction.filter(|f| !f.is_empty());
    let digits = |s: &str| s.bytes().all(|b| b.is_ascii_digit());
    if fraction.is_some_and(|f| !digits(f)) {
        return Err(format);
    }
    let whole = ungroup(whole, &[separator.grouping(), '\'', '’', ' ']).ok_or(format)?;
    let whole = if whole.is_empty() && fraction.is_some() {
        "0".to_string()
    } else {
        whole
    };
    if whole.is_empty() {
        return Err(format);
    }

    let mut canonical = String::with_capacity(whole.len() + 8);
    if negative {
        canonical.push('-');
    }
    canonical.push_str(&whole);
    if let Some(f) = fraction {
        canonical.push('.');
        canonical.push_str(f);
    }
    let value = quantity::parse_exact(&canonical).map_err(BankAmountError::Exact)?;
    Ok(Some(if value.is_zero() {
        Decimal::ZERO
    } else {
        value
    }))
}

/// Remove grouping from the whole part, accepting groups of three (or the
/// Indian 2-2-3 grouping), or digits with no grouping at all.
fn ungroup(whole: &str, groupings: &[char]) -> Option<String> {
    let groups: Vec<&str> = whole.split(|c| groupings.contains(&c)).collect();
    if !groups.iter().all(|g| g.bytes().all(|b| b.is_ascii_digit())) {
        return None;
    }
    if groups.len() > 1 {
        let (first, rest) = groups.split_first()?;
        let (last, middle) = rest.split_last()?;
        let first_ok = (1..=3).contains(&first.len());
        let middle_ok = middle.iter().all(|g| g.len() == 3) || middle.iter().all(|g| g.len() == 2);
        if !first_ok || last.len() != 3 || !middle_ok {
            return None;
        }
    }
    Some(groups.concat())
}

#[cfg(test)]
mod tests {
    use super::*;
    use DecimalSeparator::{Comma, Point};

    fn ok(raw: &str, sep: DecimalSeparator) -> String {
        parse_bank_amount(raw, sep).unwrap().unwrap().to_string()
    }

    #[test]
    fn reads_plain_and_grouped_amounts_exactly() {
        assert_eq!(ok("-42.50", Point), "-42.50");
        assert_eq!(ok("1,234.56", Point), "1234.56");
        assert_eq!(ok("1.234,56", Comma), "1234.56");
        assert_eq!(ok("1 234,56", Comma), "1234.56");
        assert_eq!(ok("1\u{202F}234,56", Comma), "1234.56");
        assert_eq!(ok("1'234.56", Point), "1234.56");
        assert_eq!(ok("1,23,456.78", Point), "123456.78");
        assert_eq!(ok("0.125", Point), "0.125");
        assert_eq!(ok(".5", Point), "0.5");
        assert_eq!(ok("5.", Point), "5");
    }

    #[test]
    fn removes_currency_and_reads_every_negative_form() {
        assert_eq!(ok("$1,234.56", Point), "1234.56");
        assert_eq!(ok("-$42.50", Point), "-42.50");
        assert_eq!(ok("EUR -42,50", Comma), "-42.50");
        assert_eq!(ok("42.50-", Point), "-42.50");
        assert_eq!(ok("(42.50)", Point), "-42.50");
        assert_eq!(ok("\u{2212}42.50", Point), "-42.50");
        assert_eq!(ok("+42.50", Point), "42.50");
        assert_eq!(ok("-0.00", Point), "0");
    }

    #[test]
    fn blank_is_none() {
        assert_eq!(parse_bank_amount("  ", Point), Ok(None));
        assert_eq!(parse_bank_amount("USD", Point), Ok(None));
    }

    #[test]
    fn rejects_ambiguous_or_malformed_amounts() {
        for raw in ["1.234,56", "12,34.5", "1,2345", "1..2", "abc1x2", "1.2.3"] {
            assert!(parse_bank_amount(raw, Point).is_err(), "{raw}");
        }
        assert!(parse_bank_amount("1,234.56", Comma).is_err());
        assert!(parse_bank_amount("-(42.50)", Point).is_err());
        assert_eq!(
            parse_bank_amount("-42.50-", Point),
            Err(BankAmountError::Sign)
        );
    }

    #[test]
    fn errors_never_contain_the_value() {
        let err = parse_bank_amount("98765,4321.1", Point).unwrap_err();
        assert!(!err.to_string().contains("98765"));
    }
}
