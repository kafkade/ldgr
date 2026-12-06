import SwiftUI
import LdgrSwift

/// The account hierarchy with balances (R-04, R-06). Parents show the total of
/// their sub-accounts; implicit parents (a name prefix with no account) only
/// group. Opening an account shows its register.
struct AccountListView: View {
    let store: VaultDataStore
    let client: LdgrClient

    @State private var tree = AccountTreeModel()
    @State private var collapsed: Set<String> = []
    @State private var sheet: AccountSheet?
    @State private var actionError: String?
    @State private var showCommodities = false
    @Environment(\.displayPrecisions) private var precisions

    var body: some View {
        List {
            if let message = tree.errorMessage {
                Section {
                    Label(message, systemImage: "exclamationmark.triangle")
                        .foregroundStyle(.red)
                }
            }
            if !tree.hasLoaded && tree.isLoading {
                ProgressView("Loading…")
                    .frame(maxWidth: .infinity)
            } else if tree.hasLoaded && tree.shownNodes.isEmpty {
                emptyState
            } else {
                let shown = tree.shownNodes
                ForEach(tree.visibleNodes(collapsed: collapsed)) { node in
                    row(node, hasChildren: tree.hasChildren(node, in: shown))
                }
            }
        }
        .navigationTitle("Accounts")
        .refreshable {
            await store.reload(client: client)
        }
        .toolbar {
            ToolbarItem(placement: .primaryAction) {
                Menu {
                    Button("New Account…", systemImage: "plus") { present(.create) }
                    Button("Opening Balances…", systemImage: "list.bullet.rectangle") {
                        present(.openingBalances)
                    }
                } label: {
                    Label("Add", systemImage: "plus")
                }
            }
            ToolbarItem(placement: .secondaryAction) {
                Button("Commodities & Prices", systemImage: "dollarsign.arrow.circlepath") {
                    showCommodities = true
                }
            }
            ToolbarItem(placement: .secondaryAction) {
                Toggle(isOn: $tree.showArchived) {
                    Label("Show Archived", systemImage: "archivebox")
                }
            }
        }
        // Reload when the ledger changes, the archive filter changes or a new
        // session starts; the load is bound to the session it started in.
        .task(id: "\(store.revision)|\(client.session.map(String.init) ?? "-")") {
            await tree.load(client: client, session: client.session)
        }
        .sheet(item: $sheet) { sheet in
            AccountSheetContent(sheet: sheet, client: client, store: store)
        }
        .navigationDestination(isPresented: $showCommodities) {
            CommoditiesView(store: store, client: client)
        }
        .alert("Couldn't Change Account", isPresented: Binding(
            get: { actionError != nil }, set: { if !$0 { actionError = nil } }
        )) {
            Button("OK") { actionError = nil }
        } message: {
            Text(actionError ?? "")
        }
    }

    // MARK: - Rows

    /// Disclosure and navigation are sibling controls, each with its own
    /// VoiceOver focus.
    private func row(_ node: AccountNode, hasChildren: Bool) -> some View {
        HStack(spacing: 4) {
            disclosure(node, hasChildren: hasChildren)
            rowContent(node)
        }
        .padding(.leading, CGFloat(node.depth) * 16)
    }

    @ViewBuilder
    private func disclosure(_ node: AccountNode, hasChildren: Bool) -> some View {
        let isCollapsed = collapsed.contains(node.name)
        if hasChildren {
            Button {
                if isCollapsed { collapsed.remove(node.name) } else { collapsed.insert(node.name) }
            } label: {
                Image(systemName: isCollapsed ? "chevron.right" : "chevron.down")
                    #if os(iOS)
                    .frame(width: 44, height: 44)
                    #else
                    .frame(width: 20, height: 20)
                    #endif
                    .contentShape(Rectangle())
            }
            .buttonStyle(.borderless)
            .accessibilityLabel(isCollapsed ? "Expand \(node.segment)" : "Collapse \(node.segment)")
        } else {
            Color.clear
                #if os(iOS)
                .frame(width: 44, height: 1)
                #else
                .frame(width: 20, height: 1)
                #endif
                .accessibilityHidden(true)
        }
    }

    @ViewBuilder
    private func rowContent(_ node: AccountNode) -> some View {
        if let accountId = node.accountId {
            NavigationLink {
                AccountRegisterView(
                    accountId: accountId, tree: tree, store: store, client: client
                )
            } label: {
                rowLabel(node)
            }
            .contextMenu { actions(node, accountId: accountId) }
            #if os(iOS)
            .swipeActions(edge: .trailing) {
                if node.isArchived {
                    Button("Restore") { setArchived(accountId, false) }
                        .tint(.blue)
                } else {
                    Button("Archive") { setArchived(accountId, true) }
                        .tint(.orange)
                }
                Button("Rename") { present(.rename(id: accountId, name: node.name)) }
            }
            #endif
            .accessibilityAction(named: "Rename") { present(.rename(id: accountId, name: node.name)) }
            .accessibilityAction(named: node.isArchived ? "Restore" : "Archive") {
                setArchived(accountId, !node.isArchived)
            }
        } else {
            rowLabel(node)
        }
    }

