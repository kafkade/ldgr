//! Exact decimal quantities (release-alpha N-08).
//!
//! One grammar for every amount that enters the vault as text: an optional `-`,
//! ASCII digits, and an optional `.` followed by digits (`42`, `-42.50`,
//! `0.125`). No exponent, thousands separator, `+`, bare `.`, or whitespace.
//! Parsing is exact: a value `rust_decimal` can't hold without rounding is an
//! error, never silently rounded. Errors never echo the value (amounts are
//! financial plaintext).

use rust_decimal::Decimal;

/// The most decimal places a quantity may have (`rust_decimal`'s scale limit).
pub const MAX_DECIMAL_PLACES: usize = 28;

/// [`MAX_DECIMAL_PLACES`] as a `u32`, for display precisions.
pub const MAX_DISPLAY_PLACES: u32 = 28;

/// Why a quantity string was rejected.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum QuantityError {
    /// Not `-?DIGITS(.DIGITS)?`.
    #[error(
        "not a decimal number (use digits, an optional leading '-' and '.' as the decimal point)"
    )]
    Syntax,
    /// More than [`MAX_DECIMAL_PLACES`] digits after the decimal point.
    #[error("too many decimal places (at most 28)")]
    TooManyDecimalPlaces,
    /// The value needs more significant digits than can be stored exactly.
    #[error("too many significant digits to store exactly")]
    TooManyDigits,
}

/// Parse a quantity exactly.
///
/// # Errors
///
/// Returns a [`QuantityError`] when `s` doesn't match the grammar or can't be
/// represented without rounding.
pub fn parse_exact(s: &str) -> Result<Decimal, QuantityError> {
    let unsigned = s.strip_prefix('-').unwrap_or(s);
    let (int, frac) = match unsigned.split_once('.') {
        Some((int, frac)) => (int, Some(frac)),
        None => (unsigned, None),
    };
    let digits = |part: &str| !part.is_empty() && part.bytes().all(|b| b.is_ascii_digit());
    if !digits(int) || !frac.is_none_or(digits) {
        return Err(QuantityError::Syntax);
    }
    if frac.map_or(0, str::len) > MAX_DECIMAL_PLACES {
        return Err(QuantityError::TooManyDecimalPlaces);
    }
    Decimal::from_str_exact(s).map_err(|_| QuantityError::TooManyDigits)
}

/// Parse exactly and return the canonical text (`007.50` → `7.50`, `-0` → `0`).
///
/// The scale is kept, so `50.00` stays `50.00`.
///
/// # Errors
///
/// As [`parse_exact`].
pub fn normalize(s: &str) -> Result<String, QuantityError> {
    parse_exact(s).map(|d| d.to_string())
}

/// Whether `token` is shaped like a quantity (after an optional `-`, it starts
/// with a digit or `.`), as opposed to a commodity symbol, which starts with a
/// letter or currency sign. Decides a token's role independently of whether its
/// value is representable, so an over-precise number is an error rather than a
/// commodity name.
pub fn looks_like_quantity(token: &str) -> bool {
    let unsigned = token.strip_prefix('-').unwrap_or(token);
    unsigned
        .chars()
        .next()
        .is_some_and(|c| c.is_ascii_digit() || c == '.')
}

/// Add two quantities exactly.
///
/// Returns `None` on overflow, or when the exact sum needs more significant
/// digits than `rust_decimal` holds (it would otherwise round silently).
/// `rust_decimal` may drop trailing zeros from a sum (`1 + 0.00 = 1`); that is
/// exact and accepted. Exactness is checked by subtracting back: a rounded sum
/// can't reproduce both operands.
pub fn checked_exact_add(a: Decimal, b: Decimal) -> Option<Decimal> {
    let sum = a.checked_add(b)?;
    (sum.checked_sub(a)? == b && sum.checked_sub(b)? == a).then_some(sum)
}

/// Text for showing `q` with exactly `decimal_places` decimals (a commodity's
/// display precision, release-alpha R-11), rounding half away from zero.
/// For display only: stored amounts are never rounded.
pub fn display(q: Decimal, decimal_places: u32) -> String {
    let places = decimal_places.min(MAX_DISPLAY_PLACES);
    let rounded =
        q.round_dp_with_strategy(places, rust_decimal::RoundingStrategy::MidpointAwayFromZero);
    let text = if rounded.is_zero() {
        "0".to_string()
    } else {
        rounded.to_string()
    };
    let (int, frac) = text.split_once('.').unwrap_or((&text, ""));
    if places == 0 {
        return int.to_string();
    }
    format!("{int}.{frac:0<width$}", width = places as usize)
}

