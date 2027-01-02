import XCTest

/// Screenshots of the transaction, unlock, vault, settings, accounts, import,
/// report, export and Dashboard screens for design review (spec 005 FR-014), kept as
/// test attachments. Opt-in: run with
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
            open(element("tx.import"))
            open(element("tx.importStatement"))
            try choose("Assets:Bank:Checking", in: "import.account")
            shot("import-setup", look)
            open(element("import.preview"))
            try waitFor(element("import.summary"))
            shot("import-review", look)
        }
        // hledger journal review (J6): one that can be imported, one with problems.
        for (fixture, name) in [("journal", "journal-review"), ("journal-bad", "journal-problems")] {
            for look in [Look.light, .dark] {
                makeApp("shots-journal", fixture: "demo")
                app.launchEnvironment["LDGR_IMPORT_FIXTURE"] = fixture
                launch(look)
                defer { app.terminate() }
                try unlock(password: Self.fixturePassword)
                try openSection("Transactions")
                open(element("tx.import"))
                open(element("tx.importJournal"))
                try waitFor(element("import.summary"))
                shot(name, look)
                if fixture == "journal" {
                    try reveal(app.staticTexts["Balance Assertions Checked"].firstMatch)
                    shot("\(name)-bottom", look)
                }
            }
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
            try openSection("Reports")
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
            open(app.buttons["Dates and accounts"].firstMatch)
            #else
            let scope = app.radioButtons["Dates and accounts"]
            open(scope.exists ? scope.firstMatch : app.buttons["Dates and accounts"].firstMatch)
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

    /// The vault's threshold screens (spec 005 US1): creation, the recovery
    /// code, recovery unlock and the new password after recovery.
    @MainActor
    func testVaultScreens() throws {
        for look in Look.allCases {
            makeApp("shots-vault")
            launch(look)
            defer { app.terminate() }
            try waitFor(element("setup.name"))
            shot("setup-empty", look)
            // A long name wraps rather than clipping (spec edge cases).
            try type("Household and Small Business Finances 2026", into: "setup.name")
            try type(Self.fixturePassword, into: "setup.password")
            try type("correct horse", into: "setup.confirm")
            try waitFor(element("setup.mismatch"))
            shot("setup-mismatch", look)
            try type(Self.fixturePassword, into: "setup.confirm")
            let proceed = element("setup.continue")
            try waitFor(proceed, toBe: "enabled") { $0.isEnabled }
            open(proceed)
            let code = try readRecoveryCode()
            shot("recovery-code", look)
            let wroteItDown = element("recovery.wroteItDown")
            try reveal(wroteItDown)
            if !isOn(wroteItDown) { try turnOn(wroteItDown) }
            open(actionButton("recovery.continue"))
            try type("AAAAA BBBBB CCCCC DDDDD EEEEE FFFFF", into: "recovery.entry")
            open(actionButton("recovery.confirm"))
            try waitFor(element("recovery.error"))
            shot("recovery-code-typo", look)
            try type(code, into: "recovery.entry")
            open(actionButton("recovery.confirm"))
            try waitForMainScreen()

            app.terminate()
            launch(look)
            try waitFor(element("unlock.password"))
            shot("unlock", look)
            open(element("unlock.useCode"))
            try type("AAAAA BBBBB CCCCC DDDDD EEEEE FFFFF", into: "recovery.unlockEntry")
            open(actionButton("recovery.unlock"))
            try waitFor(element("recovery.unlockError"))
            shot("recovery-unlock", look)
            try type(code, into: "recovery.unlockEntry")
            open(actionButton("recovery.unlock"))
            try waitFor(element("newPassword.password"))
            shot("new-password-after-recovery", look)
        }
    }

    /// Settings and its security sheets (spec 005 US2).
    @MainActor
    func testSettingsScreens() throws {
        for look in Look.allCases {
            makeApp("shots-settings", fixture: "demo")
            launch(look)
            defer { app.terminate() }
            try unlock(password: Self.fixturePassword)
            try openSettings()
            try waitFor(element("settings.changePassword"))
            shot("settings", look)
            #if os(iOS)
            try reveal(element("settings.export"))
            shot("settings-bottom", look)
            try reveal(element("settings.changePassword"), up: true)
            #endif

            open(element("settings.changePassword"))
            try type(Self.fixturePassword, into: "changePassword.current")
            try type("violet tugboat marmalade pinwheel", into: "changePassword.new")
            try type("violet", into: "changePassword.confirm")
            sleep(1)
            shot("change-password-mismatch", look)
            try type("violet tugboat marmalade pinwheel", into: "changePassword.confirm")
            try waitFor(actionButton("changePassword.save"), toBe: "enabled") { $0.isEnabled }
            shot("change-password-ready", look)
            open(dialogButton("Cancel"))

            let newCode = element("settings.newCode")
            try reveal(newCode)
            open(newCode)
            try type("not the password at all", into: "newCode.current")
            open(actionButton("newCode.continue"))
            sleep(3)
            shot("new-code-wrong-password", look)
            open(dialogButton("Cancel"))

            let rules = element("settings.rules")
            try reveal(rules)
            open(rules)
            try waitFor(element("rule.add"))
            shot("payee-rules", look)
            open(element("rule.add"))
            try waitFor(element("rule.pattern"))
            shot("payee-rule-form", look)
            open(dialogButton("Cancel"))
        }
    }

    /// Accounts, the register and the account sheets (spec 005 US3).
    /// The Dashboard (spec 008, SC-004): the demo ledger on 2026-12-05, top
    /// and bottom, then a new vault's empty state and the no-Checking hero.
    @MainActor
    func testDashboardScreens() throws {
        for look in Look.allCases {
            makeApp("shots-dashboard", fixture: "demo")
            app.launchEnvironment["LDGR_TODAY"] = "2026-12-05"
            launch(look)
            defer { app.terminate() }
            try unlock(password: Self.fixturePassword)
            try waitFor(element("dashboard.chart"))
            shot("dashboard", look)
            let tile = element("dashboard.tile.Visa")
            try reveal(tile)
            shot("dashboard-bottom", look)
        }
        for look in Look.allCases {
            makeApp("shots-dashboard-none", fixture: "no-checking")
            app.launchEnvironment["LDGR_TODAY"] = "2026-12-05"
            launch(look)
            defer { app.terminate() }
            try unlock(password: Self.fixturePassword)
            try waitFor(element("dashboard.noChecking"))
            shot("dashboard-no-checking", look)
        }
        makeApp("shots-dashboard-new")
        launch(.light)
        defer { app.terminate() }
        try createVault()
        try waitFor(element("dashboard.empty"))
        shot("dashboard-empty", .light)
    }

    @MainActor
    func testAccountScreens() throws {
        for look in Look.allCases {
            makeApp("shots-accounts", fixture: "reports")
            launch(look)
            defer { app.terminate() }
            try unlock(password: Self.fixturePassword)
            try openSection("Accounts")
            try waitFor(element("account.Assets:Bank:Checking"))
            shot("accounts", look)

            // New Account, then one with a long name, which wraps (spec edge cases).
            openAddMenu("New Account…")
            try waitFor(element("accountForm.name"))
            shot("new-account", look)
            // The long name wraps. On iPhone, the largest text's stacked field
            // doesn't take the select-all tap reliably, so only light and dark.
            #if os(iOS)
            let longName = look != .large
            #else
            let longName = true
            #endif
            if longName {
                // The field starts as "Assets:"; a Mac selects it on focus.
                let name = element("accountForm.name")
                #if os(macOS)
                open(name)
                name.typeKey("a", modifierFlags: .command)
                name.typeText("Assets:Bank:Household Emergency Fund for the Next Two Years")
                #else
                // A triple tap selects the prefilled "Assets:", which typing replaces.
                open(name)
                sleep(1)
                name.tap(withNumberOfTaps: 3, numberOfTouches: 1)
                sleep(1)
                name.typeText("Assets:Bank:Household Emergency Fund for the Next Two Years")
                #endif
                open(actionButton("accountForm.save"))
                let long = element("account.Assets:Bank:Household Emergency Fund for the Next Two Years")
                try reveal(long)
                shot("accounts-long-name", look)
            } else {
                open(dialogButton("Cancel"))
            }

            openAddMenu("Opening Balances…")
            sleep(2)
            shot("opening-balances", look)
            open(dialogButton("Cancel"))

            let checking = element("account.Assets:Bank:Checking")
            try reveal(checking, up: true)
            open(checking)
            try waitFor(element("register.balance"))
            shot("register", look)
            #if os(iOS)
            app.navigationBars.buttons.element(boundBy: 0).tap()
            let more = app.navigationBars.buttons["More"].firstMatch
            if more.waitForExistence(timeout: 3) { open(more) }
            open(app.buttons["Commodities & Prices"].firstMatch)
            #else
            open(app.windows.buttons["Back"].firstMatch)
            open(app.descendants(matching: .any).matching(
                NSPredicate(format: "label == %@", "Commodities & Prices")).firstMatch)
            #endif
            sleep(2)
            shot("commodities", look)

            // The commodity sheets, Save as the default button (#432).
            openAddMenu("Define Commodity…")
            let symbol = app.textFields.firstMatch
            try waitFor(symbol)
            open(symbol)
            symbol.typeText("GBP")
            sleep(1)
            shot("define-commodity", look)
            open(dialogButton("Cancel"))
            openAddMenu("Add Price…")
            sleep(2)
            shot("add-price", look)
            open(dialogButton("Cancel"))

            // A commodity's definition and prices.
            open(element("commodity.EUR"))
            sleep(2)
            shot("commodity-detail", look)
        }
    }

    /// Vault Can't Be Opened, before and while confirming a reset.
    @MainActor
    func testStoreProblemScreens() throws {
        for look in Look.allCases {
            makeApp("shots-damaged", fixture: "damaged-library")
            launch(look)
            defer { app.terminate() }
            try waitFor(element("unlock.password"), timeout: 60)
            try type(Self.fixturePassword, into: "unlock.password")
            open(element("unlock.submit"))
            try waitFor(element("storeProblem.message"), timeout: 30)
            shot("store-problem", look)
            open(element("storeProblem.reset"))
            try waitFor(element("storeProblem.confirmReset"))
            shot("store-problem-confirm", look)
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
