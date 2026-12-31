import SwiftUI
import LdgrSwift

// Building blocks of the Reports screen (spec 001-reports, layout A "The
// Ledger Book"). Amounts arrive from Rust as exact, display-signed strings;
// these views only round them to each commodity's display precision and
// never add them up (N-05, N-08).

/// Amount text as shown.
struct ReportFormat {
    let precisions: DisplayPrecisions

    /// The number rounded for display, with the true minus sign.
    func number(_ amount: String, commodity: String) -> String {
        TransactionDraft.trueMinus(precisions.number(amount, commodity: commodity))
    }

    func amount(_ a: CommodityAmount) -> String {
        a.commodity.isEmpty ? number(a.amount, commodity: "") : "\(number(a.amount, commodity: a.commodity)) \(a.commodity)"
    }

    /// e.g. "1 EUR = 1.08 USD (1 Dec 2026)".
    func valuation(_ v: Valuation) -> String {
        "1 \(v.commodity) = \(number(v.price, commodity: "")) \(v.target) (\(ReportFormat.day(v.priceDate)))"
    }

    static func day(_ civil: String) -> String {
        CivilDate.date(from: civil)?.formatted(date: .abbreviated, time: .omitted) ?? civil
    }

    /// What a value is missing, in words; empty when complete.
    static func problems(_ v: ReportValue) -> [String] {
        var out: [String] = []
        if !v.notConverted.isEmpty {
            out.append("Not converted: " + v.notConverted.map(\.commodity).joined(separator: ", "))
        }
        if !v.incomplete.isEmpty {
            out.append("Incomplete: " + v.incomplete.joined(separator: ", "))
        }
        if v.isIncompleteUnknown { out.append("An amount couldn't be worked out") }
        if !v.inexact.isEmpty {
            out.append("Too large to total exactly: " + v.inexact.joined(separator: ", "))
        }
        if v.isConvertedInexact { out.append("A conversion couldn't be made exactly") }
        return out
    }
}

/// The report's one board: its equation as figures, and a strip stating in
/// words whether the report is complete. The dot repeats the words: light
/// blue when complete, ember when something is missing.
struct ReportBoard: View {
    struct Figure: Identifiable {
        let label: String
        let value: ReportValue
        var id: String { label }
    }

    let title: String
    let detail: String
    let figures: [Figure]
    /// Operators drawn between figures, e.g. ["−", "="].
    let operators: [String]
    let target: String?
    let valuations: [Valuation]
    /// Every other value the screen shows (section totals and lines), so the
    /// strip also reports what is missing below the headline figures.
    var details: [ReportValue] = []

    @Environment(\.displayPrecisions) private var precisions
    @Environment(\.dynamicTypeSize) private var typeSize
    #if os(iOS)
    @Environment(\.horizontalSizeClass) private var sizeClass
    #endif

    private var format: ReportFormat { ReportFormat(precisions: precisions) }

    /// Narrow screens lead with the last figure (the result) and put the
    /// others beneath it.
    private var leadWithResult: Bool {
        #if os(iOS)
        sizeClass == .compact || typeSize.isAccessibilitySize
        #else
        typeSize.isAccessibilitySize
        #endif
    }

    var body: some View {
        VStack(alignment: .leading, spacing: 0) {
            HStack(alignment: .firstTextBaseline) {
                Text(title)
                Spacer(minLength: 8)
                Text(detail).multilineTextAlignment(.trailing)
            }
            .font(.footnote)
            .foregroundStyle(Color("LedgerBoardSecondary"))
            .padding(.horizontal, 14)
            .padding(.top, 10)
            figuresView
                .padding(.horizontal, 14)
                .padding(.vertical, 10)
            strip
        }
        .background(Color("LedgerBoard"))
        .clipShape(RoundedRectangle(cornerRadius: 10))
        .accessibilityElement(children: .contain)
        .accessibilityIdentifier("reports.board")
    }

