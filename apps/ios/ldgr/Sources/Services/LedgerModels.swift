import Foundation
import SwiftUI
import LdgrSwift

// MARK: - Display helpers

/// Display precision (decimal places) per defined commodity symbol (R-11).
/// Amounts in other commodities show exactly as stored.
struct DisplayPrecisions: Equatable {
    var places: [String: UInt32] = [:]

    init(_ commodities: [Commodity] = []) {
        for c in commodities where c.isDefined {
            if let p = c.decimalPlaces { places[c.symbol] = p }
        }
    }

    /// The number as shown: rounded to the commodity's precision when it has
    /// one. Never changes what is stored.
    func number(_ amount: String, commodity: String) -> String {
        guard let p = places[commodity], let shown = LdgrAmount.display(amount, decimalPlaces: p) else {
            return amount
        }
        return shown
    }
}

extension EnvironmentValues {
    @Entry var displayPrecisions = DisplayPrecisions()
}

extension CommodityAmount {
    /// Text as shown, e.g. `-50.00 USD` (no commodity: just the number). The
    /// sign is always written out, so meaning never depends on color (N-10).
    func display(_ precisions: DisplayPrecisions) -> String {
        let number = precisions.number(amount, commodity: commodity)
        return commodity.isEmpty ? number : "\(number) \(commodity)"
    }

    /// Exact stored text, e.g. `-50.004 USD`.
    var display: String { display(DisplayPrecisions()) }

    /// As shown on screen: `display(_:)` with the true minus (U+2212), e.g.
    /// `−50.00 USD` (The True Minus Rule). Never changes the stored amount;
    /// `display` stays the exact text for spoken labels and tests.
    func shown(_ precisions: DisplayPrecisions) -> String {
        Self.trueMinus(display(precisions))
    }

    /// The number alone as shown, e.g. `−50.00`.
    func shownNumber(_ precisions: DisplayPrecisions) -> String {
        Self.trueMinus(precisions.number(amount, commodity: commodity))
    }

    /// A leading hyphen-minus as the true minus.
    static func trueMinus(_ text: String) -> String {
        text.hasPrefix("-") ? "\u{2212}" + text.dropFirst() : text
    }

    /// Negative as shown (an amount that rounds to zero isn't).
    func isNegative(_ precisions: DisplayPrecisions) -> Bool {
        precisions.number(amount, commodity: commodity).hasPrefix("-")
    }
}

/// How a balance reads: an empty list is zero only when it's complete.
enum BalanceState: Equatable {
    case notLoaded
    case available([CommodityAmount], partial: Bool)

    init(_ amounts: [CommodityAmount]?, incomplete: Bool) {
        guard let amounts else { self = .notLoaded; return }
        self = .available(amounts, partial: incomplete)
    }

    /// Spoken/plain form, e.g. "-5.00 USD, 2 EUR", "zero", "unavailable".
    func spoken(_ precisions: DisplayPrecisions = DisplayPrecisions()) -> String {
        switch self {
        case .notLoaded: return "not loaded"
        case .available(let amounts, let partial):
            if amounts.isEmpty { return partial ? "unavailable" : "zero" }
            let text = amounts.map { $0.display(precisions) }.joined(separator: ", ")
            return partial ? "\(text), incomplete" : text
        }
    }
}

extension TransactionKind {
    var label: String {
        switch self {
        case .cleared: return "Cleared"
        case .pending: return "Pending"
        case .unmarked: return "Unmarked"
        }
    }

    var symbol: String {
        switch self {
        case .cleared: return "checkmark.circle.fill"
        case .pending: return "clock.fill"
        case .unmarked: return "circle"
        }
    }
}

// MARK: - Account tree

/// The account hierarchy for the Accounts screen, read on its own (not through
/// the shared snapshot) and bound to the session it was read in. Archived
/// accounts are always loaded, so an open register finds its account; the
/// list hides them unless ``showArchived``.
@MainActor
@Observable
final class AccountTreeModel {
    private(set) var nodes: [AccountNode] = []
    private(set) var isLoading = false
    private(set) var hasLoaded = false
    var errorMessage: String?
    var showArchived = false
    private var request = 0

    /// Load the tree in `session` (captured when the load was started). A
    /// result from an older request or an ended session is dropped.
    func load(client: LdgrClient, session: UInt64?) async {
        request += 1
        let current = request
        guard let session else { return clear() }
        isLoading = true
        defer { if current == request { isLoading = false } }
        do {
            let nodes = try await client.accountTree(includeArchived: true, session: session)
            guard current == request, client.session == session else { return }
            self.nodes = nodes
            hasLoaded = true
            errorMessage = nil
        } catch LdgrClientError.cancelled, LdgrClientError.vaultLocked {
            if current == request { clear() }
        } catch {
            guard current == request, client.session == session else { return }
            errorMessage = error.localizedDescription
        }
    }

    func node(accountId: String) -> AccountNode? {
        nodes.first { $0.accountId == accountId }
    }

