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
/// - `LDGR_FIXTURE=reports`: the demo ledger plus a EUR account with a price
///   in USD and an index fund without one (`reportsJournal`).
/// - `LDGR_TODAY=YYYY-MM-DD`: the date reports treat as today, so presets
///   give the same periods on every run.
/// - `LDGR_APPEARANCE=light|dark`: the colour scheme, for screenshots.
/// - `LDGR_WINDOW_SIZE=WxH` (Mac): the window's size at launch, top left of
///   the screen, so UI tests see the hosted runners' 1024×768 screen.
/// - `LDGR_IMPORT_FIXTURE=csv`: "Import Statement…" opens `importStatementCSV`
///   instead of the system file picker; `journal` and `journal-bad` make
///   "Import hledger Journal…" open `importJournal` or `importJournalBad`.
enum UITestHooks {
    static let dataDirectoryKey = "LDGR_DATA_DIR"
    static let fixtureKey = "LDGR_FIXTURE"
    static let fixturePassword = "correct horse battery staple wobbly"

    private static var environment: [String: String] { ProcessInfo.processInfo.environment }

    /// Resize the app's windows to `LDGR_WINDOW_SIZE`, when set (Mac only;
    /// nothing on iPhone, whose screen sets the size).
    @MainActor
    static func applyWindowSize() {
        #if os(macOS)
        let parts = (environment["LDGR_WINDOW_SIZE"] ?? "").split(separator: "x").compactMap { Double($0) }
        guard parts.count == 2 else { return }
        DispatchQueue.main.async {
            for window in NSApplication.shared.windows where window.isVisible {
                guard let screen = window.screen?.visibleFrame else { continue }
                window.setFrame(
                    NSRect(x: screen.minX, y: screen.maxY - parts[1], width: parts[0], height: parts[1]),
                    display: true
                )
            }
        }
        #endif
    }

    /// The date reports treat as today, when a UI test pinned one.
    static var today: CivilDay? { environment["LDGR_TODAY"].flatMap(CivilDay.init) }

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

    private static var importFixtureName: String? {
        guard let fixture = environment["LDGR_IMPORT_FIXTURE"] else { return nil }
        guard ["csv", "journal", "journal-bad"].contains(fixture) else {
            preconditionFailure("Unknown LDGR_IMPORT_FIXTURE: \(fixture)")
        }
        return fixture
    }

    /// The statement a UI test imports instead of picking a file.
    static var importFixture: (name: String, data: Data)? {
        guard importFixtureName == "csv" else { return nil }
        return ("checking-december.csv", Data(importStatementCSV.utf8))
    }

    /// The journal a UI test imports instead of picking a file.
    static var journalFixture: (name: String, data: Data)? {
        switch importFixtureName {
        case "journal": ("december.journal", Data(importJournal.utf8))
        case "journal-bad": ("broken.journal", Data(importJournalBad.utf8))
        default: nil
        }
    }

    /// A journal over the demo ledger: a new account, a price, a payment on
    /// the Visa card, and a transfer that names Checking in lowercase and
    /// asserts its balance (4820.15 − 500.00).
    static let importJournal = """
        P 2026-12-01 EUR 1.08 USD

        account Expenses:Dining

        2026-12-08 * Corner Bistro
            Expenses:Dining                   28.40 USD
            Liabilities:Visa

        2026-12-09 * Transfer to savings
            Assets:Bank:Savings              500.00 USD
            assets:bank:checking  = 4320.15 USD

        """

    /// Two problems: an unbalanced transaction (line 1) and a balance
    /// assertion Checking doesn't meet (line 7).
    static let importJournalBad = """
        2026-12-10 * Hardware store
            Expenses:Housing                  40.00 USD
            Assets:Bank:Checking             -45.00 USD

        2026-12-11 * Groceries
            Expenses:Groceries                10.00 USD
            Assets:Bank:Checking  = 100.00 USD

        """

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
        guard fixture == "demo" || fixture == "reports" else {
            preconditionFailure("Unknown \(fixtureKey): \(fixture)")
        }
        guard case .empty = try await client.storeState() else { return }
        let pending = try await client.beginVaultCreation(password: fixturePassword, name: "Demo")
        try await client.confirmVaultCreation(pending, recoveryKey: pending.recoveryKey)
        _ = try await client.importJournal(source: fixture == "reports" ? demoJournal + reportsJournal : demoJournal)
        await client.closeAndWait()
    }

    /// Added to the demo ledger for the reports tests: 500.00 EUR valued at
    /// 1.08 USD from 1 Dec, and 42 FUND with no price (shown as not converted).
    static let reportsJournal = """
        commodity EUR
        commodity FUND

        account Assets:Bank:Euro
        account Assets:Investments:Index Fund

        P 2026-12-01 EUR 1.08 USD

        2026-11-15 * Euro savings
            Assets:Bank:Euro                  500.00 EUR
            Equity:Opening Balances

        2026-11-20 * Index fund
            Assets:Investments:Index Fund         42 FUND
            Equity:Opening Balances

        """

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
