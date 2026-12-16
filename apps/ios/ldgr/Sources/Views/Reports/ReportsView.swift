import SwiftUI
import LdgrSwift

/// Reports (R-10, layout A "The Ledger Book"): one report at a time, its
/// equation on the board, sections that fold open underneath, and Learn
/// links that explain the terms.
struct ReportsView: View {
    let store: VaultDataStore
    let client: LdgrClient

    @State private var model = ReportsModel()
    @State private var tree = AccountTreeModel()
    @Environment(\.dynamicTypeSize) private var typeSize

    var body: some View {
        ScrollView {
            VStack(alignment: .leading, spacing: 14) {
                controls
                content
                #if DEBUG
                if UITestHooks.exposesReportTimings {
                    // Read by ReportsPerformanceUITests only; never in Release.
                    Text(model.debugShown)
                        .font(.system(size: 1))
                        .foregroundStyle(.clear)
                        .frame(width: 1, height: 1)
                        .accessibilityIdentifier("reports.debug.shown")
                }
                #endif
            }
            .padding(16)
            .frame(maxWidth: 1100, alignment: .leading)
        }
        .background(Color("LedgerGround"))
        .navigationTitle("Reports")
        #if os(macOS)
        .toolbar { macToolbar }
        #endif
        .task(id: "\(store.revision)|\(client.session.map(String.init) ?? "-")") {
            await model.loadContext(client: client)
            await tree.load(client: client, session: client.session)
        }
        .task(id: "\(model.requestKey)|\(store.revision)|\(client.session.map(String.init) ?? "-")|\(model.firstTransaction?.string ?? "-")") {
            await model.load(client: client)
        }
        .onChange(of: model.shownLoad) { _, load in
            // The next main-queue turn runs after this update is laid out:
            // the N-09 interval for that load ends when its report is up.
            DispatchQueue.main.async { model.markShown(load: load) }
        }
    }

    // MARK: - Controls

    private var kindPicker: some View {
        Picker("Report", selection: $model.kind) {
            ForEach(ReportsModel.Kind.allCases) { kind in
                #if os(iOS)
                Text(kind.short).tag(kind)
                #else
                Text(kind.rawValue).tag(kind)
                #endif
            }
        }
        .pickerStyle(.segmented)
        .labelsHidden()
        .accessibilityIdentifier("reports.kind")
    }

    private var valueIn: some View {
        Menu {
            Picker("Value in", selection: $model.target) {
                Text("Native amounts").tag(String?.none)
                ForEach(model.targets, id: \.self) { Text($0).tag(String?.some($0)) }
            }
            .pickerStyle(.inline)
            if model.targets.isEmpty {
                Text("Add prices under Accounts › Commodities & Prices to value reports in one currency.")
            }
        } label: {
            Label(model.target.map { "Value in \($0)" } ?? "Value in…", systemImage: "equal.circle")
        }
        .accessibilityIdentifier("reports.valueIn")
    }

    @ViewBuilder
    private var dateControls: some View {
        switch model.kind {
        case .balanceSheet:
            DatePicker("Date", selection: $model.date, displayedComponents: .date)
                .labelsHidden()
                .accessibilityIdentifier("reports.date")
        case .incomeStatement:
            Picker("Period", selection: $model.incomePeriod) {
                ForEach(IncomePeriod.allCases) { Text($0.rawValue).tag($0) }
            }
            .accessibilityIdentifier("reports.period")
        case .netWorth:
            Picker("Range", selection: $model.netWorthRange) {
                ForEach(NetWorthRange.allCases) { Text($0.rawValue).tag($0) }
            }
            .accessibilityIdentifier("reports.range")
            Picker("Every", selection: $model.interval) {
                ForEach(ReportInterval.allCases, id: \.self) { Text($0.label).tag($0) }
            }
            .accessibilityIdentifier("reports.interval")
        }
    }

