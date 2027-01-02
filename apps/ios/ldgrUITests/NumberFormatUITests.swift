import XCTest

/// Spec 006 (#431, R-11): amounts read in the owner's number format,
/// the same on every screen. The app is launched in a region (`-AppleLocale`)
/// with English labels (`-AppleLanguages`), so identifiers and titles stay
/// the same while numbers follow the region. The demo ledger: Assets 55182.63,
/// Checking 4820.15, Rent 1950.00; the grouping fixture adds a reserve of
/// 1234567.89 (Assets 1289750.52).
final class NumberFormatUITests: LdgrUITestCase {
    @MainActor
    private func start(region: String, fixture: String = "demo") throws {
        makeApp("format-\(region)-\(fixture)", fixture: fixture)
        app.launchArguments += ["-AppleLocale", region, "-AppleLanguages", "(en)"]
        app.launch()
        try unlock(password: Self.fixturePassword)
        try openSection("Reports")
    }

    @MainActor
    private func openChecking() throws {
        try openSection("Accounts")
        let checking = element("account.Assets:Bank:Checking")
        try waitFor(checking)
        open(checking)
        #if os(macOS)
        // On a runner whose window wasn't key, the first click only activates it.
        if !element("register.balance").waitForExistence(timeout: 5) { open(checking) }
        #endif
        try waitFor(element("register.balance"))
    }

    /// German: `.` groups and `,` separates decimals on every screen; Checking's
    /// balance reads the same on Reports, Accounts and its register, and Rent
    /// the same in the transactions list (SC-001, SC-002).
    @MainActor
    func testGermanAmountsReadTheSameOnEveryScreen() throws {
        try start(region: "de_DE")
        try waitFor(element("reports.figure.Assets"), toShow: "55.182,63")
        try waitFor(element("reports.figure.Liabilities"), toShow: "1.284,33")
        #if os(iOS)
        let bank = element("reports.toggle.Assets:Bank")
        try reveal(bank)
        open(bank)
        #endif
        let line = element("reports.line.Assets:Bank:Checking")
        try reveal(line)
        try waitFor(line, toShow: "4.820,15")

        try openSection("Accounts")
        try waitFor(element("account.Assets"), toShow: "55.182,63 USD")
        try waitFor(element("account.Assets:Bank:Checking"), toShow: "4.820,15 USD")
        try openChecking()
        try waitFor(element("register.balance"), toShow: "4.820,15 USD")

        try openSection("Transactions")
        let rent = element("tx.row.Rent")
        try reveal(rent)
        try waitFor(rent, toShow: "1.950,00")
    }

    /// French: groups of three with the narrow no-break space (SC-001).
    @MainActor
    func testFrenchGroupingUsesNarrowSpaces() throws {
        try start(region: "fr_FR")
        try waitFor(element("reports.figure.Assets"), toShow: "55\u{202F}182,63")
        try openSection("Accounts")
        try waitFor(element("account.Assets:Bank:Checking"), toShow: "4\u{202F}820,15 USD")
    }

    /// Indian English: a group of three, then groups of two (SC-001).
    @MainActor
    func testIndianGroupingOnTheGroupingFixture() throws {
        try start(region: "en_IN", fixture: "grouping")
        try waitFor(element("reports.figure.Assets"), toShow: "12,89,750.52")
        try openSection("Accounts")
        let reserve = element("account.Assets:Bank:Reserve")
        try reveal(reserve)
        try waitFor(reserve, toShow: "12,34,567.89 USD")
        try waitFor(element("account.Assets:Bank:Checking"), toShow: "4,820.15 USD")
    }

    /// The amount field keeps the stored amount with only the region's decimal
    /// separator, so it saves back unchanged (FR-005); the read-only inferred
    /// amount is grouped. The Mac inspector shows Rent's two postings, the
    /// iPhone its From → To amount.
    @MainActor
    func testEditorFieldStaysUngrouped() throws {
        try start(region: "de_DE")
        try openSection("Transactions")
        let rent = element("tx.row.Rent")
        try reveal(rent)
        try open(rent, showing: element("tx.payee"))
        #if os(macOS)
        let field = element("tx.leg.0.amount")
        #else
        let field = element("tx.amount")
        #endif
        try waitFor(field, toBe: "the stored amount, ungrouped") { ($0.value as? String) == "1950,00" }
        #if os(macOS)
        try waitFor(element("tx.balance"), toShow: "\u{2212}1.950,00 USD")
        #endif
    }

    /// The register finds an amount written as it's shown (FR-008, SC-005).
    @MainActor
    func testSearchFindsTheAmountAsShown() throws {
        for (region, term) in [("en_US", "1,950.00"), ("de_DE", "1.950,00")] {
            try start(region: region)
            try openChecking()
            let search = app.searchFields.firstMatch
            #if os(iOS)
            // The search field sits above the list until it's pulled down.
            if !search.waitForExistence(timeout: 3) { element("register.balance").swipeDown() }
            #endif
            try waitFor(search)
            open(search)
            search.typeText(term)
            try waitFor(text("Rent"))
            XCTAssertTrue(text("Payroll Acme Co").waitForNonExistence(timeout: 10),
                          "\(region): \(term) should find only Rent")
            app.terminate()
        }
    }
}
