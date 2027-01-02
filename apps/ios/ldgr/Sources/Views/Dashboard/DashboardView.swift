import SwiftUI
import LdgrSwift

/// What the Dashboard opens elsewhere. Each shell passes its own (spec 008):
/// the Mac opens transactions in the window's inspector, iPhone in a sheet
/// the Dashboard presents itself (`openTransaction == nil`).
struct DashboardActions {
    var showTransactions: () -> Void = {}
    /// `true` also opens the new-account form.
    var openAccounts: (Bool) -> Void = { _ in }
    var openTransaction: ((Transaction) -> Void)?
    var newTransaction: (() -> Void)?
    var searchTransactions: (() -> Void)?
}

/// The Dashboard (spec 008, the "Departure Board"): net worth today and its
/// change this month, the Checking balance through the month, the empty
/// "Next due" board, recent transactions and account tiles. Every figure
/// comes from Rust in one snapshot (`LdgrClient.dashboard`); this view only
/// lays them out.
struct DashboardView: View {
    let store: VaultDataStore
    let client: LdgrClient
    /// Owned by the navigation shell, so returning to the Dashboard shows the
    /// last figures at once while they reload (contracts/dashboard-ui.md).
    let model: DashboardModel
    var actions = DashboardActions()

    @State private var tree = AccountTreeModel()
    @State private var editing: Transaction?
    @State private var importingStatement = false
    @State private var importingJournal = false
    @Environment(\.displayPrecisions) private var precisions
    @Environment(\.dynamicTypeSize) private var typeSize
    #if os(iOS)
    @Environment(\.horizontalSizeClass) private var sizeClass
    #endif

    var body: some View {
        ScrollView {
            VStack(alignment: .leading, spacing: 16) {
                header
                content
                #if DEBUG
                if UITestHooks.exposesReportTimings {
                    // Read by ReportsPerformanceUITests only; never in Release.
                    Text(model.debugShown)
                        .font(.system(size: 1))
                        .foregroundStyle(.clear)
                        .frame(width: 1, height: 1)
                        .accessibilityIdentifier("dashboard.debug.shown")
                }
                #endif
            }
            .padding(16)
            .frame(maxWidth: 1100, alignment: .leading)
        }
        .background(Color("LedgerGround"))
        .navigationTitle("Dashboard")
        #if os(iOS)
        .navigationBarTitleDisplayMode(.inline)
        .refreshable { await store.reload(client: client) }
        #else
        .toolbar { macToolbar }
        #endif
        .task(id: "\(store.revision)|\(client.session.map(String.init) ?? "-")|\(CivilDay.reportsToday.string)") {
            await model.load(client: client)
            await tree.load(client: client, session: client.session)
        }
        .onChange(of: model.shownLoad) { _, load in
            // The next main-queue turn runs after this update is laid out.
            DispatchQueue.main.async { model.markShown(load: load) }
        }
        .sheet(item: $editing) { tx in
            TransactionFormView(client: client, store: store, editingTransaction: tx)
        }
        .statementImporter(isPresented: $importingStatement, client: client, store: store)
        .journalImporter(isPresented: $importingJournal, client: client, store: store)
    }

    // MARK: - Layout

    /// Side by side on the Mac (and regular widths), one column on iPhone and
    /// at accessibility text sizes.
    private var wide: Bool {
        if typeSize.isAccessibilitySize { return false }
        #if os(macOS)
        return true
        #else
        return sizeClass == .regular
        #endif
    }

    @ViewBuilder
    private var content: some View {
        if let message = model.errorMessage {
            EmberMessage(readableError(message))
                .accessibilityIdentifier("dashboard.error")
        }
        if let d = model.result {
            if !d.hasAccounts {
                emptyState
            } else if wide {
                hero(d)
                HStack(alignment: .top, spacing: 18) {
                    NextDueBoard(showsFrom: true).frame(maxWidth: .infinity)
                    recent(d).frame(maxWidth: .infinity)
                }
                tiles(d)
            } else {
                hero(d)
                NextDueBoard()
                recent(d)
                tiles(d)
            }
        } else if model.isLoading || model.errorMessage == nil {
            ProgressView("Loading…")
                .frame(maxWidth: .infinity, minHeight: 160)
        }
    }

    /// The ldgr mark (iPhone) and today: "December · day 5".
    private var header: some View {
        HStack(alignment: .center, spacing: 8) {
            #if os(iOS)
            BrandGlyph()
                .frame(width: 34, height: 34 * 243 / 659)
                .accessibilityHidden(true)
            Text("ldgr")
                .font(.title.weight(.bold))
                .foregroundStyle(Color("LedgerInk"))
                .accessibilityHidden(true)
            Spacer()
            #endif
            Text(Self.dateHeader(CivilDay.reportsToday.string))
                .font(.footnote)
                .foregroundStyle(Color("LedgerMuted"))
                .accessibilityLabel(CivilDateText.string(CivilDay.reportsToday.string, style: .full))
                .accessibilityIdentifier("dashboard.date")
            #if os(macOS)
            Spacer()
            #endif
        }
    }

