/// Bank statement import, import profiles and payee rules (release-alpha
/// R-07, R-08).
///
/// The app passes the picked file's bytes; Rust decodes, parses, matches and
/// commits them. Preview first with ``LdgrClient/previewStatement(_:session:)``,
/// then commit the same ``StatementSource`` with one ``ImportDecision`` per
/// previewed row. A commit made after the ledger changed throws
/// ``LdgrClientError/conflict(_:)`` and writes nothing: preview again.

import Foundation
import LdgrFFI

// MARK: - Types

/// What a statement file is.
public enum StatementKind: Sendable, Equatable {
    case csv
    case ofx

    init(_ ffi: FfiStatementKind) {
        self = ffi == .ofx ? .ofx : .csv
    }

    var ffi: FfiStatementKind { self == .ofx ? .ofx : .csv }
}

/// Which CSV columns hold what (0-based column numbers).
public struct CsvMapping: Sendable, Hashable {
    /// One signed amount column, or money out and money in separately.
    public enum Amount: Sendable, Hashable {
        case single(column: Int)
        case split(outColumn: Int, inColumn: Int)
    }

    /// `,`, `;`, a tab or `|`; `nil` detects it.
    public var delimiter: String?
    /// Rows at the top to skip (headings).
    public var headerRows: Int
    public var dateColumn: Int
    /// One of ``LdgrImport/dateFormats``.
    public var dateFormat: String
    public var descriptionColumn: Int
    public var amount: Amount
    /// `1.234,56` rather than `1,234.56`.
    public var decimalComma: Bool
    /// Negate every amount (spending shown as positive).
    public var flipSign: Bool
    /// The bank's transaction id, kept so re-imports match exactly.
    public var idColumn: Int?

    public init(
        delimiter: String? = nil, headerRows: Int = 1, dateColumn: Int = 0, dateFormat: String = "%Y-%m-%d",
        descriptionColumn: Int = 1, amount: Amount = .single(column: 2), decimalComma: Bool = false,
        flipSign: Bool = false, idColumn: Int? = nil
    ) {
        self.delimiter = delimiter
        self.headerRows = headerRows
        self.dateColumn = dateColumn
        self.dateFormat = dateFormat
        self.descriptionColumn = descriptionColumn
        self.amount = amount
        self.decimalComma = decimalComma
        self.flipSign = flipSign
        self.idColumn = idColumn
    }

    init(_ f: FfiCsvMapping) {
        let amount: Amount
        if let outColumn = f.outColumn, let inColumn = f.inColumn {
            amount = .split(outColumn: Int(outColumn), inColumn: Int(inColumn))
        } else {
            amount = .single(column: Int(f.amountColumn ?? 0))
        }
        self.init(
            delimiter: f.delimiter, headerRows: Int(f.headerRows), dateColumn: Int(f.dateColumn),
            dateFormat: f.dateFormat, descriptionColumn: Int(f.descriptionColumn), amount: amount,
            decimalComma: f.decimalComma, flipSign: f.flipSign, idColumn: f.idColumn.map(Int.init)
        )
    }

    var ffi: FfiCsvMapping {
        let column = { (c: Int) in UInt32(clamping: c) }
        var single: UInt32?
        var out: UInt32?
        var into: UInt32?
        switch amount {
        case .single(let c): single = column(c)
        case .split(let o, let i): (out, into) = (column(o), column(i))
        }
        return FfiCsvMapping(
            delimiter: delimiter, headerRows: column(headerRows), dateColumn: column(dateColumn),
            dateFormat: dateFormat, descriptionColumn: column(descriptionColumn), amountColumn: single,
            outColumn: out, inColumn: into, decimalComma: decimalComma, flipSign: flipSign,
            idColumn: idColumn.map(column)
        )
    }
}

/// A date format a mapping can use.
public struct DateFormatOption: Sendable, Hashable, Identifiable {
    public var id: String { format }
    /// `chrono` syntax, e.g. `%d/%m/%Y`.
    public let format: String
    /// How a date looks in it, e.g. `31/01/2024`.
    public let example: String
}

/// The start of a CSV file and a proposed mapping.
public struct CsvInspection: Sendable {
    public let delimiter: String
    /// The first rows, headings included.
    public let sample: [[String]]
    public let columnCount: Int
    public let suggested: CsvMapping?
    /// Date formats that read the date column.
    public let dateFormats: [String]
    /// A saved profile made from a file with the same headings.
    public let profileId: String?
}

