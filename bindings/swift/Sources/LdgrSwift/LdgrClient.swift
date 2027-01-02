/// Idiomatic Swift wrapper for the ldgr FFI bindings: the ``LdgrClient`` actor
/// owns the vault's working store (release-alpha N-11).
///
/// Usage:
/// ```swift
/// let client = try LdgrClient(path: FileManager.documentsPath)
/// let pending = try await client.beginVaultCreation(password: strongPassword, name: "My Finances")
/// // Show pending.recoveryCode once (no copy or share), let the user write it
/// // down, then confirm with the code *as they re-typed it*:
/// let unlocked = try await client.confirmVaultCreation(pending, recoveryCode: reEnteredCode)
/// // Save unlocked.remembered in the Keychain and pass it into every unlock.
///
/// let accountId = try await client.addAccount(name: "Assets:Checking", type: .asset, commodity: "USD")
/// let txId = try await client.addTransaction(
///     date: "2024-06-15",
///     description: "Grocery store",
///     status: .cleared,
///     postings: [
///         .init(accountId: accountId, amount: "-50.00", commodity: "USD"),
///         .init(accountId: expenseId, amount: "50.00", commodity: "USD"),
///     ]
/// )
/// let sheet = try await client.balanceSheet(date: "2026-12-31")
/// ```

import Foundation
import LdgrFFI
import os

// MARK: - Public Types

/// Account type classification.
public enum AccountKind: String, Sendable, CaseIterable {
    case asset
    case liability
    case income
    case expense
    case equity
}

/// Transaction clearing status.
public enum TransactionKind: String, Sendable, CaseIterable {
    case unmarked
    case pending
    case cleared
}

/// A vault being created: show ``recoveryCode`` once, then confirm it.
public struct PendingVault: Sendable {
    public let attempt: UInt64
    /// 30 characters in six groups of five, joined by `-`. Show once; never
    /// copy it to the clipboard or share it.
    public let recoveryCode: String
    let generation: UInt64
}

extension PendingVault: CustomStringConvertible, CustomDebugStringConvertible, CustomReflectable {
    public var description: String { "PendingVault(\(attempt))" }
    public var debugDescription: String { description }
    public var customMirror: Mirror { Mirror(self, children: ["attempt": attempt]) }
}

/// A new recovery code being made for an open vault: show ``recoveryCode``
/// once, then confirm it. Nothing is written until it's confirmed.
public struct PendingCode: Sendable {
    public let attempt: UInt64
    /// Same form as ``PendingVault/recoveryCode``.
    public let recoveryCode: String
    let generation: UInt64
}

extension PendingCode: CustomStringConvertible, CustomDebugStringConvertible, CustomReflectable {
    public var description: String { "PendingCode(\(attempt))" }
    public var debugDescription: String { description }
    public var customMirror: Mirror { Mirror(self, children: ["attempt": attempt]) }
}

/// The highest key-header revision this device has seen (research R5). Not a
/// secret; the app keeps a copy in a device-only Keychain item and passes it
/// into every unlock, so an older key file is refused (``LdgrClientError/rolledBack``).
public struct RememberedRevision: Sendable, Equatable {
    public let revision: UInt32
    /// 16 bytes.
    public let commit: Data

    public init(revision: UInt32, commit: Data) {
        self.revision = revision
        self.commit = commit
    }

    /// The Keychain item's value: `revision` (u32, big-endian) then `commit`: 20 bytes.
    public var keychainValue: Data {
        withUnsafeBytes(of: revision.bigEndian) { Data($0) } + commit
    }

    /// Read a Keychain item's value; `nil` unless it's 20 bytes.
    public init?(keychainValue data: Data) {
        guard data.count == 20 else { return nil }
        let bytes = [UInt8](data)
        revision = bytes[0..<4].reduce(0) { $0 << 8 | UInt32($1) }
        commit = Data(bytes[4...])
    }

    init(_ ffi: FfiRemembered) {
        self.init(revision: ffi.revision, commit: ffi.commit)
    }

    var ffi: FfiRemembered { FfiRemembered(revision: revision, commit: commit) }
}

/// An unlocked vault.
public struct Unlocked: Sendable, Equatable {
    /// Save it in the Keychain (unchanged if nothing moved).
    public let remembered: RememberedRevision
    /// After a recovery-code unlock: the ledger stays closed until
    /// ``LdgrClient/setPasswordAfterRecovery(_:)`` succeeds.
    public let mustSetPassword: Bool
    public let keyCheckRepaired: Bool
    public let journalRepaired: Bool

    init(_ ffi: FfiUnlocked) {
        remembered = RememberedRevision(ffi.remembered)
        mustSetPassword = ffi.mustSetPassword
        keyCheckRepaired = ffi.keyCheckRepaired
        journalRepaired = ffi.journalRepaired
    }
}

/// What's in the vault directory (R-03).
public enum StoreState: Sendable, Equatable {
    /// No vault: set one up.
    case empty
    /// A vault that can be unlocked.
    case vault
    /// The vault's data is missing or empty.
    case missingStore
    /// Data without a vault header.
    case orphanStore
    /// A vault this version can't open: see ``LdgrClient/unsupportedReason()``.
    case unsupported

    init(_ ffi: FfiStoreState) {
        switch ffi {
        case .empty: self = .empty
        case .vault: self = .vault
        case .missingStore: self = .missingStore
        case .orphanStore: self = .orphanStore
        case .unsupported: self = .unsupported
        }
    }
}

/// Why the store is ``StoreState/unsupported``.
public enum UnsupportedReason: Sendable, Equatable {
    /// Vault v1 files from an earlier build: never opened, only reset.
    case earlierBuild
    /// A newer key-header format: update ldgr.
    case tooNew

    init(_ ffi: FfiUnsupportedReason) {
        switch ffi {
        case .earlierBuild: self = .earlierBuild
        case .tooNew: self = .tooNew
        }
    }
}

/// The verdict on a candidate master password (computed in Rust).
public struct PassphraseCheck: Sendable, Equatable {
    public let length: Int
    /// 0 (weakest) to 4.
    public let score: Int
    public let isAcceptable: Bool
    public let warning: String?
    public let suggestions: [String]
}

public enum LdgrPassphrase {
    /// Check a candidate master password against the policy (at least 12
    /// characters and a zxcvbn score of 3+, the vault name counting against
    /// it). Pure and fast enough to call as the user types.
    public static func check(_ password: String, vaultName: String) -> PassphraseCheck {
        let c = checkPassphrase(password: password, vaultName: vaultName)
        return PassphraseCheck(
            length: Int(c.length), score: Int(c.score), isAcceptable: c.acceptable,
            warning: c.warning, suggestions: c.suggestions
        )
    }
}

/// A posting to write. Leave `amount` out on at most one posting to have it
/// inferred. When editing, set `id` to the stored posting's id to keep its
/// identity (and balance assertion); new transactions take no ids.
public struct NewPosting: Sendable {
    public let id: String?
    public let accountId: String
    public let amount: String?
    public let commodity: String?

    public init(accountId: String, amount: String? = nil, commodity: String? = nil, id: String? = nil) {
        self.id = id
        self.accountId = accountId
        self.amount = amount
        self.commodity = commodity
    }
}

/// An account in the vault.
public struct Account: Sendable, Identifiable {
    public let id: String
    public let name: String
    public let type: AccountKind
    public let commodity: String?
    /// Archived accounts keep their history but are hidden from pickers and
    /// refuse new postings until restored.
    public let isArchived: Bool
}

/// One account's starting balance for ``LdgrClient/addOpeningBalances(date:balances:equityAccount:)``.
public struct OpeningBalance: Sendable {
    public let accountId: String
    /// Exact decimal text (see ``LdgrAmount/normalize(_:)``).
    public let amount: String
    public let commodity: String?

    public init(accountId: String, amount: String, commodity: String? = nil) {
        self.accountId = accountId
        self.amount = amount
        self.commodity = commodity
    }
}

/// A transaction with its postings.
public struct Transaction: Sendable, Identifiable {
    public let id: String
    /// Pass to ``LdgrClient/updateTransaction(id:expectedVersion:date:description:status:postings:)``.
    public let version: UInt64
    public let date: String
    public let description: String
    public let status: TransactionKind
    public let postings: [Posting]
    /// The note, if any.
    public let note: String?
    /// Tags in key order.
    public let tags: [TransactionTag]
}

/// A transaction tag (R-05): a name of letters, digits, `_` and `-`, and a
/// value that may be empty. Rust checks both when the transaction is written.
public struct TransactionTag: Sendable, Hashable {
    public var key: String
    public var value: String

    public init(key: String, value: String = "") {
        self.key = key
        self.value = value
    }
}

/// A posting within a transaction.
public struct Posting: Sendable, Identifiable {
    public let id: String
    public let accountId: String
    public let amount: String?
    public let commodity: String?
}

/// A revocable permission for a multi-step flow (a sync cycle) to keep writing.
///
/// The store actor checks it when each call is admitted; once ``revoke()`` is
/// called, calls still queued with it throw ``LdgrClientError/cancelled``. A
/// call already running finishes (it is ordered before the revocation).
public final class SyncTicket: Sendable {
    private let valid = OSAllocatedUnfairLock(initialState: true)

    public init() {}

    public var isValid: Bool { valid.withLock { $0 } }

    public func revoke() { valid.withLock { $0 = false } }
}

/// A consistent read of the ledger: see ``LdgrClient/snapshot()``. `accounts`
/// includes archived accounts so history can show their names; filter on
/// ``Account/isArchived`` for pickers.
public struct LedgerSnapshot: Sendable {
    public let vaultName: String
    public let accounts: [Account]
    /// Defined and used commodity symbols (display precisions).
    public let commodities: [Commodity]
    public let transactions: [Transaction]
}

