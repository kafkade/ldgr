import XCTest

/// J6 (R-09) over the demo fixture: preview an hledger journal
/// (`UITestHooks.importJournal`, loaded instead of the file picker), import it
/// and find its transactions; a journal with problems lists them by line and
/// imports nothing.
final class JournalImportUITests: LdgrUITestCase {
    override func setUpWithError() throws {
        makeApp("journal", fixture: "demo")
    }

    @MainActor
    func testPreviewAndImportAJournal() throws {
        app.launchEnvironment["LDGR_IMPORT_FIXTURE"] = "journal"
        app.launch()
        try unlock(password: Self.fixturePassword)
        try openSection("Transactions")

        try startImport()
        let summary = element("import.summary")
        try waitFor(summary, toShow: "Ready to import 2")
        let commit = app.buttons["import.commit"].firstMatch
        try waitFor(commit, toBe: "enabled") { $0.isEnabled }
        open(commit)
        let done = dialogButton("Done")
        try waitFor(done)
        open(done)
        XCTAssertTrue(summary.waitForNonExistence(timeout: 15), "the import sheet stayed open after Done")
        try reveal(element("tx.row.Corner Bistro"))
        XCTAssertTrue(element("tx.row.Transfer to savings").exists)

        // The same journal again: its Checking assertion no longer holds, so
        // nothing is imported twice.
        try startImport()
        try waitFor(summary, toShow: "1 problem · nothing will be imported")
        try reveal(element("journal.issue.11"))
        open(dialogButton("Cancel"))
        XCTAssertTrue(summary.waitForNonExistence(timeout: 15))
    }

    @MainActor
    func testAJournalWithProblemsImportsNothing() throws {
        app.launchEnvironment["LDGR_IMPORT_FIXTURE"] = "journal-bad"
        app.launch()
        try unlock(password: Self.fixturePassword)
        try openSection("Transactions")

        try startImport()
        let summary = element("import.summary")
        try waitFor(summary, toShow: "2 problems · nothing will be imported")
        XCTAssertFalse(app.buttons["import.commit"].firstMatch.isEnabled, "a journal with problems must not import")
        try reveal(element("journal.issue.1"))
        try reveal(element("journal.issue.7"))
        open(dialogButton("Cancel"))
        XCTAssertTrue(summary.waitForNonExistence(timeout: 15))
        XCTAssertFalse(element("tx.row.Hardware store").exists)
    }

    @MainActor
    private func startImport() throws {
        let menu = element("tx.import")
        try waitFor(menu)
        open(menu)
        let start = element("tx.importJournal")
        try waitFor(start)
        open(start)
    }
}