    // MARK: - Hero

    private func hero(_ d: Dashboard) -> some View {
        VStack(alignment: .leading, spacing: 12) {
            let layout = typeSize.isAccessibilitySize
                ? AnyLayout(VStackLayout(alignment: .leading, spacing: 8))
                : AnyLayout(HStackLayout(alignment: .top, spacing: 12))
            layout {
                netWorth(d.netWorth)
                if !typeSize.isAccessibilitySize { Spacer(minLength: 8) }
                change(d.change)
            }
            if let month = d.month {
                VStack(alignment: .leading, spacing: 6) {
                    Text("\(Self.leaf(month.accountName)) through \(Self.monthName(d.monthBegin))")
                        .font(.footnote)
                        .foregroundStyle(Color("LedgerMuted"))
                        .accessibilityIdentifier("dashboard.chartTitle")
                    DashboardChart(
                        month: month, monthBegin: d.monthBegin, monthEnd: d.monthEnd,
                        height: wide ? 150 : 128
                    )
                    if let note = Self.chartNote(month) {
                        Text(note)
                            .font(.caption)
                            .foregroundStyle(Color("LedgerMuted"))
                            .accessibilityIdentifier("dashboard.chartNote")
                    }
                }
            } else {
                Text("No Checking account. Name an asset account “…:Checking” to follow its balance here.")
                    .font(.footnote)
                    .foregroundStyle(Color("LedgerMuted"))
                    .fixedSize(horizontal: false, vertical: true)
                    .accessibilityIdentifier("dashboard.noChecking")
            }
        }
        .padding(.horizontal, 16)
        .padding(.vertical, 14)
        .frame(maxWidth: .infinity, alignment: .leading)
        .background(cardFill, in: RoundedRectangle(cornerRadius: 10))
        .overlay { cardBorder }
        .accessibilityElement(children: .contain)
        .accessibilityIdentifier("dashboard.hero")
    }

    private func netWorth(_ value: ReportValue) -> some View {
        VStack(alignment: .leading, spacing: 2) {
            Text("Net worth")
                .font(.caption)
                .foregroundStyle(Color("LedgerMuted"))
            if value.amounts.isEmpty && !value.isFlagged {
                Text(precisions.number("0", commodity: ""))
                    .font(.title.weight(.semibold).monospacedDigit())
                    .foregroundStyle(Color("LedgerInk"))
            }
            ForEach(value.amounts, id: \.commodity) { amount in
                AmountText(amount: amount, mutedCommodity: true, font: .title)
            }
            ForEach(ReportFormat.problems(value), id: \.self) { problem in
                Text(problem).font(.caption).foregroundStyle(Color("LedgerMuted"))
            }
        }
        .accessibilityElement(children: .ignore)
        .accessibilityLabel(netWorthLabel(value))
        .accessibilityIdentifier("dashboard.netWorth")
    }

    private func change(_ value: ReportValue) -> some View {
        VStack(alignment: typeSize.isAccessibilitySize ? .leading : .trailing, spacing: 2) {
            ForEach(value.amounts, id: \.commodity) { amount in
                Text(signedText(amount))
                    .font(.subheadline.weight(.semibold).monospacedDigit())
                    .foregroundStyle(Color("LedgerInk"))
            }
            ForEach(ReportFormat.problems(value), id: \.self) { problem in
                Text(problem).font(.caption).foregroundStyle(Color("LedgerMuted"))
            }
            Text("this month")
                .font(.caption)
                .foregroundStyle(Color("LedgerMuted"))
        }
        .accessibilityElement(children: .ignore)
        .accessibilityLabel(changeLabel(value))
        .accessibilityIdentifier("dashboard.change")
    }

    // MARK: - Recent

