import Foundation
import LdgrSwift
import os

/// The Reports screen's state (R-10): which report, its dates, the optional
/// "value in" currency, and the last result. Reports are computed in Rust on
/// the client's owner actor; nothing here is persisted (D2, N-03), and the
/// model is discarded with the unlocked UI when the vault locks.
@MainActor
@Observable
final class ReportsModel {
    enum Kind: String, CaseIterable, Identifiable {
        case balanceSheet = "Balance Sheet"
        case incomeStatement = "Income Statement"
        case netWorth = "Net Worth"
        var id: String { rawValue }
        /// Short label for narrow segmented controls.
        var short: String {
            switch self {
            case .balanceSheet: "Balance"
            case .incomeStatement: "Income"
            case .netWorth: "Net Worth"
            }
        }
    }

    enum Result: Equatable {
        case balanceSheet(BalanceSheet)
        case incomeStatement(IncomeStatement)
        case netWorth(NetWorthSeries)
    }

    var kind: Kind = .balanceSheet
    /// Balance sheet date.
    var date = CivilDate.date(from: CivilDay.reportsToday.string) ?? Date()
    var incomePeriod: IncomePeriod = .thisMonth
    var incomeBegin = Date()
    var incomeEnd = Date()
    var netWorthRange: NetWorthRange = .last12Months
    var netWorthBegin = Date()
    var netWorthEnd = Date()
    var interval: ReportInterval = .month
    /// Value in this commodity; `nil` shows native amounts only (D2). Kept in
    /// memory only.
    var target: String?

    /// Currencies that prices are quoted in: the "Value in" choices.
    private(set) var targets: [String] = []
    private(set) var firstTransaction: CivilDay?
    private(set) var result: Result?
    private(set) var isLoading = false
    var errorMessage: String?
    /// Why the chosen range was refused; the previous report stays shown.
    private(set) var rangeError: String?

    private var request = 0
    /// A load's signpost interval, ended by ``markShown()`` once its report
    /// is on screen.
    private var pendingInterval: (load: Int, name: StaticString, state: OSSignpostIntervalState)?
    /// Changes with every published report, even an identical one, so the
    /// view can report that load as shown.
    private(set) var shownLoad = 0
    /// Signpost names are static and carry no data (N-03); they time a request
    /// to its result for the N-09 measurement.
    private static let signposter = OSSignposter(subsystem: "com.kafkade.ldgr", category: "reports")

    #if DEBUG
    /// For `ReportsPerformanceUITests` (`LDGR_PERF=1`): the last report
    /// committed to the view as "load|kind|target|begin|end|interval|points|ms",
    /// where ms runs from the first request not yet answered (a load replaced
    /// before it was shown doesn't restart it) to the main-queue turn after the
    /// update that shows the report. No amounts or names.
    private var debugRequested: ContinuousClock.Instant?
    private var debugPending: (load: Int, request: String)?
    private(set) var debugShown = ""
    #endif

    /// Identity of the current request; a change reloads.
    var requestKey: String {
        [kind.rawValue, CivilDate.string(from: date), incomePeriod.rawValue,
         CivilDate.string(from: incomeBegin), CivilDate.string(from: incomeEnd),
         netWorthRange.rawValue, CivilDate.string(from: netWorthBegin),
         CivilDate.string(from: netWorthEnd), interval.rawValue, target ?? "-"]
            .joined(separator: "|")
    }

    /// The first transaction's date if the request depends on it ("All Time"
    /// net worth), so other reports don't reload when it arrives.
    var firstTransactionKey: String {
        kind == .netWorth && netWorthRange == .allTime ? firstTransaction?.string ?? "-" : "-"
    }

    /// The income statement's inclusive range, or `nil` when it's invalid.
    func incomeRange(today: CivilDay = .reportsToday) -> (begin: String, end: String)? {
        if let r = incomePeriod.range(today: today) { return (r.begin.string, r.end.string) }
        let (b, e) = (CivilDate.string(from: incomeBegin), CivilDate.string(from: incomeEnd))
        return b <= e ? (b, e) : nil
    }

    func netWorthDates(today: CivilDay = .reportsToday) -> (begin: String, end: String)? {
        if let r = netWorthRange.range(today: today, firstTransaction: firstTransaction) {
            return (r.begin.string, r.end.string)
        }
        let (b, e) = (CivilDate.string(from: netWorthBegin), CivilDate.string(from: netWorthEnd))
        return b <= e ? (b, e) : nil
    }

