//! Decode a statement file's bytes to text.
//!
//! Banks export UTF-8 (with or without a byte-order mark), UTF-16 with a mark,
//! or Windows-1252, often without saying which. Valid UTF-8 is taken as
//! UTF-8; anything else without a mark is read as Windows-1252, which maps
//! every byte to a character, so decoding never fails.

/// Decode `bytes` as UTF-8, UTF-16 (byte-order mark required) or Windows-1252.
/// A UTF-8 byte-order mark is removed.
pub fn decode_text(bytes: &[u8]) -> String {
    if let Some(rest) = bytes.strip_prefix(&[0xEF, 0xBB, 0xBF]) {
        return std::str::from_utf8(rest).map_or_else(|_| windows_1252(rest), str::to_string);
    }
    if let Some(rest) = bytes.strip_prefix(&[0xFF, 0xFE]) {
        return utf16(rest, u16::from_le_bytes);
    }
    if let Some(rest) = bytes.strip_prefix(&[0xFE, 0xFF]) {
        return utf16(rest, u16::from_be_bytes);
    }
    std::str::from_utf8(bytes).map_or_else(|_| windows_1252(bytes), str::to_string)
}

fn utf16(bytes: &[u8], unit: fn([u8; 2]) -> u16) -> String {
    let (pairs, _) = bytes.as_chunks::<2>();
    let units = pairs.iter().map(|pair| unit(*pair));
    char::decode_utf16(units)
        .map(|c| c.unwrap_or(char::REPLACEMENT_CHARACTER))
        .collect()
}

/// Windows-1252: Latin-1 except 0x80–0x9F, which hold typographic marks.
fn windows_1252(bytes: &[u8]) -> String {
    const HIGH: [u32; 32] = [
        0x20AC, 0x0081, 0x201A, 0x0192, 0x201E, 0x2026, 0x2020, 0x2021, 0x02C6, 0x2030, 0x0160,
        0x2039, 0x0152, 0x008D, 0x017D, 0x008F, 0x0090, 0x2018, 0x2019, 0x201C, 0x201D, 0x2022,
        0x2013, 0x2014, 0x02DC, 0x2122, 0x0161, 0x203A, 0x0153, 0x009D, 0x017E, 0x0178,
    ];
    bytes
        .iter()
        .map(|&b| match b {
            0x80..=0x9F => char::from_u32(HIGH[usize::from(b - 0x80)]).unwrap_or('\u{FFFD}'),
            _ => char::from(b),
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn utf8_with_and_without_a_byte_order_mark() {
        assert_eq!(decode_text("Café".as_bytes()), "Café");
        assert_eq!(decode_text(b"\xEF\xBB\xBFDate"), "Date");
    }

    #[test]
    fn windows_1252_when_not_utf8() {
        // "Café 5€" in Windows-1252.
        assert_eq!(decode_text(b"Caf\xE9 5\x80"), "Café 5€");
    }

    #[test]
    fn utf16_with_a_byte_order_mark() {
        assert_eq!(decode_text(b"\xFF\xFEA\x00\xE9\x00"), "Aé");
        assert_eq!(decode_text(b"\xFE\xFF\x00A\x00\xE9"), "Aé");
    }
}
