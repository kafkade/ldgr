/// Plaintext export (release-alpha R-13, spec `specs/002-export`).
///
/// ``LdgrClient/exportLedger(_:session:)`` builds the whole ledger, or a date
/// range and accounts, as an hledger journal or a CSV, from one snapshot of
/// the vault. It writes nothing: the app saves ``LedgerExport/content`` where
/// the owner chooses, after the plaintext warning. When anything can't be
/// written exactly, ``LedgerExport/problems`` lists it and there is no
/// content. ``LdgrClient/cancelExport()`` stops a running export.

import Foundation
import LdgrFFI

// MARK: - Types

public enum ExportFormat: String, Sendable, CaseIterable {
    case journal, csv
}

/// A selected account, optionally with its subaccounts (`<name>:…`).
public struct ExportAccount: Sendable, Hashable {
    public var accountId: String
    public var includeSubaccounts: Bool

    public init(accountId: String, includeSubaccounts: Bool) {
        self.accountId = accountId
        self.includeSubaccounts = includeSubaccounts
    }
}

/// What to export. A range or accounts make it a selection; neither is the
/// whole ledger.
public struct ExportRequest: Sendable {
    public var format: ExportFormat
    /// Inclusive civil dates (`YYYY-MM-DD`).
    public var beginDate: String?
    public var endDate: String?
    /// Empty: every account.
    public var accounts: [ExportAccount]
    /// The app's civil "today", written in the file's header.
    public var exportDate: String

    public var isSelection: Bool { beginDate != nil || endDate != nil || !accounts.isEmpty }

    public init(
        format: ExportFormat, beginDate: String? = nil, endDate: String? = nil,
        accounts: [ExportAccount] = [], exportDate: String
    ) {
        self.format = format
        self.beginDate = beginDate
        self.endDate = endDate
        self.accounts = accounts
        self.exportDate = exportDate
    }
}

/// One selected account's figures in one commodity, in ledger signs, as
/// exact decimal text: opening + increases − decreases = closing.
public struct ReconciliationLine: Sendable, Identifiable, Equatable {
    public var id: String { "\(accountId)|\(commodity ?? "")" }
    public let accountId: String
    public let accountName: String
    /// `nil` for an account with no balance and no activity.
    public let commodity: String?
    public let opening: String
    public let increases: String
    public let decreases: String
    public let closing: String
}

/// Something that can't be written exactly; the owner fixes it in the app.
public struct ExportProblem: Sendable, Equatable {
    public enum Kind: String, Sendable {
        case description, code, amount, accountName = "account-name", total, price, other
    }
    public let kind: Kind
    public let transactionId: String?
    public let date: String?
    public let description: String?
    public let accountId: String?
    public let accountName: String?
    public let commodity: String?
}

/// Written, but worth knowing before saving.
public struct ExportNotice: Sendable, Equatable {
    public enum Kind: String, Sendable {
        case staleAssertion = "stale-assertion"
        case assertionOutsideSelection = "assertion-outside-selection"
    }
    public let kind: Kind
    public let count: Int
}

/// The export: the file's bytes, or the problems that stop it.
public struct LedgerExport: Sendable {
    /// Plaintext. `nil` when ``problems`` isn't empty.
    public let content: Data?
    public let problems: [ExportProblem]
    public let notices: [ExportNotice]
    /// Selection only.
    public let reconciliation: [ReconciliationLine]
    /// Transactions written (not the opening and closing entries).
    public let transactions: Int
    public let postings: Int
    public let firstDate: String?
    public let lastDate: String?
    /// The account the opening balances are set against.
    public let counterpart: String?
}

// No financial data in logs or crash reports (N-03).
extension ReconciliationLine: CustomStringConvertible, CustomDebugStringConvertible, CustomReflectable {
    public var description: String { "ReconciliationLine" }
    public var debugDescription: String { description }
    public var customMirror: Mirror { Mirror(self, children: [:]) }
}

// `description` is a field here (the transaction's), so only the debug
// description and mirror are replaced; `String(describing:)` uses them.
extension ExportProblem: CustomDebugStringConvertible, CustomReflectable {
    public var debugDescription: String { "ExportProblem(\(kind.rawValue))" }
    public var customMirror: Mirror { Mirror(self, children: ["kind": kind]) }
}

extension LedgerExport: CustomStringConvertible, CustomDebugStringConvertible, CustomReflectable {
    public var description: String {
        "LedgerExport(transactions: \(transactions), problems: \(problems.count), bytes: \(content?.count ?? 0))"
    }
    public var debugDescription: String { description }
    public var customMirror: Mirror { Mirror(self, children: [:]) }
}

// MARK: - Client

extension LdgrClient {
    /// Build a plaintext export from one snapshot of the ledger. Writes
    /// nothing.
    ///
    /// - Throws: ``LdgrClientError/invalidInput(_:)`` for a bad date, a start
    ///   after the end, or an unknown account; ``LdgrClientError/cancelled``
    ///   after ``cancelExport()`` or a lock.
    public nonisolated func exportLedger(
        _ request: ExportRequest, session: UInt64? = nil
    ) async throws(LdgrClientError) -> LedgerExport {
        try await submit(session: session) { vault in
            let r = try vault.exportLedger(request: FfiExportRequest(
                format: request.format.rawValue,
                beginDate: request.beginDate,
                endDate: request.endDate,
                accounts: request.accounts.map {
                    FfiExportAccount(accountId: $0.accountId, includeSubaccounts: $0.includeSubaccounts)
                },
                exportDate: request.exportDate
            ))
            return LedgerExport(
                content: r.content,
                problems: r.problems.map {
                    ExportProblem(
                        kind: ExportProblem.Kind(rawValue: $0.kind) ?? .other,
                        transactionId: $0.transactionId, date: $0.date, description: $0.description,
                        accountId: $0.accountId, accountName: $0.accountName, commodity: $0.commodity
                    )
                },
                notices: r.notices.compactMap { n in
                    ExportNotice.Kind(rawValue: n.kind).map { ExportNotice(kind: $0, count: Int(n.count)) }
                },
                reconciliation: r.reconciliation.map {
                    ReconciliationLine(
                        accountId: $0.accountId, accountName: $0.accountName, commodity: $0.commodity,
                        opening: $0.opening, increases: $0.increases, decreases: $0.decreases,
                        closing: $0.closing
                    )
                },
                transactions: Int(r.transactions), postings: Int(r.postings),
                firstDate: r.firstDate, lastDate: r.lastDate, counterpart: r.counterpart
            )
        }
    }
}
