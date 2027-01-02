// Hand-written; not generated. Generated report and export records carry ledger data
// (account names, amounts, commodities), so their descriptions and mirrors
// omit it: `print`, `String(reflecting:)` and `dump` show the type only
// (release-alpha N-03, N-12). The vault records that carry a recovery code
// (`FfiPendingVault`, `FfiPendingCode`) show only their attempt (spec 003,
// FR-023). Keep this list in step with the report, dashboard, export and vault
// dictionaries in `crates/ldgr-ffi/src/ldgr.udl`.

extension FfiPendingVault: CustomStringConvertible, CustomDebugStringConvertible, CustomReflectable {
    public var description: String { "FfiPendingVault(\(attempt))" }
    public var debugDescription: String { description }
    public var customMirror: Mirror { Mirror(self, children: ["attempt": attempt]) }
}

extension FfiPendingCode: CustomStringConvertible, CustomDebugStringConvertible, CustomReflectable {
    public var description: String { "FfiPendingCode(\(attempt))" }
    public var debugDescription: String { description }
    public var customMirror: Mirror { Mirror(self, children: ["attempt": attempt]) }
}

extension FfiAmount: CustomStringConvertible, CustomDebugStringConvertible, CustomReflectable {
    public var description: String { "FfiAmount(…)" }
    public var debugDescription: String { description }
    public var customMirror: Mirror { Mirror(self, children: [:]) }
}

extension FfiReportValue: CustomStringConvertible, CustomDebugStringConvertible, CustomReflectable {
    public var description: String { "FfiReportValue(…)" }
    public var debugDescription: String { description }
    public var customMirror: Mirror { Mirror(self, children: [:]) }
}

extension FfiReportLine: CustomStringConvertible, CustomDebugStringConvertible, CustomReflectable {
    public var description: String { "FfiReportLine(…)" }
    public var debugDescription: String { description }
    public var customMirror: Mirror { Mirror(self, children: [:]) }
}

extension FfiReportSection: CustomStringConvertible, CustomDebugStringConvertible, CustomReflectable {
    public var description: String { "FfiReportSection(…)" }
    public var debugDescription: String { description }
    public var customMirror: Mirror { Mirror(self, children: [:]) }
}

extension FfiValuation: CustomStringConvertible, CustomDebugStringConvertible, CustomReflectable {
    public var description: String { "FfiValuation(…)" }
    public var debugDescription: String { description }
    public var customMirror: Mirror { Mirror(self, children: [:]) }
}

extension FfiBalanceSheet: CustomStringConvertible, CustomDebugStringConvertible, CustomReflectable {
    public var description: String { "FfiBalanceSheet(…)" }
    public var debugDescription: String { description }
    public var customMirror: Mirror { Mirror(self, children: [:]) }
}

extension FfiIncomeStatement: CustomStringConvertible, CustomDebugStringConvertible, CustomReflectable {
    public var description: String { "FfiIncomeStatement(…)" }
    public var debugDescription: String { description }
    public var customMirror: Mirror { Mirror(self, children: [:]) }
}

extension FfiNetWorthPoint: CustomStringConvertible, CustomDebugStringConvertible, CustomReflectable {
    public var description: String { "FfiNetWorthPoint(…)" }
    public var debugDescription: String { description }
    public var customMirror: Mirror { Mirror(self, children: [:]) }
}

extension FfiNetWorthSeries: CustomStringConvertible, CustomDebugStringConvertible, CustomReflectable {
    public var description: String { "FfiNetWorthSeries(…)" }
    public var debugDescription: String { description }
    public var customMirror: Mirror { Mirror(self, children: [:]) }
}

extension FfiDashboardDay: CustomStringConvertible, CustomDebugStringConvertible, CustomReflectable {
    public var description: String { "FfiDashboardDay(…)" }
    public var debugDescription: String { description }
    public var customMirror: Mirror { Mirror(self, children: [:]) }
}

extension FfiDashboardMonth: CustomStringConvertible, CustomDebugStringConvertible, CustomReflectable {
    public var description: String { "FfiDashboardMonth(…)" }
    public var debugDescription: String { description }
    public var customMirror: Mirror { Mirror(self, children: [:]) }
}

extension FfiDashboardTile: CustomStringConvertible, CustomDebugStringConvertible, CustomReflectable {
    public var description: String { "FfiDashboardTile(…)" }
    public var debugDescription: String { description }
    public var customMirror: Mirror { Mirror(self, children: [:]) }
}

extension FfiDashboard: CustomStringConvertible, CustomDebugStringConvertible, CustomReflectable {
    public var description: String { "FfiDashboard(…)" }
    public var debugDescription: String { description }
    public var customMirror: Mirror { Mirror(self, children: [:]) }
}

extension FfiExportRequest: CustomStringConvertible, CustomDebugStringConvertible, CustomReflectable {
    public var description: String { "FfiExportRequest(…)" }
    public var debugDescription: String { description }
    public var customMirror: Mirror { Mirror(self, children: [:]) }
}

extension FfiReconciliationLine: CustomStringConvertible, CustomDebugStringConvertible, CustomReflectable {
    public var description: String { "FfiReconciliationLine(…)" }
    public var debugDescription: String { description }
    public var customMirror: Mirror { Mirror(self, children: [:]) }
}

// `description` is a field here (the transaction's), so only the debug
// description and mirror are replaced; `String(describing:)` uses them.
extension FfiExportProblem: CustomDebugStringConvertible, CustomReflectable {
    public var debugDescription: String { "FfiExportProblem(…)" }
    public var customMirror: Mirror { Mirror(self, children: [:]) }
}

extension FfiExport: CustomStringConvertible, CustomDebugStringConvertible, CustomReflectable {
    public var description: String { "FfiExport(…)" }
    public var debugDescription: String { description }
    public var customMirror: Mirror { Mirror(self, children: [:]) }
}
