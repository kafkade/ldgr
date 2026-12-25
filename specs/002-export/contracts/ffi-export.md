# Contract: export over the FFI and `LdgrSwift`

Adds one export call and one cancel call. No existing export changes; `ldgr.udl`'s other
interfaces are untouched. Strings that are enums on the Rust side cross as lowercase strings, as
`FfiRegisterQuery.statuses` and report kinds do.

## `ldgr.udl`

```idl
dictionary FfiExportAccount {
    string account_id;
    boolean include_subaccounts;
};

dictionary FfiExportRequest {
    string format;                       // "journal" | "csv"
    string? begin_date;                  // inclusive civil date
    string? end_date;                    // inclusive civil date
    sequence<FfiExportAccount> accounts; // empty: every account
    string export_date;                  // the app's today, for the header
};

dictionary FfiReconciliationLine {
    string account_id;
    string account_name;
    string? commodity;                   // none: no balance and no activity
    string opening;                      // exact decimal text, ledger sign
    string increases;
    string decreases;
    string closing;
};

dictionary FfiExportProblem {
    string kind;                         // "description" | "code" | "amount" | "account-name" | "total" | "price"
    string? transaction_id;
    string? date;
    string? description;
    string? account_id;
    string? account_name;
    string? commodity;
};

dictionary FfiExportNotice {
    string kind;                         // "stale-assertion" | "assertion-outside-selection"
    u32 count;
};

dictionary FfiExport {
    bytes? content;                      // none when problems is not empty
    sequence<FfiExportProblem> problems;
    sequence<FfiExportNotice> notices;
    sequence<FfiReconciliationLine> reconciliation;
    u32 transactions;
    u32 postings;
    string? first_date;
    string? last_date;
    string? counterpart;
};

interface LdgrVault {
    // …existing members…

    /// Build a plaintext export from one snapshot of the ledger (R-13). Never
    /// writes a file. Errors: VaultLocked, Cancelled (lock or cancel_export),
    /// InvalidInput (format, dates, unknown or deleted account).
    [Throws=LdgrError]
    FfiExport export_ledger(FfiExportRequest request);

    /// Cancel a running export_ledger without waiting; no-op otherwise.
    void cancel_export();
};
```

Rules:

- `export_ledger` runs inside `with_store` and the panic guard like every export; it checks
  `Session::check` and the export epoch (R9) while scanning and once more before returning, so
  nothing is returned after a lock or cancel.
- A `content` of `Some` is returned only when `problems` is empty.
- Error messages never contain ledger text (account names, descriptions, amounts); ledger text
  only appears in `FfiExportProblem` fields.
- `cancel_export` takes no store lock: it bumps an atomic epoch, which the export checks every
  4,096 rows, between phases and before returning. It doesn't interrupt SQL (a late cancel would
  otherwise hit the next call on the serial client actor).

## `LdgrSwift`

```swift
public enum ExportFormat: String, Sendable { case journal, csv }

public struct ExportAccount: Sendable, Hashable {
    public var accountId: String
    public var includeSubaccounts: Bool
}

public struct ExportRequest: Sendable {
    public var format: ExportFormat
    public var beginDate: String?      // civil YYYY-MM-DD
    public var endDate: String?
    public var accounts: [ExportAccount]
    public var exportDate: String
    public var isSelection: Bool { beginDate != nil || endDate != nil || !accounts.isEmpty }
}

public struct ReconciliationLine: Sendable, Identifiable, Equatable {
    public var id: String { "\(accountId)|\(commodity ?? "")" }
    public let accountId, accountName: String
    public let commodity: String?
    public let opening, increases, decreases, closing: String
}

public struct ExportProblem: Sendable, Equatable {
    public enum Kind: String, Sendable { case description, code, amount, accountName = "account-name", total, price, other }
    public let kind: Kind
    public let transactionId, date, description, accountId, accountName, commodity: String?
}

public struct ExportNotice: Sendable, Equatable {
    public enum Kind: String, Sendable { case staleAssertion = "stale-assertion", assertionOutsideSelection = "assertion-outside-selection" }
    public let kind: Kind
    public let count: Int
}

public struct LedgerExport: Sendable {
    public let content: Data?
    public let problems: [ExportProblem]
    public let notices: [ExportNotice]
    public let reconciliation: [ReconciliationLine]
    public let transactions, postings: Int
    public let firstDate, lastDate, counterpart: String?
}

extension LdgrClient {
    /// One snapshot of the ledger as a journal or CSV (R-13); writes nothing.
    public nonisolated func exportLedger(
        _ request: ExportRequest, session: UInt64? = nil
    ) async throws(LdgrClientError) -> LedgerExport

    /// Cancel a running ``exportLedger(_:session:)`` without queueing behind it.
    public nonisolated func cancelExport()
}
```

- `exportLedger` goes through `submit(session:)` like the other reads, so a lock between
  request and execution throws `.cancelled`.
- `cancelExport` calls the vault directly (like `close()`), not through the actor.
- An unknown problem `kind` maps to `.other`, which still blocks the file and is shown as "This
  transaction can't be exported exactly". An unknown notice kind is dropped from the list; the
  file is still valid.
- `LedgerExport` holds plaintext; the app keeps it only in the export model, which a lock drops.