    @ViewBuilder
    private var figuresView: some View {
        if leadWithResult, let result = figures.last {
            VStack(alignment: .leading, spacing: 10) {
                figure(result, large: true)
                let rest = Array(figures.dropLast())
                let layout = typeSize.isAccessibilitySize
                    ? AnyLayout(VStackLayout(alignment: .leading, spacing: 8))
                    : AnyLayout(HStackLayout(alignment: .top, spacing: 12))
                layout {
                    ForEach(Array(rest.enumerated()), id: \.element.id) { i, f in
                        if i > 0, !typeSize.isAccessibilitySize { operatorView(operators[i - 1]) }
                        figure(f, large: false)
                    }
                }
            }
        } else {
            HStack(alignment: .top, spacing: 12) {
                ForEach(Array(figures.enumerated()), id: \.element.id) { i, f in
                    if i > 0 { operatorView(operators[i - 1]) }
                    figure(f, large: false)
                }
            }
        }
    }

    /// The equation's operators are drawn only when it holds as shown: every
    /// figure complete (nothing missing, unconverted or inexact) and on one
    /// basis, all converted to the target or all one commodity (an empty,
    /// complete figure is zero in any).
    private var commonBasis: Bool {
        let complete = figures.allSatisfy {
            !$0.value.isPartial && !$0.value.isFlagged && $0.value.notConverted.isEmpty
        }
        guard complete else { return false }
        if target != nil { return figures.allSatisfy { $0.value.converted != nil } }
        let sets = figures.map { Set($0.value.amounts.map(\.commodity)) }.filter { !$0.isEmpty }
        return sets.allSatisfy { $0.count == 1 && $0 == sets.first }
    }

    @ViewBuilder
    private func operatorView(_ op: String) -> some View {
        if commonBasis { operatorText(op) }
    }

    private func operatorText(_ op: String) -> some View {
        Text(op)
            .font(.title3)
            .foregroundStyle(Color("LedgerBoardSecondary"))
            .padding(.top, 18)
            .accessibilityHidden(true)
    }

    private func figure(_ f: Figure, large: Bool) -> some View {
        let lines = figureLines(f.value)
        return VStack(alignment: .leading, spacing: 2) {
            Text(f.label)
                .font(.caption)
                .foregroundStyle(Color("LedgerBoardSecondary"))
            // Several commodities stack, so each takes less room.
            let size: Font = lines.numbers.count > 1 ? .title3 : (large ? .largeTitle : .title2)
            ForEach(lines.numbers, id: \.self) { n in
                Text(n)
                    .font(size.monospacedDigit().weight(.semibold))
                    .foregroundStyle(Color("LedgerPaper"))
                    .lineLimit(1)
                    .minimumScaleFactor(0.6)
            }
            if !lines.caption.isEmpty {
                Text(lines.caption)
                    .font(.caption)
                    .foregroundStyle(Color("LedgerBoardSecondary"))
            }
        }
        .frame(maxWidth: .infinity, alignment: .leading)
        .accessibilityElement(children: .combine)
        .accessibilityIdentifier("reports.figure.\(f.label)")
    }

    /// The figure's numbers and its caption: converted when a target is set
    /// and something converted, else each commodity's amount.
    private func figureLines(_ v: ReportValue) -> (numbers: [String], caption: String) {
        let partial = v.isPartial || v.isFlagged ? " · partial" : ""
        if let target, let converted = v.converted {
            return ([format.number(converted, commodity: target)], target + partial)
        }
        switch v.amounts.count {
        case 0:
            return v.isFlagged || !v.notConverted.isEmpty ? (["—"], "unavailable") : (["0"], "")
        case 1:
            let a = v.amounts[0]
            return ([format.number(a.amount, commodity: a.commodity)], a.commodity + partial)
        default:
            return (v.amounts.map(format.amount), partial.isEmpty ? "" : "partial")
        }
    }

