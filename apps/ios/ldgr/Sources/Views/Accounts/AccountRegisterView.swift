import SwiftUI
import LdgrSwift

/// One account's register (R-06): postings newest first with the running
/// balance per commodity, searchable by payee, description or amount, and
/// filterable by status, date range and sub-accounts. Pages load on demand.
struct AccountRegisterView: View {
    let accountId: String
    let tree: AccountTreeModel
    let store: VaultDataStore
    let client: LdgrClient

    @State private var model: RegisterModel
    @State private var editing: EditRequest?
    @State private var sheet: AccountSheet?
    @State private var message: String?
    @State private var hasQueried = false
    @Environment(\.displayPrecisions) private var precisions
    #if os(macOS)
    @State private var selection: Set<String> = []
    #endif

    /// `initialRange` opens the register on those dates, with sub-accounts
    /// when the report line's figure includes them (spec 001-reports, US6).
    init(
        accountId: String, tree: AccountTreeModel, store: VaultDataStore, client: LdgrClient,
        initialRange: (begin: Date, end: Date)? = nil, includeSubaccounts: Bool = true
    ) {
        self.accountId = accountId
        self.tree = tree
        self.store = store
        self.client = client
        let model = RegisterModel(accountId: accountId)
        if let initialRange {
            model.limitDates = true
            model.beginDate = initialRange.begin
            model.endDate = initialRange.end
            model.includeSubaccounts = includeSubaccounts
        }
        _model = State(initialValue: model)
    }

    private var node: AccountNode? { tree.node(accountId: accountId) }

    var body: some View {
        content
            .navigationTitle(node?.name ?? store.account(byId: accountId)?.name ?? "Register")
            #if os(iOS)
            .navigationBarTitleDisplayMode(.inline)
            #endif
            .searchable(text: $model.search, prompt: "Payee, description or amount")
            .autocorrectionDisabled()
            #if os(iOS)
            .textInputAutocapitalization(.never)
            #endif
            .toolbar { toolbar }
            // Requery when filters change (search debounced), the ledger
            // changes or a new session starts; bound to the session current
            // when the change happened.
            .task(id: "\(model.filterKey)|\(store.revision)|\(client.session.map(String.init) ?? "-")") {
                let session = client.session
                // Old results go at once; only the new first page is debounced.
                model.invalidate()
                if hasQueried {
                    try? await Task.sleep(for: .milliseconds(300))
                    if Task.isCancelled { return }
                }
                hasQueried = true
                await model.reload(client: client, session: session)
            }
            .sheet(item: $editing) { request in
                TransactionFormView(
                    client: client, store: store,
                    editingTransaction: request.transaction, session: request.session
                )
            }
            .sheet(item: $sheet) { sheet in
                AccountSheetContent(sheet: sheet, client: client, store: store)
            }
            .alert("ldgr", isPresented: Binding(
                get: { message != nil }, set: { if !$0 { message = nil } }
            )) {
                Button("OK") { message = nil }
            } message: {
                Text(message ?? "")
            }
    }

    // MARK: - Layouts

