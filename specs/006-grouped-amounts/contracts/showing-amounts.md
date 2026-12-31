# Contract: Showing amounts (Rust, FFI, LdgrSwift, app)

The cross-language surface this feature changes. Data rules are in
[data-model.md](../data-model.md).

## Rust (`ldgr-core`, `accounting::quantity`)

```rust
pub struct LocaleSeparators {
    pub decimal: char,
    pub grouping: Option<char>,
    pub primary_group: u8,
    pub secondary_group: u8,
    pub minimum_grouping_digits: u8, // new; 0 is read as 1
}

/// Exact amount text for display in a number format. `decimal_places`
/// rounds half away from zero; `None` keeps every stored decimal.
pub fn display_localized(
    q: Decimal,
    decimal_places: Option<u32>,
    separators: LocaleSeparators,
) -> Result<String, LocalizedAmountError>; // Err only for LocalizedAmountError::Separators
```

`normalize_localized` keeps its behaviour and ignores `minimum_grouping_digits`.

## FFI (`crates/ldgr-ffi/src/ldgr.udl`)

```text
namespace ldgr {
    [Throws=LdgrError]
    string show_amount(string amount, u32? decimal_places, FfiNumberFormat format);   // new
    // removed: string format_amount(string amount, u32 decimal_places);
};

dictionary FfiNumberFormat {
    string decimal_separator;
    string? grouping_separator;
    u8 primary_group;
    u8 secondary_group;
    u8 minimum_grouping_digits = 1;   // new
};

dictionary FfiRegisterQuery {
    ...
    string? search;
    FfiNumberFormat? search_format = null;   // new
    ...
};
```

- `show_amount` errors: `InvalidInput` for unreadable amount text or unusable separators. It runs
  inside the panic guard like every export.
- The generated Swift (`bindings/swift/Sources/LdgrFFI/ldgr.swift`) and the XCFramework are
  regenerated with `build-xcframework.sh`.

## LdgrSwift (`bindings/swift/Sources/LdgrSwift/LdgrClient.swift`)

```swift
/// How a region writes numbers (research R2).
public struct NumberFormat: Sendable, Equatable {
    public let decimalSeparator: String
    public let groupingSeparator: String?
    public let primaryGroup: UInt8
    public let secondaryGroup: UInt8
    public let minimumGroupingDigits: UInt8
    public init(locale: Locale)
    /// `.` with no grouping.
    public static let canonical: NumberFormat
}

extension LdgrAmount {
    /// Exact amount text as shown: rounded to `decimalPlaces` when given,
    /// grouped and separated as `format` says, with the true minus. Falls
    /// back to `.canonical` if `format`'s separators are unusable. `nil` if
    /// `amount` isn't exact decimal text.
    public static func shown(_ amount: String, decimalPlaces: UInt32?, format: NumberFormat) -> String?
    // removed: display(_:decimalPlaces:)
}

public struct RegisterQuery {
    ...
    /// When set, `search` counts as an amount only in this format.
    public var searchFormat: NumberFormat?   // new, default nil
}
```

`LdgrAmount.normalize(_:locale:)` and `LdgrAmount.localized(_:locale:)` are unchanged, apart from
reusing `NumberFormat` internally.

## App

- `DisplayPrecisions` gains `format: NumberFormat` (default `.canonical`). `number(_:commodity:)`
  returns `LdgrAmount.shown(amount, decimalPlaces: places[commodity], format: format)`, and a new
  `exact(_:)` shows an amount with no rounding (the editor). The roots (`MainTabView`,
  `MacRootView`) inject it with the format for `\.locale`.
- Every read-only amount goes through `DisplayPrecisions`. Surfaces (FR-009):

  | Surface | File | Today | After |
  | --- | --- | --- | --- |
  | Reports board, lines, totals, valuations | `Views/Reports/ReportComponents.swift` | `precisions.number` | same call, formatted |
  | Net worth table and point labels | `Views/Reports/NetWorthReportView.swift` | `format.number` | same call, formatted |
  | Accounts tree | `Views/Accounts/AccountListView.swift` | `amount.shown(precisions)` | same call, formatted |
  | Register header, rows, spoken row label | `Views/Accounts/AccountRegisterView.swift` | `shownNumber`, `display(precisions)` | same calls, formatted |
  | Transactions list | `Views/Transactions/TransactionListView.swift` | `precisions.number` | same call, formatted |
  | Editor board, balance strip, inferred amounts | `Views/Transactions/TransactionEditor.swift` | `LdgrAmount.localized` | `precisions.exact` |
  | Amount text everywhere | `Views/Design/LedgerText.swift` (`AmountText`) | `shown` / `shownNumber` | same calls, formatted |
  | Commodities prices, precision example | `Views/Commodities/CommoditiesView.swift` | `AmountText`, `LdgrAmount.display` | `AmountText`, `precisions` |
  | Statement import preview | `Views/Import/StatementImportView.swift` | `number` + `localized` | `precisions.number` |
  | Export preview | `Views/Export/ExportFlow.swift` | `precisions.number` | same call, formatted |
  | Spoken amounts | `Services/LedgerModels.swift` | `display(precisions)` | same call, formatted |

- Editable fields keep `LdgrAmount.localized` (FR-005).
- The register model passes the format as `RegisterQuery.searchFormat` (FR-008).
- Accessibility identifiers are unchanged; UI tests read the shown text.
