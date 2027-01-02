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
    /// Set to focus the search field (the Mac Dashboard's Search, spec 008);
    /// reset once applied.
    var searchRequest: Binding<Bool>?

    @State private var searchText = ""
    @State private var statusFilter: TransactionKind?
    @State private var presentedForm: FormPresentation?
    @State private var errorMessage: String?
    @State private var pendingDelete: Transaction?
    @State private var importingStatement = false
    @State private var importingJournal = false
    @FocusState private var searchFocused: Bool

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
        let shown = filteredTransactions
        List(selection: selection) {
            transactionSections(shown)
        }
        .overlay {
            if store.isLoadingTransactions && !store.transactionsLoaded {
                ProgressView("Loading…")
            } else if shown.isEmpty {
                emptyState
            }
        }
        .usesTransactions(store: store, client: client)
        .scrollContentBackground(.hidden)
        .background(Color("LedgerGround"))
        #if os(macOS)
        .modifier(MacInspector(store: store, client: client, inspector: inspector))
        #endif
        .navigationTitle("Transactions")
        .searchable(text: $searchText, prompt: "Search transactions")
        .searchFocused($searchFocused)
        .task(id: searchRequest?.wrappedValue) {
            guard let searchRequest, searchRequest.wrappedValue else { return }
            searchFocused = true
            searchRequest.wrappedValue = false
        }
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
            ToolbarItem(placement: .primaryAction) {
                Menu {
                    Button("Bank Statement…") { importingStatement = true }
                        .accessibilityIdentifier("tx.importStatement")
                    Button("hledger Journal…") { importingJournal = true }
                        .accessibilityIdentifier("tx.importJournal")
                } label: {
                    Label("Import", systemImage: "square.and.arrow.down")
                }
                .accessibilityIdentifier("tx.import")
            }
            ToolbarItem(placement: .secondaryAction) {
                filterMenu
            }
        }
        .statementImporter(isPresented: $importingStatement, client: client, store: store)
        .journalImporter(isPresented: $importingJournal, client: client, store: store)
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

    /// No transactions at all, none matching the search, or none with the
    /// chosen status.
    @ViewBuilder
    private var emptyState: some View {
        if store.transactions.isEmpty {
            ContentUnavailableView {
                Label("No Transactions", systemImage: "list.bullet.rectangle")
            } description: {
                #if os(macOS)
                Text("Click + or press ⌘N to add your first transaction.")
                #else
                Text("Tap + to add your first transaction.")
                #endif
            }
        } else if !searchText.isEmpty {
            ContentUnavailableView.search(text: searchText)
        } else if let statusFilter {
            ContentUnavailableView {
                Label("No \(Self.statusName(statusFilter)) Transactions", systemImage: "line.3.horizontal.decrease.circle")
            } actions: {
                Button("Show All") { self.statusFilter = nil }
            }
        }
    }

    private static func statusName(_ status: TransactionKind) -> String {
        switch status {
        case .cleared: "Cleared"
        case .pending: "Pending"
        case .unmarked: "Unmarked"
        }
    }

    // MARK: - Transaction Sections (grouped by date)

    private func transactionSections(_ transactions: [Transaction]) -> some View {
        let grouped = Dictionary(grouping: transactions) { tx in
            String(tx.date.prefix(7)) // group by YYYY-MM
        }
        let sortedKeys = grouped.keys.sorted(by: >)

        return ForEach(sortedKeys, id: \.self) { month in
            Section(Self.monthHeader(month)) {
                ForEach(grouped[month] ?? []) { tx in
                    row(tx)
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

    /// On iPhone a row is a button that opens the form; on the Mac,
    /// selecting it opens the inspector.
    @ViewBuilder
    private func row(_ tx: Transaction) -> some View {
        #if os(iOS)
        Button {
            presentedForm = .edit(tx)
        } label: {
            // The list's row button highlights when pressed. `Color.primary`
            // (not `.primary`, which is the button's tint here) keeps the
            // payee in the label colour.
            TransactionListRow(transaction: tx, store: store)
                .foregroundStyle(Color.primary)
                .contentShape(Rectangle())
        }
        .accessibilityHint("Opens the transaction for editing")
        #else
        TransactionListRow(transaction: tx, store: store)
            .contentShape(Rectangle())
        #endif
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

    /// "December 2026" for a `YYYY-MM` group, in the user's language. The
    /// groups are Gregorian civil months, so they're named in the Gregorian
    /// calendar whatever the user's calendar is.
    nonisolated static func monthHeader(_ yearMonth: String, locale: Locale = .current, timeZone: TimeZone = .current) -> String {
        guard let date = CivilDate.date(from: yearMonth + "-01", timeZone: timeZone) else { return yearMonth }
        let style = Date.FormatStyle(
            date: .omitted, time: .omitted, locale: locale,
            calendar: Calendar(identifier: .gregorian), timeZone: timeZone
        ).month(.wide).year()
        return date.formatted(style)
    }
}

/// A transaction in the list: payee, then the date and where the money went
/// ("Dec 5 · Groceries ← Visa"), and the amount moved.
struct TransactionListRow: View {
    let transaction: Transaction
    let store: VaultDataStore

    @Environment(\.dynamicTypeSize) private var typeSize
    @Environment(\.displayPrecisions) private var precisions

    var body: some View {
        let summary = summary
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
                Text(subtitle(route: summary.route))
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

    private func subtitle(route: String) -> String {
        var parts: [String] = []
        parts.append(Self.day(transaction.date))
        parts.append(route)
        return parts.joined(separator: " · ")
    }

    /// "Dec 5" for a civil date, in the user's language and, like the month
    /// headers, in the Gregorian calendar the date is stored in.
    nonisolated static func day(_ civil: String, locale: Locale = .current, timeZone: TimeZone = .current) -> String {
        CivilDateText.string(civil, style: .day, locale: locale, timeZone: timeZone)
    }

    /// Where it went and how much: for two postings, "To ← From" and the
    /// amount moved; otherwise the number of postings.
    private var summary: (route: String, amount: String?) {
        Self.summary(
            transaction.postings, precisions: precisions,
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

