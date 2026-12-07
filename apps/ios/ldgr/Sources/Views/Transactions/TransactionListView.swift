import SwiftUI
import LdgrSwift

/// Transaction list with search, filter, refresh, add, and delete with
/// confirmation (R-05). On the Mac, selecting a transaction edits it in an
/// inspector beside the list; on iPhone it opens the form.
struct TransactionListView: View {
    let store: VaultDataStore
    let client: LdgrClient
    /// The Mac inspector's state, owned by the window so an unsaved edit
    /// survives switching sections.
    var inspector: TransactionInspectorModel?

    @State private var searchText = ""
    @State private var statusFilter: TransactionKind?
    @State private var presentedForm: FormPresentation?
    @State private var errorMessage: String?
    @State private var pendingDelete: Transaction?

    enum FormPresentation: Identifiable {
        case add
        case edit(Transaction)

        var id: String {
            switch self {
            case .add: return "add"
            case .edit(let tx): return tx.id
            }
        }
    }

    private var filteredTransactions: [Transaction] {
        var result = store.sortedTransactions

        if let filter = statusFilter {
            result = result.filter { $0.status == filter }
        }

        if !searchText.isEmpty {
            let query = searchText.lowercased()
            result = result.filter { tx in
                tx.description.lowercased().contains(query)
                    || tx.date.contains(query)
                    || tx.postings.contains { p in
                        let accountName = store.account(byId: p.accountId)?.name ?? ""
                        return accountName.lowercased().contains(query)
                    }
            }
        }

        return result
    }

    var body: some View {
        List(selection: selection) {
            if store.isLoading && store.transactions.isEmpty {
                Section {
                    ProgressView("Loading…")
                        .frame(maxWidth: .infinity)
                }
            } else if filteredTransactions.isEmpty {
                Section {
                    if store.transactions.isEmpty {
                        emptyState
                    } else {
                        noResultsView
                    }
                }
            } else {
                transactionSections
            }
        }
        .scrollContentBackground(.hidden)
        .background(Color("LedgerGround"))
        #if os(macOS)
        .modifier(MacInspector(store: store, client: client, inspector: inspector))
        #endif
        .navigationTitle("Transactions")
        .searchable(text: $searchText, prompt: "Search transactions")
        .refreshable {
            await store.reload(client: client)
        }
        .toolbar {
            ToolbarItem(placement: .primaryAction) {
                Button {
                    presentedForm = .add
                } label: {
                    Label("New Transaction", systemImage: "plus")
                }
                .accessibilityIdentifier("tx.new")
            }
            ToolbarItem(placement: .secondaryAction) {
                filterMenu
            }
        }
        .sheet(item: $presentedForm) { form in
            switch form {
            case .add:
                TransactionFormView(
                    client: client,
                    store: store,
                    editingTransaction: nil
                )
            case .edit(let tx):
                TransactionFormView(
                    client: client,
                    store: store,
                    editingTransaction: tx
                )
            }
        }
        .alert("Couldn't Delete", isPresented: .constant(errorMessage != nil)) {
            Button("OK") { errorMessage = nil }
        } message: {
            Text(errorMessage ?? "")
        }
        .confirmationDialog(
            "Delete this transaction?",
            isPresented: Binding(get: { pendingDelete != nil }, set: { if !$0 { pendingDelete = nil } }),
            titleVisibility: .visible,
            presenting: pendingDelete
        ) { tx in
            Button("Delete Transaction", role: .destructive) { deleteTransaction(tx) }
                .accessibilityIdentifier("tx.delete.confirm")
            Button("Cancel", role: .cancel) {}
        } message: { tx in
            Text("“\(tx.description)” is removed from every account. This can't be undone.")
        }
    }

    /// The selected transaction, which the Mac inspector edits.
    private var selection: Binding<String?> {
        #if os(macOS)
        if let inspector {
            return Binding(get: { inspector.selectedId }, set: { inspector.select($0, store: store, client: client) })
        }
        #endif
        return .constant(nil)
    }

    // MARK: - Empty States

