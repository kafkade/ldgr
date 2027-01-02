import XCTest

/// N-09 (SC-005; spec 008 FR-015): each report, and the Dashboard, under 1 s
/// on the N-09 ledger (`LDGR_FIXTURE=n09`:
/// 50,000 transactions, 150,000 postings, ten years of monthly prices), with
/// "today" pinned to 2025-12-31. Opt-in: run with `TEST_RUNNER_LDGR_PERF=1`
/// (see apps/ios/README.md). The first launch imports the ledger.
///
/// Each sample is one report request, timed twice:
/// - `app`: in the app, from the first request not yet answered to the
///   main-queue turn after the update showing its report (read from the
///   Debug-only `reports.debug.shown` element; not a frame-presented signal).
///   The test fails if any sample reaches 1 s.
/// - `observed`: from the UI test's action until it sees that report, an
///   upper bound dominated by XCUITest's own waits. Reported only.
///
/// Only the Dashboard, the first screen, is sampled cold: "cold" is the first
/// screen after unlock on a fresh vault, "process-cold" the same after
/// relaunching the app (the operating system may still cache the file). The
/// Dashboard's time comes from its own Debug-only `dashboard.debug.shown`
/// ("load|ms"). The balance sheet is sampled "first" when Reports opens; the
/// other samples are a preset or currency change ("first", "target change")
/// or a switch between reports already loaded ("warm").
final class ReportsPerformanceUITests: LdgrUITestCase {
    private struct Shown {
        let load: Int
        let kind, target, begin, end, interval: String
        let points: Int
        let ms: Double
    }

    private struct Sample {
        let report, basis, mode: String
        let app, observed: Double
    }

    private var samples: [Sample] = []
    private var lastLoad = 0

    override func setUpWithError() throws {
        try XCTSkipUnless(ProcessInfo.processInfo.environment["LDGR_PERF"] == "1",
                          "Performance runs are opt-in (LDGR_PERF=1)")
    }

    @MainActor
    func testReportTimingsOnTheN09Ledger() throws {
        makeApp("perf", fixture: "n09")
        app.launchEnvironment["LDGR_TODAY"] = "2025-12-31"
        app.launchEnvironment["LDGR_PERF"] = "1"

        for launch in 1...2 {
            app.launch()
            lastLoad = 0
            // The first launch imports the N-09 ledger before the unlock screen.
            try waitFor(element("unlock.password"), timeout: 600)
            try type(Self.fixturePassword, into: "unlock.password")
            let submit = element("unlock.submit")
            try waitFor(submit, toBe: "enabled") { $0.isEnabled }
            try measureDashboard(launch == 1 ? "cold" : "process-cold") {
                open(submit)
            }
            if launch == 2 { break }

            try measure("balance sheet", "native", "first",
                        expect: ("balanceSheet", "-", "2025-12-31", "2025-12-31", 0), timeout: 120) {
                try openSection("Reports")
            }

            // One-year income statement and ten years of monthly net worth.
            try chooseReport(iPhone: "Income", mac: "Income Statement")
            _ = try waitForShown(kind: "incomeStatement", target: "-", begin: "2025-12-01", end: "2025-12-31")
            try measure("income statement, one year", "native", "first",
                        expect: ("incomeStatement", "-", "2025-01-01", "2025-12-31", 0)) {
                try choose("Year to Date", in: "reports.period")
            }
            try chooseReport(iPhone: "Net Worth", mac: "Net Worth")
            _ = try waitForShown(kind: "netWorth", target: "-", begin: "2025-01-01", end: "2025-12-31", points: 12)
            try measure("net worth, 10 years monthly", "native", "first",
                        expect: ("netWorth", "-", "2016-01-01", "2025-12-31", 120)) {
                try choose("All Time", in: "reports.range")
            }

            try rounds(target: "-")
            try measure("net worth, 10 years monthly", "USD", "target change",
                        expect: ("netWorth", "USD", "2016-01-01", "2025-12-31", 120)) {
                try choose("USD", in: "reports.valueIn")
            }
            try rounds(target: "USD")
            app.terminate()
        }
        report()
    }

    /// Three rounds of balance sheet → income statement → net worth.
    @MainActor
    private func rounds(target: String) throws {
        let basis = target == "-" ? "native" : target
        for _ in 1...3 {
            try measure("balance sheet", basis, "warm",
                        expect: ("balanceSheet", target, "2025-12-31", "2025-12-31", 0)) {
                try chooseReport(iPhone: "Balance", mac: "Balance Sheet")
            }
            try measure("income statement, one year", basis, "warm",
                        expect: ("incomeStatement", target, "2025-01-01", "2025-12-31", 0)) {
                try chooseReport(iPhone: "Income", mac: "Income Statement")
            }
            try measure("net worth, 10 years monthly", basis, "warm",
                        expect: ("netWorth", target, "2016-01-01", "2025-12-31", 120)) {
                try chooseReport(iPhone: "Net Worth", mac: "Net Worth")
            }
        }
    }

