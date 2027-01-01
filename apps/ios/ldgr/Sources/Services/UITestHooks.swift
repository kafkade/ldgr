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
///   in USD, an index fund without one, and a parent account with postings of
///   its own (`reportsJournal`).
/// - `LDGR_FIXTURE=flags`: the demo ledger plus an account whose total is too
///   large to represent exactly (`flagsJournal`).
/// - `LDGR_FIXTURE=precision`: the demo ledger with USD shown with no decimal
///   places (`commodity 1 USD`); amounts stay stored with two.
/// - `LDGR_FIXTURE=grouping`: the demo ledger plus a reserve of 1234567.89 USD
///   (`groupingJournal`), so Indian grouping (`12,34,567.89`) shows.
/// - `LDGR_FIXTURE=no-checking`: the demo ledger with Checking renamed
///   `Assets:Bank:Current`, so the Dashboard follows no account (spec 008).
/// - `LDGR_FIXTURE=n09`: the N-09 ledger, 50,000 transactions and 150,000
///   postings over ten years (`n09Journal`, the shape of the Rust
///   `report_performance_baseline`). Importing it takes a few seconds.
/// - `LDGR_FIXTURE=v1-vault`: an earlier build's vault (`vault.ldgr`,
///   `vault.db`, made-up bytes) in the empty folder, for the "earlier test
///   build" screen.
/// - `LDGR_FIXTURE=damaged-library`: a library behind `fixturePassword` with
///   one bit of `library.db`'s first page flipped.
/// - `LDGR_FIXTURE=needs-repair`: a library behind `fixturePassword` with a
///   leftover `library.db-journal` that must be rolled back before it opens.
/// - `LDGR_FIXTURE=newer-header`: a library whose `library.khdr` says it's a
///   newer key-header version.
///   No fixture writes a recovery code or key anywhere: tests read the code
///   from `recovery.code` on screen.
/// - `LDGR_PERF=1`: Reports shows an invisible `reports.debug.shown` element
///   describing the last report drawn and how long it took (no amounts), for
///   `ReportsPerformanceUITests`; and the window shows `vault.debug.timing`
///   with the last vault creation's and password unlock's time in the core
///   and the app's peak memory, for `VaultPerformanceUITests`.
/// - `LDGR_TODAY=YYYY-MM-DD`: the date reports and new transactions treat as
///   today, so presets give the same periods on every run.
/// - `LDGR_APPEARANCE=light|dark`: the colour scheme, for screenshots.
/// - `LDGR_WINDOW_SIZE=WxH` (Mac): the window's size at launch, top left of
///   the screen, so UI tests see the hosted runners' 1024×768 screen.
/// - `LDGR_IMPORT_FIXTURE=csv`: "Import Statement…" opens `importStatementCSV`
///   instead of the system file picker; `journal` and `journal-bad` make
///   "Import hledger Journal…" open `importJournal` or `importJournalBad`.
/// - `LDGR_FIXTURE=export-problem`: the demo ledger plus one transaction
///   whose description contains `;`, which a journal can't hold.
/// - `LDGR_EXPORT_DIR`: a bare folder name. Export's Save skips the system
///   picker or save panel: the iPhone stages the file and copies it to that
///   folder in the app's temporary directory, the Mac writes it there.
/// - `LDGR_EXPORT_FAIL=1`: with `LDGR_EXPORT_DIR`, that write fails.
/// - `LDGR_EXPORT_HOLD=1` (iPhone): Save stages the file and stops, without
///   presenting the picker (the forced-quit cleanup test).
/// - `LDGR_EXPORT_SLOW=1`: preparing an export waits until it is cancelled
///   (or a lock ends it) before starting, so a test can cancel it.
/// - `LDGR_EXPORT_DEBUG=1`: a 1 pt `export.debug.staging` element at the
///   window's root reads `staged:<files in the staging folder>
///   saved:<bytes saved under LDGR_EXPORT_DIR> names:<their names>`.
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

    // MARK: Export (spec 002)

    /// Where Save writes instead of the system UI (`LDGR_EXPORT_DIR`).
    static var exportDirectory: URL? {
        guard let name = environment["LDGR_EXPORT_DIR"] else { return nil }
        guard !name.isEmpty, !name.contains("/"), name != ".", name != ".." else {
            preconditionFailure("LDGR_EXPORT_DIR must be a bare folder name, not \(name)")
        }
        return FileManager.default.temporaryDirectory.appendingPathComponent(name)
    }

    static var holdsExport: Bool { environment["LDGR_EXPORT_HOLD"] == "1" }
    static var slowsExport: Bool { environment["LDGR_EXPORT_SLOW"] == "1" }
    static var exposesExportDebug: Bool { environment["LDGR_EXPORT_DEBUG"] == "1" }

    // MARK: Picker copies (N-03)

    /// After startup's cleanup, leave the copies the document picker and
    /// "Open in" make of a picked statement (`LDGR_PLANT_INBOX`), as a forced
    /// quit mid-import would: the next launch must remove them.
    static func plantPickerCopiesIfRequested() {
        guard environment["LDGR_PLANT_INBOX"] == "1" else { return }
        let fm = FileManager.default
        guard let documents = fm.urls(for: .documentDirectory, in: .userDomainMask).first else { return }
        let bundle = Bundle.main.bundleIdentifier ?? "ldgr"
        for folder in [documents.appendingPathComponent("Inbox"),
                       fm.temporaryDirectory.appendingPathComponent("\(bundle)-Inbox")] {
            try? fm.createDirectory(at: folder, withIntermediateDirectories: true)
            fm.createFile(atPath: folder.appendingPathComponent("statement.csv").path,
                          contents: Data("2026-12-01,Rent,-1950.00\n".utf8))
        }
    }

    /// The picker copies left in the app's container.
    static func pickerCopyCount() -> Int {
        let fm = FileManager.default
        var folders: [URL] = (try? fm.contentsOfDirectory(at: fm.temporaryDirectory, includingPropertiesForKeys: nil))?
            .filter { $0.lastPathComponent.hasSuffix("-Inbox") } ?? []
        if let documents = fm.urls(for: .documentDirectory, in: .userDomainMask).first {
            folders.append(documents.appendingPathComponent("Inbox"))
        }
        return folders.reduce(0) { $0 + ((try? fm.contentsOfDirectory(atPath: $1.path).count) ?? 0) }
    }
    private static var exportFails: Bool { environment["LDGR_EXPORT_FAIL"] == "1" }

    /// Save as the real path would, into `directory`: the iPhone stages the
    /// file first and always removes the staged copy. `nil` on success, else
    /// the message shown.
    static func saveExport(_ data: Data, named name: String, in directory: URL) -> String? {
        let fm = FileManager.default
        #if os(iOS)
        let staged: URL
        do { staged = try ExportStaging.stage(data, named: name) } catch { return error.localizedDescription }
        defer { ExportStaging.purge() }
        #endif
        do {
            try fm.createDirectory(at: directory, withIntermediateDirectories: true)
            var target = directory
            if exportFails {
                // A file where a folder is expected: the write really fails.
                target = directory.appendingPathComponent("blocked")
                fm.createFile(atPath: target.path, contents: Data())
            }
            let destination = target.appendingPathComponent(name)
            try? fm.removeItem(at: destination)
            #if os(iOS)
            try fm.copyItem(at: staged, to: destination)
            return nil
            #else
            return MacExportWriter.write(data, to: destination)
            #endif
        } catch {
            return "The file couldn't be saved: \(error.localizedDescription)"
        }
    }

    /// Total bytes and names of the files saved under `LDGR_EXPORT_DIR`.
    static func savedExports() -> (bytes: Int, names: [String]) {
        guard let dir = exportDirectory,
              let names = try? FileManager.default.contentsOfDirectory(atPath: dir.path) else { return (0, []) }
        var bytes = 0
        var saved: [String] = []
        for name in names.sorted() where name != "blocked" {
            let values = try? dir.appendingPathComponent(name)
                .resourceValues(forKeys: [.isRegularFileKey, .fileSizeKey])
            guard values?.isRegularFile == true else { continue }
            bytes += values?.fileSize ?? 0
            saved.append(name)
        }
        return (bytes, saved)
    }

    /// Whether Reports exposes its load timings (`LDGR_PERF=1`).
    static var exposesReportTimings: Bool { environment["LDGR_PERF"] == "1" }

    /// The date reports and new transactions treat as today, when a UI test
    /// pinned one.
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
        if let library = LibraryFixture(rawValue: fixture) {
            return try await library.seed(client: client, in: vaultDirectory!)
        }
        let journal: String
        let transactions: UInt32
        switch fixture {
        case "demo": (journal, transactions) = (demoJournal, 4)
        case "reports": (journal, transactions) = (demoJournal + reportsJournal, 8)
        case "flags": (journal, transactions) = (demoJournal + flagsJournal, 6)
        case "precision":
            let wholeUSD = demoJournal.replacingOccurrences(of: "commodity USD\n", with: "commodity 1 USD\n")
            precondition(wholeUSD != demoJournal, "demoJournal no longer declares USD")
            (journal, transactions) = (wholeUSD, 4)
        case "grouping": (journal, transactions) = (demoJournal + groupingJournal, 5)
        case "no-checking":
            let current = demoJournal.replacingOccurrences(of: "Assets:Bank:Checking", with: "Assets:Bank:Current")
            precondition(current != demoJournal, "demoJournal no longer has Assets:Bank:Checking")
            (journal, transactions) = (current, 4)
        case "n09": (journal, transactions) = (n09Journal(), 50_000)
        case "export-problem": (journal, transactions) = (demoJournal, 4)
        default: preconditionFailure("Unknown \(fixtureKey): \(fixture)")
        }
        guard case .empty = try await client.storeState() else { return }
        let pending = try await client.beginVaultCreation(password: fixturePassword, name: "Demo")
        try await client.confirmVaultCreation(pending, recoveryCode: pending.recoveryCode)
        let summary = try await client.importJournal(source: journal)
        // A partial fixture would make every later assertion misleading.
        precondition(summary.transactionsImported == transactions,
                     "\(fixtureKey)=\(fixture) imported \(summary.transactionsImported) transactions")
        if fixture == "export-problem" {
            let accounts = try await client.listAccounts()
            let id = { (name: String) in accounts.first { $0.name == name }?.id ?? "" }
            _ = try await client.addTransaction(
                date: "2026-12-06", description: "ACME; REF 4471", status: .unmarked,
                postings: [
                    NewPosting(accountId: id("Expenses:Groceries"), amount: "12.00", commodity: "USD"),
                    NewPosting(accountId: id("Assets:Bank:Checking"), amount: "-12.00", commodity: "USD"),
                ]
            )
        }
        await client.closeAndWait()
    }

    /// Store-problem fixtures (spec 003 `contracts/vault-ui.md` Test hooks).
    /// Each is made once, in an empty folder; later launches change nothing.
    enum LibraryFixture: String {
        case v1Vault = "v1-vault"
        case damagedLibrary = "damaged-library"
        case needsRepair = "needs-repair"
        case newerHeader = "newer-header"

        func seed(client: LdgrClient, in folder: URL) async throws {
            guard case .empty = try await client.storeState() else { return }
            let fm = FileManager.default
            try fm.createDirectory(at: folder, withIntermediateDirectories: true)
            if self == .v1Vault {
                try Data("earlier ldgr vault header".utf8).write(to: folder.appendingPathComponent("vault.ldgr"))
                try Data("earlier ldgr working store".utf8).write(to: folder.appendingPathComponent("vault.db"))
                return
            }
            let pending = try await client.beginVaultCreation(password: fixturePassword, name: "Fixture")
            try await client.confirmVaultCreation(pending, recoveryCode: pending.recoveryCode)
            await client.closeAndWait()
            switch self {
            case .damagedLibrary:
                // One bit inside page 1, past SQLCipher's salt.
                try flip(byte: 1000, bit: 0, of: folder.appendingPathComponent("library.db"))
            case .needsRepair:
                // SQLite treats a journal beside a database as hot when its
                // first byte isn't zero: it must be rolled back first.
                try Data(repeating: 0xA5, count: 512)
                    .write(to: folder.appendingPathComponent("library.db-journal"))
            case .newerHeader:
                // Byte 4 is the key header's format version (KHDR v0).
                let header = folder.appendingPathComponent("library.khdr")
                var bytes = try Data(contentsOf: header)
                bytes[4] = 1
                try bytes.write(to: header)
            case .v1Vault:
                break
            }
        }

        private func flip(byte offset: Int, bit: Int, of file: URL) throws {
            var bytes = try Data(contentsOf: file)
            bytes[offset] ^= UInt8(1 << bit)
            try bytes.write(to: file)
        }
    }

    // MARK: Vault timings (spec 003, User Story 5)

    /// Whether the window shows `vault.debug.timing` (`LDGR_PERF=1`).
    static var exposesVaultTimings: Bool { environment["LDGR_PERF"] == "1" }

    /// Run a vault call and record how long it took, for
    /// `VaultPerformanceUITests` (only with `LDGR_PERF=1`).
    @MainActor
    static func timed<T, E: Error>(
        _ kind: VaultTimings.Kind, _ body: () async throws(E) -> T
    ) async throws(E) -> T {
        guard exposesVaultTimings else { return try await body() }
        let start = ContinuousClock.now
        let result = try await body()
        VaultTimings.shared.record(kind, start.duration(to: .now))
        return result
    }

    /// Added to the demo ledger for the reports tests: 500.00 EUR valued at
    /// 1.08 USD from 1 Dec, 42 FUND with no price (shown as not converted),
    /// and Housing as a parent with postings of its own: movers in November
    /// (300.00) and December's rent (1950.00) on Housing, a 120.00 electric
    /// bill on Housing:Utilities. Checking ends at 4400.15 USD (demo 4820.15
    /// − 300.00 − 120.00); December's expenses are 2156.42 USD.
    /// Cross-checked with hledger 1.52 (2026-12-15).
    static let reportsJournal = """
        commodity EUR
        commodity FUND

        account Assets:Bank:Euro
        account Assets:Investments:Index Fund
        account Expenses:Housing:Utilities

        P 2026-12-01 EUR 1.08 USD

        2026-11-15 * Euro savings
            Assets:Bank:Euro                  500.00 EUR
            Equity:Opening Balances

        2026-11-20 * Index fund
            Assets:Investments:Index Fund         42 FUND
            Equity:Opening Balances

        2026-11-28 * Movers
            Expenses:Housing                 300.00 USD
            Assets:Bank:Checking

        2026-12-10 * Electric bill
            Expenses:Housing:Utilities       120.00 USD
            Assets:Bank:Checking

        """

    /// Added to the demo ledger for the number format tests (spec 006): a
    /// reserve of 1234567.89 USD, so a figure has more than one group. Assets
    /// end at 1289750.52 USD (demo 55182.63 + 1234567.89); Checking stays at
    /// 4820.15. Cross-checked with hledger 1.52 (2026-12-31).
    static let groupingJournal = """
        account Assets:Bank:Reserve

        2026-11-01 * Reserve
            Assets:Bank:Reserve          1234567.89 USD
            Equity:Opening Balances

        """

    /// Added to the demo ledger for the flag tests: two deposits of the
    /// largest exact amount into one account, so its total (and every total
    /// above it) can't be represented exactly and is flagged, not rounded.
    static let flagsJournal = """
        account Assets:Vault

        2026-11-02 * Vault deposit
            Assets:Vault     79228162514264337593543950335 USD
            Equity:Opening Balances

        2026-11-03 * Vault deposit
            Assets:Vault     79228162514264337593543950335 USD
            Equity:Opening Balances

        """

    /// The N-09 ledger (release-alpha N-09): ten years of monthly EUR and
    /// FUND prices in USD, and 50,000 three-posting transactions in USD, EUR
    /// and FUND, 2016–2025. Same shape as `report_performance_baseline` in
    /// `crates/ldgr-ffi/src/lib.rs`, so device and host timings compare.
    static func n09Journal() -> String {
        var journal = ""
        journal.reserveCapacity(6_000_000)
        for year in 2016..<2026 {
            for month in 1...12 {
                let m = month < 10 ? "0\(month)" : "\(month)"
                journal += "P \(year)-\(m)-01 EUR 1.\(m) USD\n"
                journal += "P \(year)-\(m)-01 FUND \(100 + month).50 USD\n"
            }
        }
        journal += "\n"
        func two(_ n: Int) -> String { n < 10 ? "0\(n)" : "\(n)" }
        for i in 0..<50_000 {
            let day = 1 + i % 28
            let month = 1 + (i / 28) % 12
            let year = 2016 + i / 5000
            let (account, commodity) = switch i % 3 {
            case 0: ("Assets:Checking", "USD")
            case 1: ("Assets:Euro", "EUR")
            default: ("Assets:Broker", "FUND")
            }
            journal += "\(year)-\(two(month))-\(two(day)) Payee \(i)\n"
            journal += "    Expenses:Food  \(i % 200).\(two(i % 100)) \(commodity)\n"
            journal += "    Expenses:Misc  1 \(commodity)\n"
            journal += "    \(account)\n\n"
        }
        return journal
    }

    /// The demo ledger. Expected balances (the UI tests assert these):
    /// Assets:Bank:Checking 4820.15 USD, Assets:Bank:Savings 18400.00 USD,
    /// Assets:Investments:Brokerage 31962.48 USD, Liabilities:Visa
    /// -1284.33 USD; Assets 55182.63 USD; December income 3412.00 USD and
    /// expenses 2036.42 USD. Cross-checked with hledger 1.52 (2026-12-15).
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
/// The last vault creation's and password unlock's time (no secrets), for
/// `VaultPerformanceUITests`.
@MainActor @Observable
final class VaultTimings {
    /// A creation's time is both steps' (hashing, then writing).
    enum Kind { case beginCreation, confirmCreation, unlock }