    /// Whether `node` has shown children (the next shown node is deeper).
    func hasChildren(_ node: AccountNode, in shown: [AccountNode]) -> Bool {
        guard let i = shown.firstIndex(of: node), i + 1 < shown.count else { return false }
        return shown[i + 1].depth > node.depth
    }

    /// Nodes shown with the archive filter: active accounts, archived ones when
    /// ``showArchived``, and any node on the path to a shown account.
    var shownNodes: [AccountNode] {
        if showArchived { return nodes }
        var keep: Set<String> = []
        for node in nodes where node.accountId != nil && !node.isArchived {
            // The account and every prefix of its name (its ancestors).
            let segments = node.name.split(separator: ":", omittingEmptySubsequences: false)
            for end in 1...segments.count {
                keep.insert(segments[..<end].joined(separator: ":"))
            }
        }
        return nodes.filter { keep.contains($0.name) }
    }

    /// Shown nodes not hidden inside a collapsed parent.
    func visibleNodes(collapsed: Set<String>) -> [AccountNode] {
        var out: [AccountNode] = []
        var hiddenBelow: Int?
        for node in shownNodes {
            if let depth = hiddenBelow {
                if node.depth > depth { continue }
                hiddenBelow = nil
            }
            out.append(node)
            if collapsed.contains(node.name) { hiddenBelow = node.depth }
        }
        return out
    }

    private func clear() {
        nodes = []
        hasLoaded = false
        isLoading = false
    }
}

// MARK: - Register

/// One account's register: a paged, filtered query run in the vault (R-06).
@MainActor
@Observable
final class RegisterModel {
    static let pageSize: UInt32 = 200

    let accountId: String
    private(set) var rows: [RegisterRow] = []
    private(set) var total: UInt64 = 0
    private(set) var isLoading = false
    private(set) var hasLoaded = false
    var errorMessage: String?

    // Filters (the view debounces changes to `search`).
    var includeSubaccounts = false
    var search = ""
    var statuses: Set<TransactionKind> = []
    var limitDates = false
    var beginDate = Date()
    var endDate = Date()

    private var request = 0
    private var session: UInt64?
    /// The query of the current results; appends page through it unchanged.
    private var activeQuery: RegisterQuery?

    init(accountId: String) {
        self.accountId = accountId
    }

    var canLoadMore: Bool { hasLoaded && UInt64(rows.count) < total && !isLoading }

    /// Identity of the current filters; a change starts a new query.
    var filterKey: String {
        let dates = limitDates
            ? "\(CivilDate.string(from: beginDate))…\(CivilDate.string(from: endDate))"
            : ""
        let kinds = statuses.map(\.rawValue).sorted().joined(separator: ",")
        return "\(includeSubaccounts)|\(search)|\(kinds)|\(dates)"
    }

    func query(offset: Int) -> RegisterQuery {
        let trimmed = search.trimmingCharacters(in: .whitespaces)
        var begin: String?
        var end: String?
        if limitDates {
            let (a, b) = (CivilDate.string(from: beginDate), CivilDate.string(from: endDate))
            (begin, end) = a <= b ? (a, b) : (b, a)
        }
        return RegisterQuery(
            accountIds: [accountId],
            includeSubaccounts: includeSubaccounts,
            beginDate: begin,
            endDate: end,
            statuses: TransactionKind.allCases.filter(statuses.contains),
            search: trimmed.isEmpty ? nil : trimmed,
            offset: UInt32(clamping: offset),
            limit: Self.pageSize
        )
    }

    /// Drop the current results at once (filters, ledger or session changed),
    /// so nothing in flight or appended later mixes old and new queries.
    func invalidate() {
        request += 1
        activeQuery = nil
        rows = []
        total = 0
        hasLoaded = false
        isLoading = false
        errorMessage = nil
    }

    /// Start over with the current filters, in `session` (captured when the
    /// change that triggered this happened).
    func reload(client: LdgrClient, session: UInt64?) async {
        invalidate()
        self.session = session
        let query = query(offset: 0)
        activeQuery = query
        await fetch(client: client, query: query, request: request)
    }

    /// Append the next page of the current query (one at a time; stops at
    /// `total`).
    func loadMore(client: LdgrClient) async {
        guard canLoadMore, var query = activeQuery else { return }
        query.offset = UInt32(clamping: rows.count)
        await fetch(client: client, query: query, request: request)
    }

    private func fetch(client: LdgrClient, query: RegisterQuery, request current: Int) async {
        guard let session else {
            rows = []
            hasLoaded = false
            return
        }
        isLoading = true
        defer { if current == request { isLoading = false } }
        do {
            let page = try await client.register(query, session: session)
            guard current == request, client.session == session else { return }
            let seen = Set(rows.map(\.postingId))
            rows += page.rows.filter { !seen.contains($0.postingId) }
            total = page.total
            hasLoaded = true
        } catch LdgrClientError.cancelled, LdgrClientError.vaultLocked {
            guard current == request else { return }
            rows = []
            hasLoaded = false
        } catch {
            guard current == request, client.session == session else { return }
            errorMessage = error.localizedDescription
        }
    }
}
