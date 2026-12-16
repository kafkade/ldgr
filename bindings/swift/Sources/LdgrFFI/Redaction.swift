// Hand-written; not generated. Generated report records carry ledger data
// (account names, amounts, commodities), so their descriptions and mirrors
// omit it: `print`, `String(reflecting:)` and `dump` show the type only
// (release-alpha N-03, N-12). Keep this list in step with the report
// dictionaries in `crates/ldgr-ffi/src/ldgr.udl`.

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