    private var emptyState: some View {
        VStack(spacing: 16) {
            Image(systemName: "list.bullet.rectangle")
                .font(.system(size: 48))
                .foregroundStyle(.secondary)
            Text("No Transactions")
                .font(.title3.weight(.semibold))
            Text("Tap + to add your first transaction.")
                .font(.subheadline)
                .foregroundStyle(.secondary)
        }
        .frame(maxWidth: .infinity)
        .padding(.vertical, 24)
    }

    private var noResultsView: some View {
        VStack(spacing: 12) {
            Image(systemName: "magnifyingglass")
                .font(.system(size: 32))
                .foregroundStyle(.secondary)
            Text("No matching transactions")
                .font(.subheadline)
                .foregroundStyle(.secondary)
        }
        .frame(maxWidth: .infinity)
        .padding(.vertical, 24)
    }

    // MARK: - Transaction Sections (grouped by date)

    private var transactionSections: some View {
        let grouped = Dictionary(grouping: filteredTransactions) { tx in
            String(tx.date.prefix(7)) // group by YYYY-MM
        }
        let sortedKeys = grouped.keys.sorted(by: >)

        return ForEach(sortedKeys, id: \.self) { month in
            Section(formatMonthHeader(month)) {
                ForEach(grouped[month] ?? []) { tx in
                    TransactionListRow(transaction: tx, store: store)
                        .contentShape(Rectangle())
                        #if os(iOS)
                        .onTapGesture {
                            presentedForm = .edit(tx)
                        }
                        #endif
                        .tag(tx.id)
                        .accessibilityIdentifier("tx.row.\(tx.description)")
                        .contextMenu {
                            Button("Delete Transaction…", systemImage: "trash", role: .destructive) {
                                pendingDelete = tx
                            }
                        }
                        .swipeActions(edge: .trailing, allowsFullSwipe: false) {
                            Button(role: .destructive) {
                                pendingDelete = tx
                            } label: {
                                Label("Delete", systemImage: "trash")
                            }
                        }
                }
            }
        }
    }

    // MARK: - Filter Menu

    private var filterMenu: some View {
        Menu {
            Button {
                statusFilter = nil
            } label: {
                Label("All", systemImage: statusFilter == nil ? "checkmark" : "")
            }
            Divider()
            Button {
                statusFilter = .cleared
            } label: {
                Label("Cleared", systemImage: statusFilter == .cleared ? "checkmark" : "")
            }
            Button {
                statusFilter = .pending
            } label: {
                Label("Pending", systemImage: statusFilter == .pending ? "checkmark" : "")
            }
            Button {
                statusFilter = .unmarked
            } label: {
                Label("Unmarked", systemImage: statusFilter == .unmarked ? "checkmark" : "")
            }
        } label: {
            Image(systemName: statusFilter != nil ? "line.3.horizontal.decrease.circle.fill" : "line.3.horizontal.decrease.circle")
        }
    }

    // MARK: - Actions

    private func deleteTransaction(_ tx: Transaction) {
        let session = client.session
        Task {
            errorMessage = await TransactionWrites.delete(tx, client: client, store: store, session: session)
        }
    }

    // MARK: - Helpers

    private func formatMonthHeader(_ yearMonth: String) -> String {
        let parts = yearMonth.split(separator: "-")
        guard parts.count == 2,
              let year = Int(parts[0]),
              let month = Int(parts[1]) else {
            return yearMonth
        }

        let formatter = DateFormatter()
        formatter.dateFormat = "MMMM yyyy"
        var components = DateComponents()
        components.year = year
        components.month = month
        components.day = 1
        if let date = Calendar.current.date(from: components) {
            return formatter.string(from: date)
        }
        return yearMonth
    }
}

/// A transaction in the list: payee, then the date and where the money went
/// ("Dec 5 · Groceries ← Visa"), and the amount moved.
struct TransactionListRow: View {
    let transaction: Transaction
    let store: VaultDataStore

    @Environment(\.dynamicTypeSize) private var typeSize