/// How the locale an amount was typed in writes numbers (release-alpha R-05).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct LocaleSeparators {
    pub decimal: char,
    /// `None` when the locale doesn't group digits.
    pub grouping: Option<char>,
    /// Digits in the group next to the decimal separator (3 in most locales).
    pub primary_group: u8,
    /// Digits in each group before that one; 0 means the same as
    /// `primary_group` (2 in Indian locales: `12,34,567`).
    pub secondary_group: u8,
}

/// Why a locale-formatted amount was rejected. Messages show the expected
/// format with the locale's separators, never the value typed.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum LocalizedAmountError {
    /// The separators can't be told apart (equal, or a digit or sign).
    #[error("the decimal and grouping separators can't be told apart")]
    Separators,
    /// Characters other than digits, one decimal separator, grouping
    /// separators in the whole-number part and a leading minus; or digit
    /// groups that don't follow the locale's grouping, which could mean the
    /// other separator was intended.
    #[error("not an amount in this format: {example}")]
    Format { example: String },
    /// Well formed but not representable exactly.
    #[error(transparent)]
    Quantity(#[from] QuantityError),
}

fn is_space_separator(c: char) -> bool {
    matches!(c, ' ' | '\u{00A0}' | '\u{202F}')
}

impl LocaleSeparators {
    /// `-1,234.56` written with these separators.
    pub fn example(self) -> String {
        match self.grouping {
            Some(g) if self.primary_group > 0 => {
                let last = "234567890"
                    .get(..usize::from(self.primary_group))
                    .unwrap_or("234");
                format!("-1{g}{last}{}56", self.decimal)
            }
            _ => format!("-1234{}56", self.decimal),
        }
    }

    fn secondary(self) -> usize {
        usize::from(if self.secondary_group == 0 {
            self.primary_group
        } else {
            self.secondary_group
        })
    }

    fn is_grouping(self, c: char) -> bool {
        match self.grouping {
            // A space-like separator accepts all of them; typing a narrow
            // no-break space is impractical.
            Some(g) if is_space_separator(g) => is_space_separator(c),
            // Swiss grouping is `’`; the ASCII apostrophe is what keyboards type.
            Some('\u{2019}') => c == '\u{2019}' || c == '\'',
            Some(g) => c == g,
            None => false,
        }
    }
}

/// Parse an amount typed in a locale's format into canonical text (see
/// [`normalize`]): `1.234,56` with `,` as the decimal separator gives
/// `1234.56`. Strict, so a misread is never stored: only ASCII digits (other
/// scripts' digits are rejected), at most one decimal separator, a leading `-`
/// or `−`, and grouping separators only in the whole-number part, in the
/// locale's group sizes (`1,234,567`, or `12,34,567` in Indian locales).
/// Grouping is optional (`1234` is fine); `12,5` with `,` for grouping is
/// rejected rather than read as 125.
///
/// # Errors
///
/// [`LocalizedAmountError`] for ambiguous separators, a malformed amount or one
/// that can't be stored exactly.
pub fn normalize_localized(
    text: &str,
    separators: LocaleSeparators,
) -> Result<String, LocalizedAmountError> {
    let LocaleSeparators {
        decimal,
        grouping,
        primary_group,
        ..
    } = separators;
    let bad_separator = |c: char| {
        c.is_ascii_digit()
            || c == '-'
            || c == '\u{2212}'
            || c.is_whitespace() && c != ' ' && !is_space_separator(c)
    };
    if bad_separator(decimal)
        || is_space_separator(decimal)
        || grouping.is_some_and(|g| {
            g == decimal
                || bad_separator(g)
                || separators.is_grouping(decimal)
                || primary_group == 0
        })
    {
        return Err(LocalizedAmountError::Separators);
    }
    let format = || LocalizedAmountError::Format {
        example: separators.example(),
    };

    let trimmed = text.trim_matches(|c: char| c.is_whitespace());
    let (negative, unsigned) = match trimmed.strip_prefix(['-', '\u{2212}']) {
        Some(rest) => (true, rest),
        None => (false, trimmed),
    };
    let (int, frac) = match unsigned.split_once(decimal) {
        Some((int, frac)) => (int, Some(frac)),
        None => (unsigned, None),
    };
    let all_digits = |s: &str| !s.is_empty() && s.bytes().all(|b| b.is_ascii_digit());
    if frac.is_some_and(|f| !all_digits(f)) {
        return Err(format());
    }

    let groups: Vec<&str> = int.split(|c| separators.is_grouping(c)).collect();
    if !groups.iter().all(|g| all_digits(g)) {
        return Err(format());
    }
    if let [first, middle @ .., last] = groups.as_slice() {
        // Every group left of the last is a secondary group, the leading one
        // possibly short (`1,23,456`, `12,345`, never `123,456`, in Indian
        // locales).
        let (primary, secondary) = (usize::from(primary_group), separators.secondary());
        if last.len() != primary
            || middle.iter().any(|g| g.len() != secondary)
            || first.len() > secondary
        {
            return Err(format());
        }
    }

    let mut canonical = String::with_capacity(trimmed.len());
    if negative {
        canonical.push('-');
    }
    canonical.extend(groups);
    if let Some(frac) = frac {
        canonical.push('.');
        canonical.push_str(frac);
    }
    Ok(normalize(&canonical)?)
}

