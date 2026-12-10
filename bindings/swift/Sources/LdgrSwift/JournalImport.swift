/// hledger journal import (release-alpha R-09).
///
/// The app passes the picked file's bytes; Rust decodes, parses, checks and
/// commits them. Preview first with ``LdgrClient/previewJournal(_:session:)``,
/// then commit the same bytes with the preview's ``JournalPreview/fingerprint``.
/// A commit made after the file, the ledger or the unlocked session changed
/// throws ``LdgrClientError/conflict(_:)`` and writes nothing: preview again.

import Foundation
import LdgrFFI

// MARK: - Types

/// A journal problem that stops the import, with its line in the file.
public struct JournalIssue: Sendable, Equatable {
    public let line: Int
    /// Fixed text: no amounts or names from the file.
    public let message: String
}

/// A balance assertion the journal makes that the ledger wouldn't satisfy.
public struct JournalAssertionFailure: Sendable, Equatable {
    public let line: Int
    public let account: String
    public let commodity: String
    /// Exact decimal text: what the journal asserts.
    public let expected: String
    /// Exact decimal text: what the account would hold.
    public let actual: String
}

/// An account the journal names.
public struct JournalAccount: Sendable, Equatable {
    /// The name as it will be stored (root capitalized).
    public let name: String
    /// `asset`, `liability`, `income`, `expense` or `equity`.
    public let accountType: String
    public let line: Int
    /// Other spellings the journal uses for it.
    public let spellings: [String]
}

/// A commodity the journal declares.
public struct JournalCommodity: Sendable, Equatable {
    public let symbol: String
    /// Display decimals.
    public let precision: Int
    /// Already defined: the vault's definition is kept.
    public let kept: Bool
}

/// What importing a journal would do, or why it can't.
public struct JournalPreview: Sendable {
    /// What stops the import; empty when it can go ahead.
    public let issues: [JournalIssue]
    public let assertionFailures: [JournalAssertionFailure]
    public let newAccounts: [JournalAccount]
    /// Existing accounts the journal spells differently.
    public let matchedAccounts: [JournalAccount]
    public let commodities: [JournalCommodity]
    public let pricesAdded: Int
    public let pricesExisting: Int
    public let transactions: Int
    public let firstDate: String?
    public let lastDate: String?
    public let assertionsChecked: Int
    /// Transactions that look already imported (they would be added again).
    public let likelyDuplicates: Int
    public let importable: Bool
    /// Pass back to ``LdgrClient/commitJournal(_:fingerprint:session:)``.
    public let fingerprint: String
}

/// What a journal import did.
public struct JournalImportResult: Sendable, Equatable {
    public let accountsCreated: Int
    public let transactionsImported: Int
    public let commoditiesDefined: Int
    public let pricesAdded: Int
}

// No financial data in logs or crash reports (N-03).
extension JournalAssertionFailure: CustomStringConvertible, CustomDebugStringConvertible, CustomReflectable {
    public var description: String { "JournalAssertionFailure(line: \(line))" }
    public var debugDescription: String { description }
    public var customMirror: Mirror { Mirror(self, children: ["line": line]) }
}

extension JournalAccount: CustomStringConvertible, CustomDebugStringConvertible, CustomReflectable {
    public var description: String { "JournalAccount(line: \(line))" }
    public var debugDescription: String { description }
    public var customMirror: Mirror { Mirror(self, children: ["line": line]) }
}

extension JournalCommodity: CustomStringConvertible, CustomDebugStringConvertible, CustomReflectable {
    public var description: String { "JournalCommodity" }
    public var debugDescription: String { description }
    public var customMirror: Mirror { Mirror(self, children: [:]) }
}

extension JournalPreview: CustomStringConvertible, CustomDebugStringConvertible, CustomReflectable {
    public var description: String {
        "JournalPreview(transactions: \(transactions), issues: \(issues.count), importable: \(importable))"
    }
    public var debugDescription: String { description }
    public var customMirror: Mirror { Mirror(self, children: [:]) }
}

// MARK: - Client

extension LdgrClient {
    /// Read an hledger journal and check it against the ledger: balance,
    /// assertions, account names, commodities and prices. Writes nothing.
    ///
    /// Problems come back as ``JournalPreview/issues`` (with line numbers),
    /// not as errors.
    ///
    /// - Throws: ``LdgrClientError/invalidInput(_:)`` for a file that is too
    ///   large.
    public nonisolated func previewJournal(
        _ data: Data, session: UInt64? = nil
    ) async throws(LdgrClientError) -> JournalPreview {
        try await submit(session: session) { vault in
            let f = try vault.previewJournal(data: data)
            let account = { (a: FfiJournalAccount) in
                JournalAccount(name: a.name, accountType: a.accountType, line: Int(a.line), spellings: a.spellings)
            }
            return JournalPreview(
                issues: f.issues.map { JournalIssue(line: Int($0.line), message: $0.message) },
                assertionFailures: f.assertionFailures.map {
                    JournalAssertionFailure(
                        line: Int($0.line), account: $0.account, commodity: $0.commodity, expected: $0.expected,
                        actual: $0.actual
                    )
                },
                newAccounts: f.newAccounts.map(account),
                matchedAccounts: f.matchedAccounts.map(account),
                commodities: f.commodities.map {
                    JournalCommodity(symbol: $0.symbol, precision: Int($0.precision), kept: $0.kept)
                },
                pricesAdded: Int(f.pricesAdded), pricesExisting: Int(f.pricesExisting),
                transactions: Int(f.transactions), firstDate: f.firstDate, lastDate: f.lastDate,
                assertionsChecked: Int(f.assertionsChecked), likelyDuplicates: Int(f.likelyDuplicates),
                importable: f.importable, fingerprint: f.fingerprint
            )
        }
    }

    /// Import a previewed journal: the same bytes and the preview's
    /// fingerprint. All or nothing.
    ///
    /// - Throws: ``LdgrClientError/conflict(_:)`` when the file, the ledger or
    ///   the unlocked session changed since the preview (nothing written;
    ///   preview again), ``LdgrClientError/invalidInput(_:)`` when the journal
    ///   has problems.
    public nonisolated func commitJournal(
        _ data: Data, fingerprint: String, session: UInt64? = nil
    ) async throws(LdgrClientError) -> JournalImportResult {
        try await submit(session: session) { vault in
            let r = try vault.commitJournal(data: data, fingerprint: fingerprint)
            return JournalImportResult(
                accountsCreated: Int(r.accountsCreated), transactionsImported: Int(r.transactionsImported),
                commoditiesDefined: Int(r.commoditiesDefined), pricesAdded: Int(r.pricesAdded)
            )
        }
    }
}
