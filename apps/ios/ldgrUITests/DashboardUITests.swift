import XCTest

/// Spec 008: the Dashboard over the demo fixture (`UITestHooks.demoJournal`),
/// with "today" pinned to 2026-12-05. Expected figures are hand-computed in
/// specs/008-departure-board-dashboard/contracts/ffi-dashboard.md: net worth
/// 53,898.30 (52,522.72 at the end of November, so +1,375.58 this month), and
/// Checking opening December at 3,358.15 and standing at 4,820.15 from Dec 1.
final class DashboardUITests: LdgrUITestCase {
    @MainActor
    private func start(_ fixture: String = "demo") throws {
        makeApp("dashboard-\(fixture)", fixture: fixture)
        app.launchEnvironment["LDGR_TODAY"] = "2026-12-05"
        app.launch()
        try unlock(password: Self.fixturePassword)
    }

    /// Scroll until `target` can be hit. On the Mac the scroll goes to the
    /// Dashboard's own content: one sent to the window (`reveal`) doesn't move
    /// the Dashboard once another section has been shown (measured: 0 pt), so
    /// its lazily built tiles never appeared on the 1024×674 hosted runner.
    @MainActor
    private func revealOnDashboard(_ target: XCUIElement, file: StaticString = #filePath, line: UInt = #line) throws {
        #if os(macOS)
        let content = element("dashboard.nextDue")
        try waitFor(content, file: file, line: line)
        for _ in 0..<8 where !(target.exists && target.isHittable) {
            content.scroll(byDeltaX: 0, deltaY: -300)
        }
        try waitFor(target, timeout: 5, file: file, line: line)
        #else
        try reveal(target, file: file, line: line)
        #endif
    }

    /// US1, FR-001–FR-006, SC-002: the Dashboard is the first screen, with no
    /// tap, and its hero matches the demo ledger.
    @MainActor
    func testDemoDashboardAfterUnlock() throws {
        try start()
        try waitFor(element("dashboard.hero"))
        try waitFor(element("dashboard.netWorth"), toShow: "53,898.30 USD")
        try waitFor(element("dashboard.change"), toShow: "up 1,375.58 USD this month")
        try waitFor(element("dashboard.date"), toShow: "Dec 5, 2026")
        try waitFor(element("dashboard.chartTitle"), toShow: "Checking through December")
        let chart = element("dashboard.chart")
        try waitFor(chart, toShow: "Opened the month at 3,358.15 USD")
        try waitFor(chart, toShow: "today 4,820.15 USD")
        try waitFor(chart, toShow: "lowest 4,820.15 USD on Dec 1")
        XCTAssertFalse(element("dashboard.chartNote").exists, "the demo line is complete")
    }

    /// FR-014: a transaction added elsewhere moves the Dashboard's figures.
    @MainActor
    func testDashboardFollowsLedgerChanges() throws {
        try start()
        try waitFor(element("dashboard.netWorth"), toShow: "53,898.30 USD")
        try openSection("Transactions")
        let new = element("tx.new")
        try waitFor(new)
        try open(new, showing: element("tx.payee"))
        try type("25", into: "tx.amount")
        try choose("Assets:Bank:Checking", in: "tx.from")
        try choose("Expenses:Groceries", in: "tx.to")
        try type("USD", into: "tx.commodity")
        try type("Bakery", into: "tx.payee")
        try waitFor(element("tx.balance"), toShow: "Balanced")
        let save = element("tx.save")
        open(save)
        XCTAssertTrue(save.waitForNonExistence(timeout: 30), "The form is still open after saving")
        try openSection("Dashboard")
        try waitFor(element("dashboard.netWorth"), toShow: "53,873.30 USD")
        try waitFor(element("dashboard.change"), toShow: "up 1,350.58 USD")
        try waitFor(element("dashboard.chart"), toShow: "today 4,795.15 USD")
        try waitFor(element("dashboard.recent.Bakery"))
    }