/// Canonical amount text written with a locale's decimal separator, for
/// editing (no grouping, so it parses back unchanged).
///
/// # Errors
///
/// As [`parse_exact`], if `canonical` isn't canonical amount text.
pub fn localize(canonical: &str, decimal: char) -> Result<String, QuantityError> {
    let text = normalize(canonical)?;
    Ok(text.replacen('.', &decimal.to_string(), 1))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn accepts_the_grammar_and_canonicalises() {
        for (input, canonical) in [
            ("42", "42"),
            ("-42.50", "-42.50"),
            ("0.125", "0.125"),
            ("007.50", "7.50"),
            ("-0", "0"),
            (
                "0.0000000000000000000000000001",
                "0.0000000000000000000000000001",
            ),
            (
                "7922816251426433759354395033",
                "7922816251426433759354395033",
            ),
        ] {
            assert_eq!(normalize(input).as_deref(), Ok(canonical), "{input}");
        }
    }

    #[test]
    fn rejects_other_syntax() {
        for input in [
            "", "-", "+50", "5.", ".5", "1e3", "1E3", "1_000", "1,000.00", " 5", "5 ", "--5",
            "5.0.0", "١٢", "NaN", "$5",
        ] {
            assert_eq!(parse_exact(input), Err(QuantityError::Syntax), "{input:?}");
        }
    }

    #[test]
    fn rejects_excess_scale_separately_from_excess_coefficient() {
        // 29 decimal places: beyond the scale limit.
        assert_eq!(
            parse_exact("0.12345678901234567890123456789"),
            Err(QuantityError::TooManyDecimalPlaces)
        );
        // 29-digit integer: beyond the 96-bit coefficient.
        assert_eq!(
            parse_exact("79228162514264337593543950336"),
            Err(QuantityError::TooManyDigits)
        );
        // Scale within limit, but the coefficient needs 30 digits: lossy
        // `from_str` would round this.
        assert_eq!(
            parse_exact("12345678901234567890.1234567890"),
            Err(QuantityError::TooManyDigits)
        );
    }

    #[test]
    fn errors_do_not_echo_the_value() {
        let msg = parse_exact("12345.678x").unwrap_err().to_string();
        assert!(!msg.contains("12345"), "{msg}");
    }

    #[test]
    fn token_roles_by_shape() {
        assert!(looks_like_quantity("42.50"));
        assert!(looks_like_quantity("-42.50"));
        assert!(looks_like_quantity(".5"));
        assert!(looks_like_quantity("0.12345678901234567890123456789"));
        assert!(!looks_like_quantity("USD"));
        assert!(!looks_like_quantity("$"));
        assert!(!looks_like_quantity("BTC2"));
    }

    #[test]
    fn exact_add_detects_overflow_and_rounding() {
        let d = |s: &str| parse_exact(s).unwrap();
        assert_eq!(checked_exact_add(d("0.1"), d("0.2")), Some(d("0.3")));
        // Trailing zeros may be shed; the value is still exact.
        assert_eq!(checked_exact_add(d("1"), d("0.00")), Some(d("1")));
        assert_eq!(checked_exact_add(d("1.5"), d("-1.50")), Some(Decimal::ZERO));
        // Exact only by shedding trailing zeros to fit in 96 bits.
        let big = d("7922816251426433759354395033.0");
        assert_eq!(checked_exact_add(big, d("0.0")), Some(big));
        assert_eq!(
            checked_exact_add(
                d("3961408125713216879677197516.5"),
                d("3961408125713216879677197516.5")
            ),
            Some(d("7922816251426433759354395033"))
        );
        assert_eq!(checked_exact_add(Decimal::MAX, Decimal::ONE), None);
        // The exact sum needs 30 significant digits: lossy addition would round.
        assert_eq!(
            checked_exact_add(d("10"), d("0.0000000000000000000000000001")),
            None
        );
        assert_eq!(
            checked_exact_add(
                d("1000000000000000000.0000000001"),
                d("9000000000000000000")
            ),
            None
        );
    }

    #[test]
    fn display_rounds_to_the_precision_without_touching_the_value() {
        let d = |s: &str| parse_exact(s).unwrap();
        assert_eq!(display(d("5"), 2), "5.00");
        assert_eq!(display(d("-50.004"), 2), "-50.00");
        assert_eq!(display(d("0.125"), 2), "0.13");
        assert_eq!(display(d("-0.125"), 2), "-0.13");
        assert_eq!(display(d("-0.001"), 2), "0.00");
        assert_eq!(display(d("1234.5"), 0), "1235");
        assert_eq!(display(d("0.12345678"), 8), "0.12345678");
        assert_eq!(
            display(d("7922816251426433759354395033"), 2),
            "7922816251426433759354395033.00"
        );
        assert_eq!(display(d("1"), 40), format!("1.{}", "0".repeat(28)));
    }

    fn locale(
        decimal: char,
        grouping: Option<char>,
        primary: u8,
        secondary: u8,
    ) -> LocaleSeparators {
        LocaleSeparators {
            decimal,
            grouping,
            primary_group: primary,
            secondary_group: secondary,
        }
    }

    #[test]
    fn localized_amounts_follow_the_locale() {
        let us = locale('.', Some(','), 3, 0);
        let de = locale(',', Some('.'), 3, 0);
        let fr = locale(',', Some('\u{202F}'), 3, 0);
        let ch = locale('.', Some('\u{2019}'), 3, 0);
        let india = locale('.', Some(','), 3, 2);
        let arabic = locale('\u{066B}', Some('\u{066C}'), 3, 0);
        for (sep, text, canonical) in [
            (us, "1,234.56", "1234.56"),
            (us, "1234.56", "1234.56"),
            (us, "-1,234,567", "-1234567"),
            (us, " \u{2212}12.50 ", "-12.50"),
            (us, "0.125", "0.125"),
            (de, "1.234,56", "1234.56"),
            (de, "12,50", "12.50"),
            (de, "1234", "1234"),
            (fr, "1 234,5", "1234.5"),
            (fr, "1\u{00A0}234\u{202F}567,25", "1234567.25"),
            (ch, "1'234.50", "1234.50"),
            (ch, "1\u{2019}234.50", "1234.50"),
            (india, "12,34,567.89", "1234567.89"),
            (india, "1,234", "1234"),
            (india, "12,345", "12345"),
            (arabic, "1\u{066C}234\u{066B}5", "1234.5"),
        ] {
            assert_eq!(normalize_localized(text, sep).unwrap(), canonical, "{text}");
        }
    }

    #[test]
    fn ambiguous_or_foreign_amounts_are_rejected() {
        let us = locale('.', Some(','), 3, 0);
        let de = locale(',', Some('.'), 3, 0);
        let india = locale('.', Some(','), 3, 2);
        for (sep, text) in [
            (us, "12,5"),       // a decimal comma typed in a US locale
            (us, "1,23,456"),   // Indian grouping in a US locale
            (india, "123,456"), // US grouping in an Indian locale
            (us, "1,2345"),
            (us, "1,234,56"),
            (us, ",5"),
            (us, "12."),
            (us, "1.2.3"),
            (us, "1,234.5,6"),
            (us, "+12"),
            (us, "1e3"),
            (us, "١٢٣"),   // other scripts' digits
            (us, "1 234"), // spaces aren't this locale's grouping
            (us, "--1"),
            (us, ""),
            (de, "12.50"), // a decimal point typed in a German locale
            (de, "1.234.5"),
            (india, "123,45,678"),
            (india, "1,2,345"),
        ] {
            let err = normalize_localized(text, sep).unwrap_err();
            assert!(
                matches!(err, LocalizedAmountError::Format { .. }),
                "{text}: {err:?}"
            );
        }
        let err = normalize_localized("12,5", us).unwrap_err().to_string();
        assert_eq!(err, "not an amount in this format: -1,234.56");
        assert_eq!(locale(',', None, 3, 0).example(), "-1234,56");
    }

    #[test]
    fn unusable_separators_are_rejected() {
        for sep in [
            locale('.', Some('.'), 3, 0),
            locale('1', Some(','), 3, 0),
            locale('.', Some('-'), 3, 0),
            locale(' ', None, 3, 0),
            locale('.', Some(','), 0, 0),
        ] {
            assert_eq!(
                normalize_localized("1", sep),
                Err(LocalizedAmountError::Separators)
            );
        }
    }

    #[test]
    fn localized_amounts_stay_exact() {
        let us = locale('.', Some(','), 3, 0);
        assert_eq!(
            normalize_localized("0.1234567890123456789012345678", us).unwrap(),
            "0.1234567890123456789012345678"
        );
        assert!(matches!(
            normalize_localized(&format!("0.{}", "1".repeat(29)), us),
            Err(LocalizedAmountError::Quantity(
                QuantityError::TooManyDecimalPlaces
            ))
        ));
        assert_eq!(localize("-1234.50", ',').unwrap(), "-1234,50");
        assert_eq!(localize("7", ',').unwrap(), "7");
        assert!(localize("1,5", '.').is_err());
    }
}
