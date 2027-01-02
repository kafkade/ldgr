#if os(macOS)
import SwiftUI
import LdgrSwift

/// Native macOS navigation shell: a `NavigationSplitView` sidebar + detail
/// layout that replaces the iOS `TabView`. It reuses the shared
/// `VaultDataStore`, `SyncManager`, and section content views — only the
/// navigation chrome, menu commands, and keyboard shortcuts are macOS-specific.
struct MacRootView: View {
    @Bindable var appState: AppState
    let client: LdgrClient

    @State private var store = VaultDataStore()
    @State private var dashboard = DashboardModel()
    @State private var syncManager = SyncManager()
    @State private var selection: Section? = .dashboard
    /// Set by the Dashboard: Transactions focuses its search field, Accounts
    /// opens its add form (spec 008).
    @State private var searchTransactionsRequest = false
    @State private var addAccountRequest = false
    @State private var showNewTransaction = false
    /// The transaction inspector's edit survives switching sections.
    @State private var transactionInspector = TransactionInspectorModel()
    @State private var showSettings = false
    @State private var importingJournal = false
    @State private var importingStatement = false
    @State private var exporting = false
    @State private var exportAfterSettings = false

    /// Sidebar sections. Mirrors the iOS tabs so the view models and content
    /// views are shared verbatim.
    enum Section: String, CaseIterable, Identifiable {
        case dashboard = "Dashboard"
        case transactions = "Transactions"
        case accounts = "Accounts"
        case reports = "Reports"

        var id: String { rawValue }

        var icon: String {
            switch self {
            case .dashboard: return "chart.bar"
            case .reports: return "chart.bar.doc.horizontal"
            case .transactions: return "list.bullet.rectangle"
            case .accounts: return "building.columns.fill"
            }
        }
    }

    var body: some View {
        NavigationSplitView {
            sidebar
        } detail: {
            NavigationStack {
                detail(for: selection ?? .dashboard)
                    .toolbar { detailToolbar }
            }
        }
        .frame(minWidth: 820, minHeight: 520)
        .amountFormatting(store.displayPrecisions)
        .task {
            await store.reload(client: client)
            await syncManager.configure(client: client)
            await syncManager.refreshStatus(client: client)
        }
        .sheet(isPresented: $showNewTransaction) {
            TransactionFormView(client: client, store: store, editingTransaction: nil)
        }
        // Export is presented from the window, not from inside Settings (see
        // MainTabView).
        .sheet(isPresented: $showSettings, onDismiss: {
            if exportAfterSettings {
                exportAfterSettings = false
                exporting = true
            }
        }) {
            SettingsView(
                appState: appState, client: client, store: store, syncManager: syncManager,
                startExport: { exportAfterSettings = true }
            )
        }
        .statementImporter(isPresented: $importingStatement, client: client, store: store)
        .journalImporter(isPresented: $importingJournal, client: client, store: store)
        // Expose this window's actions to the macOS menu bar while it is key.
        .exportFlow(isPresented: $exporting, client: client, store: store)
        .focusedSceneValue(\.ldgrWindowActions, windowActions)
    }

    // MARK: - Sidebar

    private var sidebar: some View {
        List(Section.allCases, selection: $selection) { section in
            Label(section.rawValue, systemImage: section.icon)
                .tag(section)
                .accessibilityIdentifier("sidebar.\(section.rawValue.lowercased())")
        }
        .navigationSplitViewColumnWidth(min: 200, ideal: 220, max: 320)
        .navigationTitle(store.vaultName.isEmpty ? "ldgr" : store.vaultName)
        #if LDGR_SERVER_SYNC
        .safeAreaInset(edge: .bottom) {
            sidebarFooter
        }
        #endif
    }

    // Sync is dormant in the alpha (spec 005 D2): its footer and menu item
    // exist only in builds with the self-hosted server client.
    #if LDGR_SERVER_SYNC
    private var sidebarFooter: some View {
        HStack(spacing: 10) {
            SyncStatusIndicator(syncManager: syncManager)
            Text(syncFooterText)
                .font(.caption)
                .foregroundStyle(.secondary)
                .lineLimit(1)
            Spacer()
            Button {
                Task { await syncManager.sync(client: client) }
            } label: {
                Image(systemName: "arrow.triangle.2.circlepath")
            }
            .buttonStyle(.borderless)
            .disabled(syncManager.isSyncing || !syncManager.isServerConfigured)
            .help("Sync Now (⌘R)")
        }
        .padding(.horizontal, 12)
        .padding(.vertical, 8)
    }

    private var syncFooterText: String {
        if syncManager.isSyncing { return "Syncing…" }
        if !syncManager.isServerConfigured { return "Sync off" }
        guard let status = syncManager.status else { return "Not synced" }
        if status.unresolvedConflictCount > 0 {
            return "\(status.unresolvedConflictCount) conflicts"
        }
        if status.pendingEventCount > 0 {
            return "\(status.pendingEventCount) pending"
        }
        return "Up to date"
    }
    #endif

    // MARK: - Detail

    @ViewBuilder
    private func detail(for section: Section) -> some View {
        switch section {
        case .dashboard:
            DashboardView(store: store, client: client, model: dashboard, actions: dashboardActions)
        case .reports:
            ReportsView(store: store, client: client)
        case .transactions:
            TransactionListView(
                store: store, client: client, inspector: transactionInspector,
                searchRequest: $searchTransactionsRequest
            )
        case .accounts:
            AccountListView(store: store, client: client, addRequest: $addAccountRequest)
        }
    }

    @ToolbarContentBuilder
    private var detailToolbar: some ToolbarContent {
        ToolbarItem(placement: .primaryAction) {
            Button {
                showSettings = true
            } label: {
                Image(systemName: "gearshape")
            }
            .help("Settings")
            .accessibilityLabel("Settings")
            .accessibilityIdentifier("toolbar.settings")
        }
        ToolbarItem(placement: .primaryAction) {
            Button {
                lockVault()
            } label: {
                Image(systemName: "lock")
            }
            .help("Lock Vault (⌘L)")
        }
    }

    /// The Dashboard's links into the other sections (spec 008).
    private var dashboardActions: DashboardActions {
        DashboardActions(
            showTransactions: { selection = .transactions },
            openAccounts: { add in
                addAccountRequest = add
                selection = .accounts
            },
            openTransaction: { tx in
                selection = .transactions
                transactionInspector.select(tx.id, store: store, client: client, transaction: tx)
            },
            newTransaction: { showNewTransaction = true },
            searchTransactions: {
                searchTransactionsRequest = true
                selection = .transactions
            }
        )
    }

    // MARK: - Menu actions

    private var windowActions: LdgrWindowActions {
        LdgrWindowActions(
            newTransaction: { showNewTransaction = true },
            importStatement: { importingStatement = true },
            importJournal: { importingJournal = true },
            export: { exporting = true },
            lock: { lockVault() },
            sync: { Task { await syncManager.sync(client: client) } },
            canSync: !syncManager.isSyncing && syncManager.isServerConfigured
        )
    }

    private func lockVault() {
        appState.lock(client: client)
    }
}
#endif
