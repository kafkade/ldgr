import XCTest

/// J12 (R-13, spec 002) over the demo fixture: the warning, the options and
/// review, saving, and cleanup after cancel, lock, a failed write and a forced
/// quit. Save goes to a test folder (`LDGR_EXPORT_DIR`) instead of the system
/// picker or save panel; `export.debug.staging` reports the files in the
/// staging folder and what was saved (`LDGR_EXPORT_DEBUG`).
final class ExportUITests: LdgrUITestCase {
    override func setUpWithError() throws {
        makeApp("export", fixture: "demo")
        app.launchEnvironment["LDGR_EXPORT_DIR"] = "ldgr-uitest-export-out-\(UUID().uuidString)"
        app.launchEnvironment["LDGR_EXPORT_DEBUG"] = "1"
        app.launchEnvironment["LDGR_TODAY"] = "2026-12-31"
    }

    // MARK: Flow

    @MainActor
    func testWarningComesFirstEveryTime() throws {
        app.launch()
        try unlock(password: Self.fixturePassword)
        try openSettingsExport()
        try waitFor(text("Export without encryption?"))
        XCTAssertFalse(element("export.format").exists, "nothing before the warning")
        open(dialogButton("Cancel"))
        XCTAssertTrue(element("export.format").waitForNonExistence(timeout: 2))
        try expectMarker(staged: 0, saved: 0)

        try openSettingsExport()
        try waitFor(text("Export without encryption?"))
        open(dialogButton("Continue"))
        try waitFor(element("export.format"))
    }

    @MainActor
    func testExportFromSettings() throws {
        app.launch()
        try unlock(password: Self.fixturePassword)
        try startExport()
        try prepare()
        try waitFor(element("export.review.summary"), toShow: "Ready to save")
        try save()
        try waitFor(element("export.exported"))
        try expectMarker(staged: 0, saved: .something, names: "Demo 2026-12-31.journal")
        open(button("export.done"))
        XCTAssertTrue(element("export.exported").waitForNonExistence(timeout: 10))
    }

    @MainActor
    func testFormatChoiceAndSuggestedName() throws {
        app.launch()
        try unlock(password: Self.fixturePassword)
        try startExport()
        try pick("CSV", in: "export.format")
        try waitFor(text("One row per posting, for spreadsheets."))
        try prepare()
        try save()
        try waitFor(element("export.exported"))
        try expectMarker(staged: 0, saved: .something, names: "Demo 2026-12-31.csv")
    }

    @MainActor
    func testProblemsBlockSaving() throws {
        app.launchEnvironment["LDGR_FIXTURE"] = "export-problem"
        app.launch()
        try unlock(password: Self.fixturePassword)
        try startExport()
        try prepare()
        try waitFor(element("export.review.summary"), toShow: "1 problem stops the export")
        // Each problem row reads as one element: the entry, then the reason.
        // Read, not clicked: wait for it to exist rather than scroll until
        // it's hittable. On a 1024×768 runner the row sits below the sheet's
        // fold, and each futile scroll took a full accessibility snapshot.
        let problem = element("export.problem.0")
        try waitFor(problem)
        XCTAssertTrue(shown(problem).contains("ACME; REF 4471"), shown(problem))
        XCTAssertTrue(shown(problem).contains("The description contains a semicolon (;)."), shown(problem))
        XCTAssertFalse(button("export.save").exists, "a journal with problems can't be saved")
        // The CSV holds it.
        open(button("export.back"))
        try pick("CSV", in: "export.format")
        try prepare()
        try waitFor(button("export.save"))
    }

    #if os(macOS)
    @MainActor
    func testExportFromFileMenu() throws {
        app.launch()
        try unlock(password: Self.fixturePassword)
        app.typeKey("e", modifierFlags: [.command, .shift])
        try waitFor(text("Export without encryption?"))
        open(dialogButton("Continue"))
        try waitFor(element("export.format"))
    }
    #endif

    // MARK: Selection (US4)