    @ViewBuilder
    private var customRange: some View {
        if model.kind == .incomeStatement, model.incomePeriod == .custom {
            rangePickers(begin: $model.incomeBegin, end: $model.incomeEnd)
        } else if model.kind == .netWorth, model.netWorthRange == .custom {
            rangePickers(begin: $model.netWorthBegin, end: $model.netWorthEnd)
        }
    }

    private func rangePickers(begin: Binding<Date>, end: Binding<Date>) -> some View {
        let layout = typeSize.isAccessibilitySize
            ? AnyLayout(VStackLayout(alignment: .leading, spacing: 8))
            : AnyLayout(HStackLayout(spacing: 12))
        return layout {
            DatePicker("From", selection: begin, displayedComponents: .date)
                .accessibilityIdentifier("reports.begin")
            DatePicker("To", selection: end, displayedComponents: .date)
                .accessibilityIdentifier("reports.end")
        }
    }

    /// Date, period and "Value in" sit above the report on both platforms:
    /// in a Mac toolbar they would go behind the overflow button in a window
    /// narrower than about 1100 pt (the report picker alone fits).
    private var controls: some View {
        VStack(alignment: .leading, spacing: 10) {
            #if os(iOS)
            kindPicker
            #endif
            let layout = typeSize.isAccessibilitySize
                ? AnyLayout(VStackLayout(alignment: .leading, spacing: 8))
                : AnyLayout(HStackLayout(spacing: 8))
            layout {
                dateControls
                if !typeSize.isAccessibilitySize { Spacer(minLength: 0) }
                valueIn
            }
            customRange
            rangeError
        }
    }

    #if os(macOS)
    @ToolbarContentBuilder
    private var macToolbar: some ToolbarContent {
        ToolbarItem(placement: .principal) { kindPicker.fixedSize() }
    }
    #endif

    @ViewBuilder
    private var rangeError: some View {
        if let error = model.rangeError {
            Label(error, systemImage: "exclamationmark.triangle")
                .font(.footnote)
                .foregroundStyle(Color("EmberText"))
                .accessibilityIdentifier("reports.rangeError")
        }
    }

    // MARK: - Content

    @ViewBuilder
    private var content: some View {
        if let error = model.errorMessage {
            HStack {
                Label(error, systemImage: "exclamationmark.triangle").foregroundStyle(Color("EmberText"))
                Button("Retry") { Task { await model.load(client: client) } }
            }
        }
        switch model.result {
        case .balanceSheet(let sheet) where model.kind == .balanceSheet:
            balanceSheet(sheet)
        case .incomeStatement(let statement) where model.kind == .incomeStatement:
            incomeStatement(statement)
        case .netWorth(let series) where model.kind == .netWorth:
            if series.points.allSatisfy({ $0.value.amounts.isEmpty && !$0.value.isFlagged }) {
                empty("Nothing to report yet", "Add accounts and transactions to see your net worth over time.")
            } else {
                NetWorthReportView(series: series)
                ReportLearnCard(topics: [.netWorth, .conversion])
            }
        default:
            if model.isLoading || model.result != nil {
                ProgressView().frame(maxWidth: .infinity, minHeight: 120)
            }
        }
    }

    private func balanceSheet(_ s: BalanceSheet) -> some View {
        let empty = s.assets.lines.isEmpty && s.liabilities.lines.isEmpty && s.equity.lines.isEmpty
            && s.netIncomeNotClosed.amounts.isEmpty && !s.netIncomeNotClosed.isFlagged
        return Group {
            if empty {
                self.empty("Nothing to report yet", "The balance sheet lists your accounts once transactions are dated on or before \(ReportFormat.day(s.date)).")
            } else {
                ReportBoard(
                    title: "Balance sheet · \(ReportFormat.day(s.date))",
                    detail: s.target.map { "Value in \($0)" } ?? "Native amounts",
                    figures: [
                        .init(label: "Assets", value: s.assets.total),
                        .init(label: "Liabilities", value: s.liabilities.total),
                        .init(label: "Net worth", value: s.netWorth),
                    ],
                    operators: ["\u{2212}", "="],
                    target: s.target,
                    valuations: s.valuations,
                    details: Self.details([s.assets, s.liabilities, s.equity]) + [s.netIncomeNotClosed]
                )
                let assets = card(s.assets, "Assets", target: s.target)
                let rest = VStack(alignment: .leading, spacing: 14) {
                    card(s.liabilities, "Liabilities", target: s.target)
                    card(s.equity, "Equity", target: s.target, extra: (
                        "Net income, not closed", "Income and expenses up to this date", s.netIncomeNotClosed
                    ))
                    ReportLearnCard(topics: [.balanceSheet, .conversion, .unclosed])
                }
                columns(assets, rest)
            }
        }
    }

