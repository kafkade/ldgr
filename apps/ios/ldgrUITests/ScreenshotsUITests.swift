import XCTest

/// Screenshots of the transaction, unlock, import, report and export screens
/// for design review, kept as test attachments. Opt-in: run with
/// `TEST_RUNNER_LDGR_SCREENSHOTS=1` and export them with
/// `xcrun xcresulttool export attachments`.
final class ScreenshotsUITests: LdgrUITestCase {
    private enum Look: String, CaseIterable {
        case light, dark, large
    }

    override func setUpWithError() throws {
        try XCTSkipUnless(ProcessInfo.processInfo.environment["LDGR_SCREENSHOTS"] == "1",
                          "Screenshots are opt-in (LDGR_SCREENSHOTS=1)")
    }

    @MainActor
    func testTransactionScreens() throws {
        for look in Look.allCases {
            try capture(look)
        }
    }

    /// Unlock, statement import (setup and review) and payee rules (J1, J5).
    @MainActor
    func testUnlockAndImportScreens() throws {
        for look in Look.allCases {
            makeApp("shots-import", fixture: "demo")
            app.launchEnvironment["LDGR_IMPORT_FIXTURE"] = "csv"
            launch(look)
            defer { app.terminate() }
            try waitFor(element("unlock.password"))
            shot("unlock", look)
            try unlock(password: Self.fixturePassword)
            try openSection("Transactions")
            open(element("tx.importStatement"))
            try choose("Assets:Bank:Checking", in: "import.account")
            shot("import-setup", look)
            open(element("import.preview"))
            try waitFor(element("import.summary"))
            shot("import-review", look)
        }
    }

    /// Reports (J7): balance sheet valued in USD, income statement, net worth.
    @MainActor
    func testReportScreens() throws {
        for look in Look.allCases {
            makeApp("shots-reports", fixture: "reports")
            app.launchEnvironment["LDGR_TODAY"] = "2026-12-15"
            launch(look)
            defer { app.terminate() }
            try unlock(password: Self.fixturePassword)
            try waitFor(element("reports.board"))
            shot("reports-balance", look)
            try choose("USD", in: "reports.valueIn")
            try waitFor(element("reports.flag.partial"))
            shot("reports-balance-usd", look)
            #if os(iOS)
            open(app.buttons["Income"].firstMatch)
            #else
            open(app.radioButtons["Income Statement"].firstMatch)
            #endif
            try waitFor(element("reports.figure.Income"))
            shot("reports-income", look)
            #if os(iOS)
            open(app.buttons["Net Worth"].firstMatch)
            #else
            open(app.radioButtons["Net Worth"].firstMatch)
            #endif
            try waitFor(element("reports.netWorth.chart"))
            shot("reports-networth", look)
        }
    }

    /// Plaintext export (J11): options, the selection and its review.
    @MainActor
    func testExportScreens() throws {
        for look in Look.allCases {
            makeApp("shots-export", fixture: "demo")
            app.launchEnvironment["LDGR_TODAY"] = "2026-12-31"
            launch(look)
            defer { app.terminate() }
            try unlock(password: Self.fixturePassword)
            #if os(iOS)
            open(app.buttons["toolbar.settings"].firstMatch)
            #else
            open(app.windows.buttons["toolbar.settings"].firstMatch)
            #endif
            let export = element("settings.export")
            try reveal(export)
            open(export)
            let proceed = dialogButton("Continue")
            try waitFor(proceed)
            shot("export-warning", look)
            open(proceed)
            try waitFor(element("export.format"))
            shot("export-options", look)
            #if os(iOS)
            open(app.buttons["Choose dates and accounts"].firstMatch)
            #else
            let scope = app.radioButtons["Choose dates and accounts"]
            open(scope.exists ? scope.firstMatch : app.buttons["Choose dates and accounts"].firstMatch)
            #endif
            let bank = element("export.account.Assets:Bank:Checking")
            try reveal(bank)
            open(bank)
            shot("export-selection", look)
            #if os(iOS)
            open(app.buttons["export.prepare"].firstMatch)
            #else
            open(app.windows.buttons["export.prepare"].firstMatch)
            #endif
            try waitFor(element("export.review.summary"))
            shot("export-review", look)
        }
    }

    @MainActor
    private func capture(_ look: Look) throws {
        makeApp("shots", fixture: "demo")
        launch(look)
        defer { app.terminate() }
        try unlock(password: Self.fixturePassword)
        try openSection("Transactions")
        try waitFor(element("tx.row.Rent"))
        shot("list", look)

        // New transaction, From → To.
        open(element("tx.new"))
        try waitFor(element("tx.amount"))
        shot("new-empty", look)
        try type("86.42", into: "tx.amount")
        try choose("Liabilities:Visa", in: "tx.from")
        try choose("Expenses:Groceries", in: "tx.to")
        try type("Trader Joe's", into: "tx.payee")
        #if os(iOS)
        element("tx.payee").typeText("\n")
        try reveal(element("tx.amount"), up: true)
        #endif
        shot("new-fromto", look)

        // Split, with one amount left to infer.
        let split = element("tx.split")
        try reveal(split, up: true)
        open(split)
        try reveal(element("tx.leg.add"))
        open(element("tx.leg.add"))
        try reveal(element("tx.balance"))
        shot("new-split", look)
        open(element("tx.cancel"))
        let discard = dialogButton("Discard Changes")
        if discard.waitForExistence(timeout: 5) { open(discard) }

        // Editing an existing one: on the Mac in the inspector.
        let rent = element("tx.row.Rent")
        try waitFor(rent)
        open(rent)
        try reveal(element("tx.note"))
        try type("December", into: "tx.note")
        try type("home: flat", into: "tx.tag.add")
        element("tx.tag.add").typeText("\n")
        try waitFor(element("tx.tag.home"))
        shot("edit-notes", look)
        #if os(iOS)
        try reveal(element("tx.amount"), up: true)
        #endif
        shot("edit", look)
    }

    private func launch(_ look: Look) {
        app.launchEnvironment["LDGR_APPEARANCE"] = look == .dark ? "dark" : "light"
        if look == .large {
            app.launchArguments += ["-UIPreferredContentSizeCategoryName", "UICTContentSizeCategoryAccessibilityL"]
        }
        app.launch()
    }

    private func shot(_ name: String, _ look: Look) {
        #if os(iOS)
        let platform = "iphone"
        #else
        let platform = "mac"
        #endif
        // The app's window only: a Mac screen shows other apps too.
        #if os(iOS)
        let image = app.screenshot()
        #else
        let image = app.windows.firstMatch.screenshot()
        #endif
        let attachment = XCTAttachment(screenshot: image)
        attachment.name = "\(platform)-\(look.rawValue)-\(name)"
        attachment.lifetime = .keepAlways
        add(attachment)
    }
}
