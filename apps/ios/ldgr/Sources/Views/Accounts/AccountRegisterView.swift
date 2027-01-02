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
            .onChange(of: precisions.format, initial: true) { model.searchFormat = precisions.format }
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
                MacCard { header }
                if model.limitDates { dateRange }
                statusLine
            }
            .padding(16)
            // A native table (spec 005 D9): the cells follow the rules, no
            // status column (Pending is written beside the payee), no stripes.
            Table(model.rows, selection: $selection) {
                TableColumn("Date") { row in
                    Text(CivilDateText.string(row.date))
                        .monospacedDigit()
                        .foregroundStyle(Color("LedgerMuted"))
                }
                .width(min: 60, ideal: 70, max: 110)
                TableColumn("Description") { row in
                    HStack(alignment: .firstTextBaseline, spacing: 6) {
                        // The payee keeps its width; the route gives way first.
                        Text(row.description).fontWeight(.semibold).layoutPriority(1)
                        if row.status == .pending { pendingMark }
                        Text(route(row))
                            .font(.footnote)
                            .foregroundStyle(Color("LedgerMuted"))
                    }
                    .lineLimit(1)
                }
                .width(min: 200, ideal: 380)
                if model.includeSubaccounts {
                    TableColumn("Account") { Text(accountName($0.accountId)) }
                }
                TableColumn("Amount") { row in
                    amountText(row)
                        .frame(maxWidth: .infinity, alignment: .trailing)
                }
                .width(min: 120, ideal: 160, max: 220)
                TableColumn("Balance") { row in
                    BalanceText(amounts: row.runningBalance, incomplete: row.balanceIncomplete, emphasis: .secondary)
                        .frame(maxWidth: .infinity, alignment: .trailing)
                }
                .width(min: 110, ideal: 150, max: 200)
            }
            .alternatingRowBackgrounds(.disabled)
            .contextMenu(forSelectionType: String.self) { ids in
                Button("Edit Transaction…") { edit(postingIds: ids) }
                    .disabled(ids.count != 1)
            } primaryAction: { ids in
                edit(postingIds: ids)
            }
            HStack {
                Text("Showing \(model.rows.count) of \(model.total)")
                    .foregroundStyle(Color("LedgerMuted"))
                Spacer()
                Button("Load More") { Task { await model.loadMore(client: client) } }
                    .disabled(!model.canLoadMore)
            }
            .padding(8)
        }
        .background(Color("LedgerGround"))
        #else
        List {
            Section { header }
            if model.limitDates {
                Section {
                    dateRange
                } header: {
                    Text("Dates")
                        .foregroundStyle(Color("LedgerMuted"))
                }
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
                    .foregroundStyle(Color("LedgerMuted"))
            }
        }
        .ledgerGround()
        .refreshable { await store.reload(client: client) }
        #endif
    }

    /// The account's balance now, on a card (spec 005 D3): its own, or with
    /// sub-accounts when they are included in the register.
    private var header: some View {
        VStack(spacing: 4) {
            Text(model.includeSubaccounts ? "Balance with sub-accounts" : "Balance")
                .font(.caption)
                .foregroundStyle(Color("LedgerMuted"))
            switch headerBalance {
            case .available(let amounts, let partial) where !amounts.isEmpty:
                ForEach(amounts, id: \.self) { amount in
                    Text("\(Text(amount.shownNumber(precisions)).foregroundStyle(Color("LedgerInk"))) \(Text(amount.commodity).font(.title3).foregroundStyle(Color("LedgerMuted")))")
                        .font(Self.figureFont.monospacedDigit().weight(.light))
                        .minimumScaleFactor(0.5)
                        .lineLimit(1)
                }
                if partial {
                    Text("Incomplete")
                        .font(.caption.weight(.semibold))
                        .foregroundStyle(Color("EmberText"))
                }
            default:
                BalanceText(state: headerBalance)
                    .font(.title3.weight(.semibold))
            }
            if node?.isArchived == true {
                Text("Archived").font(.caption).foregroundStyle(Color("LedgerMuted"))
            }
        }
        .frame(maxWidth: .infinity)
        .padding(.vertical, 6)
        .accessibilityElement(children: .ignore)
        .accessibilityLabel((model.includeSubaccounts ? "Balance with sub-accounts, " : "Balance, ")
                            + headerBalance.spoken(precisions))
        .accessibilityIdentifier("register.balance")
    }

    /// The entry sheet's amount-display figure (DESIGN.md), light.
    private static let figureFont = Font.largeTitle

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
                EmberMessage(error)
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
                .foregroundStyle(Color("LedgerMuted"))
        }
    }

    /// The transaction list's grammar (DESIGN.md): payee, then the day and
    /// route in muted text; the amount trailing in ink, the running balance
    /// under it.
    private func listRow(_ row: RegisterRow) -> some View {
        VStack(alignment: .leading, spacing: 3) {
            HStack(alignment: .firstTextBaseline, spacing: 8) {
                HStack(alignment: .firstTextBaseline, spacing: 6) {
                    Text(row.description)
                        .font(.body.weight(.semibold))
                        .lineLimit(2)
                    if row.status == .pending { pendingMark }
                }
                Spacer(minLength: 8)
                amountText(row)
            }
            HStack(alignment: .firstTextBaseline, spacing: 8) {
                Text(subtitle(row))
                    .foregroundStyle(Color("LedgerMuted"))
                Spacer(minLength: 8)
                Text("Balance")
                    .foregroundStyle(Color("LedgerMuted"))
                BalanceText(amounts: row.runningBalance, incomplete: row.balanceIncomplete, emphasis: .secondary)
            }
            .font(.footnote)
        }
        .padding(.vertical, 2)
        .accessibilityElement(children: .ignore)
        .accessibilityLabel(rowLabel(row))
        .accessibilityIdentifier("register.row")
    }

    private var pendingMark: some View {
        Text("Pending")
            .font(.caption2.weight(.semibold))
            .foregroundStyle(Color("LedgerMuted"))
    }

    /// "Dec 10 · Utilities ← Checking", with the sub-account when it isn't
    /// this account.
    private func subtitle(_ row: RegisterRow) -> String {
        var parts = [CivilDateText.string(row.date)]
        if model.includeSubaccounts && row.accountId != accountId {
            parts.append(accountName(row.accountId))
        }
        let route = route(row)
        if !route.isEmpty { parts.append(route) }
        return parts.joined(separator: " · ")
    }

    /// Where the money went, from this row's account and the transaction's
    /// other accounts: "To ← From" by the amount's sign, or "N accounts".
    private func route(_ row: RegisterRow) -> String {
        func leaf(_ id: String) -> String {
            let name = accountName(id)
            return name.split(separator: ":").last.map(String.init) ?? name
        }
        let others = row.counterpartAccountIds
        switch others.count {
        case 0:
            return ""
        case 1:
            let outflow = row.amount?.amount.hasPrefix("-") ?? false
            return outflow
                ? "\(leaf(others[0])) \u{2190} \(leaf(row.accountId))"
                : "\(leaf(row.accountId)) \u{2190} \(leaf(others[0]))"
        default:
            return "\(others.count + 1) accounts"
        }
    }

    /// The amount in ink with the true minus; "inferred" is a muted word
    /// before it, never a colour (spec 005 FR-004).
    @ViewBuilder
    private func amountText(_ row: RegisterRow) -> some View {
        if let amount = row.amount {
            HStack(alignment: .firstTextBaseline, spacing: 6) {
                if row.amountInferred {
                    Text("inferred")
                        .font(.caption)
                        .foregroundStyle(Color("LedgerMuted"))
                }
                AmountText(amount: amount, precisions: precisions)
            }
        } else {
            Text("Amount unknown")
                .font(.subheadline.weight(.semibold))
                .foregroundStyle(Color("EmberText"))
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