    @ViewBuilder
    private var content: some View {
        #if os(macOS)
        VStack(spacing: 0) {
            VStack(alignment: .leading, spacing: 8) {
                header
                if model.limitDates { dateRange }
                statusLine
            }
            .padding()
            Table(model.rows, selection: $selection) {
                TableColumn("Date") { Text($0.date).monospacedDigit() }
                    .width(min: 80, ideal: 90)
                TableColumn("Status") { row in
                    Label(row.status.label, systemImage: row.status.symbol)
                }
                .width(min: 90, ideal: 100)
                TableColumn("Description") { Text($0.description) }
                if model.includeSubaccounts {
                    TableColumn("Account") { Text(accountName($0.accountId)) }
                }
                TableColumn("Amount") { row in amountText(row) }
                    .width(min: 100, ideal: 130)
                TableColumn("Balance") { row in
                    BalanceText(amounts: row.runningBalance, incomplete: row.balanceIncomplete)
                }
                .width(min: 110, ideal: 150)
            }
            .contextMenu(forSelectionType: String.self) { ids in
                Button("Edit Transaction…") { edit(postingIds: ids) }
                    .disabled(ids.count != 1)
            } primaryAction: { ids in
                edit(postingIds: ids)
            }
            HStack {
                Text("Showing \(model.rows.count) of \(model.total)")
                    .foregroundStyle(.secondary)
                Spacer()
                Button("Load More") { Task { await model.loadMore(client: client) } }
                    .disabled(!model.canLoadMore)
            }
            .padding(8)
        }
        #else
        List {
            Section { header }
            if model.limitDates {
                Section("Dates") { dateRange }
            }
            Section {
                if model.rows.isEmpty {
                    statusLine
                } else {
                    ForEach(model.rows) { row in
                        Button { edit(postingIds: [row.postingId]) } label: { listRow(row) }
                            .buttonStyle(.plain)
                            .accessibilityHint("Opens the transaction for editing")
                            .onAppear {
                                if row.postingId == model.rows.last?.postingId {
                                    Task { await model.loadMore(client: client) }
                                }
                            }
                    }
                    if model.canLoadMore || model.isLoading || model.errorMessage != nil {
                        HStack {
                            statusLine
                            Spacer()
                            Button("Load More") { Task { await model.loadMore(client: client) } }
                                .disabled(!model.canLoadMore)
                        }
                    }
                }
            } header: {
                Text("Transactions (\(model.total))")
            }
        }
        .refreshable { await store.reload(client: client) }
        #endif
    }

    /// The account's balance now: its own, or with sub-accounts when they are
    /// included in the register.
    private var header: some View {
        HStack(alignment: .firstTextBaseline) {
            VStack(alignment: .leading, spacing: 4) {
                Text(model.includeSubaccounts ? "Balance with sub-accounts" : "Balance")
                    .font(.caption)
                    .foregroundStyle(.secondary)
                if node?.isArchived == true {
                    Text("Archived").font(.caption).foregroundStyle(.secondary)
                }
            }
            Spacer()
            BalanceText(state: headerBalance)
            .font(.title3.weight(.semibold))
        }
        .accessibilityElement(children: .combine)
        .accessibilityIdentifier("register.balance")
    }

    /// Own balance, or with sub-accounts when they're included; not loaded
    /// until the tree has this account.
    private var headerBalance: BalanceState {
        guard let node else { return .notLoaded }
        return model.includeSubaccounts
            ? BalanceState(node.total, incomplete: node.isIncomplete)
            : BalanceState(node.own, incomplete: node.isOwnIncomplete)
    }

    private var dateRange: some View {
        Group {
            DatePicker("From", selection: $model.beginDate, displayedComponents: .date)
            DatePicker("To", selection: $model.endDate, displayedComponents: .date)
        }
    }

    @ViewBuilder
    private var statusLine: some View {
        if let error = model.errorMessage {
            HStack {
                Label(error, systemImage: "exclamationmark.triangle").foregroundStyle(.red)
                Button("Retry") {
                    let session = client.session
                    Task { await model.reload(client: client, session: session) }
                }
            }
        } else if model.isLoading {
            ProgressView()
        } else if model.hasLoaded && model.rows.isEmpty {
            Text(hasFilters || !model.search.isEmpty
                 ? "No matching transactions" : "No transactions for this account")
                .foregroundStyle(.secondary)
        }
    }

    private func listRow(_ row: RegisterRow) -> some View {
        VStack(alignment: .leading, spacing: 4) {
            HStack(alignment: .firstTextBaseline) {
                Image(systemName: row.status.symbol)
                    .foregroundStyle(.secondary)
                    .accessibilityHidden(true)
                Text(row.description).font(.body.weight(.medium))
                Spacer()
                amountText(row)
            }
            HStack(alignment: .firstTextBaseline) {
                Text(row.date).monospacedDigit()
                if model.includeSubaccounts && row.accountId != accountId {
                    Text(accountName(row.accountId))
                }
                Spacer()
                Text("Balance")
                BalanceText(amounts: row.runningBalance, incomplete: row.balanceIncomplete)
            }
            .font(.caption)
            .foregroundStyle(.secondary)
        }
        .padding(.vertical, 2)
        .accessibilityElement(children: .ignore)
        .accessibilityLabel(rowLabel(row))
        .accessibilityIdentifier("register.row")
    }

