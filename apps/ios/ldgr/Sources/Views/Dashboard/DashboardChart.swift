import Charts
import SwiftUI
import LdgrSwift

/// The followed account's balance through the month (spec 008, research R7):
/// a solid step line from the balance the month opened with to today, an
/// ember point on today, and the lowest day labelled. Nothing after today is
/// drawn; there is no forecast in the alpha.
///
/// Amounts arrive as exact strings. `Double` places the marks only; every
/// amount read or shown is the exact string through `DisplayPrecisions`.
struct DashboardChart: View {
    let month: DashboardMonth
    let monthBegin: String
    let monthEnd: String
    var height: CGFloat = 150

    @Environment(\.displayPrecisions) private var precisions
    @Environment(\.dynamicTypeSize) private var typeSize

    var body: some View {
        Chart {
            ForEach(points) { point in
                LineMark(
                    x: .value("Day", point.x),
                    y: .value("Balance", point.y),
                    series: .value("Part", point.segment)
                )
                .interpolationMethod(.stepStart)
                .lineStyle(StrokeStyle(lineWidth: 2.5, lineJoin: .round))
                .foregroundStyle(Color("LedgerInk"))
            }
            if let low = lowestPoint, low.day != month.days.last?.date {
                PointMark(x: .value("Day", low.x), y: .value("Balance", low.y))
                    .symbolSize(40)
                    .foregroundStyle(Color("LedgerInk"))
                    .annotation(
                        position: .bottom, alignment: .leading, spacing: 6,
                        overflowResolution: .init(x: .fit(to: .chart), y: .disabled)
                    ) {
                        Text(lowestText)
                            .font(.caption2.weight(.semibold))
                            .foregroundStyle(Color("LedgerInk"))
                    }
            }
            if let today = todayPoint {
                PointMark(x: .value("Day", today.x), y: .value("Balance", today.y))
                    .symbolSize(90)
                    .foregroundStyle(Color("Ember"))
                    .annotation(
                        position: .top, alignment: .center, spacing: 4,
                        overflowResolution: .init(x: .fit(to: .chart), y: .disabled)
                    ) {
                        Text(todayIsLowest ? "Today · \(lowestText)" : "Today")
                            .font(.caption2.weight(.semibold))
                            .foregroundStyle(Color("LedgerInk"))
                    }
            }
        }
        .chartXScale(domain: domainStart...domainEnd)
        .chartXAxis {
            AxisMarks(values: [domainStart]) { value in
                AxisTick()
                AxisValueLabel(anchor: .topLeading) { dayLabel(value) }
            }
            // The month's last day, kept inside the plot's trailing edge.
            AxisMarks(values: [domainEnd]) { value in
                AxisTick()
                AxisValueLabel(anchor: .topTrailing) {
                    Text(lastDayStart, format: .dateTime.month(.abbreviated).day())
                }
            }
        }
        .chartYScale(domain: .automatic(includesZero: true))
        .chartYAxis {
            AxisMarks(position: .leading) { _ in
                AxisGridLine()
                AxisValueLabel(format: FloatingPointFormatStyle<Double>.number.notation(.compactName))
            }
        }
        // Large text needs room for its axis labels, and headroom above the
        // plot for the "Today" label.
        .frame(height: typeSize.isAccessibilitySize ? height * 1.8 : height)
        .padding(.top, typeSize.isAccessibilitySize ? 28 : 10)
        .accessibilityElement(children: .ignore)
        .accessibilityLabel(summary)
        .accessibilityChartDescriptor(descriptor)
        .accessibilityIdentifier("dashboard.chart")
    }

    private func dayLabel(_ value: AxisValue) -> Text {
        guard let date = value.as(Date.self) else { return Text(verbatim: "") }
        return Text(date, format: .dateTime.month(.abbreviated).day())
    }

    // MARK: - Points

    struct Point: Identifiable {
        let id: Int
        /// The civil day whose end this point is (`nil` for the opening).
        let day: String?
        let x: Date
        let y: Double
        /// A new segment starts after a day without a balance.
        let segment: Int
    }

    private static let calendar = Calendar(identifier: .gregorian)

    private var domainStart: Date { CivilDate.date(from: monthBegin) ?? .now }
    private var lastDayStart: Date { CivilDate.date(from: monthEnd) ?? domainStart }
    private var domainEnd: Date { Self.endOfDay(lastDayStart) }