/// A node of the account hierarchy (``LdgrClient/accountTree(includeArchived:session:)``).
public struct AccountNode: Sendable, Identifiable, Equatable {
    public var id: String { name }
    /// Full name, e.g. `Assets:Bank:Checking`.
    public let name: String
    /// Last segment, e.g. `Checking`.
    public let segment: String
    /// 0 for a root.
    public let depth: Int
    /// `nil` for an implicit parent (a name prefix with no account of its own).
    public let accountId: String?
    public let type: AccountKind
    public let isArchived: Bool
    /// The account's own balance, per commodity.
    public let own: [CommodityAmount]
    /// Own plus every sub-account, per commodity (archived ones included).
    public let total: [CommodityAmount]
    /// Some of the account's own amounts couldn't be resolved or totalled
    /// exactly, so ``own`` may be missing part of them (an empty ``own`` then
    /// means unavailable, not zero).
    public let isOwnIncomplete: Bool
    /// The same for the whole subtree (``total``).
    public let isIncomplete: Bool
}

// Ledger data (names, amounts, descriptions) never appears in descriptions,
// debug output or mirrors (release-alpha N-12).
extension AccountNode: CustomStringConvertible, CustomDebugStringConvertible, CustomReflectable {
    public var description: String { "AccountNode(depth: \(depth))" }
    public var debugDescription: String { description }
    public var customMirror: Mirror { Mirror(self, children: [:]) }
}

// `description` is the transaction's own field, so `print` falls back to
// `debugDescription`.
extension RegisterRow: CustomDebugStringConvertible, CustomReflectable {
    public var debugDescription: String { "RegisterRow(\(postingId))" }
    public var customMirror: Mirror { Mirror(self, children: ["postingId": postingId]) }
}

extension CommodityAmount: CustomStringConvertible, CustomDebugStringConvertible, CustomReflectable {
    public var description: String { "CommodityAmount(…)" }
    public var debugDescription: String { description }
    public var customMirror: Mirror { Mirror(self, children: [:]) }
}

/// An exact amount in one commodity (`""` when there is none).
public struct CommodityAmount: Sendable, Hashable {
    public let amount: String
    public let commodity: String

    public init(amount: String, commodity: String) {
        self.amount = amount
        self.commodity = commodity
    }
}

/// What ``LdgrClient/register(_:)`` lists.
public struct RegisterQuery: Sendable {
    /// Account ids; empty for every account.
    public var accountIds: [String]
    public var includeSubaccounts: Bool
    /// Inclusive civil dates (`YYYY-MM-DD`).
    public var beginDate: String?
    public var endDate: String?
    /// Empty for every status.
    public var statuses: [TransactionKind]
    /// Matches the description, or (for a number) the amount ignoring sign.
    public var search: String?
    /// When set, `search` counts as an amount only if it reads as one in this
    /// format (`1.950,00` in German), as entry reads it; `nil` for canonical
    /// numbers only (spec 006).
    public var searchFormat: NumberFormat?
    public var offset: UInt32
    /// 1 to 500.
    public var limit: UInt32

    public init(
        accountIds: [String] = [],
        includeSubaccounts: Bool = false,
        beginDate: String? = nil,
        endDate: String? = nil,
        statuses: [TransactionKind] = [],
        search: String? = nil,
        searchFormat: NumberFormat? = nil,
        offset: UInt32 = 0,
        limit: UInt32 = 100
    ) {
        self.accountIds = accountIds
        self.includeSubaccounts = includeSubaccounts
        self.beginDate = beginDate
        self.endDate = endDate
        self.statuses = statuses
        self.search = search
        self.searchFormat = searchFormat
        self.offset = offset
        self.limit = limit
    }
}

/// One posting in the register. Balances are historical: filters choose rows,
/// not what the balances include.
public struct RegisterRow: Sendable, Identifiable {
    public var id: String { postingId }
    public let transactionId: String
    public let transactionVersion: UInt64
    public let date: String
    public let status: TransactionKind
    public let description: String
    public let postingId: String
    public let accountId: String
    /// The accounts of the transaction's other postings, each once, in
    /// posting order, without `accountId`: the route a list shows.
    public let counterpartAccountIds: [String]
    /// `nil` when the amount was omitted and can't be inferred.
    public let amount: CommodityAmount?
    public let amountInferred: Bool
    /// The selected accounts' balance after this row, per commodity.
    public let runningBalance: [CommodityAmount]
    /// This row's account's balance after this row, per commodity.
    public let accountBalance: [CommodityAmount]
    /// An earlier amount couldn't be resolved and is left out of the balances.
    public let balanceIncomplete: Bool
}

/// A page of register rows, newest transaction first.
public struct RegisterPage: Sendable {
    public let rows: [RegisterRow]
    /// Rows matching the query across all pages.
    public let total: UInt64
}

// MARK: - Reports (R-10; specs/001-reports/contracts/ffi-reports.md)

/// The amounts of a report line, section total or point. Amounts are exact
/// decimal strings, display-signed (normal balance positive). Report
/// problems are flags, never errors.
public struct ReportValue: Sendable, Equatable {
    /// Exact sums by commodity, zeros left out (inexact commodities too).
    public let amounts: [CommodityAmount]
    /// Commodities whose sum couldn't be represented exactly.
    public let inexact: [String]
    /// Commodities known to miss an amount that couldn't be read.
    public let incomplete: [String]
    /// An amount of unknown commodity couldn't be inferred or read.
    public let isIncompleteUnknown: Bool
    /// With a target: the exact sum of what could be converted.
    public let converted: String?
    /// A conversion or the converted sum couldn't be represented exactly.
    public let isConvertedInexact: Bool
    /// Amounts without a usable price, in their own commodity.
    public let notConverted: [CommodityAmount]
    /// With a target: ``converted`` leaves something out.
    public let isPartial: Bool

    /// Whether some amount is missing or inexact.
    public var isFlagged: Bool {
        !inexact.isEmpty || !incomplete.isEmpty || isIncompleteUnknown || isConvertedInexact
    }
}

/// One account (or implicit parent) of a report section.
public struct ReportLine: Sendable, Identifiable, Equatable {
    /// The account id; an implicit parent's name (names of historical
    /// accounts can repeat, ids can't).
    public var id: String { accountId ?? name }
    public let name: String
    public let segment: String
    public let depth: Int
    /// `nil` for an implicit parent.
    public let accountId: String?
    public let type: AccountKind
    public let isArchived: Bool
    public let own: ReportValue
    public let total: ReportValue
}

/// A report section: listed lines depth first, and the total of all its
/// accounts (for balance sheet equity, including "Net income, not closed").
public struct ReportSection: Sendable, Equatable {
    public enum Kind: String, Sendable { case assets, liabilities, equity, income, expenses }
    public let kind: Kind
    public let lines: [ReportLine]
    public let total: ReportValue
}

/// A price used for a conversion.
public struct Valuation: Sendable, Equatable {
    public let commodity: String
    public let target: String
    public let price: String
    public let priceDate: String
}

/// ``LdgrClient/balanceSheet(date:target:session:)``.
public struct BalanceSheet: Sendable, Equatable {
    public let date: String
    public let target: String?
    public let assets: ReportSection
    public let liabilities: ReportSection
    public let equity: ReportSection
    /// Income and expenses up to the date, not closed to equity.
    public let netIncomeNotClosed: ReportValue
    public let netWorth: ReportValue
    public let valuations: [Valuation]
}

/// ``LdgrClient/incomeStatement(begin:end:target:session:)``.
public struct IncomeStatement: Sendable, Equatable {
    public let beginDate: String
    public let endDate: String
    public let target: String?
    public let income: ReportSection
    public let expenses: ReportSection
    public let netIncome: ReportValue
    public let valuations: [Valuation]
}

/// Spacing of net worth points.
public enum ReportInterval: String, Sendable, CaseIterable { case month, quarter, year }

/// Net worth at one date.
public struct NetWorthPoint: Sendable, Identifiable, Equatable {
    public var id: String { date }
    public let date: String
    public let value: ReportValue
    public let valuations: [Valuation]
}

/// ``LdgrClient/netWorthSeries(begin:end:interval:target:session:)``.
public struct NetWorthSeries: Sendable, Equatable {
    public let beginDate: String
    public let endDate: String
    public let interval: ReportInterval
    public let target: String?
    public let points: [NetWorthPoint]
}

// MARK: - Dashboard (spec 008; specs/008-departure-board-dashboard/contracts/ffi-dashboard.md)

/// ``LdgrClient/dashboard(today:session:)``: where the owner stands at a
/// civil date, from one snapshot. Amounts are exact decimal strings.
public struct Dashboard: Sendable {
    public let today: String
    /// The first and last days of `today`'s month.
    public let monthBegin: String
    public let monthEnd: String
    /// Net worth at `today`, with no conversion.
    public let netWorth: ReportValue
    /// Net worth at `today` minus at the end of the previous month, per
    /// commodity; zero changes are kept.
    public let change: ReportValue
    /// The followed account's month; `nil` when no asset account is named
    /// `…:Checking`.
    public let month: DashboardMonth?
    public let tiles: [DashboardTile]
    /// At most five, newest first, whatever their date.
    public let recent: [Transaction]
    /// Whether any account exists, archived ones included.
    public let hasAccounts: Bool
}

/// The followed account's balance through the month.
public struct DashboardMonth: Sendable, Equatable {
    public let accountId: String
    public let accountName: String
    /// The commodity drawn; empty when the account has never held one.
    public let commodity: String
    /// Other commodities the account holds, not drawn.
    public let otherCommodities: [String]
    /// The balance at the end of the previous month; `nil` when unknown.
    public let opening: String?
    /// One per day from the first of the month to `today`.
    public let days: [DashboardDay]
    /// The lowest of `days`, the earliest on a tie.
    public let lowest: DashboardDay?
    /// Some balance is unknown because an amount can't be read.
    public let isIncomplete: Bool
}

/// An end-of-day balance; `nil` when an amount up to that day can't be read.
public struct DashboardDay: Sendable, Equatable, Identifiable {
    public var id: String { date }
    public let date: String
    public let balance: String?
}

/// One account's balance at `today`, in ledger signs (liabilities negative).
public struct DashboardTile: Sendable, Equatable, Identifiable {
    public var id: String { accountId }
    public let accountId: String
    public let name: String
    public let type: AccountKind
    public let balance: ReportValue
}