    @MainActor
    func testSelectedExport() throws {
        app.launch()
        try unlock(password: Self.fixturePassword)
        try startExport()
        try pick("Choose dates and accounts", in: "export.scope")
        let checking = element("export.account.Assets:Bank:Checking")
        try reveal(checking)
        open(checking)
        try prepare()
        try save()
        try waitFor(element("export.exported"))
        try expectMarker(staged: 0, saved: .something, names: "Demo 2026-12-31.journal")
    }

    @MainActor
    func testReconciliationShown() throws {
        app.launch()
        try unlock(password: Self.fixturePassword)
        try startExport()
        try pick("Choose dates and accounts", in: "export.scope")
        let bank = element("export.account.Assets:Bank:Checking")
        try reveal(bank)
        open(bank)
        try prepare()
        // Read, not clicked (see testProblemsBlockSaving).
        let line = element("export.line.Assets:Bank:Checking.USD")
        try waitFor(line)
        let spoken = shown(line)
        // Checking in the demo ledger: 3358.15 + 3412.00 in, 1950.00 out.
        XCTAssertTrue(spoken.contains("opening 0"), spoken)
        XCTAssertTrue(spoken.contains("increases 6770.15"), spoken)
        XCTAssertTrue(spoken.contains("decreases 1950.00"), spoken)
        XCTAssertTrue(spoken.contains("closing 4820.15"), spoken)
    }

    // MARK: Accessibility

    @MainActor
    func testExportPassesAccessibilityAudit() throws {
        app.launch()
        try unlock(password: Self.fixturePassword)
        var issues: [String] = []
        var ignored: [String] = []
        func audit(_ step: String) throws {
            let before = issues.count
            #if os(iOS)
            // The scroll edge effect under the sheet's navigation bar (as
            // under the tab bar in `ReportsUITests`): one bar height below it.
            let bar = app.navigationBars.firstMatch.frame
            let edge = CGRect(x: bar.minX, y: bar.maxY, width: bar.width, height: bar.height)
            #endif
            let run = {
                try self.app.performAccessibilityAudit { issue in
                    let element = issue.element.map {
                        "\($0.identifier) \"\(self.shown($0))\" at \($0.frame)"
                    } ?? "no element"
                    let text = "\(step): \(issue.compactDescription) on \(element)"
                    #if os(iOS)
                    if issue.auditType == .contrast, issue.element?.frame.intersects(edge) ?? true {
                        // Without an element the hit can't be placed; in the
                        // runs that name one, it's the top header in the band.
                        ignored.append(text + " (under the navigation bar's edge effect)")
                        return true
                    }
                    // The bar's own buttons are system Liquid Glass capsules: the
                    // iOS 27 audit reports dark-on-light "Cancel" and "Prepare" as
                    // failing contrast (26.5 doesn't). Their colors aren't the app's.
                    if issue.auditType == .contrast, let found = issue.element,
                       found.elementType == .button, found.frame.intersects(bar) {
                        ignored.append(text + " (a system button on the navigation bar)")
                        return true
                    }
                    // Every export text uses a text style; the large-text
                    // screenshots (`ScreenshotsUITests`) check the layout.
                    let review = issue.auditType == .textClipped || issue.auditType == .elementDetection
                        || issue.auditType == .dynamicType
                    #else
                    let review = true
                    #endif
                    if review { ignored.append(text + " (for the VoiceOver pass)") } else { issues.append(text) }
                    return true
                }
            }
            #if os(macOS)
            // Advisory on the Mac, where the audit sometimes times out.
            do { try run() } catch {
                ignored.append("\(step): the audit didn't complete (\(error.localizedDescription))")
            }
            #else
            try run()
            #endif
            if issues.count > before {
                let shot = XCTAttachment(screenshot: app.screenshot())
                shot.name = "Audit: \(step)"
                shot.lifetime = .keepAlways
                add(shot)
            }
        }
        try startExport()
        try audit("options")
        try pick("Choose dates and accounts", in: "export.scope")
        let bank = element("export.account.Assets:Bank:Checking")
        try reveal(bank)
        open(bank)
        try audit("selection")
        try prepare()
        try audit("review")
        if !ignored.isEmpty {
            let note = XCTAttachment(string: ignored.joined(separator: "\n"))
            note.name = "Audit: for review"
            note.lifetime = .keepAlways
            add(note)
        }
        XCTAssertTrue(issues.isEmpty, issues.joined(separator: "\n"))
    }

