import Charts
import SwiftUI
import LdgrSwift

/// Net worth over time: the board (latest point and where the range
/// started), a line chart, and the same numbers as a table, so the chart
/// never hides a figure.
struct NetWorthReportView: View {
    let series: NetWorthSeries
    @State private var showAll = false

    @Environment(\.displayPrecisions) private var precisions
    private var format: ReportFormat { ReportFormat(precisions: precisions) }

    /// One plotted value: a converted figure (with a target) or one
    /// commodity's amount. `Double` places the mark only; every figure shown
    /// as text is the exact string. A point whose value is unknown breaks
    /// the line (a new `segment`) instead of being bridged.
    private struct Plot: Identifiable {
        let date: Date
        let civil: String
        let series: String
        let segment: String
        let y: Double
        /// The exact figure this mark stands for, for VoiceOver.
        let text: String
        let partial: Bool
        var id: String { "\(civil)|\(series)" }
    }

    private var plots: [Plot] {
        let keys: [String] = series.target.map { [$0] }
            ?? Array(Set(series.points.flatMap { $0.value.amounts.map(\.commodity) })).sorted()
        var out: [Plot] = []
        for key in keys {
            var segment = 0
            for p in series.points {
                guard let date = CivilDate.date(from: p.date) else { continue }
                let v = p.value
                let exact: String?
                if series.target != nil {
                    exact = v.converted
                } else if let a = v.amounts.first(where: { $0.commodity == key }) {
                    exact = a.amount
                } else {
                    // Zero amounts are left out of lists: absent means zero
                    // unless this commodity (or an unknown one) is missing.
                    let missing = v.inexact.contains(key) || v.incomplete.contains(key) || v.isIncompleteUnknown
                    exact = missing ? nil : "0"
                }
                guard let exact, let y = Double(exact) else { segment += 1; continue }
                let partial = v.isPartial || v.isFlagged
                let text = "\(format.number(exact, commodity: key)) \(key)\(partial ? ", partial" : "")"
                out.append(Plot(date: date, civil: p.date, series: key, segment: "\(key)#\(segment)",
                                y: y, text: text, partial: partial))
            }
        }
        return out
    }

    var body: some View {
        VStack(alignment: .leading, spacing: 14) {
            if let last = series.points.last {
                ReportBoard(
                    title: "Net worth · \(series.interval.label)",
                    detail: series.target.map { "Value in \($0)" } ?? "Native amounts",
                    figures: boardFigures(last: last),
                    operators: ["→"],
                    target: series.target,
                    valuations: shownValuations(last: last)
                )
            }
            chart
            table
        }
    }

    private func boardFigures(last: NetWorthPoint) -> [ReportBoard.Figure] {
        var figures: [ReportBoard.Figure] = []
        if let first = series.points.first, first.date != last.date {
            figures.append(.init(label: "First point · \(ReportFormat.day(first.date))", value: first.value))
        }
        figures.append(.init(label: "Last point · \(ReportFormat.day(last.date))", value: last.value))
        return figures
    }

    /// The prices behind both figures on the board.
    private func shownValuations(last: NetWorthPoint) -> [Valuation] {
        var out = last.valuations
        if let first = series.points.first, first.date != last.date {
            out += first.valuations.filter { !out.contains($0) }
        }
        return out
    }

    private var chart: some View {
        let data = plots
        let several = Set(data.map(\.series)).count > 1
        return Chart(data) { p in
            LineMark(x: .value("Date", p.date), y: .value("Net worth", p.y), series: .value("Segment", p.segment))
                .foregroundStyle(by: .value("Commodity", p.series))
                // Commodities differ by dash pattern, not colour alone.
                .lineStyle(by: .value("Commodity", p.series))
            PointMark(x: .value("Date", p.date), y: .value("Net worth", p.y))
                .foregroundStyle(by: .value("Commodity", p.series))
                .symbol {
                    // Hollow when the point is partial; the table says so in words.
                    Circle()
                        .strokeBorder(Color("LedgerInk"), lineWidth: 2)
                        .background(Circle().fill(p.partial ? Color.clear : Color("LedgerInk")))
                        .frame(width: 7, height: 7)
                }
                .accessibilityLabel(ReportFormat.day(p.civil))
                .accessibilityValue(p.text)
        }
        .chartForegroundStyleScale(range: [Color("LedgerInk")])
        .chartLegend(several ? .visible : .hidden)
        .frame(height: 180)
        .padding(12)
        .background(cardFill)
        .clipShape(RoundedRectangle(cornerRadius: 10))
        .accessibilityIdentifier("reports.netWorth.chart")
        .accessibilityHint("Dates whose value is unavailable are missing from the chart; the table below lists every date.")
    }

