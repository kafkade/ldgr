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

/// Multiply two quantities exactly (a price conversion, release-alpha R-10).
///
/// Returns `None` when the exact product doesn't fit `rust_decimal` (a 96-bit
/// coefficient with at most 28 decimal places). `Decimal::checked_mul` would
/// round such a product silently, so the coefficients are multiplied here in
/// full; only trailing zeros are shed, which keeps the value exact.
pub fn checked_exact_mul(a: Decimal, b: Decimal) -> Option<Decimal> {
    let (ma, mb) = (a.mantissa().unsigned_abs(), b.mantissa().unsigned_abs());
    if ma == 0 || mb == 0 {
        return Some(Decimal::ZERO);
    }
    let negative = a.is_sign_negative() != b.is_sign_negative();
    from_wide(mul_wide(ma, mb), a.scale() + b.scale(), negative)
}

/// Sum quantities exactly, in any order.
///
/// Returns `None` only when the exact total doesn't fit `rust_decimal`. Unlike
/// adding pairwise with [`checked_exact_add`], an intermediate sum that
/// wouldn't fit (`MAX + 1 − 1`) doesn't lose a term: every term is added at a
/// common scale in 256 bits before the total is checked.
pub fn checked_exact_sum(items: &[Decimal]) -> Option<Decimal> {
    let scale = items.iter().map(Decimal::scale).max().unwrap_or(0);
    let (mut pos, mut neg) = ([0u64; 4], [0u64; 4]);
    for d in items {
        let wide = mul_wide(d.mantissa().unsigned_abs(), 10u128.pow(scale - d.scale()));
        let acc = if d.is_sign_negative() {
            &mut neg
        } else {
            &mut pos
        };
        add_wide(acc, &wide)?;
    }
    if wide_ge(&pos, &neg) {
        from_wide(sub_wide(&pos, &neg), scale, false)
    } else {
        from_wide(sub_wide(&neg, &pos), scale, true)
    }
}

fn wide_ge(a: &[u64; 4], b: &[u64; 4]) -> bool {
    for i in (0..4).rev() {
        if a[i] != b[i] {
            return a[i] > b[i];
        }
    }
    true
}

fn add_wide(acc: &mut [u64; 4], x: &[u64; 4]) -> Option<()> {
    let mut carry = 0u128;
    for (a, b) in acc.iter_mut().zip(x) {
        let t = u128::from(*a) + u128::from(*b) + carry;
        #[allow(clippy::cast_possible_truncation)]
        {
            *a = t as u64;
        }
        carry = t >> 64;
    }
    (carry == 0).then_some(())
}

/// `a − b`, for `a ≥ b`.
fn sub_wide(a: &[u64; 4], b: &[u64; 4]) -> [u64; 4] {
    let mut out = [0u64; 4];
    let mut borrow = false;
    for i in 0..4 {
        let (d1, b1) = a[i].overflowing_sub(b[i]);
        let (d2, b2) = d1.overflowing_sub(u64::from(borrow));
        out[i] = d2;
        borrow = b1 || b2;
    }
    out
}

/// A 256-bit coefficient at `scale` as a `Decimal`, shedding only exact
/// trailing zeros; `None` when it still doesn't fit.
fn from_wide(mut coefficient: [u64; 4], mut scale: u32, negative: bool) -> Option<Decimal> {
    while scale > 0 {
        let mut shed = coefficient;
        if div_small(&mut shed, 10) != 0 {
            break;
        }
        coefficient = shed;
        scale -= 1;
    }
    if scale > 28 || coefficient[2] != 0 || coefficient[3] != 0 {
        return None;
    }
    let mantissa = (u128::from(coefficient[1]) << 64) | u128::from(coefficient[0]);
    if mantissa >= 1 << 96 {
        return None;
    }
    let signed = i128::try_from(mantissa).ok()?;
    Decimal::try_from_i128_with_scale(if negative { -signed } else { signed }, scale).ok()
}