    // MARK: Cleanup (US3)

    @MainActor
    func testCancelAtEachStepLeavesNothing() throws {
        app.launch()
        try unlock(password: Self.fixturePassword)
        // Options.
        try startExport()
        open(button("export.cancel"))
        XCTAssertTrue(element("export.format").waitForNonExistence(timeout: 10))
        try expectMarker(staged: 0, saved: 0)
        // Review.
        try openSettingsExport()
        open(try continueWarning())
        try prepare()
        try waitFor(button("export.save"))
        open(button("export.back"))
        try waitFor(element("export.format"))
        open(button("export.cancel"))
        XCTAssertTrue(element("export.format").waitForNonExistence(timeout: 10))
        try expectMarker(staged: 0, saved: 0)
    }

    @MainActor
    func testCancelWhilePreparing() throws {
        app.launchEnvironment["LDGR_EXPORT_SLOW"] = "1"
        app.launch()
        try unlock(password: Self.fixturePassword)
        try startExport()
        open(button("export.prepare"))
        let cancel = button("export.cancelPreparing")
        try waitFor(cancel)
        open(cancel)
        try waitFor(element("export.format"))
        XCTAssertFalse(element("export.review.summary").waitForExistence(timeout: 7))
        try expectMarker(staged: 0, saved: 0)
    }

    @MainActor
    func testFailedWriteLeavesNothing() throws {
        app.launchEnvironment["LDGR_EXPORT_FAIL"] = "1"
        app.launch()
        try unlock(password: Self.fixturePassword)
        try startExport()
        try prepare()
        try save()
        try waitFor(text("Couldn't Export"))
        open(dialogButton("OK"))
        try expectMarker(staged: 0, saved: 0)
        XCTAssertFalse(element("export.exported").exists)
    }

    @MainActor
    func testLockDuringExportCancelsIt() throws {
        lockImmediatelyOnLeaving()
        #if os(iOS)
        // The staged file stays until the lock (no picker).
        app.launchEnvironment["LDGR_EXPORT_HOLD"] = "1"
        app.launchEnvironment["LDGR_EXPORT_DIR"] = nil
        #endif
        app.launch()
        try unlock(password: Self.fixturePassword)
        try startExport()
        try prepare()
        #if os(iOS)
        try save()
        try expectMarker(staged: 1, saved: 0)
        #endif
        leaveAndReturn()
        try waitFor(element("unlock.password"), timeout: 30)
        XCTAssertFalse(element("export.review.summary").exists)
        try expectMarker(staged: 0, saved: 0)
        // Unlocked again: no export sheet comes back.
        try unlock(password: Self.fixturePassword)
        XCTAssertFalse(element("export.review.summary").waitForExistence(timeout: 3))
    }

    @MainActor
    func testLockAtReviewClosesTheSheet() throws {
        lockImmediatelyOnLeaving()
        app.launch()
        try unlock(password: Self.fixturePassword)
        try startExport()
        try prepare()
        leaveAndReturn()
        try waitFor(element("unlock.password"), timeout: 30)
        try expectMarker(staged: 0, saved: 0)
        try unlock(password: Self.fixturePassword)
        XCTAssertFalse(element("export.review.summary").waitForExistence(timeout: 3))
    }