    private func valueText(_ v: ReportValue) -> String {
        var text: String
        if let target = series.target, let c = v.converted {
            text = "\(format.number(c, commodity: target)) \(target)"
        } else if v.amounts.isEmpty {
            text = v.isFlagged ? "unavailable" : "0"
        } else {
            text = v.amounts.map(format.amount).joined(separator: ", ")
        }
        if v.isPartial || v.isFlagged { text += " · partial" }
        return text
    }

    private var table: some View {
        let rows = Array(series.points.reversed())
        let shown = showAll ? rows : Array(rows.prefix(4))
        return VStack(alignment: .leading, spacing: 6) {
            HStack {
                Text("By \(series.interval.noun)").font(.subheadline.weight(.semibold))
                Spacer()
                if rows.count > 4 {
                    Button { showAll.toggle() } label: {
                        Text(showAll ? "Show fewer" : "Show all \(rows.count)")
                            .frame(minHeight: 44)
                            .contentShape(Rectangle())
                    }
                    .font(.subheadline)
                    .buttonStyle(.plain)
                    .foregroundStyle(Color.brandAccent)
                    .accessibilityIdentifier("reports.netWorth.showAll")
                }
            }
            .foregroundStyle(Color("LedgerMuted"))
            .padding(.horizontal, 4)
            VStack(spacing: 0) {
                ForEach(Array(shown.enumerated()), id: \.element.id) { i, p in
                    if i > 0 { Divider() }
                    HStack(alignment: .firstTextBaseline) {
                        Text(ReportFormat.day(p.date))
                        Spacer()
                        VStack(alignment: .trailing, spacing: 1) {
                            Text(valueText(p.value))
                                .font(.body.monospacedDigit().weight(.semibold))
                                .foregroundStyle(Color("LedgerInk"))
                            ReportFlags(value: p.value)
                            if series.target != nil, !p.value.amounts.isEmpty {
                                Text(p.value.amounts.map(format.amount).joined(separator: ", "))
                                    .font(.caption.monospacedDigit()).foregroundStyle(Color("LedgerMuted"))
                            }
                            if !p.value.notConverted.isEmpty {
                                Text("Not converted: " + p.value.notConverted.map(format.amount).joined(separator: ", "))
                                    .font(.caption).foregroundStyle(Color("LedgerMuted"))
                            }
                            if !p.valuations.isEmpty {
                                Text(p.valuations.map(format.valuation).joined(separator: "; "))
                                    .font(.caption).foregroundStyle(Color("LedgerMuted"))
                            }
                        }
                        .multilineTextAlignment(.trailing)
                    }
                    .padding(.horizontal, 12)
                    .padding(.vertical, 8)
                    .accessibilityElement(children: .combine)
                    .accessibilityIdentifier("reports.netWorth.row")
                }
            }
            .background(cardFill)
            .clipShape(RoundedRectangle(cornerRadius: 10))
            .accessibilityIdentifier("reports.netWorth.table")
        }
    }

    private var cardFill: Color {
        #if os(macOS)
        Color(nsColor: .controlBackgroundColor)
        #else
        Color(.secondarySystemGroupedBackground)
        #endif
    }
}

extension ReportInterval {
    var label: String {
        switch self {
        case .month: "Monthly"
        case .quarter: "Quarterly"
        case .year: "Yearly"
        }
    }

    var noun: String { rawValue }
}