    @ViewBuilder
    private func amountText(_ row: RegisterRow) -> some View {
        if let amount = row.amount {
            let shown = amount.display(precisions)
            Text(row.amountInferred ? "\(shown) (inferred)" : shown)
                .monospacedDigit()
                .foregroundStyle(amount.isNegative(precisions) ? .red : .primary)
        } else {
            Text("Amount unknown").foregroundStyle(.orange)
        }
    }

    private func rowLabel(_ row: RegisterRow) -> String {
        var parts = [row.date, row.description, row.status.label]
        if model.includeSubaccounts { parts.append(accountName(row.accountId)) }
        parts.append(row.amount.map { "amount \($0.display(precisions))" + (row.amountInferred ? ", inferred" : "") }
            ?? "amount unknown")
        parts.append("balance " + BalanceState(row.runningBalance, incomplete: row.balanceIncomplete).spoken(precisions))
        return parts.joined(separator: ", ")
    }

    private func accountName(_ id: String) -> String {
        store.account(byId: id)?.name ?? tree.node(accountId: id)?.name ?? ""
    }

    // MARK: - Toolbar

    @ToolbarContentBuilder
    private var toolbar: some ToolbarContent {
        ToolbarItem(placement: .primaryAction) {
            Menu {
                Toggle("Include Sub-accounts", isOn: $model.includeSubaccounts)
                Section("Status") {
                    ForEach(TransactionKind.allCases, id: \.self) { kind in
                        Toggle(kind.label, isOn: Binding(
                            get: { model.statuses.contains(kind) },
                            set: { on in
                                if on { model.statuses.insert(kind) } else { model.statuses.remove(kind) }
                            }
                        ))
                    }
                }
                Toggle("Date Range", isOn: $model.limitDates)
            } label: {
                Label("Filter", systemImage: hasFilters
                      ? "line.3.horizontal.decrease.circle.fill" : "line.3.horizontal.decrease.circle")
            }
        }
        #if os(macOS)
        ToolbarItem(placement: .primaryAction) {
            Button("Edit", systemImage: "pencil") { edit(postingIds: selection) }
                .disabled(selection.count != 1)
                .help("Edit the selected transaction")
        }
        #endif
        if let node {
            ToolbarItem(placement: .secondaryAction) {
                Menu {
                    Button("Rename Account…", systemImage: "pencil") {
                        if let id = node.accountId, let session = client.session {
                            sheet = AccountSheet(kind: .rename(id: id, name: node.name), session: session)
                        }
                    }
                    Button(node.isArchived ? "Restore Account" : "Archive Account",
                           systemImage: node.isArchived ? "tray.and.arrow.up" : "archivebox") {
                        setArchived(!node.isArchived)
                    }
                } label: {
                    Label("Account", systemImage: "ellipsis.circle")
                }
            }
        }
    }

    private var hasFilters: Bool {
        model.includeSubaccounts || !model.statuses.isEmpty || model.limitDates
    }

    // MARK: - Actions

    /// Open the current version of the selected row's transaction.
    private func edit(postingIds: Set<String>) {
        guard postingIds.count == 1, let id = postingIds.first,
              let row = model.rows.first(where: { $0.postingId == id }),
              let session = client.session else { return }
        Task {
            do {
                let tx = try await client.transaction(id: row.transactionId, session: session)
                guard client.session == session else { return }
                if let tx {
                    editing = EditRequest(transaction: tx, session: session)
                } else {
                    message = "This transaction was deleted."
                }
            } catch LdgrClientError.cancelled, LdgrClientError.vaultLocked {
                // Locked meanwhile.
            } catch {
                message = error.localizedDescription
            }
        }
    }

    private func setArchived(_ archived: Bool) {
        guard let session = client.session else { return }
        Task {
            do {
                if archived {
                    try await client.archiveAccount(id: accountId, session: session)
                } else {
                    try await client.unarchiveAccount(id: accountId, session: session)
                }
                store.ledgerChanged()
                await store.reload(client: client)
            } catch LdgrClientError.cancelled, LdgrClientError.vaultLocked {
            } catch {
                message = error.localizedDescription
            }
        }
    }
}

/// A transaction to edit, with the session it was loaded in.
struct EditRequest: Identifiable {
    let transaction: Transaction
    let session: UInt64
    var id: String { transaction.id }
}
