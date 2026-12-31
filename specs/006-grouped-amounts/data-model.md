# Data model: Amounts shown in the owner's number format

Nothing is persisted. Both entities live in memory for display.

## NumberFormat

How the owner's region writes numbers. Rust: `quantity::LocaleSeparators` (extended);
FFI: `FfiNumberFormat`; Swift: `LdgrSwift.NumberFormat`.

| Field | Type | Rule |
| --- | --- | --- |
| decimal | one character | Not a digit, sign, space-like or other whitespace |
| grouping | one character or none | Not the decimal separator, a digit or a sign; space-like separators (U+0020, U+00A0, U+202F) allowed |
| primary group | 1–255 | Digits next to the decimal separator (3; must be > 0 when grouping is set) |
| secondary group | 0–255 | Digits in each earlier group; 0 means the same as primary (2 in India) |
| minimum grouping digits | 1–3 | **New.** Group only when the whole-number part has at least primary + this many digits (2 in Spain and Poland, else 1). Ignored by entry, where grouping is optional |

- **Source**: read from the device's region (research R2); recomputed when the locale changes.
- **Canonical format**: `.` with no grouping. Used when the region's separators are unusable
  (research R3), and by code with no region (tests, dormant clients).

## Shown amount

The text for an exact amount in a commodity, display only.

- **Input**: exact canonical amount text; the commodity's display precision, or none; a
  `NumberFormat`.
- **Steps**: round half away from zero to the precision when there is one (`quantity::display`),
  else keep every stored decimal; group the whole-number part from the right (primary group,
  then secondary groups) if it has at least primary + minimum grouping digits; join with the
  decimal separator; prefix U+2212 when the value isn't zero after rounding.
- **Invariants**:
  - Removing the grouping separators, writing `-` for U+2212 and parsing with
    `normalize_localized` in the same format gives the same value as the rounded amount
    (property-tested).
  - With the canonical format the text equals today's `quantity::display` output, apart from
    U+2212.
  - The decimals are never grouped.
- **Errors**: unreadable amount text (as `format_amount` today); unusable separators
  (`LocalizedAmountError::Separators`), which Swift answers with the canonical format.

## Register query (changed)

- **New field**: `search_separators` (core) / `search_format` (FFI, optional) /
  `RegisterQuery.searchFormat` (Swift, default nil).
- **Rule**: with a format, the term is an amount only if `normalize_localized` accepts it in that
  format; without one, today's canonical parse. The description match is unchanged.