    private static func endOfDay(_ start: Date) -> Date {
        calendar.date(byAdding: .day, value: 1, to: start) ?? start
    }

    /// The opening at the start of the month, then each day's balance at its
    /// end, so the step rises where the day's postings are.
    private var points: [Point] {
        var out: [Point] = []
        var segment = 0
        var broken = false
        if let opening = month.opening.flatMap(Double.init) {
            out.append(Point(id: 0, day: nil, x: domainStart, y: opening, segment: segment))
        }
        for (i, day) in month.days.enumerated() {
            guard let balance = day.balance.flatMap(Double.init),
                  let start = CivilDate.date(from: day.date) else {
                broken = true
                continue
            }
            if broken {
                segment += 1
                broken = false
            }
            out.append(Point(id: i + 1, day: day.date, x: Self.endOfDay(start), y: balance, segment: segment))
        }
        return out
    }

    private var todayPoint: Point? {
        guard let last = month.days.last else { return nil }
        return points.last { $0.day == last.date }
    }

    private var lowestPoint: Point? {
        guard let lowest = month.lowest else { return nil }
        return points.first { $0.day == lowest.date }
    }

    private var todayIsLowest: Bool {
        month.lowest != nil && month.lowest?.date == month.days.last?.date
    }

    private var descriptor: DashboardChartDescriptor {
        DashboardChartDescriptor(
            title: "\(leaf) this month",
            summary: summary,
            points: month.days.compactMap { day in
                guard let balance = day.balance, let y = Double(balance) else { return nil }
                return .init(day: CivilDateText.string(day.date), y: y, label: withCommodity(balance))
            }
        )
    }

    private var leaf: String {
        month.accountName.split(separator: ":").last.map(String.init) ?? month.accountName
    }

    // MARK: - Text

    private func shown(_ amount: String) -> String {
        precisions.number(amount, commodity: month.commodity)
    }

    private var withCommodity: (String) -> String {
        { month.commodity.isEmpty ? shown($0) : "\(shown($0)) \(month.commodity)" }
    }

    /// "Lowest 4,820.15 · Dec 1".
    private var lowestText: String {
        guard let lowest = month.lowest, let balance = lowest.balance else { return "" }
        return "Lowest \(shown(balance)) · \(CivilDateText.string(lowest.date))"
    }

    /// The chart in words, for VoiceOver (FR-013).
    var summary: String {
        let first = month.days.first.map { CivilDateText.string($0.date) } ?? ""
        let last = month.days.last.map { CivilDateText.string($0.date) } ?? ""
        var parts = ["\(leaf), \(first) to \(last)."]
        if let opening = month.opening {
            parts.append("Opened the month at \(withCommodity(opening));")
        }
        if let today = month.days.last?.balance {
            parts.append("today \(withCommodity(today));")
        }
        if let lowest = month.lowest, let balance = lowest.balance {
            parts.append("lowest \(withCommodity(balance)) on \(CivilDateText.string(lowest.date)).")
        }
        if month.isIncomplete {
            parts.append("Some amounts can't be read, so part of the line is missing.")
        }
        return parts.joined(separator: " ")
    }
}

// VoiceOver's chart details and audio graph: one point per day, each read as
// its exact shown amount (research R7). Plain values, so it needn't run on
// the main actor.
struct DashboardChartDescriptor: AXChartDescriptorRepresentable {
    struct Point {
        let day: String
        let y: Double
        let label: String
    }

    let title: String
    let summary: String
    let points: [Point]

    func makeChartDescriptor() -> AXChartDescriptor {
        let values = points.map(\.y)
        let low = min(values.min() ?? 0, 0)
        let high = max(values.max() ?? 0, 0)
        let xAxis = AXCategoricalDataAxisDescriptor(title: "Day", categoryOrder: points.map(\.day))
        let yAxis = AXNumericDataAxisDescriptor(
            title: "Balance", range: low...high, gridlinePositions: []
        ) { value in value.formatted(.number) }
        let series = AXDataSeriesDescriptor(
            name: title,
            isContinuous: true,
            dataPoints: points.map { AXDataPoint(x: $0.day, y: $0.y, label: $0.label) }
        )
        return AXChartDescriptor(
            title: title, summary: summary, xAxis: xAxis, yAxis: yAxis, additionalAxes: [], series: [series]
        )
    }
}