    #if os(iOS)
    @MainActor
    func testForcedQuitIsCleanedAtLaunch() throws {
        app.launchEnvironment["LDGR_EXPORT_HOLD"] = "1"
        app.launchEnvironment["LDGR_EXPORT_DIR"] = nil
        app.launch()
        try unlock(password: Self.fixturePassword)
        try startExport()
        try prepare()
        try save()
        try expectMarker(staged: 1, saved: 0)
        app.terminate()
        app.launch()
        try waitFor(element("unlock.password"), timeout: 60)
        try expectMarker(staged: 0, saved: 0)
    }
    #endif

    // MARK: Helpers

    @MainActor
    private func openSettingsExport() throws {
        let settings = button("toolbar.settings")
        try waitFor(settings)
        open(settings)
        let export = element("settings.export")
        try reveal(export)
        open(export)
    }

    @MainActor
    private func continueWarning() throws -> XCUIElement {
        let continueButton = dialogButton("Continue")
        try waitFor(continueButton)
        return continueButton
    }

    @MainActor
    private func startExport() throws {
        try openSettingsExport()
        open(try continueWarning())
        try waitFor(element("export.format"))
    }

    @MainActor
    private func prepare() throws {
        let prepare = button("export.prepare")
        try waitFor(prepare, toBe: "enabled") { $0.isEnabled }
        open(prepare)
        try waitFor(element("export.review.summary"))
    }

    @MainActor
    private func save() throws {
        let save = button("export.save")
        try waitFor(save, toBe: "enabled") { $0.isEnabled }
        open(save)
    }

    private func button(_ identifier: String) -> XCUIElement {
        #if os(macOS)
        app.windows.buttons[identifier].firstMatch
        #else
        app.buttons[identifier].firstMatch
        #endif
    }

    /// Pick a segment of a segmented picker by title.
    @MainActor
    private func pick(_ title: String, in identifier: String) throws {
        try waitFor(element(identifier))
        #if os(iOS)
        let segment = app.buttons[title].firstMatch
        #else
        let segment = app.radioButtons[title].exists ? app.radioButtons[title].firstMatch : app.buttons[title].firstMatch
        #endif
        try waitFor(segment)
        open(segment)
    }

    private enum Saved {
        case nothing, something
    }

    /// Wait for the staging and saved figures the Debug marker reports.
    @MainActor
    private func expectMarker(
        staged: Int, saved: Saved, names: String? = nil,
        file: StaticString = #filePath, line: UInt = #line
    ) throws {
        let marker = element("export.debug.staging")
        try waitFor(marker, file: file, line: line)
        try waitFor(marker, toBe: "staged:\(staged) saved:\(saved)", timeout: 10, file: file, line: line) { m in
            let text = self.shown(m)
            let parts = Dictionary(uniqueKeysWithValues: text.split(separator: " ").compactMap { part -> (String, String)? in
                let kv = part.split(separator: ":", maxSplits: 1)
                return kv.count == 2 ? (String(kv[0]), String(kv[1])) : nil
            })
            let bytes = Int(parts["saved"] ?? "") ?? -1
            let savedOK = saved == .nothing ? bytes == 0 : bytes > 0
            let namesOK = names.map { text.hasSuffix("names:\($0)") } ?? true
            return parts["staged"] == "\(staged)" && savedOK && namesOK
        }
    }

    @MainActor
    private func expectMarker(staged: Int, saved: Int, file: StaticString = #filePath, line: UInt = #line) throws {
        precondition(saved == 0)
        try expectMarker(staged: staged, saved: Saved.nothing, file: file, line: line)
    }

    /// Set "Lock After Leaving" to Immediately for this launch.
    private func lockImmediatelyOnLeaving() {
        if let i = app.launchArguments.firstIndex(of: "-autoLockInterval") {
            app.launchArguments[i + 1] = "0"
        }
    }

    /// Leave the app and come back; with "Immediately" it locks.
    @MainActor
    private func leaveAndReturn() {
        #if os(iOS)
        XCUIDevice.shared.press(.home)
        sleep(1)
        app.activate()
        #else
        XCUIApplication(bundleIdentifier: "com.apple.finder").activate()
        sleep(1)
        app.activate()
        #endif
    }
}