extension Dashboard: CustomStringConvertible, CustomDebugStringConvertible, CustomReflectable {
    public var description: String { "Dashboard(…)" }
    public var debugDescription: String { description }
    public var customMirror: Mirror { Mirror(self, children: [:]) }
}
extension DashboardMonth: CustomStringConvertible, CustomDebugStringConvertible, CustomReflectable {
    public var description: String { "DashboardMonth(…)" }
    public var debugDescription: String { description }
    public var customMirror: Mirror { Mirror(self, children: [:]) }
}
extension DashboardDay: CustomStringConvertible, CustomDebugStringConvertible, CustomReflectable {
    public var description: String { "DashboardDay(…)" }
    public var debugDescription: String { description }
    public var customMirror: Mirror { Mirror(self, children: [:]) }
}
extension DashboardTile: CustomStringConvertible, CustomDebugStringConvertible, CustomReflectable {
    public var description: String { "DashboardTile(…)" }
    public var debugDescription: String { description }
    public var customMirror: Mirror { Mirror(self, children: [:]) }
}

// Ledger data never appears in descriptions, debug output or mirrors (N-12).
extension ReportValue: CustomStringConvertible, CustomDebugStringConvertible, CustomReflectable {
    public var description: String { "ReportValue(…)" }
    public var debugDescription: String { description }
    public var customMirror: Mirror { Mirror(self, children: [:]) }
}
extension ReportLine: CustomStringConvertible, CustomDebugStringConvertible, CustomReflectable {
    public var description: String { "ReportLine(depth: \(depth))" }
    public var debugDescription: String { description }
    public var customMirror: Mirror { Mirror(self, children: [:]) }
}
extension ReportSection: CustomStringConvertible, CustomDebugStringConvertible, CustomReflectable {
    public var description: String { "ReportSection(\(kind.rawValue))" }
    public var debugDescription: String { description }
    public var customMirror: Mirror { Mirror(self, children: [:]) }
}
extension Valuation: CustomStringConvertible, CustomDebugStringConvertible, CustomReflectable {
    public var description: String { "Valuation(…)" }
    public var debugDescription: String { description }
    public var customMirror: Mirror { Mirror(self, children: [:]) }
}
extension BalanceSheet: CustomStringConvertible, CustomDebugStringConvertible, CustomReflectable {
    public var description: String { "BalanceSheet(…)" }
    public var debugDescription: String { description }
    public var customMirror: Mirror { Mirror(self, children: [:]) }
}
extension IncomeStatement: CustomStringConvertible, CustomDebugStringConvertible, CustomReflectable {
    public var description: String { "IncomeStatement(…)" }
    public var debugDescription: String { description }
    public var customMirror: Mirror { Mirror(self, children: [:]) }
}
extension NetWorthPoint: CustomStringConvertible, CustomDebugStringConvertible, CustomReflectable {
    public var description: String { "NetWorthPoint(…)" }
    public var debugDescription: String { description }
    public var customMirror: Mirror { Mirror(self, children: [:]) }
}
extension NetWorthSeries: CustomStringConvertible, CustomDebugStringConvertible, CustomReflectable {
    public var description: String { "NetWorthSeries(\(points.count) points)" }
    public var debugDescription: String { description }
    public var customMirror: Mirror { Mirror(self, children: [:]) }
}

/// A pending sync event in the outbox.
public struct SyncEvent: Sendable, Identifiable {
    public let id: String
    public let deviceId: String
    public let entityType: String
    public let entityId: String
    public let operation: String
    public let lamportClock: UInt64
    public let synced: Bool
}

/// A sync conflict requiring user resolution.
public struct SyncConflict: Sendable, Identifiable {
    public let id: String
    public let entityType: String
    public let entityId: String
    public let localPayload: String
    public let remotePayload: String
    public let detectedAt: String
}

/// Resolution strategy for a sync conflict.
public enum ConflictResolution: String, Sendable {
    case keepLocal = "keep_local"
    case keepRemote = "keep_remote"
}

/// Current sync status summary.
public struct SyncStatus: Sendable {
    public let pendingEventCount: UInt64
    public let unresolvedConflictCount: UInt64
    public let lastSyncAt: String?
    public let deviceId: String
}

#if LDGR_SERVER_SYNC
/// A composed, encrypted batch blob ready to upload to the sync server.
///
/// Produced by ``LdgrClient/exportPendingBatch()``. After a *successful*
/// upload, mark the included events synced with
/// ``LdgrClient/markEventsSynced(eventIds:)`` using ``eventIds``.
public struct ExportedBatch: Sendable {
    /// Random id for the blob (suitable as the `{batch}.enc` filename).
    public let batchId: String
    /// The device that produced the batch.
    public let deviceId: String
    /// The canonical encrypted blob bytes to upload via `putBatch`.
    public let ciphertext: Data
    /// Ids of the outbox events included — mark these synced after upload.
    public let eventIds: [String]
}

/// Outcome of applying a downloaded batch blob via ``LdgrClient/ingestBatch(ciphertext:)``.
public struct IngestOutcome: Sendable {
    /// Events applied cleanly to the canonical tables.
    public let applied: UInt32
    /// Conflicts detected and persisted for user review (see `listConflicts`).
    public let conflicts: UInt32
    /// Events skipped as already-seen or stale (no-op).
    public let skipped: UInt32
}
#endif

/// Summary of an hledger-journal import via ``LdgrClient/importJournal(source:)``.
public struct ImportSummary: Sendable {
    /// Accounts newly created because the journal referenced them.
    public let accountsCreated: UInt32
    /// Transactions inserted into the vault.
    public let transactionsImported: UInt32
}

/// Errors from the ldgr vault.
public enum LdgrClientError: Error, LocalizedError, Sendable, Equatable {
    case vaultLocked
    case invalidPassword
    case cryptoError(String)
    case storageError(String)
    case invalidInput(String)
    case notFound(String)
    case conflict(String)
    case ioError(String)
    /// The call stopped because the vault was locked (or is being replaced)
    /// while it ran; nothing it was writing was committed.
    case cancelled
    /// An internal error. Carries no details; the vault was locked as a
    /// precaution and must be unlocked again.
    case `internal`
    /// The key was right but the vault's data is missing, empty or damaged;
    /// only a reset can recover.
    case storeUnreadable
    /// The vault's data was written by a newer version of ldgr.
    case storeTooNew
    /// A recovery code with one wrong character or two neighbours swapped (C1).
    case recoveryCodeTypo
    /// Not a recovery code: the wrong length or a `U` (C2).
    case recoveryCodeCheck
    /// A code made by a newer version of ldgr (C3).
    case recoveryCodeNewerApp
    /// A valid code that doesn't open this vault (C4, C8), or isn't the one shown.
    case recoveryCodeDoesntOpen
    /// The key file is older than one this device has used (K5).
    case rolledBack
    /// The vault's data is probably damaged (L8).
    case storeDamaged
    /// The vault's data doesn't belong to its key file (L7).
    case storeMismatch
    /// A journal must be repaired first: ask, then unlock again with `allowRepair` (L12, L14).
    case storeNeedsRepair
    /// Another process has the vault open (L15).
    case storeBusy
    /// This build can't open encrypted data safely (L1–L3).
    case storeUnsafe

    public var errorDescription: String? {
        switch self {
        case .vaultLocked: return "The vault is locked. Please unlock it first."
        case .invalidPassword: return "Incorrect password."
        case .cryptoError(let msg): return "Crypto error: \(msg)"
        case .storageError(let msg): return "Storage error: \(msg)"
        case .invalidInput(let msg): return "Invalid input: \(msg)"
        case .notFound(let msg): return "Not found: \(msg)"
        case .conflict(let msg): return "Conflict: \(msg)"
        case .ioError(let msg): return "I/O error: \(msg)"
        case .cancelled: return "Cancelled because the vault was locked."
        case .internal: return "Internal error. The vault was locked; unlock it again."
        case .storeUnreadable: return "The vault's data is missing or unreadable."
        case .storeTooNew: return "The vault was created by a newer version of ldgr."
        case .recoveryCodeTypo: return "That has a typo. Check each character against your paper."
        case .recoveryCodeCheck: return "A recovery code has 30 characters."
        case .recoveryCodeNewerApp: return "This code needs a newer version of ldgr."
        case .recoveryCodeDoesntOpen: return "This code doesn't open this vault."
        case .rolledBack:
            return "This vault's key file is older than one this device has used, so ldgr won't open it."
        case .storeDamaged: return "The vault's data looks damaged."
        case .storeMismatch: return "The vault's data doesn't belong to its key file."
        case .storeNeedsRepair: return "The vault must be repaired before it opens."
        case .storeBusy: return "ldgr is open somewhere else. Close it there and try again."
        case .storeUnsafe: return "This build of ldgr can't open encrypted data safely."
        }
    }

    init(from ffiError: LdgrError) {
        switch ffiError {
        case .VaultLocked:
            self = .vaultLocked
        case .InvalidPassword:
            self = .invalidPassword
        case .CryptoError:
            self = .cryptoError(String(describing: ffiError))
        case .StorageError:
            self = .storageError(String(describing: ffiError))
        case .InvalidInput:
            self = .invalidInput(String(describing: ffiError))
        case .NotFound:
            self = .notFound(String(describing: ffiError))
        case .Conflict:
            self = .conflict(String(describing: ffiError))
        case .IoError:
            self = .ioError(String(describing: ffiError))
        case .Cancelled:
            self = .cancelled
        case .Internal:
            self = .internal
        case .StoreUnreadable:
            self = .storeUnreadable
        case .StoreTooNew:
            self = .storeTooNew
        case .RecoveryCodeTypo:
            self = .recoveryCodeTypo
        case .RecoveryCodeCheck:
            self = .recoveryCodeCheck
        case .RecoveryCodeNewerApp:
            self = .recoveryCodeNewerApp
        case .RecoveryCodeDoesntOpen:
            self = .recoveryCodeDoesntOpen
        case .RolledBack:
            self = .rolledBack
        case .StoreDamaged:
            self = .storeDamaged
        case .StoreMismatch:
            self = .storeMismatch
        case .StoreNeedsRepair:
            self = .storeNeedsRepair
        case .StoreBusy:
            self = .storeBusy
        case .StoreUnsafe:
            self = .storeUnsafe
        }
    }