    @ViewBuilder
    private func actions(_ node: AccountNode, accountId: String) -> some View {
        Button("Rename…", systemImage: "pencil") {
            present(.rename(id: accountId, name: node.name))
        }
        if node.isArchived {
            Button("Restore", systemImage: "tray.and.arrow.up") { setArchived(accountId, false) }
        } else {
            Button("Archive", systemImage: "archivebox") { setArchived(accountId, true) }
        }
    }

    private func rowLabel(_ node: AccountNode) -> some View {
        HStack(alignment: .firstTextBaseline, spacing: 8) {
            VStack(alignment: .leading, spacing: 2) {
                Text(node.segment)
                    .font(node.depth == 0 ? .headline : .body)
                if node.isArchived {
                    Text("Archived")
                        .font(.caption)
                        .foregroundStyle(.secondary)
                }
            }
            Spacer(minLength: 12)
            BalanceText(state: BalanceState(node.total, incomplete: node.isIncomplete))
        }
        .accessibilityElement(children: .combine)
        .accessibilityLabel(accessibilityLabel(node))
        .accessibilityIdentifier("account.\(node.name)")
    }

    private func accessibilityLabel(_ node: AccountNode) -> String {
        var parts = [node.name]
        if node.accountId == nil { parts.append("group") }
        if node.isArchived { parts.append("archived") }
        parts.append("balance " + BalanceState(node.total, incomplete: node.isIncomplete).spoken(precisions))
        return parts.joined(separator: ", ")
    }

    private var emptyState: some View {
        VStack(spacing: 12) {
            Image(systemName: "building.columns")
                .font(.largeTitle)
                .foregroundStyle(.secondary)
                .accessibilityHidden(true)
            Text(tree.nodes.isEmpty ? "No Accounts" : "No Active Accounts")
                .font(.title3.weight(.semibold))
            if !tree.nodes.isEmpty {
                Button("Show Archived") { tree.showArchived = true }
            }
            Button("New Account…") { present(.create) }
        }
        .frame(maxWidth: .infinity)
        .padding(.vertical, 24)
    }

    // MARK: - Actions

    /// Open a sheet bound to the session open now.
    private func present(_ kind: AccountSheet.Kind) {
        guard let session = client.session else { return }
        sheet = AccountSheet(kind: kind, session: session)
    }

    private func setArchived(_ id: String, _ archived: Bool) {
        guard let session = client.session else { return }
        Task {
            do {
                if archived {
                    try await client.archiveAccount(id: id, session: session)
                } else {
                    try await client.unarchiveAccount(id: id, session: session)
                }
                store.ledgerChanged()
                await store.reload(client: client)
            } catch LdgrClientError.cancelled, LdgrClientError.vaultLocked {
                // Locked meanwhile: nothing changed.
            } catch {
                actionError = error.localizedDescription
            }
        }
    }
}

/// A sheet over the accounts screens, bound to the session it was opened in.
struct AccountSheet: Identifiable {
    enum Kind {
        case create
        case rename(id: String, name: String)
        case openingBalances
    }

    let kind: Kind
    let session: UInt64

    var id: String {
        switch kind {
        case .create: return "create"
        case .rename(let id, _): return "rename-\(id)"
        case .openingBalances: return "opening"
        }
    }
}

struct AccountSheetContent: View {
    let sheet: AccountSheet
    let client: LdgrClient
    let store: VaultDataStore

    var body: some View {
        switch sheet.kind {
        case .create:
            AccountFormView(client: client, store: store, mode: .create, session: sheet.session)
        case .rename(let id, let name):
            AccountFormView(
                client: client, store: store, mode: .rename(id: id, name: name), session: sheet.session
            )
        case .openingBalances:
            OpeningBalancesView(client: client, store: store, session: sheet.session)
        }
    }
}

/// Balances per commodity, one per line; the sign is written out, and an
/// incomplete or unavailable balance says so in text, not color alone. An
/// empty balance reads "0" only when it is complete.
struct BalanceText: View {
    let state: BalanceState
    @Environment(\.displayPrecisions) private var precisions

    init(state: BalanceState) {
        self.state = state
    }

    init(amounts: [CommodityAmount], incomplete: Bool) {
        state = BalanceState(amounts, incomplete: incomplete)
    }

    var body: some View {
        VStack(alignment: .trailing, spacing: 2) {
            switch state {
            case .notLoaded:
                Text("—").foregroundStyle(.secondary)
            case .available(let amounts, let partial):
                if amounts.isEmpty {
                    Text(partial ? "Unavailable" : "0")
                        .foregroundStyle(partial ? .secondary : .primary)
                }
                ForEach(amounts, id: \.self) {
                    Text($0.display(precisions))
                        .monospacedDigit()
                        .foregroundStyle($0.isNegative(precisions) ? .red : .primary)
                }
                if partial && !amounts.isEmpty {
                    Label("Incomplete", systemImage: "exclamationmark.triangle")
                        .font(.caption)
                        .foregroundStyle(.orange)
                }
            }
        }
        .multilineTextAlignment(.trailing)
        .accessibilityElement(children: .ignore)
        .accessibilityLabel(state.spoken(precisions))
    }
}
