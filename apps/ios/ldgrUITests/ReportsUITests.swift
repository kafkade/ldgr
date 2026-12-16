import XCTest

/// J7 (R-10): reports over the demo ledger, with "today" pinned to
/// 2026-12-15 so presets give the same periods on every run. The reports
/// fixture adds 500.00 EUR (1.08 USD from 1 Dec) and 42 FUND with no price.
final class ReportsUITests: LdgrUITestCase {
    @MainActor
    private func start(_ fixture: String = "demo") throws {
        makeApp("reports-\(fixture)", fixture: fixture)
        app.launchEnvironment["LDGR_TODAY"] = "2026-12-15"
        app.launch()
        try unlock(password: Self.fixturePassword)
    }

    /// Pick a report from the segmented control.
    @MainActor
    private func chooseReport(iPhone: String, mac: String) throws {
        #if os(iOS)
        let segment = app.buttons[iPhone].firstMatch
        #else
        let segment = app.radioButtons[mac].exists ? app.radioButtons[mac].firstMatch : app.buttons[mac].firstMatch
        #endif
        try waitFor(segment)
        open(segment)
    }

    /// Reports is the first screen after unlock, and its balance sheet shows
    /// the demo ledger: assets 55182.63, Visa 1284.33, net worth 53898.30
    /// (SC-006: no navigation needed).
    @MainActor
    func testBalanceSheetIsTheFirstScreen() throws {
        try start()
        try waitFor(element("reports.board"))
        try waitFor(element("reports.figure.Assets"), toShow: "55182.63")
        try waitFor(element("reports.figure.Liabilities"), toShow: "1284.33")
        try waitFor(element("reports.figure.Net worth"), toShow: "53898.30")
        try waitFor(element("reports.status"))
        try waitFor(element("reports.line.netIncomeNotClosed"))
    }

    /// December's income statement: payroll 3412.00 in, rent and groceries
    /// 2036.42 out (FR-002).
    @MainActor
    func testIncomeStatementForTheMonth() throws {
        try start()
        try chooseReport(iPhone: "Income", mac: "Income Statement")
        try waitFor(element("reports.figure.Income"), toShow: "3412.00")
        try waitFor(element("reports.figure.Expenses"), toShow: "2036.42")
        try waitFor(element("reports.figure.Net income"), toShow: "1375.58")
    }

    /// Valued in USD: EUR converts with the price shown; FUND has no price and
    /// is listed as not converted, never as zero (FR-008, FR-009).
    @MainActor
    func testValueInShowsPriceUsedAndMissingPrices() throws {
        try start("reports")
        try waitFor(element("reports.board"))
        try choose("USD", in: "reports.valueIn")
        let partial = element("reports.flag.partial")
        try waitFor(partial, toShow: "Not converted: FUND")
        try waitFor(partial, toShow: "1 EUR = 1.08 USD")
    }

    /// A report line opens its account's register for the report's dates
    /// (FR-021).
    @MainActor
    func testLineOpensRegister() throws {
        try start()
        try waitFor(element("reports.board"))
        #if os(iOS)
        // Sections start folded on iPhone.
        let bank = element("reports.toggle.Assets:Bank")
        try reveal(bank)
        open(bank)
        #endif
        let checking = element("reports.line.Assets:Bank:Checking")
        try reveal(checking)
        open(checking)
        try waitFor(element("register.balance"), toShow: "4820.15 USD")
        try waitFor(text("Rent"))
    }

    /// Net worth over the last 12 months: 11 month ends and today, as a chart
    /// and a table (FR-003, FR-018).
    @MainActor
    func testNetWorthPointsAndTable() throws {
        try start()
        try chooseReport(iPhone: "Net Worth", mac: "Net Worth")
        try waitFor(element("reports.netWorth.chart"))
        let more = element("reports.netWorth.showAll")
        try reveal(more)
        try waitFor(more, toShow: "Show all 12")
    }

    /// Learn links explain a term in place.
    @MainActor
    func testLearnLinkExplains() throws {
        try start()
        let link = element("reports.learn.unclosed")
        try reveal(link)
        open(link)
        try waitFor(element("reports.learn.text"), toShow: "closing entries")
    }
}