/// A statement to preview or commit.
public struct StatementSource: Sendable {
    public var data: Data
    public var kind: StatementKind
    /// Required for CSV.
    public var mapping: CsvMapping?
    public var accountId: String
    /// The commodity to import in; must be the account's own if it has one.
    public var commodity: String?

    public init(data: Data, kind: StatementKind, mapping: CsvMapping?, accountId: String, commodity: String?) {
        self.data = data
        self.kind = kind
        self.mapping = mapping
        self.accountId = accountId
        self.commodity = commodity
    }

    var ffi: FfiStatementSource {
        FfiStatementSource(data: data, kind: kind.ffi, mapping: mapping?.ffi, accountId: accountId, commodity: commodity)
    }
}

/// A previewed row's relation to the ledger.
public enum ImportRowStatus: Sendable, Equatable {
    /// Not in the ledger: imported by default.
    case new
    /// Already imported: skipped by default.
    case duplicate
    /// Possibly already imported: the user decides.
    case uncertain

    init(_ f: FfiImportRowStatus) {
        switch f {
        case .new: self = .new
        case .duplicate: self = .duplicate
        case .uncertain: self = .uncertain
        }
    }

    var ffi: FfiImportRowStatus {
        switch self {
        case .new: .new
        case .duplicate: .duplicate
        case .uncertain: .uncertain
        }
    }
}

/// The ledger transaction a row matched.
public struct MatchedTransaction: Sendable, Equatable {
    public let transactionId: String
    public let date: String
    public let description: String
    /// Exact decimal text: the posting to the import account.
    public let amount: String
}

/// One previewed statement row.
public struct ImportRow: Sendable, Identifiable {
    /// Its position in the preview (decisions are given in this order).
    public let id: Int
    public let line: Int
    public let date: String
    public let description: String
    /// Exact decimal text; positive is money in.
    public let amount: String
    /// The bank's transaction id.
    public let code: String?
    public let status: ImportRowStatus
    public let matched: MatchedTransaction?
    /// `nil` when the suggestion is an Unknown account the import creates.
    public let suggestedAccountId: String?
    public let suggestedAccountName: String
    /// The rule that made the suggestion.
    public let ruleId: String?
}

/// A row that couldn't be read (it isn't imported).
public struct ImportRowError: Sendable, Equatable {
    public let line: Int
    public let message: String
}

/// A statement read and classified against the ledger.
public struct ImportPreview: Sendable {
    public let rows: [ImportRow]
    public let errors: [ImportRowError]
    /// The currency the file names (OFX).
    public let statementCurrency: String?
    /// The CSV heading row, to save with a profile.
    public let header: [String]?
}

/// What to do with a previewed row.
public enum ImportAction: Sendable, Equatable {
    /// Import if new, skip if a duplicate; an uncertain row needs a choice.
    case automatic
    case include
    case skip
}

/// The user's decision for one previewed row.
public struct ImportDecision: Sendable {
    public var action: ImportAction
    /// The other side's account (id or name); `nil` takes the suggestion.
    public var counterAccount: String?
    let seenStatus: ImportRowStatus
    let seenTransactionId: String?

    public init(row: ImportRow, action: ImportAction = .automatic, counterAccount: String? = nil) {
        self.action = action
        self.counterAccount = counterAccount
        seenStatus = row.status
        seenTransactionId = row.matched?.transactionId
    }

    var ffi: FfiImportDecision {
        let action: FfiImportAction = switch self.action {
        case .automatic: .default
        case .include: .import
        case .skip: .skip
        }
        return FfiImportDecision(
            action: action, counterAccount: counterAccount, seenStatus: seenStatus.ffi,
            seenTransactionId: seenTransactionId
        )
    }
}

/// What an import did.
public struct ImportResult: Sendable, Equatable {
    public let imported: Int
    public let skipped: Int
    public let accountsCreated: Int
}

/// A saved CSV mapping.
public struct ImportProfile: Sendable, Identifiable, Equatable {
    public let id: String
    public let version: UInt64
    public let name: String
    public let accountId: String?
    public let commodity: String?
    public let mapping: CsvMapping
    public let header: [String]?
}

/// How a rule's pattern is compared with a payee.
public enum RuleMatchType: String, Sendable, CaseIterable {
    case contains
    case startsWith = "starts_with"
    case exact
}

/// A payee → account rule.
public struct ImportRule: Sendable, Identifiable, Equatable {
    public let id: String
    public let version: UInt64
    public let pattern: String
    public let matchType: RuleMatchType
    public let accountId: String
}