    /// Run `action` and wait for the next report drawn, which must be the
    /// expected one; record both timings.
    @MainActor
    private func measure(
        _ report: String, _ basis: String, _ mode: String,
        expect: (kind: String, target: String, begin: String, end: String, points: Int),
        timeout: TimeInterval = 60,
        file: StaticString = #filePath, line: UInt = #line,
        _ action: () throws -> Void
    ) throws {
        let start = Date()
        try action()
        let shown = try waitForShown(
            kind: expect.kind, target: expect.target, begin: expect.begin, end: expect.end,
            points: expect.points, timeout: timeout, file: file, line: line
        )
        let observed = Date().timeIntervalSince(start) * 1000
        samples.append(Sample(report: report, basis: basis, mode: mode, app: shown.ms, observed: observed))
    }

    /// Run `action` and wait for the Dashboard's first figures; record both
    /// timings.
    @MainActor
    private func measureDashboard(
        _ mode: String, file: StaticString = #filePath, line: UInt = #line, _ action: () throws -> Void
    ) throws {
        let start = Date()
        try action()
        let marker = element("dashboard.debug.shown")
        var ms: Double?
        let deadline = Date().addingTimeInterval(120)
        while ms == nil, Date() < deadline {
            if marker.exists {
                let f = shown(marker).split(separator: "|").map(String.init)
                if f.count == 2 { ms = Double(f[1]) }
            }
            if ms == nil { RunLoop.current.run(until: Date().addingTimeInterval(0.01)) }
        }
        guard let ms else {
            throw failure("The Dashboard wasn't drawn within 120 s\(screenState())", file: file, line: line)
        }
        let observed = Date().timeIntervalSince(start) * 1000
        samples.append(Sample(report: "dashboard", basis: "native", mode: mode, app: ms, observed: observed))
    }

    /// Wait for a report drawn after the last one seen that is exactly the
    /// expected request (net worth monthly); any other load in between is
    /// skipped and listed if the wait times out.
    @MainActor
    private func waitForShown(
        kind: String, target: String, begin: String, end: String, points: Int = 0,
        timeout: TimeInterval = 60, file: StaticString = #filePath, line: UInt = #line
    ) throws -> Shown {
        let interval = kind == "netWorth" ? "month" : "-"
        let marker = element("reports.debug.shown")
        let deadline = Date().addingTimeInterval(timeout)
        var skipped: [String] = []
        while Date() < deadline {
            if marker.exists, let shown = parse(self.shown(marker)), shown.load > lastLoad {
                lastLoad = shown.load
                if shown.kind == kind, shown.target == target, shown.begin == begin, shown.end == end,
                   shown.interval == interval, shown.points == points {
                    return shown
                }
                skipped.append(self.shown(marker))
            }
            RunLoop.current.run(until: Date().addingTimeInterval(0.01))
        }
        throw failure("No \(kind) (\(target)) \(begin)…\(end) drawn after load \(lastLoad) within "
                      + "\(Int(timeout)) s; drawn instead: \(skipped)", file: file, line: line)
    }

    private func parse(_ text: String) -> Shown? {
        let f = text.split(separator: "|", omittingEmptySubsequences: false).map(String.init)
        guard f.count == 8, let load = Int(f[0]), let points = Int(f[6]), let ms = Double(f[7]) else { return nil }
        return Shown(load: load, kind: f[1], target: f[2], begin: f[3], end: f[4], interval: f[5],
                     points: points, ms: ms)
    }

    /// Print and attach every sample, then fail if any report took 1 s or more.
    private func report() {
        #if os(iOS)
        let platform = "iphone"
        #else
        let platform = "mac"
        #endif
        let lines = samples.map {
            String(format: "N09 %@ | %@ | %@ | %@ | app %.1f ms | observed %.1f ms",
                   platform, $0.report, $0.basis, $0.mode, $0.app, $0.observed)
        }
        let text = lines.joined(separator: "\n")
        print(text)
        let attachment = XCTAttachment(string: text)
        attachment.name = "N-09 report timings (\(platform))"
        attachment.lifetime = .keepAlways
        add(attachment)
        let slow = samples.filter { $0.app >= 1000 }
        XCTAssertTrue(slow.isEmpty, "Reports at or over 1 s: " + slow.map {
            "\($0.report) \($0.basis) \($0.mode) \(Int($0.app)) ms"
        }.joined(separator: "; "))
    }
}