    /// The register range a line of the *shown* report drills into: the
    /// income statement's period, or everything up to the balance sheet's
    /// date (from the first transaction).
    func drillRange(for result: Result) -> (begin: Date, end: Date)? {
        switch result {
        case .balanceSheet(let s):
            guard let end = CivilDate.date(from: s.date) else { return nil }
            let first = firstTransaction.flatMap { CivilDate.date(from: $0.string) } ?? end
            return (min(first, end), end)
        case .incomeStatement(let s):
            guard let b = CivilDate.date(from: s.beginDate), let e = CivilDate.date(from: s.endDate) else { return nil }
            return (b, e)
        case .netWorth:
            return nil
        }
    }

    /// Load the "Value in" choices and the first transaction's date.
    func loadContext(client: LdgrClient) async {
        let session = client.session
        do {
            let prices = try await client.listPrices(session: session)
            let first = try await client.firstTransactionDate(session: session)
            guard session != nil, client.session == session else { return }
            targets = Array(Set(prices.map(\.currency))).sorted()
            if let target, !targets.contains(target) { self.target = nil }
            firstTransaction = first.flatMap(CivilDay.init)
        } catch {
            // The report itself still loads; the menu just has no choices.
        }
    }

    /// End the pending load's interval: "shown" when the view reports that
    /// load drawn, "discarded" when a newer load replaces it. Device
    /// acceptance for N-09 is measured from the UI test as well.
    func markShown(load: Int? = nil, discarded: Bool = false) {
        guard let pending = pendingInterval, discarded || pending.load == load else { return }
        pendingInterval = nil
        #if DEBUG
        if !discarded, let debug = debugPending, debug.load == pending.load, let start = debugRequested {
            debugRequested = nil
            let elapsed = ContinuousClock.now - start
            let ms = Double(elapsed.components.seconds) * 1000
                + Double(elapsed.components.attoseconds) / 1e15
            debugShown = "\(debug.load)|\(debug.request)|\(String(format: "%.1f", ms))"
        }
        debugPending = nil
        #endif
        if discarded {
            Self.signposter.endInterval(pending.name, pending.state, "discarded")
        } else {
            Self.signposter.endInterval(pending.name, pending.state, "shown")
        }
    }

    #if DEBUG
    private static func describe(_ result: Result) -> String {
        switch result {
        case .balanceSheet(let s):
            "balanceSheet|\(s.target ?? "-")|\(s.date)|\(s.date)|-|0"
        case .incomeStatement(let s):
            "incomeStatement|\(s.target ?? "-")|\(s.beginDate)|\(s.endDate)|-|0"
        case .netWorth(let s):
            "netWorth|\(s.target ?? "-")|\(s.beginDate)|\(s.endDate)|\(s.interval.rawValue)|\(s.points.count)"
        }
    }
    #endif

    /// Compute the current report. A result for an outdated request, or from
    /// a session that has since ended, is discarded.
    func load(client: LdgrClient) async {
        request += 1
        let mine = request
        let session = client.session
        rangeError = nil
        let income = incomeRange()
        let worth = netWorthDates()
        if (kind == .incomeStatement && income == nil) || (kind == .netWorth && worth == nil) {
            // The last report stays shown; nothing is loading any more.
            rangeError = "The start date is after the end date."
            isLoading = false
            return
        }
        isLoading = true
        defer { if mine == request { isLoading = false } }
        let name: StaticString = switch kind {
        case .balanceSheet: "report.balanceSheet"
        case .incomeStatement: "report.incomeStatement"
        case .netWorth: "report.netWorth"
        }
        markShown(discarded: true)
        let state = Self.signposter.beginInterval(name)
        #if DEBUG
        if debugRequested == nil { debugRequested = .now }
        #endif
        // Measurements (N-09) count only intervals that end "shown", which
        // the view reports once the new report is drawn.
        var shown = false
        defer {
            if shown {
                pendingInterval = (mine, name, state)
                shownLoad = mine
            } else {
                Self.signposter.endInterval(name, state, "discarded")
            }
        }
        do {
            let loaded: Result = switch kind {
            case .balanceSheet:
                .balanceSheet(try await client.balanceSheet(
                    date: CivilDate.string(from: date), target: target, session: session))
            case .incomeStatement:
                .incomeStatement(try await client.incomeStatement(
                    begin: income!.begin, end: income!.end, target: target, session: session))
            case .netWorth:
                .netWorth(try await client.netWorthSeries(
                    begin: worth!.begin, end: worth!.end, interval: interval, target: target, session: session))
            }
            guard mine == request, !Task.isCancelled, session != nil, client.session == session else { return }
            #if DEBUG
            debugPending = (mine, Self.describe(loaded))
            #endif
            result = loaded
            errorMessage = nil
            shown = true
        } catch LdgrClientError.cancelled, LdgrClientError.vaultLocked {
            // Locked while loading: nothing to show.
        } catch {
            guard mine == request, !Task.isCancelled else { return }
            errorMessage = error.localizedDescription
        }
    }
}