    /// US2, FR-008, FR-009: Recent and the tiles, and where they lead.
    @MainActor
    func testRecentAndTiles() throws {
        try start()
        let joes = element("dashboard.recent.Trader Joe's")
        try reveal(joes)
        try waitFor(joes, toShow: "Groceries ← Visa")
        for payee in ["Rent", "Payroll Acme Co", "Opening balances"] {
            try reveal(element("dashboard.recent.\(payee)"))
        }

        // A row opens its transaction: the form on iPhone, the inspector on the Mac.
        try open(joes, showing: element("tx.payee"))
        try waitFor(element("tx.payee"), toBe: "Trader Joe's") { ($0.value as? String) == "Trader Joe's" }
        #if os(iOS)
        open(element("tx.cancel"))
        XCTAssertTrue(element("tx.payee").waitForNonExistence(timeout: 15), "the form is still open")
        #else
        try openSection("Dashboard")
        #endif

        // "All transactions" opens Transactions.
        let all = element("dashboard.allTransactions")
        try reveal(all, up: true)
        open(all)
        try waitFor(element("tx.new"))
        try openSection("Dashboard")
        // Coming back shows the last figures at once while they reload, not
        // "Loading…" (the hosted Mac runner scrolled an empty screen).
        XCTAssertTrue(element("dashboard.hero").waitForExistence(timeout: 2),
                      "returning to the Dashboard didn't keep its figures")

        // Tiles in ledger signs; one opens its register.
        let visa = element("dashboard.tile.Visa")
        try revealOnDashboard(visa)
        try waitFor(visa, toShow: "Visa, \u{2212}1,284.33 USD")
        try waitFor(element("dashboard.tile.Savings"), toShow: "18,400.00 USD")
        try waitFor(element("dashboard.tile.Brokerage"), toShow: "31,962.48 USD")
        let checking = element("dashboard.tile.Checking")
        try waitFor(checking, toShow: "4,820.15 USD")
        try open(checking, showing: element("register.balance"))
        try waitFor(element("register.balance"), toShow: "4,820.15 USD")
    }

    #if os(macOS)
    /// FR-017 (D5 = B): the Mac toolbar's Search and New Transaction.
    @MainActor
    func testMacSearchAndNewTransaction() throws {
        try start()
        let search = element("dashboard.search")
        try waitFor(search)
        open(search)
        let rent = element("tx.row.Rent")
        try waitFor(rent)
        // The search field has focus: typing filters the list at once.
        app.typeText("Rent")
        XCTAssertTrue(element("tx.row.Trader Joe's").waitForNonExistence(timeout: 15),
                      "the search didn't filter the list")
        try waitFor(rent)

        try openSection("Dashboard")
        let new = element("dashboard.new")
        try waitFor(new)
        try open(new, showing: element("tx.payee"))
        open(element("tx.cancel"))
    }
    #endif

    /// US3, FR-010: a new vault shows only the empty state, whose Add Account
    /// opens the new-account form.
    @MainActor
    func testNewVaultShowsOnlyTheEmptyState() throws {
        makeApp("dashboard-new")
        app.launch()
        try createVault()
        try waitFor(element("dashboard.empty"))
        try waitFor(element("dashboard.empty.import"))
        XCTAssertFalse(element("dashboard.netWorth").exists)
        XCTAssertFalse(element("dashboard.nextDue").exists)
        let add = element("dashboard.empty.addAccount")
        try waitFor(add)
        try open(add, showing: element("accountForm.name"))
    }

    /// US3, FR-011: no asset account named "…:Checking": net worth stays, the
    /// line gives way to an explanation.
    @MainActor
    func testNoCheckingAccount() throws {
        try start("no-checking")
        try waitFor(element("dashboard.netWorth"), toShow: "53,898.30 USD")
        try waitFor(element("dashboard.noChecking"))
        XCTAssertFalse(element("dashboard.chart").exists)
    }

    /// US3, FR-007: the alpha has no scheduled payments; the board says so.
    @MainActor
    func testNextDueIsEmptyInTheAlpha() throws {
        try start()
        let empty = element("dashboard.nextDue.empty")
        try reveal(empty)
        try waitFor(empty, toShow: "Scheduled payments come in a later version.")
    }

    #if os(iOS)
    /// US4, FR-013, SC-005: the Dashboard passes Apple's audit, top and bottom.
    @MainActor
    func testDashboardPassesAccessibilityAudit() throws {
        try start()
        try waitFor(element("dashboard.hero"))
        let log = ScreenAudit()
        try audit("dashboard", into: log)
        try reveal(element("dashboard.tile.Visa"))
        try audit("dashboard, scrolled", into: log)
        finish(log)
    }
    #endif
}