    private var strip: some View {
        let problems = (figures.map(\.value) + details).flatMap { ReportFormat.problems($0) }
        var seen = Set<String>()
        let unique = problems.filter { seen.insert($0).inserted }
        var sentence: String
        if unique.isEmpty {
            sentence = target.map { "Complete: every amount is valued in \($0)." } ?? "Complete."
        } else {
            sentence = "Partial. " + unique.joined(separator: ". ") + "."
        }
        if !valuations.isEmpty {
            let used = valuations.map(format.valuation).joined(separator: "; ")
            sentence += valuations.count == 1 ? " Price used: \(used)." : " Prices used: \(used)."
        }
        return HStack(alignment: .firstTextBaseline, spacing: 8) {
            Image(systemName: "circle.fill")
                .imageScale(.small)
                .foregroundStyle(unique.isEmpty ? Color("LedgerBoardSecondary") : Color("Ember"))
                .accessibilityHidden(true)
            Text(sentence)
                .foregroundStyle(Color("LedgerPaper"))
                .fixedSize(horizontal: false, vertical: true)
                // "Complete." alone doesn't say what is; VoiceOver names it.
                .accessibilityLabel("Report status: \(sentence)")
                .accessibilityIdentifier(unique.isEmpty ? "reports.status" : "reports.flag.partial")
        }
        .font(.footnote.weight(.medium))
        .padding(.horizontal, 14)
        .padding(.vertical, 9)
        .frame(maxWidth: .infinity, alignment: .leading)
        .background(Color("LedgerBoardStrip"))
    }
}

/// The amounts of one report line, trailing: each commodity's figure in ink
/// with its commodity under it, the converted value, and what's missing.
struct ReportAmounts: View {
    let value: ReportValue
    let target: String?
    var emphasized = false

    @Environment(\.displayPrecisions) private var precisions
    private var format: ReportFormat { ReportFormat(precisions: precisions) }

    var body: some View {
        VStack(alignment: .trailing, spacing: 1) {
            if value.amounts.isEmpty {
                Text(value.isFlagged ? "—" : "0")
                    .font(.body.monospacedDigit().weight(.semibold))
                    .foregroundStyle(Color("LedgerInk"))
            }
            ForEach(value.amounts, id: \.commodity) { a in
                Text(format.number(a.amount, commodity: a.commodity))
                    .font(.body.monospacedDigit().weight(emphasized ? .bold : .semibold))
                    .foregroundStyle(Color("LedgerInk"))
                Text(caption(for: a))
                    .font(.caption)
                    .foregroundStyle(Color("LedgerMuted"))
            }
            if let target, value.amounts.count > 1, let c = value.converted {
                Text("= \(format.number(c, commodity: target)) \(target)\(value.isPartial ? " · partial" : "")")
                    .font(.caption.monospacedDigit())
                    .foregroundStyle(Color("LedgerMuted"))
            }
        }
        .multilineTextAlignment(.trailing)
    }

    private func caption(for a: CommodityAmount) -> String {
        guard let target, a.commodity != target else { return a.commodity }
        if value.notConverted.contains(where: { $0.commodity == a.commodity }) {
            return "\(a.commodity) · not converted"
        }
        // The converted figure belongs to the whole value; show it once, under
        // a single-commodity amount, where it is that amount's conversion.
        if value.amounts.count == 1, let c = value.converted {
            let partial = value.isPartial || value.isFlagged ? " · partial" : ""
            return "\(a.commodity) · = \(format.number(c, commodity: target)) \(target)\(partial)"
        }
        return a.commodity
    }
}

/// A line's missing amounts, in words with a symbol (never colour alone).
struct ReportFlags: View {
    let value: ReportValue

    var body: some View {
        let problems = ReportFormat.problems(value).filter { !$0.hasPrefix("Not converted") }
        if !problems.isEmpty {
            Label(problems.joined(separator: " · "), systemImage: "exclamationmark.triangle")
                .font(.caption)
                .foregroundStyle(Color("EmberText"))
                .accessibilityIdentifier(value.isConvertedInexact || !value.inexact.isEmpty
                    ? "reports.flag.inexact" : "reports.flag.incomplete")
        }
    }
}