    /// Map any error from the generated bindings. Anything other than a typed
    /// `LdgrError` (for example UniFFI's own internal error, whose message
    /// could carry details) becomes the payload-free ``internal``.
    static func from(_ error: any Error) -> LdgrClientError {
        if let ffi = error as? LdgrError {
            return LdgrClientError(from: ffi)
        }
        return .internal
    }
}

/// Run a generated-binding call, mapping its errors to ``LdgrClientError``.
func bridged<T>(_ body: () throws -> T) throws(LdgrClientError) -> T {
    do {
        return try body()
    } catch {
        throw LdgrClientError.from(error)
    }
}

/// Exact decimal amounts (release-alpha N-08).
public enum LdgrAmount {
    /// Normalize an amount to the canonical exact text the vault stores:
    /// `-?DIGITS(.DIGITS)?`, at most 28 decimal places, never rounded
    /// (`007.50` → `7.50`). Parsing lives in Rust; locale-aware entry is the
    /// caller's job.
    ///
    /// - Throws: ``LdgrClientError/invalidInput(_:)`` for anything else
    ///   (`1e3`, `+5`, `.5`, `1,000`, or more precision than can be stored).
    public static func normalize(_ text: String) throws(LdgrClientError) -> String {
        try bridged { try normalizeAmount(amount: text) }
    }

    /// Exact amount text as shown (R-11, spec 006): rounded half away from
    /// zero to `decimalPlaces` when given (a commodity's display precision),
    /// else every stored decimal; grouped and separated as `format` says; the
    /// true minus (U+2212) for negatives. Display only: the stored amount is
    /// unchanged. Falls back to ``NumberFormat/canonical`` if `format`'s
    /// separators can't be told apart. `nil` if `amount` isn't exact decimal
    /// text.
    public static func shown(_ amount: String, decimalPlaces: UInt32?, format: NumberFormat) -> String? {
        if let text = try? showAmount(amount: amount, decimalPlaces: decimalPlaces, format: format.ffi) {
            return text
        }
        guard format != .canonical else { return nil }
        return try? showAmount(amount: amount, decimalPlaces: decimalPlaces, format: NumberFormat.canonical.ffi)
    }

    /// Normalize an amount typed in `locale`'s format (`1.234,56` in German)
    /// to the canonical exact text the vault stores. Parsed in Rust, strictly:
    /// anything that could be misread (`12,5` in English) is rejected, with
    /// the expected format in the message, never guessed or rounded.
    public static func normalize(_ text: String, locale: Locale) throws(LdgrClientError) -> String {
        try bridged { try normalizeLocalizedAmount(amount: text, format: NumberFormat(locale: locale).ffi) }
    }

    /// Canonical amount text written with `locale`'s decimal separator, for
    /// editing (no grouping). `nil` if `amount` isn't canonical amount text.
    public static func localized(_ amount: String, locale: Locale) -> String? {
        try? localizeAmount(amount: amount, decimalSeparator: NumberFormat(locale: locale).decimalSeparator)
    }
}

/// How a region writes numbers (spec 006): read from the platform's number
/// formatter, so what's shown can be typed back. Build it once per locale
/// change, not per amount.
public struct NumberFormat: Sendable, Equatable {
    public let decimalSeparator: String
    /// `nil` when the region doesn't group digits.
    public let groupingSeparator: String?
    /// Digits in the group next to the decimal separator (3 in most regions).
    public let primaryGroup: UInt8
    /// Digits in each earlier group; 0 means the same as `primaryGroup`
    /// (2 in India: `12,34,567`).
    public let secondaryGroup: UInt8
    /// Group only from `primaryGroup` + this many digits (2 in Spain and
    /// Poland: `1234,50` but `12.345,50`).
    public let minimumGroupingDigits: UInt8

    public init(
        decimalSeparator: String, groupingSeparator: String?, primaryGroup: UInt8,
        secondaryGroup: UInt8, minimumGroupingDigits: UInt8 = 1
    ) {
        self.decimalSeparator = decimalSeparator
        self.groupingSeparator = groupingSeparator
        self.primaryGroup = primaryGroup
        self.secondaryGroup = secondaryGroup
        self.minimumGroupingDigits = minimumGroupingDigits
    }

    /// How `locale` writes numbers. The platform exposes no minimum grouping,
    /// so it's read from how 10^p and 10^(p+1) are written (p the primary
    /// group).
    public init(locale: Locale) {
        let formatter = NumberFormatter()
        formatter.locale = locale
        formatter.numberStyle = .decimal
        formatter.maximumFractionDigits = 0
        let grouping = formatter.usesGroupingSeparator ? formatter.groupingSeparator : nil
        let separator = grouping.flatMap { $0.isEmpty ? nil : $0 }
        let primary = UInt8(clamping: formatter.groupingSize)
        var minimum: UInt8 = 1
        if let separator, primary > 0, primary < 30 {
            let grouped = { (digits: Int) -> Bool in
                let n = NSDecimalNumber(mantissa: 1, exponent: Int16(digits), isNegative: false)
                return formatter.string(from: n)?.contains(separator) ?? false
            }
            minimum = grouped(Int(primary)) ? 1 : grouped(Int(primary) + 1) ? 2 : 3
        }
        self.init(
            decimalSeparator: formatter.decimalSeparator ?? ".",
            groupingSeparator: separator,
            primaryGroup: primary,
            secondaryGroup: UInt8(clamping: formatter.secondaryGroupingSize),
            minimumGroupingDigits: minimum
        )
    }

    /// `.` with no grouping: the stored text's own format.
    public static let canonical = NumberFormat(
        decimalSeparator: ".", groupingSeparator: nil, primaryGroup: 3, secondaryGroup: 0
    )

    var ffi: FfiNumberFormat {
        FfiNumberFormat(
            decimalSeparator: decimalSeparator,
            groupingSeparator: groupingSeparator,
            primaryGroup: primaryGroup,
            secondaryGroup: secondaryGroup,
            minimumGroupingDigits: minimumGroupingDigits
        )
    }
}

/// Whether postings balance, checked by the same Rust rules a save uses
/// (R-05): see ``LdgrPostings/check(_:)``.
public struct PostingsCheck: Sendable, Equatable {
    public struct Resolved: Sendable, Equatable {
        /// Exact amount text; `nil` when it can't be resolved.
        public let amount: String?
        public let commodity: String
        /// The amount was left out and is inferred from the others.
        public let inferred: Bool

        public init(amount: String?, commodity: String, inferred: Bool) {
            self.amount = amount
            self.commodity = commodity
            self.inferred = inferred
        }
    }

    /// The postings can be saved as they are.
    public let balanced: Bool
    /// One per posting, in order.
    public let postings: [Resolved]
    /// Per commodity, how far the postings are from balancing.
    public let residuals: [CommodityAmount]
    /// Why they can't be saved, in words (never with amounts).
    public let problem: String?
}

/// Checks on postings that need no vault.
public enum LdgrPostings {
    /// Resolve and total postings the way a save does. Amounts must be
    /// canonical text (see ``LdgrAmount/normalize(_:locale:)``).
    public static func check(_ postings: [NewPosting]) throws(LdgrClientError) -> PostingsCheck {
        let ffi = try bridged { try checkPostings(postings: LdgrClient.ffiPostings(postings)) }
        return PostingsCheck(
            balanced: ffi.balanced,
            postings: ffi.postings.map {
                .init(amount: $0.amount, commodity: $0.commodity, inferred: $0.inferred)
            },
            residuals: ffi.residuals.map { CommodityAmount(amount: $0.amount, commodity: $0.commodity) },
            problem: ffi.problem
        )
    }
}

/// A commodity symbol in use or defined (R-11).
public struct Commodity: Sendable, Identifiable, Equatable {
    public var id: String { symbol }
    public let symbol: String
    /// Defined commodities have a display precision and may have a name;
    /// amounts in an undefined one show as stored.
    public let isDefined: Bool
    public let name: String?
    public let decimalPlaces: UInt32?
    /// Pass to ``LdgrClient/updateCommodity(symbol:expectedVersion:name:decimalPlaces:session:)``.
    public let version: UInt64?
    public init(symbol: String, isDefined: Bool, name: String?, decimalPlaces: UInt32?, version: UInt64?) {
        self.symbol = symbol
        self.isDefined = isDefined
        self.name = name
        self.decimalPlaces = decimalPlaces
        self.version = version
    }
}

/// A manual price: one unit of ``commodity`` costs ``price`` of ``currency``
/// on ``date``.
public struct Price: Sendable, Identifiable, Equatable {
    public let id: String
    public let version: UInt64
    public let commodity: String
    public let currency: String
    /// Exact decimal text.
    public let price: String
    /// Civil `YYYY-MM-DD` date.
    public let date: String
}

extension Commodity: CustomStringConvertible, CustomDebugStringConvertible, CustomReflectable {
    public var description: String { "Commodity(…)" }
    public var debugDescription: String { description }
    public var customMirror: Mirror { Mirror(self, children: [:]) }
}

extension Price: CustomStringConvertible, CustomDebugStringConvertible, CustomReflectable {
    public var description: String { "Price(\(id))" }
    public var debugDescription: String { description }
    public var customMirror: Mirror { Mirror(self, children: ["id": id]) }
}

// MARK: - LdgrClient