// No financial data in logs or crash reports (N-03).
extension CsvInspection: CustomStringConvertible, CustomDebugStringConvertible, CustomReflectable {
    public var description: String { "CsvInspection(columns: \(columnCount))" }
    public var debugDescription: String { description }
    public var customMirror: Mirror { Mirror(self, children: ["columnCount": columnCount]) }
}

extension StatementSource: CustomStringConvertible, CustomDebugStringConvertible, CustomReflectable {
    public var description: String { "StatementSource(\(data.count) bytes)" }
    public var debugDescription: String { description }
    public var customMirror: Mirror { Mirror(self, children: [:]) }
}

// `description` is the payee, so interpolation uses `debugDescription`.
extension MatchedTransaction: CustomDebugStringConvertible, CustomReflectable {
    public var debugDescription: String { "MatchedTransaction(\(transactionId))" }
    public var customMirror: Mirror { Mirror(self, children: ["transactionId": transactionId]) }
}

// `description` is the payee, so interpolation uses `debugDescription`.
extension ImportRow: CustomDebugStringConvertible, CustomReflectable {
    public var debugDescription: String { "ImportRow(line: \(line))" }
    public var customMirror: Mirror { Mirror(self, children: ["line": line]) }
}

extension ImportPreview: CustomStringConvertible, CustomDebugStringConvertible, CustomReflectable {
    public var description: String { "ImportPreview(rows: \(rows.count), errors: \(errors.count))" }
    public var debugDescription: String { description }
    public var customMirror: Mirror { Mirror(self, children: [:]) }
}

extension ImportProfile: CustomStringConvertible, CustomDebugStringConvertible, CustomReflectable {
    public var description: String { "ImportProfile(\(id))" }
    public var debugDescription: String { description }
    public var customMirror: Mirror { Mirror(self, children: ["id": id]) }
}

extension ImportRule: CustomStringConvertible, CustomDebugStringConvertible, CustomReflectable {
    public var description: String { "ImportRule(\(id))" }
    public var debugDescription: String { description }
    public var customMirror: Mirror { Mirror(self, children: ["id": id]) }
}

/// Statement helpers that don't need the vault.
public enum LdgrImport {
    /// The date formats a CSV mapping can use.
    public static var dateFormats: [DateFormatOption] {
        importDateFormats().map { DateFormatOption(format: $0.format, example: $0.example) }
    }

    /// Whether `data` is OFX/QFX or CSV (by content, not file name).
    public static func kind(of data: Data) -> StatementKind {
        StatementKind(detectStatementKind(data: data))
    }
}

// MARK: - Client

extension LdgrClient {
    /// Read the start of a CSV file: sample rows, a suggested mapping, the
    /// date formats that fit, and a saved profile for the same bank.
    public nonisolated func inspectCSV(
        _ data: Data, delimiter: String? = nil, session: UInt64? = nil
    ) async throws(LdgrClientError) -> CsvInspection {
        try await submit(session: session) { vault in
            let f = try vault.inspectCsv(data: data, delimiter: delimiter)
            return CsvInspection(
                delimiter: f.delimiter, sample: f.sample, columnCount: Int(f.columnCount),
                suggested: f.suggested.map(CsvMapping.init), dateFormats: f.dateFormats, profileId: f.profileId
            )
        }
    }

    /// Read a statement and classify each row against the ledger. Writes nothing.
    ///
    /// - Throws: ``LdgrClientError/invalidInput(_:)`` for a file or mapping
    ///   that can't be used, or a commodity that isn't the account's or the
    ///   file's.
    public nonisolated func previewStatement(
        _ source: StatementSource, session: UInt64? = nil
    ) async throws(LdgrClientError) -> ImportPreview {
        let ffiSource = source.ffi
        return try await submit(session: session) { vault in
            let f = try vault.previewStatement(source: ffiSource)
            return ImportPreview(
                rows: f.rows.enumerated().map { index, r in
                    ImportRow(
                        id: index, line: Int(r.line), date: r.date, description: r.description, amount: r.amount,
                        code: r.code, status: ImportRowStatus(r.status),
                        matched: r.matched.map {
                            MatchedTransaction(
                                transactionId: $0.transactionId, date: $0.date, description: $0.description,
                                amount: $0.amount
                            )
                        },
                        suggestedAccountId: r.suggestedAccountId, suggestedAccountName: r.suggestedAccountName,
                        ruleId: r.ruleId
                    )
                },
                errors: f.errors.map { ImportRowError(line: Int($0.line), message: $0.message) },
                statementCurrency: f.statementCurrency,
                header: f.header
            )
        }
    }