/// The full 256-bit product of two `u128`s, little-endian 64-bit limbs.
fn mul_wide(a: u128, b: u128) -> [u64; 4] {
    #[allow(clippy::cast_possible_truncation)]
    let split = |v: u128| [v as u64, (v >> 64) as u64];
    let (a, b) = (split(a), split(b));
    let mut out = [0u64; 4];
    for (i, &ai) in a.iter().enumerate() {
        let mut carry = 0u128;
        for (j, &bj) in b.iter().enumerate() {
            let t = u128::from(out[i + j]) + u128::from(ai) * u128::from(bj) + carry;
            #[allow(clippy::cast_possible_truncation)]
            {
                out[i + j] = t as u64;
            }
            carry = t >> 64;
        }
        #[allow(clippy::cast_possible_truncation)]
        {
            out[i + 2] = carry as u64;
        }
    }
    out
}

/// Divide `limbs` in place by `d`; returns the remainder.
fn div_small(limbs: &mut [u64; 4], d: u64) -> u64 {
    let mut rem = 0u128;
    for limb in limbs.iter_mut().rev() {
        let cur = (rem << 64) | u128::from(*limb);
        #[allow(clippy::cast_possible_truncation)]
        {
            *limb = (cur / u128::from(d)) as u64;
        }
        rem = cur % u128::from(d);
    }
    #[allow(clippy::cast_possible_truncation)]
    {
        rem as u64
    }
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

/// Text for showing `q` in a locale's number format (release-alpha R-11):
/// rounded half away from zero to `decimal_places` when given (as
/// [`display`]), else every decimal it has; the whole-number part grouped as
/// the locale groups it; the locale's decimal separator; and the true minus
/// (U+2212) for a value that isn't zero once rounded. Decimals are never
/// grouped. For display only: [`normalize_localized`] reads it back as the
/// rounded value, and stored amounts are never rounded.
///
/// # Errors
///
/// [`LocalizedAmountError::Separators`] if the separators can't be told apart.
pub fn display_localized(
    q: Decimal,
    decimal_places: Option<u32>,
    separators: LocaleSeparators,
) -> Result<String, LocalizedAmountError> {
    separators.validate()?;
    let text = match decimal_places {
        Some(places) => display(q, places),
        None if q.is_zero() => q.abs().to_string(),
        None => q.to_string(),
    };
    let (negative, unsigned) = match text.strip_prefix('-') {
        Some(rest) => (true, rest),
        None => (false, text.as_str()),
    };
    let (int, frac) = match unsigned.split_once('.') {
        Some((int, frac)) => (int, Some(frac)),
        None => (unsigned, None),
    };

    let mut shown = String::with_capacity(text.len() * 2);
    if negative {
        shown.push('\u{2212}');
    }
    let primary = usize::from(separators.primary_group);
    let minimum = usize::from(separators.minimum_grouping_digits.max(1));
    match separators.grouping {
        Some(g) if int.len() >= primary + minimum => {
            // Groups from the right: one primary group, then secondary ones.
            let mut groups = Vec::new();
            let (mut end, mut size) = (int.len(), primary);
            while end > size {
                groups.push(&int[end - size..end]);
                end -= size;
                size = separators.secondary();
            }
            groups.push(&int[..end]);
            for (i, group) in groups.iter().rev().enumerate() {
                if i > 0 {
                    shown.push(g);
                }
                shown.push_str(group);
            }
        }
        _ => shown.push_str(int),
    }
    if let Some(frac) = frac {
        shown.push(separators.decimal);
        shown.push_str(frac);
    }
    Ok(shown)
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
    /// For display only: group the whole-number part only when it has at
    /// least `primary_group` + this many digits (2 in Spanish and Polish
    /// locales: `1234,50` but `12.345,50`; 0 is read as 1). Entry ignores it,
    /// as grouping is optional there.
    pub minimum_grouping_digits: u8,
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

    /// Whether these separators can be told apart from digits, signs and
    /// each other (`Err(Separators)` otherwise).
    fn validate(self) -> Result<(), LocalizedAmountError> {
        let bad_separator = |c: char| {
            c.is_ascii_digit()
                || c == '-'
                || c == '\u{2212}'
                || c.is_whitespace() && c != ' ' && !is_space_separator(c)
        };
        if bad_separator(self.decimal)
            || is_space_separator(self.decimal)
            || self.grouping.is_some_and(|g| {
                g == self.decimal
                    || bad_separator(g)
                    || self.is_grouping(self.decimal)
                    || self.primary_group == 0
            })
        {
            return Err(LocalizedAmountError::Separators);
        }
        Ok(())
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
        primary_group,
        ..
    } = separators;
    separators.validate()?;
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
    fn exact_mul_detects_overflow_and_rounding() {
        let d = |s: &str| parse_exact(s).unwrap();
        assert_eq!(checked_exact_mul(d("12.5"), d("1.08")), Some(d("13.5")));
        assert_eq!(checked_exact_mul(d("-2"), d("0.5")), Some(d("-1")));
        assert_eq!(checked_exact_mul(d("-2"), d("-0.5")), Some(d("1")));
        assert_eq!(checked_exact_mul(d("0"), d("-7.25")), Some(Decimal::ZERO));
        // 30 decimal places, no trailing zeros: rounding would be needed.
        assert_eq!(
            checked_exact_mul(d("0.000000000000001"), d("0.000000000000003")),
            None
        );
        // 30 decimal places, but only after shedding two trailing zeros: exact.
        assert_eq!(
            checked_exact_mul(d("0.000000000000010"), d("0.000000000000030")),
            Some(d("0.0000000000000000000000000003"))
        );
        // The 192-bit product is 10 × (2^96 − 1): fits once the zero is shed.
        assert_eq!(
            checked_exact_mul(d("7922816251426433759354395033.5"), d("10")),
            Some(Decimal::MAX)
        );
        assert_eq!(checked_exact_mul(Decimal::MAX, d("2")), None);
        // Rounding the 96-bit coefficient down would be lossy.
        assert_eq!(checked_exact_mul(Decimal::MAX, d("0.9")), None);
        // A product wider than 128 bits that fits once 13 zeros are shed.
        assert_eq!(
            checked_exact_mul(Decimal::MAX, d("1.0000000000000")),
            Some(Decimal::MAX)
        );
        // 30 significant digits: a lossy product would round.
        assert_eq!(
            checked_exact_mul(d("123456789012345.123456789"), d("1234567.89012345")),
            None
        );
    }

    #[test]
    fn exact_sum_is_order_independent() {
        let d = |s: &str| parse_exact(s).unwrap();
        // Pairwise, MAX + 1 overflows; the exact total is MAX.
        assert_eq!(
            checked_exact_sum(&[Decimal::MAX, d("1"), d("-1")]),
            Some(Decimal::MAX)
        );
        assert_eq!(
            checked_exact_sum(&[d("1"), d("-1"), Decimal::MAX]),
            Some(Decimal::MAX)
        );
        assert_eq!(
            checked_exact_sum(&[d("0.1"), d("0.25"), d("-1")]),
            Some(d("-0.65"))
        );
        assert_eq!(checked_exact_sum(&[]), Some(Decimal::ZERO));
        assert_eq!(checked_exact_sum(&[Decimal::MAX, d("1")]), None);
        // 30 significant digits.
        assert_eq!(
            checked_exact_sum(&[d("10"), d("0.0000000000000000000000000001")]),
            None
        );
    }

    proptest::proptest! {
        #[test]
        fn exact_mul_agrees_with_integer_arithmetic(
            a in -1_000_000_000_000i64..1_000_000_000_000,
            sa in 0u32..15,
            b in -1_000_000_000_000i64..1_000_000_000_000,
            sb in 0u32..15,
        ) {
            let x = Decimal::new(a, sa);
            let y = Decimal::new(b, sb);
            // |a·b| < 10^24 fits 96 bits and the scale is at most 28: exact.
            let expected = Decimal::from_i128_with_scale(i128::from(a) * i128::from(b), sa + sb);
            proptest::prop_assert_eq!(checked_exact_mul(x, y), Some(expected));
        }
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
            minimum_grouping_digits: 1,
        }
    }

    fn min_grouping(sep: LocaleSeparators, digits: u8) -> LocaleSeparators {
        LocaleSeparators {
            minimum_grouping_digits: digits,
            ..sep
        }
    }

    #[test]
    fn shown_amounts_follow_the_number_format() {
        let d = |s: &str| parse_exact(s).unwrap();
        let us = locale('.', Some(','), 3, 0);
        let de = locale(',', Some('.'), 3, 0);
        let fr = locale(',', Some('\u{202F}'), 3, 0);
        let ch = locale('.', Some('\''), 3, 0);
        let india = locale('.', Some(','), 3, 2);
        let es = min_grouping(de, 2);
        let pl = min_grouping(locale(',', Some('\u{00A0}'), 3, 0), 2);
        let plain = locale(',', None, 3, 0);
        for (sep, amount, places, shown) in [
            (us, "55182.63", Some(2), "55,182.63"),
            (us, "-1284.33", Some(2), "\u{2212}1,284.33"),
            (us, "950", Some(2), "950.00"),
            (us, "1234567.891", Some(2), "1,234,567.89"),
            (us, "1000", Some(0), "1,000"),
            (us, "999.995", Some(2), "1,000.00"),
            (us, "-0.004", Some(2), "0.00"),
            (us, "-0.00", None, "0.00"),
            (us, "0", Some(0), "0"),
            (us, "12345.678901", None, "12,345.678901"),
            (us, "0.00012345", None, "0.00012345"),
            (de, "55182.63", Some(2), "55.182,63"),
            (de, "-1950", None, "\u{2212}1.950"),
            (fr, "55182.63", Some(2), "55\u{202F}182,63"),
            (ch, "1234.5", Some(2), "1'234.50"),
            (india, "1234567.89", Some(2), "12,34,567.89"),
            (india, "123456789", Some(0), "12,34,56,789"),
            (india, "12345", Some(0), "12,345"),
            (es, "1234.5", Some(2), "1234,50"),
            (es, "12345.5", Some(2), "12.345,50"),
            (es, "1234567.5", Some(2), "1.234.567,50"),
            (pl, "1234.5", Some(2), "1234,50"),
            (pl, "12345.5", Some(2), "12\u{00A0}345,50"),
            (plain, "1234567.5", Some(2), "1234567,50"),
            (
                us,
                "7922816251426433759354395033",
                Some(2),
                "7,922,816,251,426,433,759,354,395,033.00",
            ),
        ] {
            assert_eq!(
                display_localized(d(amount), places, sep).unwrap(),
                shown,
                "{amount} {places:?} {sep:?}"
            );
        }
        // 0 reads as 1.
        assert_eq!(
            display_localized(d("1234"), Some(0), min_grouping(us, 0)).unwrap(),
            "1,234"
        );
    }

    #[test]
    fn shown_amounts_refuse_unusable_separators() {
        for sep in [
            locale('.', Some('.'), 3, 0),
            locale('1', Some(','), 3, 0),
            locale('.', Some('-'), 3, 0),
            locale('.', Some(','), 0, 0),
        ] {
            assert_eq!(
                display_localized(Decimal::ONE, Some(2), sep),
                Err(LocalizedAmountError::Separators)
            );
        }
    }

    proptest::proptest! {
        #[test]
        fn shown_amounts_read_back_as_the_rounded_value(
            n in -1_000_000_000_000_000i64..1_000_000_000_000_000,
            scale in 0u32..12,
            places in proptest::option::of(0u32..8),
            which in 0usize..7,
        ) {
            let seps = [
                locale('.', Some(','), 3, 0),
                locale(',', Some('.'), 3, 0),
                locale(',', Some('\u{202F}'), 3, 0),
                locale('.', Some('\''), 3, 0),
                locale('.', Some(','), 3, 2),
                min_grouping(locale(',', Some('.'), 3, 0), 2),
                locale(',', None, 3, 0),
            ];
            let q = Decimal::new(n, scale);
            let shown = display_localized(q, places, seps[which]).unwrap();
            let expected = match places {
                Some(p) => normalize(&display(q, p)).unwrap(),
                None => normalize(&q.to_string()).unwrap(),
            };
            proptest::prop_assert_eq!(normalize_localized(&shown, seps[which]).unwrap(), expected);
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
