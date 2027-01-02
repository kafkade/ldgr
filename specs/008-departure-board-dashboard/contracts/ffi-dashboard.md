# Contract: the `dashboard` FFI export and `LdgrClient.dashboard`

This is the cross-language surface added by this feature (plan decision P1). The semantics are
in [data-model.md](../data-model.md) and [research.md](../research.md) R2–R6.

## `ldgr.udl`

```text
dictionary FfiDashboardDay {
    string date;
    string? balance;
};

dictionary FfiDashboardMonth {
    string account_id;
    string account_name;
    string commodity;
    sequence<string> other_commodities;
    string? opening;
    sequence<FfiDashboardDay> days;
    FfiDashboardDay? lowest;
    boolean incomplete;
};

dictionary FfiDashboardTile {
    string account_id;
    string name;
    string account_type;
    FfiReportValue balance;
};

dictionary FfiDashboard {
    string today;
    string month_begin;
    string month_end;
    FfiReportValue net_worth;
    FfiReportValue change;
    FfiDashboardMonth? month;
    sequence<FfiDashboardTile> tiles;
    sequence<FfiTransaction> recent;
    boolean has_accounts;
};

// In interface LdgrVault, next to the report calls:
    /// The Dashboard's figures at `today` from one snapshot (spec 008).
    [Throws=LdgrError]
    FfiDashboard dashboard(string today);
```

## Behaviour

- **Input.** `today` is a civil `YYYY-MM-DD` date. A malformed date is `InvalidInput`. Any
  date is accepted, including one before the first transaction, where everything is empty or
  zero.
- **Amounts.** Every amount is exact canonical text (`quantity`'s grammar). Nothing is
  rounded (N-08).
- **Ledger data.** Bad data never fails the call. Problems come back as report flags and as
  `incomplete` and empty `balance` in the month line.
- **Locking.** The call runs through `with_store`, inside the panic guard. A lock requested
  during the call is `Cancelled` or `VaultLocked`, and nothing read is returned (`s.check()`
  before returning, as `balance_sheet` does).
- **Privacy.** `Debug` output of the core types omits names and amounts. No logging.
- **Test hooks.** `dashboard_loaded` and `dashboard_mapped`, like the report calls.

## `LdgrSwift`

```swift
public struct Dashboard: Sendable, Equatable {
    public let today: String
    public let monthBegin: String
    public let monthEnd: String
    public let netWorth: ReportValue
    public let change: ReportValue
    public let month: DashboardMonth?
    public let tiles: [DashboardTile]
    public let recent: [Transaction]
    public let hasAccounts: Bool
}
public struct DashboardMonth: Sendable, Equatable {
    public let accountId: String
    public let accountName: String
    public let commodity: String
    public let otherCommodities: [String]
    public let opening: String?
    public let days: [DashboardDay]
    public let lowest: DashboardDay?
    public let incomplete: Bool
}
public struct DashboardDay: Sendable, Equatable {
    public let date: String
    public let balance: String?
}
public struct DashboardTile: Sendable, Equatable, Identifiable {
    public var id: String { accountId }
    public let accountId: String
    public let name: String
    public let type: AccountKind
    public let balance: ReportValue
}

extension LdgrClient {
    public nonisolated func dashboard(
        today: String, session: UInt64? = nil
    ) async throws(LdgrClientError) -> Dashboard
}
```

It runs on the client's owner actor, like `balanceSheet`. `Transaction` needs `Equatable` for
`Dashboard: Equatable`. If it doesn't have it, the conformance is added or `Dashboard` drops
`Equatable`, whichever is smaller.

## Demo ledger, `today = 2026-12-05` (Rust and UI test oracle)

| Field | Value |
| --- | --- |
| `net_worth` | `53898.30 USD` |
| `change` | `1375.58 USD` |
| `month.account_name` | `Assets:Bank:Checking` |
| `month.commodity` | `USD` |
| `month.opening` | `3358.15` |
| `month.days` | Dec 1–5, each `4820.15` |
| `month.lowest` | `2026-12-01`, `4820.15` |
| `tiles` | Checking `4820.15`, Savings `18400.00`, Brokerage `31962.48`, Visa `-1284.33` |
| `recent` | Trader Joe's (12-05), then Rent and Payroll Acme Co (12-01, newest id first), then Opening balances |
| `has_accounts` | true |
