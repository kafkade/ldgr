# Contract: FFI and LdgrSwift reports API

**Feature**: [../spec.md](../spec.md) · **Data model**: [../data-model.md](../data-model.md)

Additions to `crates/ldgr-ffi/src/ldgr.udl` and `LdgrClient` (`bindings/swift/Sources/LdgrSwift`).
Every new export runs inside the panic guard through `with_store`, polls the lock generation
while reading (`s.check()`), and returns nothing read once a lock was requested
(`Cancelled`/`VaultLocked`). Amounts are exact decimal strings (N-08); dates are civil
`YYYY-MM-DD`.

## UDL additions

```text
dictionary FfiReportValue {
    sequence<FfiAmount> amounts;
    sequence<string> inexact;
    sequence<string> incomplete;
    boolean incomplete_unknown;
    string? converted;
    boolean converted_inexact;
    sequence<FfiAmount> not_converted;
    boolean partial;
};

dictionary FfiReportLine {
    string name;
    string segment;
    u32 depth;
    string? account_id;
    string account_type;
    boolean archived;
    FfiReportValue own;
    FfiReportValue total;
};

dictionary FfiReportSection {
    string kind;                       // "assets" | "liabilities" | "equity" | "income" | "expenses"
    sequence<FfiReportLine> lines;
    FfiReportValue total;
};

dictionary FfiValuation {
    string commodity;
    string target;
    string price;
    string price_date;
};

dictionary FfiBalanceSheet {
    string date;
    string? target;
    FfiReportSection assets;
    FfiReportSection liabilities;
    FfiReportSection equity;
    FfiReportValue net_income_not_closed;
    FfiReportValue net_worth;
    sequence<FfiValuation> valuations;
};

dictionary FfiIncomeStatement {
    string begin_date;
    string end_date;
    string? target;
    FfiReportSection income;
    FfiReportSection expenses;
    FfiReportValue net_income;
    sequence<FfiValuation> valuations;
};

dictionary FfiNetWorthPoint {
    string date;
    FfiReportValue value;
    sequence<FfiValuation> valuations;
};

dictionary FfiNetWorthSeries {
    string begin_date;
    string end_date;
    string interval;                   // "month" | "quarter" | "year"
    string? target;
    sequence<FfiNetWorthPoint> points;
};

// interface Vault
[Throws=LdgrError] FfiBalanceSheet balance_sheet(string date, string? target);
[Throws=LdgrError] FfiIncomeStatement income_statement(string begin_date, string end_date, string? target);
[Throws=LdgrError] FfiNetWorthSeries net_worth_series(string begin_date, string end_date, string interval, string? target);
[Throws=LdgrError] string? first_transaction_date();
```

## Errors

| Case | Error |
| --- | --- |
| Malformed date, `begin > end`, unknown interval, more than 1,200 points, empty or invalid target symbol | `InvalidInput` |
| Vault locked before or during the read | `VaultLocked` / `Cancelled` |
| Ledger data problems (uninferable, unreadable, inexact, missing price) | **Never an error**: flags in `FfiReportValue` |
| Panic in Rust | `Internal` (panic guard; store closed) |

## Removed

- `balance(account_filter, begin_date, end_date)` and `FfiBalanceEntry` (research R9).
- `LdgrClient.balance(...)`, `BalanceEntry`, and `LedgerSnapshot.balances` / `.balanceError`.

## LdgrSwift

```swift
public struct ReportValue: Sendable, Equatable {
    public let amounts: [CommodityAmount]
    public let inexact: [String]
    public let incomplete: [String]
    public let isIncompleteUnknown: Bool
    public let converted: String?
    public let isConvertedInexact: Bool
    public let notConverted: [CommodityAmount]
    public let isPartial: Bool
}
public struct ReportLine: Sendable, Identifiable, Equatable { /* name, segment, depth, accountId, type: AccountKind, isArchived, own, total; id = name */ }
public struct ReportSection: Sendable, Equatable { /* kind, lines, total */ }
public struct Valuation: Sendable, Equatable { /* commodity, target, price, priceDate */ }
public struct BalanceSheet: Sendable, Equatable { /* … as FFI */ }
public struct IncomeStatement: Sendable, Equatable { /* … as FFI */ }
public struct NetWorthSeries: Sendable, Equatable { /* … points: [NetWorthPoint] */ }
public enum ReportInterval: String, Sendable { case month, quarter, year }

extension LdgrClient {
    public nonisolated func balanceSheet(date: String, target: String?, session: UInt64? = nil) async throws(LdgrClientError) -> BalanceSheet
    public nonisolated func incomeStatement(begin: String, end: String, target: String?, session: UInt64? = nil) async throws(LdgrClientError) -> IncomeStatement
    public nonisolated func netWorthSeries(begin: String, end: String, interval: ReportInterval, target: String?, session: UInt64? = nil) async throws(LdgrClientError) -> NetWorthSeries
    public nonisolated func firstTransactionDate(session: UInt64? = nil) async throws(LdgrClientError) -> String?
}
```

All calls run on the client's serial executor (`submit(session:)`), never on the main actor.
The `Debug`/`CustomStringConvertible` output of report types omits amounts and names (N-12).
