import LdgrSwift
import SwiftUI

/// Shared data store for vault contents, observed by all tabs.
///
/// Centralizes vault reads so mutations (add/delete transaction) can
/// trigger a single reload that updates every visible surface.
///
/// Every transaction is read only while a screen that lists them is shown
/// (``usesTransactions(store:client:)``): on a large ledger that read takes
/// a while on the client's serial actor, and reports opened at unlock would
/// queue behind it (N-09).
@MainActor
@Observable
final class VaultDataStore {
    private(set) var accounts: [Account] = []
    /// Defined and used commodities; drives display precision.
    private(set) var commodities: [Commodity] = []
    private(set) var displayPrecisions = DisplayPrecisions()
    /// Every transaction, once a screen that lists them has loaded them
    /// (``transactionsLoaded``); may be behind the ledger while no such
    /// screen is shown.
    private(set) var transactions: [Transaction] = []
    private(set) var vaultName: String = ""
    private(set) var isLoading = false
    /// Whether ``transactions`` has been read in this session.
    private(set) var transactionsLoaded = false
    /// Whether a read of every transaction is in flight.
    private(set) var isLoadingTransactions = false
    /// Whether ``transactions`` reflects the ledger now: read, current, and
    /// not being read again. A transaction missing from a list that isn't
    /// current may just not have been read yet.
    var transactionsAreCurrent: Bool {
        transactionsLoaded && transactionsCurrent && !isLoadingTransactions
    }
    var errorMessage: String?
    /// Bumped whenever the ledger may have changed (a committed write or a
    /// reload after the first), so screens with their own queries (register,
    /// account tree) fetch again. Writes bump it even if the reload that
    /// follows fails.
    private(set) var revision = 0

    private var reloaded = false
    private var loads = 0
    private var transactionLoads = 0
    /// Shown screens that list transactions.
    private var transactionUsers = 0
    /// Whether ``transactions`` reflects the latest reload.
    private var transactionsCurrent = false
    /// Load order, so an older result never replaces a newer one.
    private var lastLoad = 0
    private var appliedMetadata = 0
    private var appliedTransactions = 0

    /// Record that a write committed; call before ``reload(client:)``.
    func ledgerChanged() {
        revision += 1
    }

    /// Reload from the encrypted vault: name, accounts and commodities, and
    /// the transactions if a screen lists them (otherwise they're read when
    /// one appears).
    ///
    /// Reads run on the store's owner actor (off the main actor). A result
    /// that arrives after the vault was locked is discarded.
    func reload(client: LdgrClient) async {
        let refresh = reloaded
        reloaded = true
        transactionsCurrent = transactionUsers > 0
        await load(client: client, transactions: transactionUsers > 0)
        // The first load reads the ledger the screens already query.
        if refresh { revision += 1 }
    }

    /// A screen that lists transactions appeared: read them unless they're
    /// current.
    func beginUsingTransactions(client: LdgrClient) {
        transactionUsers += 1
        guard !transactionsCurrent else { return }
        transactionsCurrent = true
        // Set before the first frame so the screen shows "Loading…".
        isLoadingTransactions = true
        Task { await load(client: client, transactions: true) }
    }

    func endUsingTransactions() {
        transactionUsers = max(0, transactionUsers - 1)
    }

    private func load(client: LdgrClient, transactions withTransactions: Bool) async {
        lastLoad += 1
        let order = lastLoad
        loads += 1
        isLoading = true
        if withTransactions {
            transactionLoads += 1
            isLoadingTransactions = true
        }
        defer {
            loads -= 1
            isLoading = loads > 0
            if withTransactions {
                transactionLoads -= 1
                isLoadingTransactions = transactionLoads > 0
            }
        }

        do {
            let session = client.session
            let name: String
            let accounts: [Account]
            let commodities: [Commodity]
            var transactions: [Transaction]?
            if withTransactions {
                // One consistent read, so postings name known accounts.
                let snapshot = try await client.snapshot()
                (name, accounts, commodities) = (snapshot.vaultName, snapshot.accounts, snapshot.commodities)
                transactions = snapshot.transactions
            } else {
                name = try await client.vaultName()
                accounts = try await client.listAccounts(includeArchived: true)
                commodities = try await client.listCommodities(session: session)
            }
            // Discard a result from a session that has since ended.
            guard session != nil, client.session == session else { return }
            if order > appliedMetadata {
                appliedMetadata = order
                vaultName = name
                self.accounts = accounts
                self.commodities = commodities
                displayPrecisions = DisplayPrecisions(commodities)
            }
            if let transactions, order > appliedTransactions {
                appliedTransactions = order
                self.transactions = transactions
                transactionsLoaded = true
            }
            errorMessage = nil
        } catch LdgrClientError.cancelled, LdgrClientError.vaultLocked {
            // Locked while loading: nothing to show.
        } catch {
            if withTransactions { transactionsCurrent = false }
            errorMessage = error.localizedDescription
        }
    }

    // MARK: - Derived Data

    /// Account lookup by ID.
    func account(byId id: String) -> Account? {
        accounts.first { $0.id == id }
    }

    /// Account lookup by name.
    func account(byName name: String) -> Account? {
        accounts.first { $0.name == name }
    }

    /// Transactions newest first, in the vault's stable register order (date,
    /// then creation order within a day).
    var sortedTransactions: [Transaction] {
        transactions
    }

    /// Accounts that aren't archived (archived ones stay in ``accounts`` so
    /// history can show their names).
    var activeAccounts: [Account] {
        accounts.filter { !$0.isArchived }
    }

    /// Active accounts grouped by type.
    var accountsByType: [(type: AccountKind, accounts: [Account])] {
        let grouped = Dictionary(grouping: activeAccounts) { $0.type }
        let order: [AccountKind] = [.asset, .liability, .income, .expense, .equity]
        return order.compactMap { kind in
            guard let accts = grouped[kind], !accts.isEmpty else { return nil }
            return (type: kind, accounts: accts.sorted { $0.name < $1.name })
        }
    }
}

extension View {
    /// Keep ``VaultDataStore/transactions`` loaded while this view is shown.
    func usesTransactions(store: VaultDataStore, client: LdgrClient) -> some View {
        onAppear { store.beginUsingTransactions(client: client) }
            .onDisappear { store.endUsingTransactions() }
    }
}