/// One section as a card: its accounts in their hierarchy, folding open
/// below their parents. A line that is an account opens its register for
/// the report's dates.
struct ReportSectionCard: View {
    let section: ReportSection
    let title: String
    let target: String?
    /// Extra line at the end (balance sheet equity's "Net income, not closed").
    var extra: (label: String, detail: String, value: ReportValue)?
    let initiallyExpanded: Bool
    /// The register for a line's postings: `subtree` is whether the figure
    /// it must match includes sub-accounts (`nil` when no register can).
    let destination: (ReportLine, Bool) -> AnyView?

    @State private var expanded: Set<String>?
    /// The register a parent's "own postings" action opened, built when the
    /// action ran so a later refresh can't change its account or dates.
    @State private var ownPostings: Route?

    struct Route: Hashable {
        let id = UUID()
        let view: AnyView
        static func == (a: Route, b: Route) -> Bool { a.id == b.id }
        func hash(into hasher: inout Hasher) { hasher.combine(id) }
    }

    @Environment(\.displayPrecisions) private var precisions

    /// A lone implicit root ("Assets") repeats the section header, so its
    /// children start the list.
    private var lines: [ReportLine] {
        let roots = section.lines.filter { $0.depth == 0 }
        if roots.count == 1, roots[0].accountId == nil {
            return section.lines.filter { $0.depth > 0 }
        }
        return section.lines
    }

    private var baseDepth: Int { lines.map(\.depth).min() ?? 0 }

    var body: some View {
        let all = lines
        let open = expanded ?? defaultExpanded(all)
        VStack(alignment: .leading, spacing: 6) {
            HStack(alignment: .firstTextBaseline) {
                Text(title).font(.subheadline.weight(.semibold))
                Spacer()
                Text(totalText)
                    .font(.subheadline.monospacedDigit())
                    .multilineTextAlignment(.trailing)
            }
            .foregroundStyle(Color("LedgerMuted"))
            .padding(.horizontal, 4)
            .accessibilityElement(children: .combine)
            .accessibilityIdentifier("reports.total.\(section.kind.rawValue)")

            if !all.isEmpty || extra != nil {
                VStack(spacing: 0) {
                    ForEach(Array(visible(all, open: open).enumerated()), id: \.element.id) { i, line in
                        if i > 0 { Divider() }
                        row(line, hasChildren: hasChildren(line, in: all), isOpen: open.contains(line.name))
                    }
                    if let extra {
                        if !all.isEmpty { Divider() }
                        extraRow(extra)
                    }
                }
                .background(cardFill)
                .clipShape(RoundedRectangle(cornerRadius: 10))
                .overlay { cardBorder }
            }
        }
        .accessibilityElement(children: .contain)
        .accessibilityIdentifier("reports.section.\(section.kind.rawValue)")
        .navigationDestination(item: $ownPostings) { route in route.view }
    }

    private var totalText: String {
        let f = ReportFormat(precisions: precisions)
        let total = section.total
        var parts: [String]
        if let target, let c = total.converted {
            parts = ["\(f.number(c, commodity: target)) \(target)"]
        } else {
            parts = total.amounts.map(f.amount)
            if parts.isEmpty { parts = [total.isFlagged ? "unavailable" : "0"] }
        }
        if total.isPartial || total.isFlagged { parts.append("partial") }
        return parts.joined(separator: " · ")
    }

    private func defaultExpanded(_ all: [ReportLine]) -> Set<String> {
        initiallyExpanded ? Set(all.map(\.name)) : []
    }

    private func hasChildren(_ line: ReportLine, in all: [ReportLine]) -> Bool {
        guard let i = all.firstIndex(of: line), i + 1 < all.count else { return false }
        return all[i + 1].depth > line.depth
    }

    /// Lines whose every ancestor is open.
    private func visible(_ all: [ReportLine], open: Set<String>) -> [ReportLine] {
        var out: [ReportLine] = []
        var closedBelow: Int?
        for line in all {
            if let d = closedBelow, line.depth > d { continue }
            closedBelow = nil
            out.append(line)
            if !open.contains(line.name), hasChildren(line, in: all) { closedBelow = line.depth }
        }
        return out
    }