    /// Import a previewed statement: one decision per previewed row, in
    /// order, all in one transaction.
    ///
    /// - Throws: ``LdgrClientError/conflict(_:)`` when the ledger changed
    ///   since the preview (nothing written; preview again),
    ///   ``LdgrClientError/invalidInput(_:)`` for an uncertain row left on
    ///   ``ImportAction/automatic``.
    public nonisolated func commitStatement(
        _ source: StatementSource, decisions: [ImportDecision], session: UInt64? = nil
    ) async throws(LdgrClientError) -> ImportResult {
        let ffiSource = source.ffi
        let ffiDecisions = decisions.map(\.ffi)
        return try await submit(session: session) { vault in
            let r = try vault.commitStatement(source: ffiSource, decisions: ffiDecisions)
            return ImportResult(
                imported: Int(r.imported), skipped: Int(r.skipped), accountsCreated: Int(r.accountsCreated)
            )
        }
    }

    // MARK: Profiles

    /// Saved CSV mappings, by name.
    public nonisolated func importProfiles(session: UInt64? = nil) async throws(LdgrClientError) -> [ImportProfile] {
        try await submit(session: session) { vault in
            try vault.listImportProfiles().map {
                ImportProfile(
                    id: $0.id, version: $0.version, name: $0.name, accountId: $0.accountId,
                    commodity: $0.commodity, mapping: CsvMapping($0.mapping), header: $0.header
                )
            }
        }
    }

    /// Save a CSV mapping. Returns its id. Names are unique ignoring case.
    public nonisolated func addImportProfile(
        name: String, accountId: String?, commodity: String?, mapping: CsvMapping, header: [String]?,
        session: UInt64? = nil
    ) async throws(LdgrClientError) -> String {
        let ffiMapping = mapping.ffi
        return try await submit(session: session) {
            try $0.addImportProfile(
                name: name, accountId: accountId, commodity: commodity, mapping: ffiMapping, header: header
            )
        }
    }

    /// Replace a profile if it's still at `expectedVersion`. Returns the new version.
    public nonisolated func updateImportProfile(
        id: String, expectedVersion: UInt64, name: String, accountId: String?, commodity: String?,
        mapping: CsvMapping, header: [String]?, session: UInt64? = nil
    ) async throws(LdgrClientError) -> UInt64 {
        let ffiMapping = mapping.ffi
        return try await submit(session: session) {
            try $0.updateImportProfile(
                id: id, expectedVersion: expectedVersion, name: name, accountId: accountId, commodity: commodity,
                mapping: ffiMapping, header: header
            )
        }
    }

    public nonisolated func deleteImportProfile(id: String, session: UInt64? = nil) async throws(LdgrClientError) {
        try await submit(session: session) { try $0.deleteImportProfile(id: id) }
    }

    // MARK: Rules

    /// Payee → account rules, by pattern.
    public nonisolated func importRules(session: UInt64? = nil) async throws(LdgrClientError) -> [ImportRule] {
        try await submit(session: session) { vault in
            try vault.listImportRules().map {
                ImportRule(
                    id: $0.id, version: $0.version, pattern: $0.pattern,
                    matchType: RuleMatchType(rawValue: $0.matchType) ?? .exact, accountId: $0.accountId
                )
            }
        }
    }

    /// Add a rule; `account` is an id or name. Returns its id.
    ///
    /// - Throws: ``LdgrClientError/conflict(_:)`` for a pattern already in a
    ///   rule of the same type, ``LdgrClientError/invalidInput(_:)`` for an
    ///   archived account or an empty pattern.
    public nonisolated func addImportRule(
        pattern: String, matchType: RuleMatchType, account: String, session: UInt64? = nil
    ) async throws(LdgrClientError) -> String {
        try await submit(session: session) {
            try $0.addImportRule(pattern: pattern, matchType: matchType.rawValue, account: account)
        }
    }

    /// Change a rule if it's still at `expectedVersion`. Returns the new version.
    public nonisolated func updateImportRule(
        id: String, expectedVersion: UInt64, pattern: String, matchType: RuleMatchType, account: String,
        session: UInt64? = nil
    ) async throws(LdgrClientError) -> UInt64 {
        try await submit(session: session) {
            try $0.updateImportRule(
                id: id, expectedVersion: expectedVersion, pattern: pattern, matchType: matchType.rawValue,
                account: account
            )
        }
    }

    public nonisolated func deleteImportRule(id: String, session: UInt64? = nil) async throws(LdgrClientError) {
        try await submit(session: session) { try $0.deleteImportRule(id: id) }
    }
}