    var body: some View {
        // At accessibility sizes the amount goes under the text rather than
        // squeezing it.
        let layout = typeSize.isAccessibilitySize
            ? AnyLayout(VStackLayout(alignment: .leading, spacing: 4))
            : AnyLayout(HStackLayout(alignment: .firstTextBaseline, spacing: 12))
        layout {
            VStack(alignment: .leading, spacing: 3) {
                HStack(spacing: 6) {
                    Text(transaction.description)
                        .font(.body.weight(.semibold))
                        .lineLimit(typeSize.isAccessibilitySize ? 2 : 1)
                    if transaction.status == .pending {
                        Text("Pending")
                            .font(.caption2.weight(.semibold))
                            .foregroundStyle(Color("LedgerMuted"))
                    }
                }
                Text(subtitle)
                    .font(.footnote)
                    .foregroundStyle(Color("LedgerMuted"))
                    .lineLimit(typeSize.isAccessibilitySize ? nil : 1)
            }
            if !typeSize.isAccessibilitySize { Spacer(minLength: 8) }
            if let amount = summary.amount {
                Text(amount)
                    .font(.body.monospacedDigit().weight(.semibold))
                    .foregroundStyle(Color("LedgerInk"))
            }
        }
        .padding(.vertical, 2)
        .accessibilityElement(children: .combine)
    }

    private var subtitle: String {
        var parts: [String] = []
        if let date = CivilDate.date(from: transaction.date) {
            parts.append(date.formatted(.dateTime.month(.abbreviated).day()))
        } else {
            parts.append(transaction.date)
        }
        parts.append(summary.route)
        return parts.joined(separator: " · ")
    }

    /// Where it went and how much: for two postings, "To ← From" and the
    /// amount moved; otherwise the number of postings.
    private var summary: (route: String, amount: String?) {
        Self.summary(
            transaction.postings, precisions: store.displayPrecisions,
            name: { store.account(byId: $0)?.name ?? $0 },
            kind: { store.account(byId: $0)?.type }
        )
    }

    /// The route and the amount moved, signed by direction: `+` when money
    /// comes into your assets and liabilities from income, expenses or
    /// equity, `−` when it leaves them, unsigned between two of your own
    /// accounts.
    static func summary(
        _ postings: [Posting], precisions: DisplayPrecisions,
        name: (String) -> String, kind: (String) -> AccountKind?
    ) -> (route: String, amount: String?) {
        func leaf(_ accountId: String) -> String {
            let full = name(accountId)
            return full.split(separator: ":").last.map(String.init) ?? full
        }
        guard postings.count == 2 else {
            return ("\(postings.count) postings", nil)
        }
        let neutral = (postings.map { leaf($0.accountId) }.joined(separator: " · "), nil as String?)
        // One transfer: two accounts whose amounts Rust resolves to a nonzero
        // amount and its opposite in one commodity (as the form's From → To).
        guard postings[0].accountId != postings[1].accountId,
              let check = try? LdgrPostings.check(postings.map {
                  NewPosting(accountId: $0.accountId, amount: $0.amount, commodity: $0.commodity)
              }),
              check.balanced,
              let first = check.postings[0].amount, let second = check.postings[1].amount,
              check.postings[0].commodity == check.postings[1].commodity,
              first.contains(where: { $0.isNumber && $0 != "0" })
        else { return neutral }
        let to = first.hasPrefix("-") ? 1 : 0
        let from = 1 - to
        let route = "\(leaf(postings[to].accountId)) \u{2190} \(leaf(postings[from].accountId))"
        let magnitude = to == 0 ? first : second
        let commodity = check.postings[0].commodity
        let ownAccount: Set<AccountKind> = [.asset, .liability]
        let fromOwn = kind(postings[from].accountId).map(ownAccount.contains) ?? false
        let toOwn = kind(postings[to].accountId).map(ownAccount.contains) ?? false
        let sign = switch (fromOwn, toOwn) {
        case (false, true): "+"
        case (true, false): "\u{2212}"
        default: ""
        }
        let shown = sign + precisions.number(magnitude, commodity: commodity)
        return (route, commodity.isEmpty ? shown : "\(shown) \(commodity)")
    }

}

