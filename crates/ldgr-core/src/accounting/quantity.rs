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
}
