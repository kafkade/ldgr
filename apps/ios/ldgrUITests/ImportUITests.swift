import XCTest

/// J5 (R-07, R-08) over the demo fixture: import a checking statement
/// (`UITestHooks.importStatementCSV`, loaded instead of the file picker),
/// decide the possible duplicate, commit, and find the new transactions;
/// importing it again finds nothing new.
final class ImportUITests: LdgrUITestCase {
    override func setUpWithError() throws {
        makeApp("import", fixture: "demo")
        app.launchEnvironment["LDGR_IMPORT_FIXTURE"] = "csv"
    }

    @MainActor
    func testImportAStatementDecideAndReimport() throws {
        app.launch()
        try unlock(password: Self.fixturePassword)
        try openSection("Transactions")

        try startImport()
        let summary = element("import.summary")
        try waitFor(summary, toShow: "1 possible duplicate needs a choice")
        let commit = app.buttons["import.commit"].firstMatch
        XCTAssertFalse(commit.isEnabled, "an undecided possible duplicate must block the import")

        // RENT PAYMENT (line 3) looks like Rent: skip it.
        let choice = element("import.choice.3")
        try reveal(choice)
        // A segmented picker is a radio group on the Mac.
        #if os(macOS)
        open(choice.radioButtons["Skip"].firstMatch)
        #else
        open(choice.buttons["Skip"].firstMatch)
        #endif
        try waitFor(summary, toShow: "Ready to import 2")
        try waitFor(commit, toBe: "enabled") { $0.isEnabled }
        open(commit)
        let done = dialogButton("Done")
        try waitFor(done)
        open(done)
        // Done closes the import, not only the alert.
        XCTAssertTrue(summary.waitForNonExistence(timeout: 15), "the import sheet stayed open after Done")
        XCTAssertTrue(done.waitForNonExistence(timeout: 5), "the result alert came back")
        try reveal(element("tx.row.Corner Cafe"))
        XCTAssertTrue(element("tx.row.Whole Foods Market").exists)

        // The same statement again: nothing new. Skipping the possible
        // duplicate leaves nothing to import.
        try startImport()
        try waitFor(summary, toShow: "1 possible duplicate needs a choice")
        try reveal(choice)
        #if os(macOS)
        open(choice.radioButtons["Skip"].firstMatch)
        #else
        open(choice.buttons["Skip"].firstMatch)
        #endif
        try waitFor(summary, toShow: "Nothing checked to import")
        open(element("import.back"))
        open(dialogButton("Cancel"))
    }

    @MainActor
    private func startImport() throws {
        let menu = element("tx.import")
        try waitFor(menu)
        open(menu)
        let start = element("tx.importStatement")
        try waitFor(start)
        open(start)
        try choose("Assets:Bank:Checking", in: "import.account")
        let preview = element("import.preview")
        try waitFor(preview, toBe: "enabled") { $0.isEnabled }
        open(preview)
    }
}