    private func incomeStatement(_ s: IncomeStatement) -> some View {
        let empty = s.income.lines.isEmpty && s.expenses.lines.isEmpty
            && !s.income.total.isFlagged && !s.expenses.total.isFlagged
        return Group {
            ReportBoard(
                title: "Income statement",
                detail: "\(ReportFormat.day(s.beginDate)) – \(ReportFormat.day(s.endDate))",
                figures: [
                    .init(label: "Income", value: s.income.total),
                    .init(label: "Expenses", value: s.expenses.total),
                    .init(label: "Net income", value: s.netIncome),
                ],
                operators: ["\u{2212}", "="],
                target: s.target,
                valuations: s.valuations,
                details: Self.details([s.income, s.expenses])
            )
            if empty {
                self.empty("No activity in this period", "No income or expenses are dated between \(ReportFormat.day(s.beginDate)) and \(ReportFormat.day(s.endDate)).")
            } else {
                columns(
                    card(s.income, "Income", target: s.target),
                    VStack(alignment: .leading, spacing: 14) {
                        card(s.expenses, "Expenses", target: s.target)
                        ReportLearnCard(topics: [.incomeStatement, .conversion])
                    }
                )
            }
        }
    }

    /// Two columns on a wide window, one on iPhone or at large text sizes.
    @ViewBuilder
    private func columns(_ left: some View, _ right: some View) -> some View {
        #if os(macOS)
        if typeSize.isAccessibilitySize {
            VStack(alignment: .leading, spacing: 14) { left; right }
        } else {
            HStack(alignment: .top, spacing: 16) {
                left.frame(maxWidth: .infinity, alignment: .top)
                right.frame(maxWidth: .infinity, alignment: .top)
            }
        }
        #else
        VStack(alignment: .leading, spacing: 14) { left; right }
        #endif
    }

    private func card(
        _ section: ReportSection, _ title: String, target: String?,
        extra: (label: String, detail: String, value: ReportValue)? = nil
    ) -> some View {
        #if os(macOS)
        let expanded = true
        #else
        let expanded = false
        #endif
        return ReportSectionCard(
            section: section, title: title, target: target, extra: extra,
            initiallyExpanded: expanded,
            destination: { line, subtree in
                // A register shows exactly one account's own postings, so a
                // line opens one only when its figure is that (no sub-accounts
                // in the report); a parent offers its own postings as a
                // separate action. Not for a historical, deleted account.
                // Dates are the shown report's.
                guard !subtree, let id = line.accountId, store.account(byId: id) != nil,
                      let result = model.result, let range = model.drillRange(for: result) else { return nil }
                return AnyView(AccountRegisterView(
                    accountId: id, tree: tree, store: store, client: client,
                    initialRange: range, includeSubaccounts: false
                ))
            }
        )
    }

    /// Section totals and every line, for the board's strip.
    private static func details(_ sections: [ReportSection]) -> [ReportValue] {
        sections.flatMap { [$0.total] + $0.lines.map(\.total) }
    }

    private func empty(_ title: String, _ detail: String) -> some View {
        ContentUnavailableView(title, systemImage: "chart.bar.doc.horizontal", description: Text(detail))
            .frame(maxWidth: .infinity)
            .accessibilityIdentifier("reports.empty")
    }
}
