import XCTest

/// J2 / J4 (R-04, R-06) over the demo fixture (`UITestHooks.demoJournal`):
/// the account tree shows each account's balance, parents include their
/// sub-accounts, and an account's register shows its transactions and balance.
final class AccountsUITests: LdgrUITestCase {
    override func setUpWithError() throws {
        makeApp("demo", fixture: "demo")
    }

    @MainActor
    func testDemoAccountBalancesAndRegister() throws {
        app.launch()
        try unlock(password: Self.fixturePassword)
        try openSection("Accounts")

        // A parent shows the total of its sub-accounts.
        try waitFor(element("account.Assets"), toShow: "55,182.63 USD")
        let checking = element("account.Assets:Bank:Checking")
        try waitFor(checking, toShow: "4,820.15 USD")
        try waitFor(element("account.Assets:Bank:Savings"), toShow: "18,400.00 USD")
        let visa = element("account.Liabilities:Visa")
        try reveal(visa)
        try waitFor(visa, toShow: "\u{2212}1,284.33 USD")

        // Back to the top, then open Checking's register.
        try reveal(checking, up: true)
        open(checking)
        #if os(macOS)
        // On a runner whose window wasn't key, the first click only activates it.
        if !element("register.balance").waitForExistence(timeout: 5) { open(checking) }
        #endif
        try waitFor(element("register.balance"), toShow: "4,820.15 USD")
        try waitFor(text("Rent"))
        try waitFor(text("Payroll Acme Co"))
    }

    #if os(iOS)
    /// FR-012, SC-005: the account list, a register and New Account pass
    /// Apple's audit.
    @MainActor
    func testAccountsPassAccessibilityAudit() throws {
        app.launch()
        try unlock(password: Self.fixturePassword)
        try openSection("Accounts")
        let log = ScreenAudit()
        let checking = element("account.Assets:Bank:Checking")
        try waitFor(checking)
        try audit("accounts", into: log)
        openAddMenu("New Account…")
        try waitFor(element("accountForm.name"))
        try audit("new account", into: log)
        open(dialogButton("Cancel"))
        try waitFor(checking)
        open(checking)
        try waitFor(element("register.balance"))
        try audit("register", into: log)
        finish(log)
    }
    #endif
}
