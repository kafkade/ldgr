import SwiftUI
import LdgrSwift

/// The account hierarchy with balances (R-04, R-06). Parents show the total of
/// their sub-accounts; implicit parents (a name prefix with no account) only
/// group. Opening an account shows its register.
struct AccountListView: View {
    let store: VaultDataStore
    let client: LdgrClient
    /// Set to open the new-account form (the Dashboard's empty state, spec
    /// 008); reset once applied.
    var addRequest: Binding<Bool>?

    @State private var tree = AccountTreeModel()
    @State private var collapsed: Set<String> = []
    @State private var sheet: AccountSheet?
    @State private var actionError: String?
    @State private var showCommodities = false
    @Environment(\.displayPrecisions) private var precisions

    #if os(macOS)
    @State private var width: CGFloat = 0
    #endif

    var body: some View {
        accounts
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
        .task(id: addRequest?.wrappedValue) {
            guard let addRequest, addRequest.wrappedValue else { return }
            addRequest.wrappedValue = false
            present(.create)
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

    // MARK: - Layout

    /// The visible rows, one group per account type (a card each, spec 005 D6).
    private var groups: [[AccountNode]] {
        var groups: [[AccountNode]] = []
        for node in tree.visibleNodes(collapsed: collapsed) {
            if node.depth == 0 || groups.isEmpty {
                groups.append([node])
            } else {
                groups[groups.count - 1].append(node)
            }
        }
        return groups
    }

    @ViewBuilder
    private var status: some View {
        if let message = tree.errorMessage {
            EmberMessage(message)
        }
    }

    #if os(iOS)
    private var accounts: some View {
        List {
            if tree.errorMessage != nil {
                Section { status }
            }
            if !tree.hasLoaded && tree.isLoading {
                ProgressView("Loading…")
                    .frame(maxWidth: .infinity)
            } else if tree.hasLoaded && tree.shownNodes.isEmpty {
                emptyState
            } else {
                let shown = tree.shownNodes
                ForEach(groups, id: \.first?.id) { group in
                    Section {
                        ForEach(group) { node in
                            row(node, hasChildren: tree.hasChildren(node, in: shown))
                        }
                    }
                }
            }
        }
        .ledgerGround()
    }
    #else
    /// Cards on the ground, in two columns when there's room (spec 005 D8).
    private var accounts: some View {
        ScrollView {
            VStack(alignment: .leading, spacing: 14) {
                status
                if !tree.hasLoaded && tree.isLoading {
                    ProgressView("Loading…")
                        .frame(maxWidth: .infinity)
                } else if tree.hasLoaded && tree.shownNodes.isEmpty {
                    emptyState
                } else {
                    let shown = tree.shownNodes
                    HStack(alignment: .top, spacing: 16) {
                        ForEach(Array(columns.enumerated()), id: \.offset) { _, column in
                            VStack(spacing: 14) {
                                ForEach(column, id: \.first?.id) { group in
                                    MacCard {
                                        ForEach(group) { node in
                                            row(node, hasChildren: tree.hasChildren(node, in: shown))
                                        }
                                    }
                                }
                            }
                            .frame(maxWidth: .infinity, alignment: .top)
                        }
                    }
                }
            }
            .padding(16)
        }
        .onGeometryChange(for: CGFloat.self) { $0.size.width } action: { width = $0 }
        .background(Color("LedgerGround"))
    }

    /// The groups in one column, or two balanced by rows when the window is
    /// at least 700 pt wide.
    private var columns: [[[AccountNode]]] {
        let groups = groups
        guard width >= 700, groups.count > 1 else { return [groups] }
        var columns: [[[AccountNode]]] = [[], []]
        var rows = [0, 0]
        for group in groups {
            let shorter = rows[0] <= rows[1] ? 0 : 1
            columns[shorter].append(group)
            rows[shorter] += group.count
        }
        return columns
    }
    #endif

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
                #if os(macOS)
                HStack(spacing: 8) {
                    rowLabel(node)
                    Image(systemName: "chevron.right")
                        .font(.footnote.weight(.semibold))
                        .foregroundStyle(.tertiary)
                        .accessibilityHidden(true)
                }
                .contentShape(Rectangle())
                #else
                rowLabel(node)
                #endif
            }
            #if os(macOS)
            .buttonStyle(.plain)
            #endif
            .contextMenu { actions(node, accountId: accountId) }
            #if os(iOS)
            .swipeActions(edge: .trailing) {
                if node.isArchived {
                    Button("Restore") { setArchived(accountId, false) }
                        .tint(Color("AccentFill"))
                } else {
                    Button("Archive") { setArchived(accountId, true) }
                        .tint(Color("LedgerMuted"))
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
                        .foregroundStyle(Color("LedgerMuted"))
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
                .foregroundStyle(Color("LedgerMuted"))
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

/// Balances per commodity, one per line, in ink with the true minus whatever
/// their sign (The Ink, Not Red Rule); an incomplete or unavailable balance
/// says so in words. An empty balance reads "0" only when it is complete.
/// `.secondary` is the muted form for running balances under a row.
struct BalanceText: View {
    enum Emphasis { case primary, secondary }

    let state: BalanceState
    var emphasis: Emphasis = .primary
    @Environment(\.displayPrecisions) private var precisions

    init(state: BalanceState, emphasis: Emphasis = .primary) {
        self.state = state
        self.emphasis = emphasis
    }

    init(amounts: [CommodityAmount], incomplete: Bool, emphasis: Emphasis = .primary) {
        state = BalanceState(amounts, incomplete: incomplete)
        self.emphasis = emphasis
    }

    var body: some View {
        VStack(alignment: .trailing, spacing: 2) {
            switch state {
            case .notLoaded:
                Text("—").foregroundStyle(Color("LedgerMuted"))
            case .available(let amounts, let partial):
                if amounts.isEmpty {
                    Text(partial ? "Unavailable" : "0")
                        .foregroundStyle(partial ? Color("LedgerMuted") : Color("LedgerInk"))
                }
                ForEach(amounts, id: \.self) { amount in
                    switch emphasis {
                    case .primary:
                        AmountText(amount: amount, precisions: precisions, mutedCommodity: true)
                    case .secondary:
                        Text(amount.shown(precisions))
                            .font(.footnote.monospacedDigit())
                            .foregroundStyle(Color("LedgerMuted"))
                    }
                }
                if partial && !amounts.isEmpty {
                    Text("Incomplete")
                        .font(.caption.weight(.semibold))
                        .foregroundStyle(Color("EmberText"))
                }
            }
        }
        .multilineTextAlignment(.trailing)
        .accessibilityElement(children: .ignore)
        .accessibilityLabel(state.spoken(precisions))
    }
}