    private func toggle(_ line: ReportLine) {
        var open = expanded ?? defaultExpanded(lines)
        if open.contains(line.name) { open.remove(line.name) } else { open.insert(line.name) }
        withAnimation(.easeOut(duration: 0.2)) { expanded = open }
    }

    @ViewBuilder
    private func row(_ line: ReportLine, hasChildren: Bool, isOpen: Bool) -> some View {
        let indent = CGFloat(line.depth - baseDepth) * 16
        HStack(alignment: .firstTextBaseline, spacing: 6) {
            Group {
                if hasChildren {
                    Button { toggle(line) } label: {
                        Image(systemName: "chevron.right")
                            .rotationEffect(.degrees(isOpen ? 90 : 0))
                            .font(.caption.weight(.semibold))
                            .foregroundStyle(Color("LedgerMuted"))
                            .frame(width: 44, height: 44)
                            .contentShape(Rectangle())
                    }
                    .buttonStyle(.plain)
                    .accessibilityLabel(isOpen ? "Collapse \(line.segment)" : "Expand \(line.segment)")
                    .accessibilityIdentifier("reports.toggle.\(line.name)")
                } else {
                    Color.clear.frame(width: 44, height: 1)
                }
            }
            .frame(height: 22)
            .padding(.leading, indent)
            if let destination = destination(line, hasChildren) {
                NavigationLink { destination } label: { rowLabel(line, hasChildren: hasChildren, isOpen: isOpen) }
                    .buttonStyle(.plain)
            } else {
                let own = hasChildren ? destination(line, false) : nil
                rowLabel(line, hasChildren: hasChildren, isOpen: isOpen)
                    .contextMenu {
                        if let own {
                            Button("Show \(line.segment)’s Own Postings", systemImage: "list.bullet") {
                                ownPostings = Route(view: own)
                            }
                        }
                    }
                    .accessibilityActions {
                        if let own {
                            Button("Show own postings") { ownPostings = Route(view: own) }
                        }
                    }
            }
        }
        .padding(.trailing, 12)
        .padding(.vertical, 9)
    }

    private func rowLabel(_ line: ReportLine, hasChildren: Bool, isOpen: Bool) -> some View {
        // A folded parent shows its subtree; an open one shows the same total
        // so the figure doesn't jump when it opens.
        let value = line.total
        return HStack(alignment: .firstTextBaseline) {
            VStack(alignment: .leading, spacing: 1) {
                Text(line.segment)
                    .font(line.depth - baseDepth == 0 ? .body.weight(.semibold) : .body)
                    .foregroundStyle(.primary)
                if hasChildren, !isOpen {
                    let count = lines.filter { $0.name.hasPrefix(line.name + ":") && $0.accountId != nil }.count
                    if count > 0 {
                        Text(count == 1 ? "1 account" : "\(count) accounts")
                            .font(.caption).foregroundStyle(Color("LedgerMuted"))
                    }
                }
                if line.isArchived {
                    Text("Archived").font(.caption).foregroundStyle(Color("LedgerMuted"))
                }
                ReportFlags(value: value)
            }
            Spacer(minLength: 8)
            ReportAmounts(value: value, target: target)
        }
        .contentShape(Rectangle())
        .accessibilityElement(children: .combine)
        .accessibilityIdentifier("reports.line.\(line.name)")
    }

    private func extraRow(_ extra: (label: String, detail: String, value: ReportValue)) -> some View {
        HStack(alignment: .firstTextBaseline) {
            Color.clear.frame(width: 44, height: 1)
            VStack(alignment: .leading, spacing: 1) {
                Text(extra.label).font(.body.weight(.semibold))
                Text(extra.detail).font(.caption).foregroundStyle(Color("LedgerMuted"))
                ReportFlags(value: extra.value)
            }
            Spacer(minLength: 8)
            ReportAmounts(value: extra.value, target: target)
        }
        .padding(.trailing, 12)
        .padding(.vertical, 9)
        .accessibilityElement(children: .combine)
        .accessibilityIdentifier("reports.line.netIncomeNotClosed")
    }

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
}