    private func recent(_ d: Dashboard) -> some View {
        VStack(alignment: .leading, spacing: 8) {
            HStack(alignment: .center) {
                Text("Recent")
                    .font(.headline)
                    .foregroundStyle(Color("LedgerInk"))
                    .accessibilityAddTraits(.isHeader)
                Spacer()
                Button {
                    actions.showTransactions()
                } label: {
                    // A full-size hit area for a small link.
                    Text("All transactions")
                        .font(.footnote)
                        .frame(minWidth: 44, minHeight: 44, alignment: .trailing)
                        .contentShape(Rectangle())
                }
                .buttonStyle(.plain)
                .foregroundStyle(Color.brandAccent)
                .accessibilityIdentifier("dashboard.allTransactions")
            }
            VStack(spacing: 0) {
                if d.recent.isEmpty {
                    Text("No transactions yet.")
                        .font(.footnote)
                        .foregroundStyle(Color("LedgerMuted"))
                        .frame(maxWidth: .infinity, alignment: .leading)
                        .padding(12)
                }
                ForEach(Array(d.recent.enumerated()), id: \.element.id) { i, tx in
                    if i > 0 { Divider() }
                    Button {
                        if let open = actions.openTransaction { open(tx) } else { editing = tx }
                    } label: {
                        TransactionListRow(transaction: tx, store: store)
                            .foregroundStyle(Color.primary)
                            .padding(.horizontal, 12)
                            .padding(.vertical, 8)
                            .contentShape(Rectangle())
                    }
                    .buttonStyle(.plain)
                    .accessibilityHint("Opens the transaction")
                    .accessibilityIdentifier("dashboard.recent.\(tx.description)")
                }
            }
            .background(cardFill, in: RoundedRectangle(cornerRadius: 10))
            .overlay { cardBorder }
        }
    }

    // MARK: - Tiles

    private func tiles(_ d: Dashboard) -> some View {
        let columns = typeSize.isAccessibilitySize ? 1 : (wide ? 4 : 2)
        return VStack(alignment: .leading, spacing: 8) {
            Text("Accounts")
                .font(.headline)
                .foregroundStyle(Color("LedgerInk"))
                .accessibilityAddTraits(.isHeader)
            LazyVGrid(
                columns: Array(repeating: GridItem(.flexible(), spacing: 10, alignment: .top), count: columns),
                alignment: .leading, spacing: 10
            ) {
                ForEach(d.tiles) { tile in
                    NavigationLink {
                        AccountRegisterView(accountId: tile.accountId, tree: tree, store: store, client: client)
                    } label: {
                        tileLabel(tile)
                    }
                    .buttonStyle(.plain)
                    .accessibilityIdentifier("dashboard.tile.\(Self.leaf(tile.name))")
                }
            }
        }
    }

    private func tileLabel(_ tile: DashboardTile) -> some View {
        VStack(alignment: .leading, spacing: 2) {
            Text(Self.leaf(tile.name))
                .font(.caption)
                .foregroundStyle(Color("LedgerMuted"))
                .lineLimit(typeSize.isAccessibilitySize ? nil : 1)
            if tile.balance.amounts.isEmpty && !tile.balance.isFlagged {
                Text(precisions.number("0", commodity: ""))
                    .font(.callout.weight(.semibold).monospacedDigit())
            }
            ForEach(tile.balance.amounts, id: \.commodity) { amount in
                AmountText(amount: amount, mutedCommodity: true, font: .callout)
            }
            ForEach(ReportFormat.problems(tile.balance), id: \.self) { problem in
                Text(problem).font(.caption2).foregroundStyle(Color("LedgerMuted"))
            }
        }
        .frame(maxWidth: .infinity, alignment: .leading)
        .padding(.horizontal, 12)
        .padding(.vertical, 10)
        .background(cardFill, in: RoundedRectangle(cornerRadius: 10))
        .overlay { cardBorder }
        .contentShape(Rectangle())
        .accessibilityElement(children: .ignore)
        .accessibilityLabel(tileLabelText(tile))
        .accessibilityHint("Opens the account's register")
    }

    // MARK: - Empty state (no accounts)

    private var emptyState: some View {
        VStack(alignment: .leading, spacing: 12) {
            Text("Your dashboard fills in once you have accounts and transactions.")
                .font(.body)
                .foregroundStyle(Color("LedgerInk"))
                .fixedSize(horizontal: false, vertical: true)
            HStack(spacing: 12) {
                Button("Add Account") { actions.openAccounts(true) }
                    .buttonStyle(.borderedProminent)
                    .tint(Color("AccentFill"))
                    .accessibilityIdentifier("dashboard.empty.addAccount")
                Menu("Import…") {
                    Button("Bank Statement…") { importingStatement = true }
                    Button("hledger Journal…") { importingJournal = true }
                }
                .fixedSize()
                .accessibilityIdentifier("dashboard.empty.import")
            }
        }
        .padding(16)
        .frame(maxWidth: .infinity, alignment: .leading)
        .background(cardFill, in: RoundedRectangle(cornerRadius: 10))
        .overlay { cardBorder }
        .accessibilityElement(children: .contain)
        .accessibilityIdentifier("dashboard.empty")
    }

    // MARK: - Mac toolbar (FR-017)

