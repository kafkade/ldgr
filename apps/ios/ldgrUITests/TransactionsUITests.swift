import XCTest

/// J3 (R-05) over the demo fixture (`UITestHooks.demoJournal`): add a
/// transaction as From → To, give one a note and a tag, and delete it after
/// confirming. On the Mac an edit happens in the inspector, and moving to
/// another transaction with unsaved changes asks first.
final class TransactionsUITests: LdgrUITestCase {
    override func setUpWithError() throws {
        makeApp("tx", fixture: "demo")
    }

    @MainActor
    func testAddFromToEditNoteAndTagThenDelete() throws {
        app.launch()
        try unlock(password: Self.fixturePassword)
        try openSection("Transactions")

        // Add: 25 from Checking to Groceries.
        let new = element("tx.new")
        try waitFor(new)
        open(new)
        try type("25", into: "tx.amount")
        try choose("Assets:Bank:Checking", in: "tx.from")
        try choose("Expenses:Groceries", in: "tx.to")
        try type("Bakery", into: "tx.payee")
        try waitFor(element("tx.balance"), toShow: "Balanced")
        save()
        let bakery = element("tx.row.Bakery")
        try waitFor(bakery)

        // Edit Rent: a note and a tag.
        let rent = element("tx.row.Rent")
        try reveal(rent)
        open(rent)
        try type("December", into: "tx.note")
        try type("home: flat", into: "tx.tag.add")
        element("tx.tag.add").typeText("\n")
        try waitFor(element("tx.tag.home"))

        #if os(macOS)
        // Leaving the edit for another transaction asks first; keep editing.
        open(bakery)
        try waitFor(element("tx.discard"))
        app.buttons["Keep Editing"].firstMatch.click()
        open(element("tx.inspector.save"))
        #else
        save()
        #endif

        // Reopen: the note and tag were saved.
        #if os(iOS)
        try reveal(rent)
        open(rent)
        #endif
        try reveal(element("tx.tag.home"))
        try waitFor(element("tx.note"), toBe: "the saved note") { ($0.value as? String) == "December" }

        // Delete, after confirming.
        let delete = element("tx.delete")
        try reveal(delete)
        open(delete)
        let confirm = element("tx.delete.confirm")
        try waitFor(confirm)
        open(confirm)
        XCTAssertTrue(rent.waitForNonExistence(timeout: 15), "Rent is still listed")
    }

    /// Pick `option` in the account menu `identifier`.
    @MainActor
    private func choose(_ option: String, in identifier: String, file: StaticString = #filePath, line: UInt = #line) throws {
        let picker = element(identifier)
        try reveal(picker, file: file, line: line)
        #if os(iOS)
        let item = app.buttons[option].firstMatch
        #else
        let item = app.menuItems[option].firstMatch
        #endif
        // A click while the form is still settling can leave the menu shut.
        for _ in 0..<3 {
            open(picker)
            if item.waitForExistence(timeout: 5) { break }
        }
        try waitFor(item, timeout: 1, file: file, line: line)
        open(item)
    }

    @MainActor
    private func save() {
        open(element("tx.save"))
    }
}
