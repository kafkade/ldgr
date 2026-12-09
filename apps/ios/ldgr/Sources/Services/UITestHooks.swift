#if DEBUG
import Foundation
import LdgrSwift
import SwiftUI

/// Launch hooks for the UI tests (`ldgrUITests`), compiled only into Debug
/// builds, so a Release app has no way to read them.
///
/// - `LDGR_DATA_DIR`: a bare folder name. The vault lives in that folder inside
///   the app's temporary directory, so a UI test never sees the developer's
///   vault. Anything that isn't a bare name stops the app.
/// - `LDGR_FIXTURE=demo`: when that vault is empty, create it with
///   `fixturePassword` and import `demoJournal`, then leave it locked, so a
///   test starts on the unlock screen with known data.
/// - `LDGR_APPEARANCE=light|dark`: the colour scheme, for screenshots.
/// - `LDGR_IMPORT_FIXTURE=csv`: "Import Statement…" opens `importStatementCSV`
///   instead of the system file picker.
enum UITestHooks {
    static let dataDirectoryKey = "LDGR_DATA_DIR"
    static let fixtureKey = "LDGR_FIXTURE"
    static let fixturePassword = "correct horse battery staple wobbly"

    private static var environment: [String: String] { ProcessInfo.processInfo.environment }

    /// The colour scheme a UI test asked for, or `nil` to follow the system.
    static var colorScheme: ColorScheme? {
        switch environment["LDGR_APPEARANCE"] {
        case "light": return .light
        case "dark": return .dark
        default: return nil
        }
    }

    /// The vault directory a UI test asked for, or `nil` when none was given.
    static var vaultDirectory: URL? {
        guard let name = environment[dataDirectoryKey] else { return nil }
        guard !name.isEmpty, !name.contains("/"), name != ".", name != ".." else {
            preconditionFailure("\(dataDirectoryKey) must be a bare folder name, not \(name)")
        }
        return FileManager.default.temporaryDirectory.appendingPathComponent(name)
    }

    /// The statement a UI test imports instead of picking a file.
    static var importFixture: (name: String, data: Data)? {
        guard let fixture = environment["LDGR_IMPORT_FIXTURE"] else { return nil }
        guard fixture == "csv" else { preconditionFailure("Unknown LDGR_IMPORT_FIXTURE: \(fixture)") }
        return ("checking-december.csv", Data(importStatementCSV.utf8))
    }

    /// A checking statement over the demo ledger: Payroll is already there
    /// (a duplicate), "RENT PAYMENT" matches Rent's amount two days later
    /// (uncertain), and two rows are new.
    static let importStatementCSV = """
        Date,Description,Amount
        12/01/2026,Payroll Acme Co,3412.00
        12/03/2026,RENT PAYMENT,-1950.00
        12/06/2026,Corner Cafe,-4.50
        12/07/2026,Whole Foods Market,-62.18

        """

    /// Create and fill the fixture vault on first launch; later launches (the
    /// same `LDGR_DATA_DIR`) find it and change nothing.
    static func seedFixtureIfRequested(client: LdgrClient) async throws {
        guard let fixture = environment[fixtureKey] else { return }
        guard vaultDirectory != nil else {
            preconditionFailure("\(fixtureKey) needs \(dataDirectoryKey), so it never touches a real vault")
        }
        guard fixture == "demo" else { preconditionFailure("Unknown \(fixtureKey): \(fixture)") }
        guard case .empty = try await client.storeState() else { return }
        let pending = try await client.beginVaultCreation(password: fixturePassword, name: "Demo")
        try await client.confirmVaultCreation(pending, recoveryKey: pending.recoveryKey)
        _ = try await client.importJournal(source: demoJournal)
        await client.closeAndWait()
    }

    /// The demo ledger. Expected balances (the UI tests assert these):
    /// Assets:Bank:Checking 4820.15 USD, Assets:Bank:Savings 18400.00 USD,
    /// Assets:Investments:Brokerage 31962.48 USD, Liabilities:Visa
    /// -1284.33 USD; Assets 55182.63 USD.
    static let demoJournal = """
        commodity USD

        account Assets:Bank:Checking
        account Assets:Bank:Savings
        account Assets:Investments:Brokerage
        account Liabilities:Visa
        account Equity:Opening Balances
        account Income:Salary
        account Expenses:Housing
        account Expenses:Groceries

        2026-11-01 * Opening balances
            Assets:Bank:Checking            3358.15 USD
            Assets:Bank:Savings            18400.00 USD
            Assets:Investments:Brokerage   31962.48 USD
            Liabilities:Visa               -1197.91 USD
            Equity:Opening Balances

        2026-12-01 * Payroll Acme Co
            Assets:Bank:Checking            3412.00 USD
            Income:Salary

        2026-12-01 * Rent
            Expenses:Housing                1950.00 USD
            Assets:Bank:Checking

        2026-12-05 * Trader Joe's
            Expenses:Groceries                86.42 USD
            Liabilities:Visa

        """
}
#endif