    static let shared = VaultTimings()
    private(set) var createMs: Double = 0
    private(set) var unlockMs: Double = 0
    private(set) var creates = 0
    private(set) var unlocks = 0

    func record(_ kind: Kind, _ duration: Duration) {
        let ms = Double(duration.components.seconds) * 1000 + Double(duration.components.attoseconds) / 1e15
        switch kind {
        case .beginCreation:
            createMs = ms
        case .confirmCreation:
            createMs += ms
            creates += 1
        case .unlock:
            unlockMs = ms
            unlocks += 1
        }
    }

    /// The process's peak physical footprint, in MiB.
    static var peakMiB: Double {
        var info = task_vm_info_data_t()
        var count = mach_msg_type_number_t(MemoryLayout<task_vm_info_data_t>.size / MemoryLayout<natural_t>.size)
        let status = withUnsafeMutablePointer(to: &info) {
            $0.withMemoryRebound(to: integer_t.self, capacity: Int(count)) {
                task_info(mach_task_self_, task_flavor_t(TASK_VM_INFO), $0, &count)
            }
        }
        guard status == KERN_SUCCESS else { return 0 }
        return Double(info.ledger_phys_footprint_peak) / 1_048_576
    }
}

/// `vault.debug.timing`: `create:<ms> creates:<n> unlock:<ms> unlocks:<n>
/// peak_mb:<MiB>`, refreshed twice a second.
struct VaultTimingMarker: View {
    var body: some View {
        TimelineView(.periodic(from: .now, by: 0.5)) { _ in
            let t = VaultTimings.shared
            Text(verbatim: String(
                format: "create:%.1f creates:%d unlock:%.1f unlocks:%d peak_mb:%.1f",
                t.createMs, t.creates, t.unlockMs, t.unlocks, VaultTimings.peakMiB
            ))
            .font(.system(size: 1))
            .foregroundStyle(.clear)
            .frame(width: 1, height: 1)
            .accessibilityIdentifier("vault.debug.timing")
        }
        .frame(maxWidth: .infinity, maxHeight: .infinity, alignment: .topLeading)
        .allowsHitTesting(false)
    }
}

/// For `ExportUITests` (`LDGR_EXPORT_DEBUG=1`): files in the export staging
/// folder and bytes saved under `LDGR_EXPORT_DIR`, refreshed twice a second.
/// No ledger data.
struct ExportDebugMarker: View {
    var body: some View {
        TimelineView(.periodic(from: .now, by: 0.5)) { _ in
            let saved = UITestHooks.savedExports()
            Text(verbatim: "staged:\(ExportStaging.stagedCount()) saved:\(saved.bytes) inbox:\(UITestHooks.pickerCopyCount()) names:\(saved.names.joined(separator: "|"))")
                .font(.system(size: 1))
                .foregroundStyle(.clear)
                .frame(width: 1, height: 1)
                .accessibilityIdentifier("export.debug.staging")
        }
        .frame(maxWidth: .infinity, maxHeight: .infinity, alignment: .topLeading)
        .allowsHitTesting(false)
    }
}
#endif