/// Short explanations behind the Learn links. Fuller documentation can
/// replace these later; the topics stay.
enum ReportTopic: String, Identifiable, CaseIterable {
    case balanceSheet, incomeStatement, netWorth, conversion, unclosed, flags
    var id: String { rawValue }

    var question: String {
        switch self {
        case .balanceSheet: "What a balance sheet shows"
        case .incomeStatement: "What an income statement shows"
        case .netWorth: "How net worth over time is counted"
        case .conversion: "Why some amounts aren’t converted"
        case .unclosed: "Net income, not closed"
        case .flags: "Incomplete and inexact amounts"
        }
    }

    var answer: String {
        switch self {
        case .balanceSheet:
            "A balance sheet shows what you own (assets) and what you owe (liabilities) on a date, counting every transaction up to and including that day. Assets minus liabilities is your net worth. Equity is the other side of the books: your opening balances, plus the income and expenses you haven’t closed yet, so assets minus liabilities always equals equity."
        case .incomeStatement:
            "An income statement shows what came in (income) and what went out (expenses) during a period, both days included. Income minus expenses is your net income for the period. Transfers between your own accounts don’t appear here."
        case .netWorth:
            "Each point is your net worth, assets minus liabilities, at the end of a month, quarter or year, and on the last day of the range. A point is the same figure the balance sheet shows for that date."
        case .conversion:
            "ldgr converts an amount only with a price you entered for that commodity in the chosen currency, dated on or before the report’s date; the latest such price is used. It doesn’t turn a price around or chain prices through a third commodity. An amount without such a price stays in its own commodity, listed as not converted, and the total is marked partial. It is never counted as zero. Add prices under Accounts › Commodities & Prices."
        case .unclosed:
            "ldgr doesn’t write closing entries. Instead, the balance sheet adds your income minus expenses up to its date to equity as “Net income, not closed”, so the two sides of the books still match."
        case .flags:
            "Every total is exact. An amount that can’t be read or worked out, from older or imported data, is left out of the totals it belongs to and they are marked incomplete. A total too large to represent exactly is marked inexact instead of being rounded. Other commodities are unaffected. The account’s register shows the transactions involved."
        }
    }
}

struct ReportLearnCard: View {
    let topics: [ReportTopic]
    @State private var shown: ReportTopic?

    var body: some View {
        VStack(alignment: .leading, spacing: 6) {
            Text("Learn")
                .font(.subheadline.weight(.semibold))
                .foregroundStyle(Color("LedgerMuted"))
                .padding(.horizontal, 4)
            VStack(spacing: 0) {
                ForEach(Array(topics.enumerated()), id: \.element) { i, topic in
                    if i > 0 { Divider() }
                    Button { shown = topic } label: {
                        HStack {
                            Label(topic.question, systemImage: "book")
                            Spacer()
                            Image(systemName: "chevron.right").font(.caption).foregroundStyle(Color("LedgerMuted"))
                        }
                        .padding(.horizontal, 12)
                        .padding(.vertical, 10)
                        .contentShape(Rectangle())
                    }
                    .buttonStyle(.plain)
                    .foregroundStyle(Color.brandAccent)
                    .accessibilityIdentifier("reports.learn.\(topic.rawValue)")
                }
            }
            #if os(macOS)
            .background(Color(nsColor: .controlBackgroundColor))
            #else
            .background(Color(.secondarySystemGroupedBackground))
            #endif
            .clipShape(RoundedRectangle(cornerRadius: 10))
        }
        .sheet(item: $shown) { topic in
            NavigationStack {
                ScrollView {
                    Text(topic.answer)
                        .frame(maxWidth: 560, alignment: .leading)
                        .padding()
                        .accessibilityIdentifier("reports.learn.text")
                }
                .navigationTitle(topic.question)
                #if os(iOS)
                .navigationBarTitleDisplayMode(.inline)
                #endif
                .toolbar {
                    ToolbarItem(placement: .confirmationAction) {
                        Button("Done") { shown = nil }
                            .macDefaultAction()
                    }
                }
            }
            #if os(macOS)
            .frame(minWidth: 420, minHeight: 240)
            #endif
        }
    }
}
