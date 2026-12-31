# Research: Amounts shown in the owner's number format

Spec: [spec.md](spec.md) (accepted 2026-12-31, D1–D4: A). Each entry records the decision, why,
and what else was considered. Facts were checked on 2026-12-31 against the code and the
platform's number formatter (macOS 26, Xcode 26).

## R1: Where the rule lives

- **Decision**: In Rust: a new `ldgr_core::accounting::quantity::display_localized` next to
  `display`, `normalize_localized` and `localize`, exported over the FFI. `LdgrSwift` wraps it
  as `LdgrAmount.shown(_:decimalPlaces:format:)`, and the app reaches it only through
  `DisplayPrecisions`.
- **Rationale**: one exact grammar for amounts in text already lives in `quantity` (AGENTS.md
  "Amounts in text"); entry's grouping rules (group sizes, the space-like and Swiss separators)
  are there, so display and entry can't drift apart, and the rule is tested once with
  property tests (FR-002, N-05). The app calls the FFI once per shown amount today
  (`format_amount`), so the call count is unchanged.
- **Alternatives considered**: Swift's `Decimal.FormatStyle`: exact and region-aware, but a
  second grammar beside Rust's, with no rule for amounts with no display precision (keep every
  decimal) and its own rounding modes to keep aligned. `NumberFormatter` with `Double`: not
  exact (N-08).

## R2: Reading the number format

- **Decision**: `LdgrSwift.NumberFormat(locale:)` reads `NumberFormatter` (`.decimal` style):
  decimal separator, grouping separator (when `usesGroupingSeparator`), `groupingSize`,
  `secondaryGroupingSize`, and the minimum grouping digits found by formatting 10^p and
  10^(p+1), where p is the primary group size: grouped at 10^p means 1, at 10^(p+1) means 2,
  else 3. The app computes it when the locale changes (SwiftUI's `\.locale`, which follows
  `Locale.autoupdatingCurrent`, plus `NSLocale.currentLocaleDidChangeNotification` for
  custom separators on macOS), not per amount.
- **Rationale**: the same source entry uses (`LdgrAmount.numberFormat`), so what's shown can be
  typed back (D2). The platform exposes no minimum-grouping property, but its output follows
  CLDR's rule:

  | Region | 1234.5 | 12345.5 | 1234567.5 | Grouping | Groups |
  | --- | --- | --- | --- | --- | --- |
  | en_US | `1,234.50` | `12,345.50` | `1,234,567.50` | `,` | 3 |
  | de_DE | `1.234,50` | `12.345,50` | `1.234.567,50` | `.` | 3 |
  | fr_FR | `1 234,50` | `12 345,50` | `1 234 567,50` | U+202F | 3 |
  | en_IN | `1,234.50` | `12,345.50` | `12,34,567.50` | `,` | 3, 2 |
  | es_ES | `1234,50` | `12.345,50` | `1.234.567,50` | `.` | 3 (min 2) |
  | pl_PL | `1234,50` | `12 345,50` | `1 234 567,50` | U+00A0 | 3 (min 2) |
  | de_CH | `1'234.50` | `12'345.50` | `1'234'567.50` | U+0027 | 3 |

  Today `numberFormat` builds a `NumberFormatter` on every call; computing it once per locale
  also removes that cost from the editor.
- **Alternatives considered**: `Locale.groupingSeparator` / `decimalSeparator` alone: no group
  sizes (India) or minimum grouping (Spain). A setting in ldgr: rejected by D2.

## R3: Unusable separators

- **Decision**: `display_localized` validates separators with the same checks as
  `normalize_localized` (a single character each; not a digit, sign or other whitespace;
  grouping different from decimal) and returns an error otherwise. `LdgrAmount.shown` then falls
  back to the canonical format (`.`, no grouping), so an amount is never hidden.
- **Rationale**: the platform can report custom separators the parser would refuse; display
  must stay readable and stay consistent with what entry accepts.
- **Alternatives considered**: showing the separators anyway: what's shown couldn't be typed
  back.

## R4: Negative amounts and zero

- **Decision**: `display_localized` writes the true minus (U+2212) itself, and never a minus on
  a value that is zero after rounding. `CommodityAmount.trueMinus` stays for text the app
  composes itself; on text that already has U+2212 it changes nothing.
- **Rationale**: FR-004 belongs to the one rule; callers that format a magnitude and add a sign
  (the transactions list) keep working.

## R5: Amounts with no display precision, and the editor

- **Decision**: `decimal_places` is optional. Without one (a commodity with no definition, the
  editor's board and inferred amounts) the amount keeps every decimal it has, exactly as stored;
  only the whole-number part is grouped.
- **Rationale**: matches today's exact display for undefined commodities and the editor
  (`LdgrAmount.localized`, which shows the stored amount unrounded) (FR-003, User Story 2).
  Editable fields keep `LdgrAmount.localized` (decimal separator only), so they save back
  unchanged (FR-005).

## R6: Register search (D3)

- **Decision**: the register query gains an optional number format (`FfiRegisterQuery.search_format`,
  core `RegisterQuery.search_separators`). With one, the search term counts as an amount only
  if `normalize_localized` accepts it in that format; otherwise it matches the description
  only. Without one (the dormant CLI, existing callers) today's canonical parse stays.
  `LedgerModels` passes the app's `NumberFormat`.
- **Rationale**: reuses entry's strict parser, so `1.950,00` in Germany and `1,950.00` in the US
  both find 1950.00, `1950` still works (grouping is optional), and `12.50` in Germany isn't
  guessed (FR-008).
- **Alternatives considered**: normalizing the term in Swift and sending canonical text: the
  description match would then see the rewritten term, not what was typed. Trying both
  formats: guesses, which entry refuses on purpose.

## R7: VoiceOver (FR-007)

- **Decision**: spoken labels use the same shown text: `AccountRegisterView`'s row label and
  `LedgerModels`' spoken amounts already go through `DisplayPrecisions`, so they follow the
  format with no call change. VoiceOver speaks
  numbers in the region's format; space-like group separators (France's U+202F, Poland's
  U+00A0) are the risk. The owner checks it on iPhone and Mac (SC-006). If a region's grouping
  breaks speech, the fallback is spoken text without grouping (decimal separator only),
  recorded as a plan revision.
- **Rationale**: one text for eyes and ears unless a check shows otherwise; the fallback is
  local to the label code.

## R8: Tests and regions

- **Decision**: UI tests keep running in the simulator's default region (US English) with
  grouped expectations (`55,182.63`; 18 expectations in `ReportsUITests` and
  `AccountsUITests`). A new `NumberFormatUITests` class launches the app with
  `-AppleLocale de_DE` (then `fr_FR`, `en_IN`) and `-AppleLanguages (en)`, so labels stay
  English while numbers follow the region. Hosted and `LdgrSwift` tests construct locales
  directly.
- **Rationale**: launch arguments set `Locale.current` for the app process on iOS and macOS
  without touching the simulator or the Mac's settings; English labels keep identifiers and
  button titles stable.

## R9: Removing the old display export

- **Decision**: remove FFI `format_amount` and `LdgrAmount.display` once nothing calls them.
  `quantity::display` stays: `display_localized` rounds through it, and dormant code uses it.
- **Rationale**: FR-002 (one rule); a second display entry point would let a screen bypass the
  number format.