    #if os(macOS)
    @ToolbarContentBuilder
    private var macToolbar: some ToolbarContent {
        ToolbarItem(placement: .primaryAction) {
            Button {
                actions.searchTransactions?()
            } label: {
                Label("Search Transactions", systemImage: "magnifyingglass")
            }
            .help("Search Transactions")
            .accessibilityIdentifier("dashboard.search")
        }
        ToolbarItem(placement: .primaryAction) {
            Button {
                actions.newTransaction?()
            } label: {
                Label("New Transaction", systemImage: "plus")
            }
            .help("New Transaction (⌘N)")
            .accessibilityIdentifier("dashboard.new")
        }
    }
    #endif

    // MARK: - Cards

    private var cardFill: Color {
        #if os(macOS)
        Color(nsColor: .controlBackgroundColor)
        #else
        Color(.secondarySystemGroupedBackground)
        #endif
    }

    @ViewBuilder
    private var cardBorder: some View {
        #if os(macOS)
        RoundedRectangle(cornerRadius: 10).strokeBorder(Color(nsColor: .separatorColor).opacity(0.5), lineWidth: 0.5)
        #endif
    }

    // MARK: - Text

    private func shown(_ a: CommodityAmount) -> String {
        let number = precisions.number(a.amount, commodity: a.commodity)
        return a.commodity.isEmpty ? number : "\(number) \(a.commodity)"
    }

    /// "+1,375.58 USD", "−7 CHF", or "0.00 USD" unsigned.
    private func signedText(_ a: CommodityAmount) -> String {
        Self.isZero(a.amount) || a.amount.hasPrefix("-") ? shown(a) : "+" + shown(a)
    }

    private func netWorthLabel(_ value: ReportValue) -> String {
        let amounts = value.amounts.map(shown)
        let figures = amounts.isEmpty && !value.isFlagged ? [precisions.number("0", commodity: "")] : amounts
        return (["Net worth"] + figures + ReportFormat.problems(value)).joined(separator: ", ")
    }

    /// "up 1,375.58 USD this month", in words as well as the sign (N-10).
    private func changeLabel(_ value: ReportValue) -> String {
        let parts = value.amounts.map { a -> String in
            if Self.isZero(a.amount) { return "no change in \(a.commodity)" }
            let magnitude = CommodityAmount(
                amount: a.amount.hasPrefix("-") ? String(a.amount.dropFirst()) : a.amount,
                commodity: a.commodity
            )
            return "\(a.amount.hasPrefix("-") ? "down" : "up") \(shown(magnitude))"
        }
        return (parts + ReportFormat.problems(value)).joined(separator: ", ") + " this month"
    }

    private func tileLabelText(_ tile: DashboardTile) -> String {
        let amounts = tile.balance.amounts.map(shown)
        let figures = amounts.isEmpty && !tile.balance.isFlagged ? [precisions.number("0", commodity: "")] : amounts
        return ([Self.leaf(tile.name)] + figures + ReportFormat.problems(tile.balance)).joined(separator: ", ")
    }

    nonisolated static func isZero(_ amount: String) -> Bool {
        amount.allSatisfy { "-0.".contains($0) }
    }

    nonisolated static func leaf(_ name: String) -> String {
        name.split(separator: ":").last.map(String.init) ?? name
    }

    /// "December" for a civil date, in the user's language and the Gregorian
    /// calendar dates are stored in.
    nonisolated static func monthName(_ civil: String, locale: Locale = .current) -> String {
        guard let date = CivilDate.date(from: civil) else { return civil }
        let style = Date.FormatStyle(
            date: .omitted, time: .omitted, locale: locale, calendar: Calendar(identifier: .gregorian)
        ).month(.wide)
        return date.formatted(style)
    }

    /// "December · day 5".
    nonisolated static func dateHeader(_ civil: String, locale: Locale = .current) -> String {
        let day = Int(civil.suffix(2)) ?? 0
        return "\(monthName(civil, locale: locale)) · day \(day)"
    }

    /// Why part of the line is missing, or which commodities aren't drawn.
    nonisolated static func chartNote(_ month: DashboardMonth) -> String? {
        var notes: [String] = []
        if month.isIncomplete {
            notes.append("Some amounts can't be read, so part of the line is missing.")
        }
        if !month.otherCommodities.isEmpty {
            let drawn = month.commodity.isEmpty ? "One commodity" : "Only \(month.commodity)"
            let others = month.otherCommodities.joined(separator: ", ")
            notes.append("\(drawn) is drawn; \(leaf(month.accountName)) also holds \(others).")
        }
        return notes.isEmpty ? nil : notes.joined(separator: " ")
    }
}