/// The single owner of the vault's working store (release-alpha N-11).
///
/// An actor on its own serial executor: every store operation runs one at a
/// time, off the main actor and off Swift's cooperative pool, so blocking work
/// (Argon2 key derivation, SQL) never stalls the UI. Callers `await` each call.
/// The underlying handle never leaves the actor: CloudKit and file work receive
/// values (bytes, strings), never the store.
///
/// Locking is two-step so it never waits for work in flight: ``close()``
/// returns immediately — new calls are refused, running SQL is interrupted, and
/// queued unlocks are cancelled — and the actor drops the keys and connection
/// once the call in flight returns. A call that was running when the lock
/// arrived throws ``LdgrClientError/cancelled`` and commits nothing, unless it
/// had already committed. Unlock calls capture the lock generation when they
/// are made (before queueing), so an unlock requested before a lock never
/// completes after it.
public actor LdgrClient {
    private let vault: LdgrVault
    private let queue: DispatchSerialQueue

    public nonisolated var unownedExecutor: UnownedSerialExecutor {
        queue.asUnownedSerialExecutor()
    }

    /// Create a client pointing at the given vault directory.
    ///
    /// Does not open or create anything — call `createVault` or `unlock` next.
    public init(path: String) throws(LdgrClientError) {
        queue = DispatchSerialQueue(label: "com.kafkade.ldgr.store", qos: .userInitiated)
        vault = try bridged { try LdgrVault(path: path) }
    }

    // MARK: - Lock state (never waits)

    /// Whether the vault is unlocked and usable. False as soon as a lock is
    /// requested.
    public nonisolated var isUnlocked: Bool {
        vault.isUnlocked()
    }

    /// Lock the vault without waiting: refuses new calls, interrupts running
    /// SQL, cancels queued unlocks, then drops all in-memory keys and the
    /// connection once the call in flight returns. Safe from any context,
    /// including the main actor.
    public nonisolated func close() {
        let ticket = vault.requestLock()
        Task { await self.finishLock(ticket) }
    }

    /// Cancel a running ``exportLedger(_:session:)`` without queueing behind
    /// it; the export throws ``LdgrClientError/cancelled``. A no-op otherwise.
    public nonisolated func cancelExport() {
        vault.cancelExport()
    }

    /// Lock and wait until the keys and connection are dropped.
    public func closeAndWait() {
        vault.finishLock(ticket: vault.requestLock())
    }

    private func finishLock(_ ticket: UInt64) {
        vault.finishLock(ticket: ticket)
    }

    // MARK: - Create and unlock

    /// Start creating a vault (R-01). Checks the master-password policy in
    /// Rust (``LdgrPassphrase/check(_:vaultName:)``), derives the keys and
    /// returns the recovery code to show **once**. Nothing is written until
    /// ``confirmVaultCreation(attempt:recoveryCode:generation:)`` gets the code
    /// back; a lock or ``cancelVaultCreation()`` discards it.
    ///
    /// - Throws: ``LdgrClientError/invalidInput(_:)`` for a weak password,
    ///   ``LdgrClientError/conflict(_:)`` if a vault already exists.
    public nonisolated func beginVaultCreation(
        password: String, name: String
    ) async throws(LdgrClientError) -> PendingVault {
        try await beginVaultCreation(password: password, name: name, generation: vault.lockGeneration())
    }

    /// ``beginVaultCreation(password:name:)`` bound to a lock generation read
    /// earlier: a lock since then cancels it.
    public nonisolated func beginVaultCreation(
        password: String, name: String, generation: UInt64
    ) async throws(LdgrClientError) -> PendingVault {
        let pending = try await performVault { vault in
            try vault.beginVaultCreation(password: password, name: name, generation: generation)
        }
        return PendingVault(attempt: pending.attempt, recoveryCode: pending.recoveryCode, generation: generation)
    }

    /// Finish creating the vault with the recovery code as the person typed
    /// it back (case, spaces and dashes don't matter). A typo throws
    /// ``LdgrClientError/recoveryCodeTypo``, the wrong length
    /// ``LdgrClientError/recoveryCodeCheck`` and another code
    /// ``LdgrClientError/recoveryCodeDoesntOpen``; each can be retried. A
    /// discarded attempt throws ``LdgrClientError/cancelled``. On success the
    /// vault is written and unlocked, unless a lock arrived after it was
    /// written, in which case it exists but is locked (check ``isUnlocked``).
    @discardableResult
    public nonisolated func confirmVaultCreation(
        attempt: UInt64, recoveryCode: String, generation: UInt64
    ) async throws(LdgrClientError) -> Unlocked {
        try await performVault { vault in
            Unlocked(try vault.confirmVaultCreation(
                attempt: attempt, recoveryCode: recoveryCode, generation: generation
            ))
        }
    }

    /// ``confirmVaultCreation(attempt:recoveryCode:generation:)`` for `pending`.
    @discardableResult
    public nonisolated func confirmVaultCreation(
        _ pending: PendingVault, recoveryCode: String
    ) async throws(LdgrClientError) -> Unlocked {
        try await confirmVaultCreation(
            attempt: pending.attempt, recoveryCode: recoveryCode, generation: pending.generation
        )
    }

    /// Discard a vault being created (nothing was written). Never waits.
    public nonisolated func cancelVaultCreation() {
        vault.cancelVaultCreation()
    }

    /// What's in the vault directory (R-03), read without a key. Advisory:
    /// unlocking re-checks, and nothing is removed except by ``resetVault()``.
    public nonisolated func storeState() async throws(LdgrClientError) -> StoreState {
        try await performVault { StoreState(try $0.storeState()) }
    }

    /// Why the store is ``StoreState/unsupported``; `nil` otherwise.
    public nonisolated func unsupportedReason() async throws(LdgrClientError) -> UnsupportedReason? {
        try await performVault { $0.unsupportedReason().map(UnsupportedReason.init) }
    }

    /// Delete the vault in this directory, whatever its state (R-03's explicit
    /// reset), including an earlier build's vault files. Refused while it is
    /// unlocked here or open elsewhere. Returns the state afterwards.
    public nonisolated func resetVault() async throws(LdgrClientError) -> StoreState {
        try await performVault { StoreState(try $0.resetVault()) }
    }

    /// The current lock generation. Read it **before** any prompt or delay
    /// that precedes an unlock and pass it to the unlock: a lock in between
    /// then cancels the unlock instead of reopening the vault behind a locked
    /// screen.
    public nonisolated var lockGeneration: UInt64 { vault.lockGeneration() }

    /// Unlock with the master password (research R4). Pass the Keychain's
    /// remembered revision and save the returned one. `allowRepair` is false
    /// on the first try; after ``LdgrClientError/storeNeedsRepair`` ask the
    /// person, then try again with `true`.
    ///
    /// - Throws: ``LdgrClientError/invalidPassword`` (K1–K4),
    ///   ``LdgrClientError/rolledBack`` (K5), and the store errors.
    @discardableResult
    public nonisolated func unlock(
        password: String,
        remembered: RememberedRevision? = nil,
        allowRepair: Bool = false,
        generation: UInt64? = nil
    ) async throws(LdgrClientError) -> Unlocked {
        let generation = generation ?? vault.lockGeneration()
        let remembered = remembered?.ffi
        return try await performVault { vault in
            Unlocked(try vault.unlockWithPassword(
                password: password, remembered: remembered, allowRepair: allowRepair, generation: generation
            ))
        }
    }

    /// Unlock with the recovery code (research R4, R6). The session is
    /// *recovered*: ledger calls throw ``LdgrClientError/vaultLocked`` until
    /// ``setPasswordAfterRecovery(_:)`` succeeds (``Unlocked/mustSetPassword``).
    ///
    /// - Throws: ``LdgrClientError/recoveryCodeTypo`` (C1),
    ///   ``LdgrClientError/recoveryCodeCheck`` (C2),
    ///   ``LdgrClientError/recoveryCodeNewerApp`` (C3),
    ///   ``LdgrClientError/recoveryCodeDoesntOpen`` (C4, C8), and as the
    ///   password unlock.
    @discardableResult
    public nonisolated func unlock(
        recoveryCode: String,
        remembered: RememberedRevision? = nil,
        allowRepair: Bool = false,
        generation: UInt64? = nil
    ) async throws(LdgrClientError) -> Unlocked {
        let generation = generation ?? vault.lockGeneration()
        let remembered = remembered?.ffi
        return try await performVault { vault in
            Unlocked(try vault.unlockWithRecoveryCode(
                code: recoveryCode, remembered: remembered, allowRepair: allowRepair, generation: generation
            ))
        }
    }

    /// Unlock with the vault key from the device-only biometric Keychain item.
    /// Never raises the remembered revision. A stale key throws
    /// ``LdgrClientError/invalidPassword``: delete the item, turn device
    /// unlock off and ask for the password.
    @discardableResult
    public nonisolated func unlock(
        vaultKey: Data,
        remembered: RememberedRevision? = nil,
        allowRepair: Bool = false,
        generation: UInt64? = nil
    ) async throws(LdgrClientError) -> Unlocked {
        let generation = generation ?? vault.lockGeneration()
        let remembered = remembered?.ffi
        return try await performVault { vault in
            Unlocked(try vault.unlockWithVaultKey(
                key: vaultKey, remembered: remembered, allowRepair: allowRepair, generation: generation
            ))
        }
    }

    /// Run a vault call that needs no open session on the store's executor.
    private func performVault<T: Sendable>(
        _ body: @Sendable (LdgrVault) throws -> T
    ) throws(LdgrClientError) -> T {
        try bridged { try body(vault) }
    }

    // MARK: - Keys and changes (research R6)

    /// The vault key (32 bytes), for the device-only biometric Keychain item
    /// only. It grants full access: keep it no longer than it takes to store.
    public nonisolated func exportVaultKey() async throws(LdgrClientError) -> Data {
        try await submit { try $0.exportVaultKey() }
    }

    /// The library id (16 bytes, not secret), for naming the Keychain items.
    /// Read from the key header without a key, so it works while locked.
    ///
    /// - Throws: ``LdgrClientError/notFound(_:)`` when there is no vault.
    public nonisolated func libraryID() async throws(LdgrClientError) -> Data {
        try await performVault { try $0.libraryId() }
    }

    /// Set a new master password after a recovery-code unlock; then the
    /// ledger opens. Returns the remembered revision to save.
    ///
    /// - Throws: ``LdgrClientError/invalidInput(_:)`` for a weak password.
    public nonisolated func setPasswordAfterRecovery(
        _ newPassword: String
    ) async throws(LdgrClientError) -> RememberedRevision {
        try await submit { RememberedRevision(try $0.setPasswordAfterRecovery(newPassword: newPassword)) }
    }

    /// Change the master password. Only the password slot changes: the
    /// recovery code and the vault key (device unlock) keep working.
    ///
    /// - Throws: ``LdgrClientError/invalidPassword`` for a wrong current
    ///   password, ``LdgrClientError/invalidInput(_:)`` for a weak new one.
    public nonisolated func changePassword(
        current: String, new: String
    ) async throws(LdgrClientError) -> RememberedRevision {
        try await submit { RememberedRevision(try $0.changePassword(current: current, newPassword: new)) }
    }

    /// Start making a new recovery code: checks the current password and
    /// returns the code to show once. Nothing is written until
    /// ``confirmNewRecoveryCode(attempt:recoveryCode:generation:)``; a lock or
    /// ``cancelNewRecoveryCode()`` discards it.
    public nonisolated func beginNewRecoveryCode(
        currentPassword: String, generation: UInt64
    ) async throws(LdgrClientError) -> PendingCode {
        let pending = try await submit {
            try $0.beginNewRecoveryCode(currentPassword: currentPassword, generation: generation)
        }
        return PendingCode(attempt: pending.attempt, recoveryCode: pending.recoveryCode, generation: generation)
    }

    /// Write the new recovery code once it's typed back (errors as in
    /// ``confirmVaultCreation(attempt:recoveryCode:generation:)``); the old
    /// code stops opening this vault. Returns the remembered revision to save.
    public nonisolated func confirmNewRecoveryCode(
        attempt: UInt64, recoveryCode: String, generation: UInt64
    ) async throws(LdgrClientError) -> RememberedRevision {
        try await submit {
            RememberedRevision(try $0.confirmNewRecoveryCode(
                attempt: attempt, recoveryCode: recoveryCode, generation: generation
            ))
        }
    }

    /// ``confirmNewRecoveryCode(attempt:recoveryCode:generation:)`` for `pending`.
    public nonisolated func confirmNewRecoveryCode(
        _ pending: PendingCode, recoveryCode: String
    ) async throws(LdgrClientError) -> RememberedRevision {
        try await confirmNewRecoveryCode(
            attempt: pending.attempt, recoveryCode: recoveryCode, generation: pending.generation
        )
    }

    /// Discard a new recovery code being made (nothing was written). Never
    /// waits for the store.
    public nonisolated func cancelNewRecoveryCode() async {
        vault.cancelNewRecoveryCode()
    }

    // MARK: - Session binding

    /// The unlocked session's identity, or `nil` when locked (or a lock was
    /// requested). Never waits. Compare before and after an `await` to tell
    /// whether a result still belongs to the session that is open now.
    public nonisolated var session: UInt64? {
        vault.currentSession()
    }

    /// Run `body` against the store in the session that is open now. It runs
    /// later, on the actor; if that session ended meanwhile (even if another
    /// started), it throws ``LdgrClientError/cancelled`` instead.
    /// With `session`, the call is bound to that session instead (a multi-step
    /// flow such as a sync cycle passes the one it started in).
    nonisolated func submit<T: Sendable>(
        session: UInt64? = nil,
        ticket: SyncTicket? = nil,
        _ body: @escaping @Sendable (LdgrVault) throws -> T
    ) async throws(LdgrClientError) -> T {
        guard let session = session ?? vault.currentSession() else { throw .vaultLocked }
        return try await run(in: session, ticket: ticket, body)
    }

    private func run<T: Sendable>(
        in session: UInt64,
        ticket: SyncTicket? = nil,
        _ body: @Sendable (LdgrVault) throws -> T
    ) throws(LdgrClientError) -> T {
        // On the actor nothing else can unlock; Rust refuses work if a lock
        // arrives after this check.
        guard vault.currentSession() == session, ticket?.isValid != false else { throw .cancelled }
        return try bridged { try body(vault) }
    }

    /// The vault name, run in `session` (tests: simulate a call submitted in
    /// an earlier session).
    nonisolated func vaultName(inSession session: UInt64) async throws(LdgrClientError) -> String {
        try await run(in: session) { try $0.vaultName() }
    }

    // MARK: - Ledger

    /// Get the vault name.
    public nonisolated func vaultName() async throws(LdgrClientError) -> String {
        try await submit { try $0.vaultName() }
    }

    /// The SQLCipher crypto provider of the open working store (diagnostic;
    /// `commoncrypto` in shipped Apple builds).
    public nonisolated func storageCipherProvider() async throws(LdgrClientError) -> String {
        try await submit { try $0.storageCipherProvider() }
    }

    /// Create a new account. Returns the account ID.
    public nonisolated func addAccount(
        name: String,
        type: AccountKind,
        commodity: String? = nil,
        session: UInt64? = nil
    ) async throws(LdgrClientError) -> String {
        try await submit(session: session) {
            try $0.addAccount(name: name, accountType: type.rawValue, commodity: commodity)
        }
    }

    /// List accounts. Archived accounts are left out unless `includeArchived`
    /// (needed to show names in history, not in pickers).
    public nonisolated func listAccounts(includeArchived: Bool = false) async throws(LdgrClientError) -> [Account] {
        try await submit { try Self.accounts($0, includeArchived: includeArchived) }
    }

    /// The account hierarchy with own and sub-account balances, depth first.
    /// Never fails on ledger data: see ``AccountNode/isIncomplete``.
    public nonisolated func accountTree(
        includeArchived: Bool = false, session: UInt64? = nil
    ) async throws(LdgrClientError) -> [AccountNode] {
        try await submit(session: session) { vault in
            try vault.accountTree(includeArchived: includeArchived).map { n in
                AccountNode(
                    name: n.name,
                    segment: n.segment,
                    depth: Int(n.depth),
                    accountId: n.accountId,
                    type: AccountKind(rawValue: n.accountType) ?? .asset,
                    isArchived: n.archived,
                    own: n.own.map { CommodityAmount(amount: $0.amount, commodity: $0.commodity) },
                    total: n.total.map { CommodityAmount(amount: $0.amount, commodity: $0.commodity) },
                    isOwnIncomplete: n.ownIncomplete,
                    isIncomplete: n.incomplete
                )
            }
        }
    }

    /// Rename an account. It keeps its identity, type and history; the name
    /// must start with its type's root (`Assets:`, `Liabilities:`, `Equity:`,
    /// `Income:` or `Expenses:`) and not match another account, ignoring case.
    public nonisolated func renameAccount(
        id: String, to newName: String, session: UInt64? = nil
    ) async throws(LdgrClientError) {
        try await submit(session: session) { try $0.renameAccount(id: id, newName: newName) }
    }

    /// Archive an account: hidden from pickers, refuses new postings, history kept.
    public nonisolated func archiveAccount(id: String, session: UInt64? = nil) async throws(LdgrClientError) {
        try await submit(session: session) { try $0.archiveAccount(id: id) }
    }

    /// Restore an archived account.
    public nonisolated func unarchiveAccount(id: String, session: UInt64? = nil) async throws(LdgrClientError) {
        try await submit(session: session) { try $0.unarchiveAccount(id: id) }
    }

    /// Record opening balances as one balanced transaction against
    /// `equityAccount` (an equity account's id or name; default
    /// `Equity:Opening Balances`, created if missing). Returns the transaction
    /// ID. All or nothing.
    // MARK: Commodities and prices

    /// Defined commodities plus every symbol used by a posting or price.
    public nonisolated func listCommodities(session: UInt64? = nil) async throws(LdgrClientError) -> [Commodity] {
        try await submit(session: session, Self.commodities)
    }

    /// Define a commodity with a display precision (0–28 decimal places).
    /// Returns its version. Throws ``LdgrClientError/conflict(_:)`` if it's
    /// already defined.
    public nonisolated func defineCommodity(
        symbol: String, name: String? = nil, decimalPlaces: UInt32, session: UInt64? = nil
    ) async throws(LdgrClientError) -> UInt64 {
        try await submit(session: session) {
            try $0.defineCommodity(symbol: symbol, name: name, decimalPlaces: decimalPlaces)
        }
    }

    /// Change a definition's name and precision; `expectedVersion` is the
    /// version you read. Returns the new version.
    public nonisolated func updateCommodity(
        symbol: String, expectedVersion: UInt64, name: String?, decimalPlaces: UInt32,
        session: UInt64? = nil
    ) async throws(LdgrClientError) -> UInt64 {
        try await submit(session: session) {
            try $0.updateCommodity(
                symbol: symbol, expectedVersion: expectedVersion, name: name, decimalPlaces: decimalPlaces
            )
        }
    }

    /// Delete a definition; amounts in the symbol then show as stored.
    public nonisolated func deleteCommodity(symbol: String, session: UInt64? = nil) async throws(LdgrClientError) {
        try await submit(session: session) { try $0.deleteCommodity(symbol: symbol) }
    }

    /// Manual prices (optionally for one commodity), newest first per pair.
    public nonisolated func listPrices(
        commodity: String? = nil, session: UInt64? = nil
    ) async throws(LdgrClientError) -> [Price] {
        try await submit(session: session) { vault in
            try vault.listPrices(commodity: commodity).map(Self.price)
        }
    }

    /// Add a manual price. `price` is exact positive decimal text and `date` a
    /// civil `YYYY-MM-DD` date. Throws ``LdgrClientError/conflict(_:)`` if the
    /// pair already has a price that day. Returns its id.
    public nonisolated func addPrice(
        commodity: String, currency: String, price: String, date: String, session: UInt64? = nil
    ) async throws(LdgrClientError) -> String {
        try await submit(session: session) {
            try $0.addPrice(commodity: commodity, currency: currency, price: price, date: date)
        }
    }

    /// Edit a price in place; `expectedVersion` is the version you read.
    /// Returns the new version.
    public nonisolated func updatePrice(
        id: String, expectedVersion: UInt64, commodity: String, currency: String, price: String,
        date: String, session: UInt64? = nil
    ) async throws(LdgrClientError) -> UInt64 {
        try await submit(session: session) {
            try $0.updatePrice(
                id: id, expectedVersion: expectedVersion, commodity: commodity, currency: currency,
                price: price, date: date
            )
        }
    }

    /// Delete a price.
    public nonisolated func deletePrice(id: String, session: UInt64? = nil) async throws(LdgrClientError) {
        try await submit(session: session) { try $0.deletePrice(id: id) }
    }

    @Sendable private static func commodities(_ vault: LdgrVault) throws -> [Commodity] {
        try vault.listCommodities().map {
            Commodity(
                symbol: $0.symbol, isDefined: $0.defined, name: $0.name,
                decimalPlaces: $0.decimalPlaces, version: $0.version
            )
        }
    }

    private static func price(_ p: FfiPrice) -> Price {
        Price(id: p.id, version: p.version, commodity: p.commodity, currency: p.currency, price: p.price, date: p.date)
    }

    public nonisolated func addOpeningBalances(
        date: String,
        balances: [OpeningBalance],
        equityAccount: String? = nil,
        session: UInt64? = nil
    ) async throws(LdgrClientError) -> String {
        try await submit(session: session) {
            try $0.addOpeningBalances(
                date: date,
                balances: balances.map {
                    FfiOpeningBalance(accountId: $0.accountId, amount: $0.amount, commodity: $0.commodity)
                },
                equityAccount: equityAccount
            )
        }
    }

    /// Add a new transaction. Returns the transaction ID.
    ///
    /// `date` is a civil `YYYY-MM-DD` date. Postings must balance per
    /// commodity (one amount may be left out to be inferred). Amounts must be
    /// exact decimal text (see ``LdgrAmount/normalize(_:)``); they are stored
    /// canonically and never rounded.
    public nonisolated func addTransaction(
        date: String,
        description: String,
        status: TransactionKind = .unmarked,
        postings: [NewPosting],
        note: String? = nil,
        tags: [TransactionTag] = [],
        session: UInt64? = nil
    ) async throws(LdgrClientError) -> String {
        try await submit(session: session) {
            try $0.addTransaction(
                date: date,
                description: description,
                status: status.rawValue,
                postings: Self.ffiPostings(postings),
                notes: Self.ffiNotes(note: note, tags: tags)
            )
        }
    }

    /// Edit transaction `id` in place: it keeps its id, note and tags, and its
    /// version moves on from `expectedVersion` (the ``Transaction/version``
    /// you read). Returns the new version. To change the note or tags, use
    /// ``updateTransaction(id:expectedVersion:date:description:status:postings:note:tags:session:)``.
    ///
    /// - Throws: ``LdgrClientError/conflict(_:)`` when the transaction changed
    ///   since it was read (nothing is written; reload and retry),
    ///   ``LdgrClientError/notFound(_:)`` when it was deleted.
    public nonisolated func updateTransaction(
        id: String,
        expectedVersion: UInt64,
        date: String,
        description: String,
        status: TransactionKind = .unmarked,
        postings: [NewPosting],
        session: UInt64? = nil
    ) async throws(LdgrClientError) -> UInt64 {
        try await submit(session: session) {
            try $0.updateTransaction(
                id: id,
                expectedVersion: expectedVersion,
                date: date,
                description: description,
                status: status.rawValue,
                postings: Self.ffiPostings(postings),
                notes: nil
            )
        }
    }

    /// Edit transaction `id` in place, replacing its note and tags (an empty
    /// note and no tags clear them). Otherwise as
    /// ``updateTransaction(id:expectedVersion:date:description:status:postings:session:)``.
    ///
    /// - Throws: ``LdgrClientError/invalidInput(_:)`` for a tag that isn't
    ///   valid or a note with a part that would read as a tag in hledger.
    public nonisolated func updateTransaction(
        id: String,
        expectedVersion: UInt64,
        date: String,
        description: String,
        status: TransactionKind = .unmarked,
        postings: [NewPosting],
        note: String?,
        tags: [TransactionTag],
        session: UInt64? = nil
    ) async throws(LdgrClientError) -> UInt64 {
        try await submit(session: session) {
            try $0.updateTransaction(
                id: id,
                expectedVersion: expectedVersion,
                date: date,
                description: description,
                status: status.rawValue,
                postings: Self.ffiPostings(postings),
                notes: Self.ffiNotes(note: note, tags: tags)
            )
        }
    }

    static func ffiNotes(note: String?, tags: [TransactionTag]) -> FfiTransactionNotes {
        FfiTransactionNotes(note: note, tags: tags.map { FfiTag(key: $0.key, value: $0.value) })
    }

    /// One transaction, or `nil` if it doesn't exist or was deleted.
    public nonisolated func transaction(id: String, session: UInt64? = nil) async throws(LdgrClientError) -> Transaction? {
        try await submit(session: session) { try $0.getTransaction(id: id).map(Self.transaction) }
    }

    /// A page of the register: see ``RegisterQuery`` and ``RegisterRow``.
    public nonisolated func register(
        _ query: RegisterQuery, session: UInt64? = nil
    ) async throws(LdgrClientError) -> RegisterPage {
        try await submit(session: session) { vault in
            let page = try vault.register(query: FfiRegisterQuery(
                accountIds: query.accountIds,
                includeSubaccounts: query.includeSubaccounts,
                beginDate: query.beginDate,
                endDate: query.endDate,
                statuses: query.statuses.map(\.rawValue),
                search: query.search,
                searchFormat: query.searchFormat?.ffi,
                offset: query.offset,
                limit: query.limit
            ))
            return RegisterPage(rows: page.rows.map(Self.registerRow), total: page.total)
        }
    }

    /// Import an hledger-journal document into the vault.
    ///
    /// Parses `source` (the supported hledger subset), creates any referenced
    /// accounts, and inserts each transaction — all or nothing, so a failed or
    /// cancelled import can simply be retried.
    ///
    /// - Throws: ``LdgrClientError/invalidInput(_:)`` with offending line
    ///   numbers when the journal cannot be parsed; nothing is written in that
    ///   case.
    public nonisolated func importJournal(
        source: String, session: UInt64? = nil
    ) async throws(LdgrClientError) -> ImportSummary {
        try await submit(session: session) { vault in
            let ffi = try vault.importJournal(source: source)
            return ImportSummary(
                accountsCreated: ffi.accountsCreated,
                transactionsImported: ffi.transactionsImported
            )
        }
    }

    /// List all transactions, newest first (by date, then creation order within
    /// a day). Amounts are canonical exact decimal text.
    public nonisolated func listTransactions() async throws(LdgrClientError) -> [Transaction] {
        try await submit(Self.transactions)
    }

    /// Delete transaction `id` if it's still at `expectedVersion` (the
    /// ``Transaction/version`` you read).
    ///
    /// - Throws: ``LdgrClientError/conflict(_:)`` when it changed since it was
    ///   read (nothing is deleted), ``LdgrClientError/notFound(_:)`` when it's
    ///   already gone.
    public nonisolated func deleteTransaction(
        id: String, expectedVersion: UInt64, session: UInt64? = nil
    ) async throws(LdgrClientError) {
        try await submit(session: session) {
            try $0.deleteTransaction(id: id, expectedVersion: expectedVersion)
        }
    }

    /// The balance sheet at `date` (civil `YYYY-MM-DD`, inclusive), optionally
    /// valued in `target` with the latest price on or before the date (R-10).
    public nonisolated func balanceSheet(
        date: String, target: String? = nil, session: UInt64? = nil
    ) async throws(LdgrClientError) -> BalanceSheet {
        try await submit(session: session) { vault in
            let r = try vault.balanceSheet(date: date, target: target)
            return BalanceSheet(
                date: r.date,
                target: r.target,
                assets: Self.section(r.assets),
                liabilities: Self.section(r.liabilities),
                equity: Self.section(r.equity),
                netIncomeNotClosed: Self.value(r.netIncomeNotClosed),
                netWorth: Self.value(r.netWorth),
                valuations: r.valuations.map(Self.valuation)
            )
        }
    }

    /// The income statement for `begin...end` (inclusive civil dates),
    /// optionally valued in `target` at `end` (R-10).
    public nonisolated func incomeStatement(
        begin: String, end: String, target: String? = nil, session: UInt64? = nil
    ) async throws(LdgrClientError) -> IncomeStatement {
        try await submit(session: session) { vault in
            let r = try vault.incomeStatement(beginDate: begin, endDate: end, target: target)
            return IncomeStatement(
                beginDate: r.beginDate,
                endDate: r.endDate,
                target: r.target,
                income: Self.section(r.income),
                expenses: Self.section(r.expenses),
                netIncome: Self.value(r.netIncome),
                valuations: r.valuations.map(Self.valuation)
            )
        }
    }

    /// Net worth at each interval end within `begin...end`, and at `end`.
    public nonisolated func netWorthSeries(
        begin: String, end: String, interval: ReportInterval = .month,
        target: String? = nil, session: UInt64? = nil
    ) async throws(LdgrClientError) -> NetWorthSeries {
        try await submit(session: session) { vault in
            let r = try vault.netWorthSeries(
                beginDate: begin, endDate: end, interval: interval.rawValue, target: target
            )
            return NetWorthSeries(
                beginDate: r.beginDate,
                endDate: r.endDate,
                interval: ReportInterval(rawValue: r.interval) ?? interval,
                target: r.target,
                points: r.points.map {
                    NetWorthPoint(
                        date: $0.date, value: Self.value($0.value),
                        valuations: $0.valuations.map(Self.valuation)
                    )
                }
            )
        }
    }

    /// The earliest transaction's date, for "All time" ranges.
    public nonisolated func firstTransactionDate(
        session: UInt64? = nil
    ) async throws(LdgrClientError) -> String? {
        try await submit(session: session) { try $0.firstTransactionDate() }
    }

    /// The Dashboard's figures at `today` (civil `YYYY-MM-DD`) from one
    /// snapshot (spec 008).
    public nonisolated func dashboard(
        today: String, session: UInt64? = nil
    ) async throws(LdgrClientError) -> Dashboard {
        try await submit(session: session) { vault in
            let r = try vault.dashboard(today: today)
            let day = { (d: FfiDashboardDay) in DashboardDay(date: d.date, balance: d.balance) }
            return Dashboard(
                today: r.today,
                monthBegin: r.monthBegin,
                monthEnd: r.monthEnd,
                netWorth: Self.value(r.netWorth),
                change: Self.value(r.change),
                month: r.month.map { m in
                    DashboardMonth(
                        accountId: m.accountId,
                        accountName: m.accountName,
                        commodity: m.commodity,
                        otherCommodities: m.otherCommodities,
                        opening: m.opening,
                        days: m.days.map(day),
                        lowest: m.lowest.map(day),
                        isIncomplete: m.incomplete
                    )
                },
                tiles: r.tiles.map {
                    DashboardTile(
                        accountId: $0.accountId,
                        name: $0.name,
                        type: AccountKind(rawValue: $0.accountType) ?? .asset,
                        balance: Self.value($0.balance)
                    )
                },
                recent: r.recent.map(Self.transaction),
                hasAccounts: r.hasAccounts
            )
        }
    }

    private static func value(_ v: FfiReportValue) -> ReportValue {
        ReportValue(
            amounts: v.amounts.map { CommodityAmount(amount: $0.amount, commodity: $0.commodity) },
            inexact: v.inexact,
            incomplete: v.incomplete,
            isIncompleteUnknown: v.incompleteUnknown,
            converted: v.converted,
            isConvertedInexact: v.convertedInexact,
            notConverted: v.notConverted.map { CommodityAmount(amount: $0.amount, commodity: $0.commodity) },
            isPartial: v.partial
        )
    }

    private static func section(_ s: FfiReportSection) -> ReportSection {
        ReportSection(
            kind: ReportSection.Kind(rawValue: s.kind) ?? .assets,
            lines: s.lines.map {
                ReportLine(
                    name: $0.name,
                    segment: $0.segment,
                    depth: Int($0.depth),
                    accountId: $0.accountId,
                    type: AccountKind(rawValue: $0.accountType) ?? .asset,
                    isArchived: $0.archived,
                    own: value($0.own),
                    total: value($0.total)
                )
            },
            total: value(s.total)
        )
    }

    private static func valuation(_ v: FfiValuation) -> Valuation {
        Valuation(commodity: v.commodity, target: v.target, price: v.price, priceDate: v.priceDate)
    }

    /// Name, accounts, commodities and transactions read in one call on the
    /// owner actor, so they describe the same state of the ledger.
    public nonisolated func snapshot() async throws(LdgrClientError) -> LedgerSnapshot {
        try await submit { vault in
            LedgerSnapshot(
                vaultName: try vault.vaultName(),
                accounts: try Self.accounts(vault, includeArchived: true),
                commodities: try Self.commodities(vault),
                transactions: try Self.transactions(vault)
            )
        }
    }

    static func ffiPostings(_ postings: [NewPosting]) -> [FfiNewPosting] {
        postings.map {
            FfiNewPosting(id: $0.id, accountId: $0.accountId, amount: $0.amount, commodity: $0.commodity)
        }
    }

    private static func accounts(_ vault: LdgrVault, includeArchived: Bool) throws -> [Account] {
        try vault.listAccounts(includeArchived: includeArchived).map { ffi in
            Account(
                id: ffi.id,
                name: ffi.name,
                type: AccountKind(rawValue: ffi.accountType) ?? .asset,
                commodity: ffi.commodity,
                isArchived: ffi.archived
            )
        }
    }

    @Sendable private static func transactions(_ vault: LdgrVault) throws -> [Transaction] {
        try vault.listTransactions().map(transaction)
    }

    private static func transaction(_ ffi: FfiTransaction) -> Transaction {
        Transaction(
            id: ffi.id,
            version: ffi.version,
            date: ffi.date,
            description: ffi.description,
            status: TransactionKind(rawValue: ffi.status) ?? .unmarked,
            postings: ffi.postings.map { p in
                Posting(id: p.id, accountId: p.accountId, amount: p.amount, commodity: p.commodity)
            },
            note: ffi.note,
            tags: ffi.tags.map { TransactionTag(key: $0.key, value: $0.value) }
        )
    }

    private static func registerRow(_ ffi: FfiRegisterRow) -> RegisterRow {
        let amount = { (a: FfiAmount) in CommodityAmount(amount: a.amount, commodity: a.commodity) }
        return RegisterRow(
            transactionId: ffi.transactionId,
            transactionVersion: ffi.transactionVersion,
            date: ffi.date,
            status: TransactionKind(rawValue: ffi.status) ?? .unmarked,
            description: ffi.description,
            postingId: ffi.postingId,
            accountId: ffi.accountId,
            counterpartAccountIds: ffi.counterpartAccountIds,
            amount: ffi.amount.map(amount),
            amountInferred: ffi.amountInferred,
            runningBalance: ffi.runningBalance.map(amount),
            accountBalance: ffi.accountBalance.map(amount),
            balanceIncomplete: ffi.balanceIncomplete
        )
    }

    // MARK: - Sync Operations

    /// Get current sync status.
    public nonisolated func syncStatus() async throws(LdgrClientError) -> SyncStatus {
        try await submit { vault in
            let ffi = try vault.syncStatus()
            return SyncStatus(
                pendingEventCount: ffi.pendingEventCount,
                unresolvedConflictCount: ffi.unresolvedConflictCount,
                lastSyncAt: ffi.lastSyncAt,
                deviceId: ffi.deviceId
            )
        }
    }

    /// Get all pending (un-synced) events.
    public nonisolated func pendingSyncEvents() async throws(LdgrClientError) -> [SyncEvent] {
        try await submit { vault in
            try vault.pendingSyncEvents().map { ffi in
                SyncEvent(
                    id: ffi.id,
                    deviceId: ffi.deviceId,
                    entityType: ffi.entityType,
                    entityId: ffi.entityId,
                    operation: ffi.operation,
                    lamportClock: ffi.lamportClock,
                    synced: ffi.synced
                )
            }
        }
    }

    /// Mark events as synced after successful push.
    public nonisolated func markEventsSynced(
        eventIds: [String],
        session: UInt64? = nil,
        ticket: SyncTicket? = nil
    ) async throws(LdgrClientError) {
        try await submit(session: session, ticket: ticket) { try $0.markEventsSynced(eventIds: eventIds) }
    }

    /// Get all unresolved sync conflicts.
    public nonisolated func listConflicts() async throws(LdgrClientError) -> [SyncConflict] {
        try await submit { vault in
            try vault.listConflicts().map { ffi in
                SyncConflict(
                    id: ffi.id,
                    entityType: ffi.entityType,
                    entityId: ffi.entityId,
                    localPayload: ffi.localPayload,
                    remotePayload: ffi.remotePayload,
                    detectedAt: ffi.detectedAt
                )
            }
        }
    }

    /// Resolve a sync conflict.
    public nonisolated func resolveConflict(id: String, resolution: ConflictResolution) async throws(LdgrClientError) {
        try await submit { try $0.resolveConflict(conflictId: id, resolution: resolution.rawValue) }
    }

    // Dormant self-hosted server sync (ADR-012 D-11): only with LDGR_SERVER_SYNC.
    #if LDGR_SERVER_SYNC
    /// Compose all currently-pending sync events into one encrypted batch blob.
    ///
    /// Returns `nil` when there are no pending events. Does **not** mark events
    /// synced — upload the ``ExportedBatch/ciphertext`` first, then call
    /// ``markEventsSynced(eventIds:)`` with ``ExportedBatch/eventIds``.
    public nonisolated func exportPendingBatch(
        session: UInt64? = nil,
        ticket: SyncTicket? = nil
    ) async throws(LdgrClientError) -> ExportedBatch? {
        try await submit(session: session, ticket: ticket) { vault in
            guard let ffi = try vault.exportPendingBatch() else { return nil }
            return ExportedBatch(
                batchId: ffi.batchId,
                deviceId: ffi.deviceId,
                ciphertext: Data(ffi.ciphertext),
                eventIds: ffi.eventIds
            )
        }
    }

    /// Apply a downloaded encrypted batch blob against local state.
    ///
    /// Decrypts, three-way merges, applies cleanly-merged events, and persists
    /// any conflicts for review (retrievable via ``listConflicts()``). Returns
    /// the applied / conflict / skipped counts. Idempotent.
    public nonisolated func ingestBatch(
        ciphertext: Data,
        session: UInt64? = nil,
        ticket: SyncTicket? = nil
    ) async throws(LdgrClientError) -> IngestOutcome {
        try await submit(session: session, ticket: ticket) { vault in
            let ffi = try vault.ingestBatch(ciphertext: [UInt8](ciphertext))
            return IngestOutcome(applied: ffi.applied, conflicts: ffi.conflicts, skipped: ffi.skipped)
        }
    }

    /// The **vault's** Argon2id salt and parameters, for the dormant
    /// server-sync layer only.
    public nonisolated func kdfParams() async throws(LdgrClientError) -> KdfParams {
        try await submit { vault in
            let p = try vault.kdfParams()
            return KdfParams(
                salt: Data(p.salt),
                memoryCostKib: p.memoryCostKib,
                iterations: p.iterations,
                parallelism: p.parallelism
            )
        }
    }
    #endif
}

#if LDGR_SERVER_SYNC
/// An Argon2id salt and parameters.
///
/// Returned by ``LdgrClient/kdfParams()`` for the **vault's** key derivation.
/// The dormant server-sync layer (`LDGR_SERVER_SYNC`) also uses it for the
/// account-scoped two-secret KDF (ADR-008 + #296), which is decoupled from any
/// vault.
public struct KdfParams: Sendable {
    public let salt: Data
    public let memoryCostKib: UInt32
    public let iterations: UInt32
    public let parallelism: UInt32

    public init(salt: Data, memoryCostKib: UInt32, iterations: UInt32, parallelism: UInt32) {
        self.salt = salt
        self.memoryCostKib = memoryCostKib
        self.iterations = iterations
        self.parallelism = parallelism
    }
}
#endif
