import SwiftUI
import LdgrSwift

/// Adaptive navigation: TabView on iPhone, NavigationSplitView on iPad.
///
/// All tabs share a single `VaultDataStore` so mutations in one tab
/// are immediately visible in others.
struct MainTabView: View {
    @Bindable var appState: AppState
    let client: LdgrClient
    @State private var store = VaultDataStore()
    @State private var dashboard = DashboardModel()
    @State private var syncManager = SyncManager()
    @State private var selectedTab: Tab = .dashboard
    /// Set by the Dashboard's empty state: Accounts opens its add form.
    @State private var addAccountRequest = false
    @State private var showSettings = false
    @State private var exporting = false
    @State private var exportAfterSettings = false
    @Environment(\.horizontalSizeClass) private var sizeClass

    enum Tab: String, CaseIterable, Identifiable {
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
        Group {
            if sizeClass == .regular {
                iPadLayout
            } else {
                iPhoneLayout
            }
        }
        .amountFormatting(store.displayPrecisions)
        // Export is presented from here once Settings has closed
        // (`contracts/export-ui.md`), not stacked on the Settings sheet.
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
        .exportFlow(isPresented: $exporting, client: client, store: store)
        .task {
            await store.reload(client: client)
            await syncManager.configure(client: client)
            await syncManager.refreshStatus(client: client)
        }
    }

    // MARK: - iPhone Layout (Tab Bar)

    private var iPhoneLayout: some View {
        TabView(selection: $selectedTab) {
            ForEach(Tab.allCases) { tab in
                NavigationStack {
                    tabContent(for: tab)
                        .toolbar {
                            ToolbarItem(placement: .platformLeading) {
                                lockButton
                            }
                            ToolbarItem(placement: .platformTrailing) {
                                HStack(spacing: 12) {
                                    #if LDGR_SERVER_SYNC
                                    SyncStatusIndicator(syncManager: syncManager)
                                    #endif
                                    settingsButton
                                }
                            }
                        }
                }
                .tabItem {
                    Label(tab.rawValue, systemImage: tab.icon)
                }
                .tag(tab)
            }
        }
    }

    // MARK: - iPad Layout (Sidebar + Detail)

    private var iPadLayout: some View {
        NavigationSplitView {
            sidebar
        } detail: {
            NavigationStack {
                tabContent(for: selectedTab)
            }
        }
    }

    /// `List` single-selection uses an optional binding on iOS; bridge our
    /// non-optional `selectedTab` so the sidebar compiles on iOS and macOS.
    private var sidebarSelection: Binding<Tab?> {
        Binding(
            get: { selectedTab },
            set: { if let newValue = $0 { selectedTab = newValue } }
        )
    }

    private var sidebar: some View {
        List(Tab.allCases, selection: sidebarSelection) { tab in
            Label(tab.rawValue, systemImage: tab.icon)
                .tag(tab)
        }
        .navigationTitle(store.vaultName.isEmpty ? "ldgr" : store.vaultName)
        .toolbar {
            ToolbarItem(placement: .platformBottomBar) {
                HStack {
                    lockButton
                    Spacer()
                    #if LDGR_SERVER_SYNC
                    SyncStatusIndicator(syncManager: syncManager)
                    #endif
                    settingsButton
                }
            }
        }
    }

    // MARK: - Tab Content

    @ViewBuilder
    private func tabContent(for tab: Tab) -> some View {
        switch tab {
        case .dashboard:
            DashboardView(store: store, client: client, model: dashboard, actions: dashboardActions)
        case .reports:
            ReportsView(store: store, client: client)
        case .transactions:
            TransactionListView(store: store, client: client)
        case .accounts:
            AccountListView(store: store, client: client, addRequest: $addAccountRequest)
        }
    }

    /// The Dashboard opens other tabs; it opens transactions itself (spec 008).
    private var dashboardActions: DashboardActions {
        DashboardActions(
            showTransactions: { selectedTab = .transactions },
            openAccounts: { add in
                addAccountRequest = add
                selectedTab = .accounts
            }
        )
    }

    // MARK: - Shared Toolbar Buttons

    private var lockButton: some View {
        Button {
            appState.lock(client: client)
        } label: {
            Image(systemName: "lock")
        }
    }

    private var settingsButton: some View {
        Button {
            showSettings = true
        } label: {
            Image(systemName: "gearshape")
        }
        .accessibilityLabel("Settings")
        .accessibilityIdentifier("toolbar.settings")
    }
}
