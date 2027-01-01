import XCTest
@testable import LdgrSwift
import LdgrFFI

/// Smoke test matching the acceptance criteria:
/// init vault → add transaction → query balance.
///
/// These tests require the XCFramework to be built first:
///   cd bindings/swift && ./build-xcframework.sh
final class LdgrSwiftTests: XCTestCase {

    func testVaultLifecycle() async throws {
        let tmpDir = FileManager.default.temporaryDirectory
            .appendingPathComponent(UUID().uuidString)
        try FileManager.default.createDirectory(at: tmpDir, withIntermediateDirectories: true)
        defer { try? FileManager.default.removeItem(at: tmpDir) }

        let client = try LdgrClient(path: tmpDir.path)

        // 1. Init vault
        let recoveryCode = try await client.createVault(password: "correct horse battery staple wobbly", name: "Test Vault")
        XCTAssertFalse(recoveryCode.isEmpty, "Recovery code should be non-empty")
        XCTAssertTrue(client.isUnlocked)
        let name = try await client.vaultName()
        XCTAssertEqual(name, "Test Vault")

        // 2. Create accounts
        let checkingId = try await client.addAccount(name: "Assets:Checking", type: .asset, commodity: "USD")
        let foodId = try await client.addAccount(name: "Expenses:Food", type: .expense, commodity: "USD")
        XCTAssertFalse(checkingId.isEmpty)

        // 3. Add transaction
        let txId = try await client.addTransaction(
            date: "2024-06-15",
            description: "Grocery store",
            status: .cleared,
            postings: [
                NewPosting(accountId: checkingId, amount: "-50.00", commodity: "USD"),
                NewPosting(accountId: foodId, amount: "50.00", commodity: "USD"),
            ]
        )
        XCTAssertFalse(txId.isEmpty)

        // 4. Query the balance sheet
        let sheet = try await client.balanceSheet(date: "2099-12-31")
        XCTAssertFalse(sheet.assets.lines.isEmpty, "The balance sheet should have lines")

        // 5. Lock and unlock
        client.close()
        XCTAssertFalse(client.isUnlocked)

        try await client.unlock(password: "correct horse battery staple wobbly")
        XCTAssertTrue(client.isUnlocked)

        // Data persisted
        let txns = try await client.listTransactions()
        XCTAssertEqual(txns.count, 1)
        XCTAssertEqual(txns[0].description, "Grocery store")
    }

    func testWrongPassword() async throws {
        let tmpDir = FileManager.default.temporaryDirectory
            .appendingPathComponent(UUID().uuidString)
        try FileManager.default.createDirectory(at: tmpDir, withIntermediateDirectories: true)
        defer { try? FileManager.default.removeItem(at: tmpDir) }

        let client = try LdgrClient(path: tmpDir.path)
        _ = try await client.createVault(password: "correct horse battery staple wobbly", name: "Test")
        client.close()

        do {
            try await client.unlock(password: "wrong")
            XCTFail("Should have thrown")
        } catch {
            XCTAssertEqual(error, .invalidPassword)
        }
    }

    /// The on-disk working store must be SQLCipher-encrypted (issue #315): no
    /// plaintext `SQLite format 3` header and no ledger identifiers readable from
    /// the raw file. This is the byte-level guarantee that a stolen locked device
    /// yields only ciphertext.
    func testWorkingStoreEncryptedAtRest() async throws {
        let tmpDir = FileManager.default.temporaryDirectory
            .appendingPathComponent(UUID().uuidString)
        try FileManager.default.createDirectory(at: tmpDir, withIntermediateDirectories: true)
        defer { try? FileManager.default.removeItem(at: tmpDir) }

        let client = try LdgrClient(path: tmpDir.path)
        _ = try await client.createVault(password: "correct horse battery staple wobbly", name: "Secret Ledger")
        _ = try await client.addAccount(name: "Assets:SecretBank", type: .asset, commodity: "USD")
        client.close()

        await client.closeAndWait()

        let dbURL = tmpDir.appendingPathComponent("library.db")
        let bytes = try Data(contentsOf: dbURL)
        XCTAssertGreaterThan(bytes.count, 16, "working store should be non-empty")

        let sqliteMagic = Data("SQLite format 3\0".utf8)
        XCTAssertNotEqual(bytes.prefix(16), sqliteMagic, "library.db must be encrypted at rest")
        XCTAssertNil(
            bytes.range(of: Data("Assets:SecretBank".utf8)),
            "account name must not be readable in plaintext"
        )
        XCTAssertNil(
            bytes.range(of: Data("sqlite_master".utf8)),
            "schema must not be readable in plaintext"
        )

        let state = try await client.storeState()
        XCTAssertEqual(state, .vault)
    }

    /// The shipped XCFramework must use SQLCipher's CommonCrypto provider
    /// (docs/validations/apple-xcframework-sqlcipher.md), not OpenSSL.
    func testStoreUsesCommonCrypto() async throws {
        let tmpDir = FileManager.default.temporaryDirectory
            .appendingPathComponent(UUID().uuidString)
        try FileManager.default.createDirectory(at: tmpDir, withIntermediateDirectories: true)
        defer { try? FileManager.default.removeItem(at: tmpDir) }

        let client = try LdgrClient(path: tmpDir.path)
        _ = try await client.createVault(password: "correct horse battery staple wobbly", name: "Provider Check")
        let provider = try await client.storageCipherProvider()
        XCTAssertEqual(provider, "commoncrypto")
        client.close()
    }

    // MARK: - Owner actor, cancellation and exact amounts (#362, N-08, N-11)

    private func makeVault(_ name: String = "Ledger") async throws -> (LdgrClient, URL) {
        let dir = FileManager.default.temporaryDirectory.appendingPathComponent(UUID().uuidString)
        try FileManager.default.createDirectory(at: dir, withIntermediateDirectories: true)
        let client = try LdgrClient(path: dir.path)
        _ = try await client.createVault(password: "correct horse battery staple wobbly", name: name)
        return (client, dir)
    }

    func testAmountsRoundTripExactly() async throws {
        let (client, dir) = try await makeVault()
        defer { try? FileManager.default.removeItem(at: dir) }
        let cash = try await client.addAccount(name: "Assets:Cash", type: .asset, commodity: "USD")
        let equity = try await client.addAccount(name: "Equity:Opening", type: .equity, commodity: "USD")
        for amount in ["0.1", "0.2", "12345678901234567890.12345678"] {
            _ = try await client.addTransaction(
                date: "2024-01-01",
                description: "x",
                status: .cleared,
                postings: [
                    NewPosting(accountId: cash, amount: amount, commodity: "USD"),
                    NewPosting(accountId: equity, amount: "-" + amount, commodity: "USD"),
                ]
            )
        }
        let sheet = try await client.balanceSheet(date: "2099-12-31")
        XCTAssertEqual(
            sheet.assets.lines.first { $0.accountId == cash }?.own.amounts.first?.amount,
            "12345678901234567890.42345678"
        )
        let amounts = try await client.listTransactions().compactMap { $0.postings.first?.amount }
        XCTAssertEqual(Set(amounts), ["0.1", "0.2", "12345678901234567890.12345678"])

        do {
            _ = try await client.addTransaction(
                date: "2024-01-01",
                description: "x",
                postings: [
                    NewPosting(accountId: cash, amount: "1e3", commodity: "USD"),
                    NewPosting(accountId: equity, amount: "-1000", commodity: "USD"),
                ]
            )
            XCTFail("exponent notation must be rejected")
        } catch {
            guard case .invalidInput = error else { return XCTFail("\(error)") }
        }
        XCTAssertEqual(try LdgrAmount.normalize("007.50"), "7.50")
        XCTAssertThrowsError(try LdgrAmount.normalize("1,000.00"))
    }

    func testConcurrentCallsRacingALockNeverCrash() async throws {
        let (client, dir) = try await makeVault()
        defer { try? FileManager.default.removeItem(at: dir) }
        let cash = try await client.addAccount(name: "Assets:Cash", type: .asset, commodity: "USD")
        let equity = try await client.addAccount(name: "Equity:Opening", type: .equity, commodity: "USD")

        let outcomes = await withTaskGroup(of: String.self) { group in
            for i in 0..<40 {
                group.addTask {
                    do {
                        if i.isMultiple(of: 2) {
                            _ = try await client.balanceSheet(date: "2099-12-31")
                            return "read"
                        } else {
                            _ = try await client.addTransaction(
                                date: "2024-01-01",
                                description: "t\(i)",
                                postings: [
                                    NewPosting(accountId: cash, amount: "1", commodity: "USD"),
                                    NewPosting(accountId: equity, amount: "-1", commodity: "USD"),
                                ]
                            )
                            return "write"
                        }
                    } catch let error as LdgrClientError {
                        switch error {
                        case .vaultLocked, .cancelled: return "locked"
                        default: return "unexpected: \(error)"
                        }
                    } catch {
                        return "unexpected: \(error)"
                    }
                }
                if i == 20 { client.close() }
            }
            return await group.reduce(into: [String]()) { $0.append($1) }
        }
        XCTAssertEqual(outcomes.filter { $0.hasPrefix("unexpected") }, [])
        XCTAssertFalse(client.isUnlocked)

        // Only committed writes exist, each one whole.
        try await client.unlock(password: "correct horse battery staple wobbly")
        // Every write that reported success committed; no other write did.
        let stored = try await client.listTransactions().count
        XCTAssertEqual(stored, outcomes.filter { $0 == "write" }.count)
    }

    func testUnlockRequestedBeforeALockIsCancelled() async throws {
        let (client, dir) = try await makeVault()
        defer { try? FileManager.default.removeItem(at: dir) }
        await client.closeAndWait()
        // An unlock submitted now carries this generation…
        let queuedAt = client.lockGeneration
        // …and a lock is requested before it runs.
        client.close()
        do {
            try await client.unlock(password: "correct horse battery staple wobbly", generation: queuedAt)
            XCTFail("an unlock queued before a lock must not unlock")
        } catch {
            XCTAssertEqual(error, .cancelled)
        }
        XCTAssertFalse(client.isUnlocked)
        XCTAssertNil(client.session)
    }

    func testWorkFromAnEndedSessionNeverRunsInANewOne() async throws {
        let (client, dir) = try await makeVault()
        defer { try? FileManager.default.removeItem(at: dir) }
        let old = try XCTUnwrap(client.session)
        await client.closeAndWait()
        try await client.unlock(password: "correct horse battery staple wobbly")
        let current = try XCTUnwrap(client.session)
        XCTAssertNotEqual(old, current)
        do {
            _ = try await client.vaultName(inSession: old)
            XCTFail("work submitted in an ended session must not run")
        } catch {
            XCTAssertEqual(error, .cancelled)
        }
        let name = try await client.vaultName(inSession: current)
        XCTAssertEqual(name, "Ledger")
        // The public sync calls honour an explicit session the same way.
        do {
            try await client.markEventsSynced(eventIds: [], session: old)
            XCTFail("acknowledgement bound to an ended session must not run")
        } catch {
            XCTAssertEqual(error, .cancelled)
        }
    }

    func testRevokedSyncTicketStopsQueuedWrites() async throws {
        let (client, dir) = try await makeVault()
        defer { try? FileManager.default.removeItem(at: dir) }
        _ = try await client.addAccount(name: "Assets:Cash", type: .asset)
        let ticket = SyncTicket()
        let eventIds = try await client.pendingSyncEvents().map(\.id)
        XCTAssertFalse(eventIds.isEmpty)
        ticket.revoke()
        do {
            try await client.markEventsSynced(eventIds: eventIds, ticket: ticket)
            XCTFail("a revoked ticket must stop the acknowledgement")
        } catch {
            XCTAssertEqual(error, .cancelled)
        }
        let pending = try await client.pendingSyncEvents().count
        XCTAssertEqual(pending, eventIds.count, "nothing was acknowledged")
    }

    /// R-05: notes and tags round trip, edits keep or replace them, and a
    /// delete only removes the version that was read.
    func testNotesTagsAndVersionedDelete() async throws {
        let (client, dir) = try await makeVault()
        defer { try? FileManager.default.removeItem(at: dir) }
        let cash = try await client.addAccount(name: "Assets:Cash", type: .asset)
        let food = try await client.addAccount(name: "Expenses:Food", type: .expense)
        let postings = [NewPosting(accountId: food, amount: "4.50"), NewPosting(accountId: cash)]
        let id = try await client.addTransaction(
            date: "2024-01-01", description: "Shop", postings: postings,
            note: "weekly shop", tags: [TransactionTag(key: "trip", value: "paris"), TransactionTag(key: "receipt")]
        )
        let read = { () async throws -> Transaction in
            let found = try await client.transaction(id: id)
            return try XCTUnwrap(found)
        }
        var t = try await read()
        XCTAssertEqual(t.note, "weekly shop")
        XCTAssertEqual(t.tags, [TransactionTag(key: "receipt"), TransactionTag(key: "trip", value: "paris")])

        // The plain edit keeps the note and tags.
        _ = try await client.updateTransaction(
            id: id, expectedVersion: 1, date: "2024-01-01", description: "Shop 2", postings: postings
        )
        t = try await read()
        XCTAssertEqual(t.tags.count, 2)
        XCTAssertEqual(t.note, "weekly shop")
        // The notes edit replaces them.
        _ = try await client.updateTransaction(
            id: id, expectedVersion: 2, date: "2024-01-01", description: "Shop 2", postings: postings,
            note: nil, tags: [TransactionTag(key: "project", value: "alpha")]
        )
        t = try await read()
        XCTAssertNil(t.note)
        XCTAssertEqual(t.tags, [TransactionTag(key: "project", value: "alpha")])

        do {
            try await client.deleteTransaction(id: id, expectedVersion: 2)
            XCTFail("a stale delete must not remove the transaction")
        } catch {
            guard case .conflict = error else { return XCTFail("\(error)") }
        }
        try await client.deleteTransaction(id: id, expectedVersion: 3)
        let gone = try await client.transaction(id: id)
        XCTAssertNil(gone)
    }

    /// R-05: amounts typed in the user's locale are parsed exactly in Rust;
    /// anything ambiguous is rejected, never guessed.
    func testLocalizedAmountsAndPostingsCheck() throws {
        let cases: [(String, String, String)] = [
            ("en_US", "1,234.56", "1234.56"),
            ("de_DE", "1.234,56", "1234.56"),
            ("de_DE", "12,50", "12.50"),
            ("fr_FR", "1\u{202F}234,5", "1234.5"),
            ("en_IN", "12,34,567.89", "1234567.89"),
        ]
        for (id, text, canonical) in cases {
            XCTAssertEqual(try LdgrAmount.normalize(text, locale: Locale(identifier: id)), canonical, id)
        }
        for (id, text) in [("en_US", "12,5"), ("de_DE", "12.50"), ("en_US", "1,23,456")] {
            XCTAssertThrowsError(try LdgrAmount.normalize(text, locale: Locale(identifier: id)), "\(id) \(text)")
        }
        XCTAssertEqual(LdgrAmount.localized("-1234.50", locale: Locale(identifier: "de_DE")), "-1234,50")

        // Spec 006: how each region writes numbers, and amounts as shown.
        let formats: [(String, String, String?, UInt8, UInt8, UInt8)] = [
            ("en_US", ".", ",", 3, 0, 1),
            ("de_DE", ",", ".", 3, 0, 1),
            ("fr_FR", ",", "\u{202F}", 3, 0, 1),
            ("en_IN", ".", ",", 3, 2, 1),
            ("es_ES", ",", ".", 3, 0, 2),
            ("pl_PL", ",", "\u{00A0}", 3, 0, 2),
            ("de_CH", ".", "'", 3, 0, 1),
        ]
        for (id, decimal, grouping, primary, secondary, minimum) in formats {
            let format = NumberFormat(locale: Locale(identifier: id))
            XCTAssertEqual(format, NumberFormat(
                decimalSeparator: decimal, groupingSeparator: grouping, primaryGroup: primary,
                secondaryGroup: secondary, minimumGroupingDigits: minimum
            ), id)
        }
        let shown: [(String, String, UInt32?, String)] = [
            ("en_US", "55182.63", 2, "55,182.63"),
            ("en_US", "-1284.33", 2, "\u{2212}1,284.33"),
            ("de_DE", "55182.63", 2, "55.182,63"),
            ("fr_FR", "55182.63", 2, "55\u{202F}182,63"),
            ("en_IN", "1234567.89", 2, "12,34,567.89"),
            ("es_ES", "1234.5", 2, "1234,50"),
            ("es_ES", "12345.5", 2, "12.345,50"),
            ("en_US", "12345.678901", nil, "12,345.678901"),
        ]
        for (id, amount, places, text) in shown {
            let format = NumberFormat(locale: Locale(identifier: id))
            XCTAssertEqual(LdgrAmount.shown(amount, decimalPlaces: places, format: format), text, "\(id) \(amount)")
        }
        // Separators that can't be told apart fall back to the canonical format.
        let clash = NumberFormat(decimalSeparator: ",", groupingSeparator: ",", primaryGroup: 3, secondaryGroup: 0)
        XCTAssertEqual(LdgrAmount.shown("1234.5", decimalPlaces: 2, format: clash), "1234.50")

        let check = try LdgrPostings.check([
            NewPosting(accountId: "a", amount: "86.42", commodity: "USD"),
            NewPosting(accountId: "b"),
        ])
        XCTAssertTrue(check.balanced)
        XCTAssertEqual(check.postings[1], .init(amount: "-86.42", commodity: "USD", inferred: true))
        let off = try LdgrPostings.check([
            NewPosting(accountId: "a", amount: "86.42", commodity: "USD"),
            NewPosting(accountId: "b", amount: "-80", commodity: "USD"),
        ])
        XCTAssertFalse(off.balanced)
        XCTAssertEqual(off.residuals, [CommodityAmount(amount: "6.42", commodity: "USD")])
        XCTAssertNotNil(off.problem)
    }

    func testUpdateTransactionEditsInPlace() async throws {
        let (client, dir) = try await makeVault()
        defer { try? FileManager.default.removeItem(at: dir) }
        let cash = try await client.addAccount(name: "Assets:Cash", type: .asset)
        let equity = try await client.addAccount(name: "Equity:Opening", type: .equity)
        let id = try await client.addTransaction(
            date: "2024-01-01",
            description: "old",
            postings: [NewPosting(accountId: cash, amount: "1"), NewPosting(accountId: equity)]
        )
        let old = try await client.transaction(id: id)
        let original = try XCTUnwrap(old)
        XCTAssertEqual(original.version, 1)
        let edit = { (version: UInt64) async throws(LdgrClientError) -> UInt64 in
            try await client.updateTransaction(
                id: id,
                expectedVersion: version,
                date: "2024-01-02",
                description: "new",
                postings: [
                    NewPosting(accountId: cash, amount: "2", id: original.postings[0].id),
                    NewPosting(accountId: equity),
                ]
            )
        }
        let version = try await edit(1)
        XCTAssertEqual(version, 2)
        do {
            _ = try await edit(1)
            XCTFail("a stale version must not overwrite")
        } catch {
            guard case .conflict = error else { return XCTFail("\(error)") }
        }
        let txns = try await client.listTransactions()
        XCTAssertEqual(txns.map(\.id), [id])
        XCTAssertEqual(txns.first?.version, 2)
        XCTAssertEqual(txns.first?.description, "new")
        XCTAssertEqual(txns.first?.postings.first?.id, original.postings[0].id)

        do {
            _ = try await client.addTransaction(
                date: "2024-01-03",
                description: "unbalanced",
                postings: [NewPosting(accountId: cash, amount: "1"), NewPosting(accountId: equity, amount: "-2")]
            )
            XCTFail("unbalanced transactions are refused")
        } catch {
            guard case .invalidInput = error else { return XCTFail("\(error)") }
        }
    }

    func testAccountTreeAndOpeningBalances() async throws {
        let (client, dir) = try await makeVault()
        defer { try? FileManager.default.removeItem(at: dir) }
        let checking = try await client.addAccount(name: "Assets:Bank:Checking", type: .asset, commodity: "USD")
        let card = try await client.addAccount(name: "Liabilities:Card", type: .liability)
        do {
            _ = try await client.addOpeningBalances(
                date: "2024-01-01",
                balances: [
                    OpeningBalance(accountId: checking, amount: "100", commodity: "USD"),
                    OpeningBalance(accountId: card, amount: "1e3", commodity: "USD"),
                ]
            )
            XCTFail("an invalid entry refuses the batch")
        } catch {
            guard case .invalidInput = error else { return XCTFail("\(error)") }
        }
        let empty = try await client.listTransactions()
        XCTAssertTrue(empty.isEmpty, "nothing written")

        _ = try await client.addOpeningBalances(
            date: "2024-01-01",
            balances: [
                OpeningBalance(accountId: checking, amount: "100.00", commodity: "USD"),
                OpeningBalance(accountId: checking, amount: "5", commodity: "EUR"),
                OpeningBalance(accountId: card, amount: "-20", commodity: "USD"),
            ]
        )
        let tree = try await client.accountTree()
        XCTAssertEqual(tree.map(\.name), [
            "Assets", "Assets:Bank", "Assets:Bank:Checking",
            "Equity", "Equity:Opening Balances",
            "Liabilities", "Liabilities:Card",
        ])
        let bank = try XCTUnwrap(tree.first { $0.name == "Assets:Bank" })
        XCTAssertNil(bank.accountId)
        XCTAssertEqual(bank.depth, 1)
        XCTAssertEqual(bank.total, [
            CommodityAmount(amount: "5", commodity: "EUR"),
            CommodityAmount(amount: "100.00", commodity: "USD"),
        ])
        let page = try await client.register(RegisterQuery(accountIds: [checking]))
        XCTAssertEqual(page.total, 2)

        // No ledger data in diagnostics.
        var dumped = ""
        dump(tree, to: &dumped)
        dump(page.rows, to: &dumped)
        let printed = "\(tree) \(String(reflecting: page.rows)) \(bank.total)"
        for text in [dumped, printed] {
            XCTAssertFalse(text.contains("Checking") || text.contains("100.00") || text.contains("USD"), text)
        }
    }

    func testReportRawFFIRecordsAreRedacted() {
        let amount = FfiAmount(amount: "474.50", commodity: "EUR")
        let value = FfiReportValue(
            amounts: [amount], inexact: [], incomplete: ["EUR"], incompleteUnknown: false,
            converted: "512.46", convertedInexact: false, notConverted: [amount], partial: true
        )
        let line = FfiReportLine(
            name: "Assets:Bank:Euro", segment: "Euro", depth: 2, accountId: "id",
            accountType: "asset", archived: false, own: value, total: value
        )
        let day = FfiDashboardDay(date: "2026-12-01", balance: "474.50")
        let month = FfiDashboardMonth(
            accountId: "id", accountName: "Assets:Bank:Euro", commodity: "EUR", otherCommodities: [],
            opening: "474.50", days: [day], lowest: day, incomplete: false
        )
        let tile = FfiDashboardTile(accountId: "id", name: "Assets:Bank:Euro", accountType: "asset", balance: value)
        let dashboard = FfiDashboard(
            today: "2026-12-01", monthBegin: "2026-12-01", monthEnd: "2026-12-31", netWorth: value,
            change: value, month: month, tiles: [tile], recent: [], hasAccounts: true
        )
        var dumped = ""
        dump(line, to: &dumped)
        dump(value, to: &dumped)
        dump(dashboard, to: &dumped)
        let printed = "\(line) \(String(reflecting: value)) \(amount) \(dashboard) \(month) \(tile) \(day)"
        for text in [dumped, printed] {
            XCTAssertFalse(text.contains("Euro") || text.contains("474") || text.contains("EUR"), text)
        }
    }

    func testReportFlagsAnOverflowingBalance() async throws {
        let (client, dir) = try await makeVault()
        defer { try? FileManager.default.removeItem(at: dir) }
        let cash = try await client.addAccount(name: "Assets:Cash", type: .asset)
        let equity = try await client.addAccount(name: "Equity:Opening", type: .equity)
        let max = "79228162514264337593543950335"
        for date in ["2024-01-01", "2024-01-02"] {
            _ = try await client.addTransaction(
                date: date, description: "Huge",
                postings: [
                    NewPosting(accountId: cash, amount: max, commodity: "BIG"),
                    NewPosting(accountId: equity, amount: "-" + max, commodity: "BIG"),
                ]
            )
        }
        let snapshot = try await client.snapshot()
        XCTAssertEqual(snapshot.accounts.count, 2)
        XCTAssertEqual(snapshot.transactions.count, 2)
        let tree = try await client.accountTree()
        XCTAssertEqual(tree.first { $0.accountId == cash }?.isIncomplete, true)
        // The report opens and flags the commodity instead of failing (R-10).
        let sheet = try await client.balanceSheet(date: "2024-12-31")
        XCTAssertEqual(sheet.assets.total.inexact, ["BIG"])
        XCTAssertTrue(sheet.assets.total.isFlagged)
    }

    // MARK: - Export (spec 002)

    private static let exportJournal = """
        account Assets:Bank
        account Assets:Bank:Checking
        account Assets:Bank:Savings
        account Expenses:Food

        2025-12-01 Opening
            Assets:Bank:Checking   1000.00 USD
            Equity:Opening        -1000.00 USD

        2026-01-05 Groceries  ; trip:lisbon
            Expenses:Food   25.50 USD
            Assets:Bank:Checking

        2026-02-01 Savings
            Assets:Bank:Savings   100.00 USD
            Assets:Bank:Checking
        """

    func testExportLedgerJournal() async throws {
        let (client, dir) = try await makeVault()
        defer { try? FileManager.default.removeItem(at: dir) }
        _ = try await client.importJournal(source: Self.exportJournal)
        let export = try await client.exportLedger(ExportRequest(format: .journal, exportDate: "2026-12-22"))
        let text = try XCTUnwrap(export.content.flatMap { String(data: $0, encoding: .utf8) })
        XCTAssertTrue(text.contains("2026-01-05 Groceries  ; trip:lisbon"))
        XCTAssertEqual(export.transactions, 3)
        XCTAssertEqual(export.postings, 6)
        XCTAssertEqual(export.firstDate, "2025-12-01")
        XCTAssertEqual(export.lastDate, "2026-02-01")
        XCTAssertTrue(export.problems.isEmpty)
        XCTAssertTrue(export.reconciliation.isEmpty)
        XCTAssertFalse(String(describing: export).contains("Groceries"))

        let csv = try await client.exportLedger(ExportRequest(format: .csv, exportDate: "2026-12-22"))
        XCTAssertEqual(csv.content?.prefix(3), Data([0xEF, 0xBB, 0xBF]))
    }

    func testExportLedgerSelection() async throws {
        let (client, dir) = try await makeVault()
        defer { try? FileManager.default.removeItem(at: dir) }
        _ = try await client.importJournal(source: Self.exportJournal)
        let accounts = try await client.listAccounts()
        let bank = try XCTUnwrap(accounts.first { $0.name == "Assets:Bank" })
        let export = try await client.exportLedger(ExportRequest(
            format: .journal, beginDate: "2026-01-01", endDate: "2026-12-31",
            accounts: [ExportAccount(accountId: bank.id, includeSubaccounts: true)], exportDate: "2026-12-22"
        ))
        XCTAssertEqual(export.reconciliation.map(\.accountName), [
            "Assets:Bank", "Assets:Bank:Checking", "Assets:Bank:Savings",
        ])
        let checking = export.reconciliation[1]
        XCTAssertEqual(
            [checking.commodity, checking.opening, checking.increases, checking.decreases, checking.closing],
            ["USD", "1000.00", "0", "125.50", "874.50"]
        )
        XCTAssertNil(export.reconciliation[0].commodity)
        XCTAssertEqual(export.counterpart, "Equity:Opening Balances")
        XCTAssertFalse(String(describing: checking).contains("874.50"))
    }

    func testExportLedgerProblemsAndInvalidInput() async throws {
        let (client, dir) = try await makeVault()
        defer { try? FileManager.default.removeItem(at: dir) }
        _ = try await client.importJournal(source: Self.exportJournal)
        let accounts = try await client.listAccounts()
        let food = try XCTUnwrap(accounts.first { $0.name == "Expenses:Food" })
        let checking = try XCTUnwrap(accounts.first { $0.name == "Assets:Bank:Checking" })
        _ = try await client.addTransaction(
            date: "2026-03-01", description: "ACME; REF", status: .unmarked,
            postings: [
                NewPosting(accountId: food.id, amount: "1.00", commodity: "USD"),
                NewPosting(accountId: checking.id, amount: "-1.00", commodity: "USD"),
            ]
        )
        let export = try await client.exportLedger(ExportRequest(format: .journal, exportDate: "2026-12-22"))
        XCTAssertNil(export.content)
        XCTAssertEqual(export.problems.map(\.kind), [.description])
        XCTAssertEqual(export.problems.first?.description, "ACME; REF")
        XCTAssertEqual(String(describing: export.problems[0]), "ExportProblem(description)")

        do {
            _ = try await client.exportLedger(ExportRequest(
                format: .journal, beginDate: "2026-12-31", endDate: "2026-01-01", exportDate: "2026-12-22"
            ))
            XCTFail("expected invalidInput")
        } catch .invalidInput {
        }
    }

    func testCancelExportIsNonblocking() async throws {
        let (client, dir) = try await makeVault()
        defer { try? FileManager.default.removeItem(at: dir) }
        _ = try await client.importJournal(source: Self.exportJournal)
        // Nothing running: a no-op, and the next export runs.
        client.cancelExport()
        let export = try await client.exportLedger(ExportRequest(format: .csv, exportDate: "2026-12-22"))
        XCTAssertNotNil(export.content)
    }

    func testExportRawFFIRecordsAreRedacted() {
        let line = FfiReconciliationLine(
            accountId: "a", accountName: "Assets:Bank", commodity: "USD", opening: "1", increases: "2",
            decreases: "3", closing: "0"
        )
        XCTAssertEqual(String(describing: line), "FfiReconciliationLine(…)")
        XCTAssertFalse(String(reflecting: line).contains("Assets"))
    }

    func testDashboardMapsTheDemoLedger() async throws {
        let (client, dir) = try await makeVault()
        defer { try? FileManager.default.removeItem(at: dir) }
        _ = try await client.importJournal(source: """
            2026-11-01 * Opening balances
                Assets:Bank:Checking   3358.15 USD
                Liabilities:Visa      -1197.91 USD
                Equity:Opening Balances

            2026-12-01 * Rent
                Expenses:Housing   1950.00 USD
                Assets:Bank:Checking

            2026-12-02 * Trader Joe's
                Expenses:Groceries   86.42 USD
                Liabilities:Visa
            """)
        let d = try await client.dashboard(today: "2026-12-02")
        XCTAssertEqual(d.netWorth.amounts, [CommodityAmount(amount: "123.82", commodity: "USD")])
        // 123.82 − (3358.15 − 1197.91)
        XCTAssertEqual(d.change.amounts, [CommodityAmount(amount: "-2036.42", commodity: "USD")])
        XCTAssertEqual(d.monthBegin, "2026-12-01")
        XCTAssertEqual(d.monthEnd, "2026-12-31")
        let month = try XCTUnwrap(d.month)
        XCTAssertEqual(month.accountName, "Assets:Bank:Checking")
        XCTAssertEqual(month.opening, "3358.15")
        XCTAssertEqual(month.days, [
            DashboardDay(date: "2026-12-01", balance: "1408.15"),
            DashboardDay(date: "2026-12-02", balance: "1408.15"),
        ])
        XCTAssertEqual(month.lowest?.date, "2026-12-01")
        XCTAssertFalse(month.isIncomplete)
        XCTAssertEqual(d.tiles.map(\.name), ["Assets:Bank:Checking", "Liabilities:Visa"])
        XCTAssertEqual(d.tiles.last?.type, .liability)
        XCTAssertEqual(d.tiles.last?.balance.amounts, [CommodityAmount(amount: "-1284.33", commodity: "USD")])
        XCTAssertEqual(d.recent.map(\.description), ["Trader Joe's", "Rent", "Opening balances"])
        XCTAssertTrue(d.hasAccounts)

        // No ledger data in diagnostics.
        var dumped = ""
        dump(d, to: &dumped)
        let printed = "\(d) \(month) \(d.tiles) \(month.days)"
        for text in [dumped, printed] {
            XCTAssertFalse(text.contains("Checking"), text)
            XCTAssertFalse(text.contains("1408"), text)
        }
    }

    func testReportBalanceSheetIncomeStatementAndNetWorth() async throws {
        let (client, dir) = try await makeVault()
        defer { try? FileManager.default.removeItem(at: dir) }
        _ = try await client.importJournal(source: """
            P 2026-02-01 EUR 1.08 USD

            2026-01-01 Opening
                Assets:Bank:Checking   1000.00 USD
                Assets:Bank:Euro        500.00 EUR
                Equity:Opening         -1000.00 USD
                Equity:Opening          -500.00 EUR

            2026-02-10 Groceries
                Expenses:Food   25.50 EUR
                Assets:Bank:Euro

            2026-02-20 Fund
                Assets:Broker   10 FUND
                Equity:Opening  -10 FUND
            """)
        let sheet = try await client.balanceSheet(date: "2026-02-28", target: "USD")
        XCTAssertEqual(sheet.assets.lines.map(\.name), [
            "Assets", "Assets:Bank", "Assets:Bank:Checking", "Assets:Bank:Euro", "Assets:Broker",
        ])
        let euro = try XCTUnwrap(sheet.assets.lines.first { $0.name == "Assets:Bank:Euro" })
        XCTAssertEqual(euro.total.amounts, [CommodityAmount(amount: "474.50", commodity: "EUR")])
        XCTAssertEqual(euro.total.converted, "512.46")
        // Equity is display-signed, and income not closed is part of its total.
        XCTAssertEqual(sheet.netIncomeNotClosed.amounts, [CommodityAmount(amount: "-25.50", commodity: "EUR")])
        XCTAssertEqual(sheet.assets.total.notConverted, [CommodityAmount(amount: "10", commodity: "FUND")])
        XCTAssertTrue(sheet.assets.total.isPartial)
        XCTAssertEqual(sheet.valuations, [Valuation(commodity: "EUR", target: "USD", price: "1.08", priceDate: "2026-02-01")])

        let statement = try await client.incomeStatement(begin: "2026-02-01", end: "2026-02-28")
        XCTAssertEqual(statement.expenses.total.amounts, [CommodityAmount(amount: "25.50", commodity: "EUR")])
        XCTAssertEqual(statement.netIncome.amounts, [CommodityAmount(amount: "-25.50", commodity: "EUR")])

        let series = try await client.netWorthSeries(begin: "2026-01-01", end: "2026-02-28", target: "USD")
        XCTAssertEqual(series.points.map(\.date), ["2026-01-31", "2026-02-28"])
        XCTAssertEqual(series.points.last?.value, sheet.netWorth)
        let first = try await client.firstTransactionDate()
        XCTAssertEqual(first, "2026-01-01")

        do {
            _ = try await client.incomeStatement(begin: "2026-03-01", end: "2026-02-01")
            XCTFail("a reversed range is refused")
        } catch {
            guard case .invalidInput = error else { return XCTFail("\(error)") }
        }

        // No ledger data in diagnostics.
        var dumped = ""
        dump(sheet, to: &dumped)
        dump(series, to: &dumped)
        let printed = "\(sheet) \(String(reflecting: statement)) \(euro) \(sheet.valuations)"
        for text in [dumped, printed] {
            XCTAssertFalse(text.contains("Euro") || text.contains("474") || text.contains("EUR"), text)
        }
    }

    func testWritesBoundToAnEndedSessionAreRefused() async throws {
        let (client, dir) = try await makeVault()
        defer { try? FileManager.default.removeItem(at: dir) }
        let old = try XCTUnwrap(client.session)
        await client.closeAndWait()
        try await client.unlock(password: "correct horse battery staple wobbly")
        do {
            _ = try await client.addAccount(name: "Assets:Late", type: .asset, session: old)
            XCTFail("a write from an ended session must not reach the new one")
        } catch {
            XCTAssertEqual(error, .cancelled)
        }
        do {
            _ = try await client.register(RegisterQuery(), session: old)
            XCTFail("a read from an ended session must not run")
        } catch {
            XCTAssertEqual(error, .cancelled)
        }
        let accounts = try await client.listAccounts()
        XCTAssertTrue(accounts.isEmpty)
    }

    func testCommoditiesAndPrices() async throws {
        let (client, dir) = try await makeVault()
        defer { try? FileManager.default.removeItem(at: dir) }
        let version = try await client.defineCommodity(symbol: "USD", name: "US dollar", decimalPlaces: 2)
        XCTAssertEqual(version, 1)
        let id = try await client.addPrice(commodity: "EUR", currency: "USD", price: "1.0850", date: "2024-01-02")
        do {
            _ = try await client.addPrice(commodity: "EUR", currency: "USD", price: "1.09", date: "2024-01-02")
            XCTFail("one price per pair and day")
        } catch {
            guard case .conflict = error else { return XCTFail("\(error)") }
        }
        _ = try await client.updatePrice(
            id: id, expectedVersion: 1, commodity: "EUR", currency: "USD", price: "1.09", date: "2024-01-03"
        )
        let prices = try await client.listPrices(commodity: "EUR")
        XCTAssertEqual(prices.map(\.price), ["1.09"])
        let commodities = try await client.listCommodities()
        XCTAssertEqual(commodities.map(\.symbol), ["EUR", "USD"])
        XCTAssertEqual(commodities.last?.decimalPlaces, 2)
        XCTAssertFalse(commodities[0].isDefined)
        let snapshot = try await client.snapshot()
        XCTAssertEqual(snapshot.commodities.count, 2)
        try await client.deletePrice(id: id)
        let none = try await client.listPrices()
        XCTAssertTrue(none.isEmpty)

        XCTAssertEqual(LdgrAmount.shown("1.005", decimalPlaces: 2, format: .canonical), "1.01")
        XCTAssertEqual(LdgrAmount.shown("-3", decimalPlaces: 2, format: .canonical), "\u{2212}3.00")
        XCTAssertNil(LdgrAmount.shown("1e3", decimalPlaces: 2, format: .canonical))
        XCTAssertFalse("\(prices) \(commodities)".contains("1.09") || "\(commodities)".contains("USD"))
    }

    func testJournalPreviewCommitAndConflict() async throws {
        let (client, dir) = try await makeVault()
        defer { try? FileManager.default.removeItem(at: dir) }
        let journal = Data("""
            commodity USD

            2024-01-01 Opening
                assets:checking  100.00 USD
                Equity:Opening

            2024-01-02 Groceries
                Expenses:Food  42.50 USD
                Assets:Checking  = 57.50 USD

            """.utf8)
        let preview = try await client.previewJournal(journal)
        XCTAssertTrue(preview.importable)
        XCTAssertEqual(preview.transactions, 2)
        XCTAssertEqual(preview.newAccounts.count, 3)
        XCTAssertEqual(preview.assertionsChecked, 1)
        XCTAssertEqual(preview.commodities, [JournalCommodity(symbol: "USD", precision: 2, kept: false)])
        XCTAssertFalse("\(preview) \(preview.newAccounts)".contains("checking"))

        let result = try await client.commitJournal(journal, fingerprint: preview.fingerprint)
        XCTAssertEqual(result.transactionsImported, 2)
        do {
            _ = try await client.commitJournal(journal, fingerprint: preview.fingerprint)
            XCTFail("a stale preview must be refused")
        } catch {
            guard case .conflict = error else { return XCTFail("\(error)") }
        }

        let failing = Data("2024-02-01 Secret\n    Assets:Checking  -1 USD = 98765.43 USD\n    Expenses:Food\n".utf8)
        let bad = try await client.previewJournal(failing)
        XCTAssertFalse(bad.importable)
        XCTAssertEqual(bad.issues.map(\.line), [2])
        XCTAssertEqual(bad.assertionFailures.map(\.actual), ["56.50"])
        XCTAssertFalse("\(bad) \(bad.assertionFailures)".contains("98765"))
    }

    func testStatementImportWithRulesAndProfiles() async throws {
        let (client, dir) = try await makeVault()
        defer { try? FileManager.default.removeItem(at: dir) }
        let checking = try await client.addAccount(name: "Assets:Checking", type: .asset, commodity: "USD")
        let groceries = try await client.addAccount(name: "Expenses:Groceries", type: .expense)
        let csv = Data("Date,Description,Amount\n2024-01-15,WHOLE FOODS,-42.50\n2024-01-16,PAYROLL,2500.00\n".utf8)
        XCTAssertEqual(LdgrImport.kind(of: csv), .csv)
        XCTAssertTrue(LdgrImport.dateFormats.contains { $0.format == "%d/%m/%Y" })

        let inspection = try await client.inspectCSV(csv)
        let mapping = try XCTUnwrap(inspection.suggested)
        XCTAssertEqual(mapping.amount, .single(column: 2))
        let ruleId = try await client.addImportRule(pattern: "whole foods", matchType: .contains, account: groceries)
        let source = StatementSource(data: csv, kind: .csv, mapping: mapping, accountId: checking, commodity: "USD")
        let preview = try await client.previewStatement(source)
        XCTAssertEqual(preview.rows.map(\.status), [.new, .new])
        XCTAssertEqual(preview.rows[0].ruleId, ruleId)
        XCTAssertEqual(preview.rows[1].suggestedAccountName, "Income:Unknown")
        XCTAssertFalse("\(preview) \(preview.rows[0]) \(source)".contains("WHOLE"))

        let result = try await client.commitStatement(source, decisions: preview.rows.map { ImportDecision(row: $0) })
        XCTAssertEqual(result, ImportResult(imported: 2, skipped: 0, accountsCreated: 1))
        let again = try await client.previewStatement(source)
        XCTAssertEqual(again.rows.map(\.status), [.duplicate, .duplicate])
        do {
            _ = try await client.commitStatement(source, decisions: preview.rows.map { ImportDecision(row: $0) })
            XCTFail("a stale preview must be refused")
        } catch {
            guard case .conflict = error else { return XCTFail("\(error)") }
        }

        let profileId = try await client.addImportProfile(
            name: "Bank", accountId: checking, commodity: "USD", mapping: mapping, header: again.header
        )
        let matched = try await client.inspectCSV(csv)
        XCTAssertEqual(matched.profileId, profileId)
        var flipped = mapping
        flipped.flipSign = true
        _ = try await client.updateImportProfile(
            id: profileId, expectedVersion: 1, name: "Bank", accountId: checking, commodity: "USD",
            mapping: flipped, header: again.header
        )
        let profiles = try await client.importProfiles()
        XCTAssertEqual(profiles.map(\.mapping.flipSign), [true])
        try await client.deleteImportProfile(id: profileId)
        _ = try await client.updateImportRule(
            id: ruleId, expectedVersion: 1, pattern: "WHOLE", matchType: .startsWith, account: "Expenses:Groceries"
        )
        let rules = try await client.importRules()
        XCTAssertEqual(rules.map(\.matchType), [.startsWith])
        try await client.deleteImportRule(id: ruleId)
        let none = try await client.importRules()
        XCTAssertTrue(none.isEmpty)
    }

    func testRegisterPagesWithRunningBalances() async throws {
        let (client, dir) = try await makeVault()
        defer { try? FileManager.default.removeItem(at: dir) }
        let cash = try await client.addAccount(name: "Assets:Cash", type: .asset)
        let food = try await client.addAccount(name: "Expenses:Food", type: .expense)
        let equity = try await client.addAccount(name: "Equity:Opening", type: .equity)
        _ = try await client.addTransaction(
            date: "2024-01-01", description: "Opening", status: .cleared,
            postings: [NewPosting(accountId: cash, amount: "100", commodity: "USD"), NewPosting(accountId: equity)]
        )
        for (n, amount) in ["30.00", "20"].enumerated() {
            _ = try await client.addTransaction(
                date: "2024-01-02", description: "Shop \(n)",
                postings: [
                    NewPosting(accountId: food, amount: amount, commodity: "USD"),
                    NewPosting(accountId: cash, amount: "-" + amount, commodity: "USD"),
                ]
            )
        }
        let page = try await client.register(RegisterQuery(accountIds: [cash], limit: 2))
        XCTAssertEqual(page.total, 3)
        XCTAssertEqual(page.rows.map(\.description), ["Shop 1", "Shop 0"])
        XCTAssertEqual(page.rows.map { $0.runningBalance.first?.amount }, ["50.00", "70.00"])
        let next = try await client.register(RegisterQuery(accountIds: [cash], offset: 2, limit: 2))
        XCTAssertEqual(next.rows.map(\.description), ["Opening"])

        let found = try await client.register(RegisterQuery(accountIds: [cash], statuses: [.unmarked], search: "30"))
        XCTAssertEqual(found.rows.map(\.description), ["Shop 0"])
        XCTAssertEqual(found.rows.first?.amount, CommodityAmount(amount: "-30.00", commodity: "USD"))

        let inferred = try await client.register(RegisterQuery(accountIds: [equity]))
        XCTAssertEqual(inferred.rows.first?.amount, CommodityAmount(amount: "-100", commodity: "USD"))
        XCTAssertEqual(inferred.rows.first?.amountInferred, true)

        // Spec 006: amounts written as shown in the owner's region.
        _ = try await client.addTransaction(
            date: "2024-01-03", description: "Rent",
            postings: [
                NewPosting(accountId: food, amount: "1950.00", commodity: "USD"),
                NewPosting(accountId: equity, amount: "-1950.00", commodity: "USD"),
            ]
        )
        let de = NumberFormat(locale: Locale(identifier: "de_DE"))
        let rent = try await client.register(RegisterQuery(accountIds: [food], search: "1.950,00", searchFormat: de))
        XCTAssertEqual(rent.rows.map(\.description), ["Rent"])
        let shop = try await client.register(RegisterQuery(accountIds: [food], search: "30,00", searchFormat: de))
        XCTAssertEqual(shop.rows.map(\.description), ["Shop 0"])
        let guessed = try await client.register(RegisterQuery(accountIds: [food], search: "30.00", searchFormat: de))
        XCTAssertTrue(guessed.rows.isEmpty, "a decimal point isn't guessed in a German format")
    }

    func testAccountLifecycleAndOpeningBalances() async throws {
        let (client, dir) = try await makeVault()
        defer { try? FileManager.default.removeItem(at: dir) }
        let cash = try await client.addAccount(name: "Assets:Cash", type: .asset, commodity: "USD")
        let card = try await client.addAccount(name: "Liabilities:Card", type: .liability, commodity: "USD")

        let opening = try await client.addOpeningBalances(
            date: "2024-01-01",
            balances: [
                OpeningBalance(accountId: cash, amount: "1000.00", commodity: "USD"),
                OpeningBalance(accountId: card, amount: "-250.25", commodity: "USD"),
            ]
        )
        let txns = try await client.listTransactions()
        XCTAssertEqual(txns.map(\.id), [opening])

        try await client.renameAccount(id: cash, to: "Assets:Wallet")
        do {
            try await client.renameAccount(id: card, to: "assets:wallet")
            XCTFail("names must follow the hierarchy rules")
        } catch {
            guard case .invalidInput = error else { return XCTFail("\(error)") }
        }

        try await client.archiveAccount(id: card)
        let active = try await client.listAccounts().map(\.name)
        XCTAssertFalse(active.contains("Liabilities:Card"))
        XCTAssertTrue(active.contains("Assets:Wallet"))
        let all = try await client.listAccounts(includeArchived: true)
        XCTAssertEqual(all.first { $0.id == card }?.isArchived, true)
        let snapshot = try await client.snapshot()
        XCTAssertTrue(snapshot.accounts.contains { $0.id == card }, "history still resolves the name")

        try await client.unarchiveAccount(id: card)
        let restored = try await client.listAccounts().map(\.id)
        XCTAssertTrue(restored.contains(card))
    }

    func testErrorMappingIsTypedAndPayloadFree() {
        XCTAssertEqual(LdgrClientError(from: .Internal(message: "x")), .internal)
        XCTAssertEqual(LdgrClientError(from: .Cancelled(message: "x")), .cancelled)
        struct Other: Error {}
        XCTAssertEqual(LdgrClientError.from(Other()), .internal)
    }

    // MARK: - Vault creation and store safety (#363)

    func testCreationNeedsTheRecoveryCodeBackAndAStrongPassword() async throws {
        let dir = FileManager.default.temporaryDirectory.appendingPathComponent(UUID().uuidString)
        try FileManager.default.createDirectory(at: dir, withIntermediateDirectories: true)
        defer { try? FileManager.default.removeItem(at: dir) }
        let client = try LdgrClient(path: dir.path)
        defer { client.close() }

        XCTAssertFalse(LdgrPassphrase.check("password1234", vaultName: "Home").isAcceptable)
        do {
            _ = try await client.beginVaultCreation(password: "password1234", name: "Home")
            XCTFail("weak passwords are refused in Rust")
        } catch {
            guard case .invalidInput = error else { return XCTFail("\(error)") }
        }
        let pending = try await client.beginVaultCreation(
            password: "correct horse battery staple wobbly", name: "Home"
        )
        let before = try await client.storeState()
        XCTAssertEqual(before, .empty, "nothing is written before confirmation")
        do {
            try await client.confirmVaultCreation(pending, recoveryCode: "0000-0000")
            XCTFail("a wrong code must not create the vault")
        } catch {
            XCTAssertEqual(error, .recoveryCodeCheck)
        }
        try await client.confirmVaultCreation(pending, recoveryCode: pending.recoveryCode.lowercased())
        XCTAssertTrue(client.isUnlocked)
        XCTAssertFalse("\(pending)".contains(pending.recoveryCode))

        do {
            _ = try await client.resetVault()
            XCTFail("an unlocked vault can't be reset")
        } catch {
            guard case .conflict = error else { return XCTFail("\(error)") }
        }
        await client.closeAndWait()
        let after = try await client.resetVault()
        XCTAssertEqual(after, .empty)
    }

    func testCancelledCreationLeavesNothing() async throws {
        let dir = FileManager.default.temporaryDirectory.appendingPathComponent(UUID().uuidString)
        try FileManager.default.createDirectory(at: dir, withIntermediateDirectories: true)
        defer { try? FileManager.default.removeItem(at: dir) }
        let client = try LdgrClient(path: dir.path)
        let pending = try await client.beginVaultCreation(
            password: "correct horse battery staple wobbly", name: "Home"
        )
        client.close()
        do {
            try await client.confirmVaultCreation(pending, recoveryCode: pending.recoveryCode)
            XCTFail("a lock discards the attempt")
        } catch {
            XCTAssertEqual(error, .cancelled)
        }
        let state = try await client.storeState()
        XCTAssertEqual(state, .empty)
    }

    // MARK: - Shared vault format (spec 003)

    private static let password = "correct horse battery staple wobbly"
    private static let newPassword = "violet tugboat marmalade pinwheel"

    private func emptyFolder() throws -> URL {
        let dir = FileManager.default.temporaryDirectory.appendingPathComponent(UUID().uuidString)
        try FileManager.default.createDirectory(at: dir, withIntermediateDirectories: true)
        return dir
    }

    /// `code` with its first character replaced by another one (C1).
    private func typo(_ code: String) -> String {
        let replacement: Character = code.first == "0" ? "1" : "0"
        return String(replacement) + code.dropFirst()
    }

    /// T020: staged creation shows a 30-character code in six groups; the typed
    /// code is checked (typo, length, another code) before anything is written.
    func testVaultStagedCreationWithTheRecoveryCode() async throws {
        let dir = try emptyFolder()
        defer { try? FileManager.default.removeItem(at: dir) }
        let client = try LdgrClient(path: dir.path)
        defer { client.close() }

        let generation = client.lockGeneration
        let pending = try await client.beginVaultCreation(
            password: Self.password, name: "Home", generation: generation
        )
        let groups = pending.recoveryCode.split(separator: "-")
        XCTAssertEqual(groups.count, 6)
        XCTAssertTrue(groups.allSatisfy { $0.count == 5 })
        XCTAssertEqual(groups.joined().count, 30)
        let state = try await client.storeState()
        XCTAssertEqual(state, .empty, "nothing is written before confirmation")

        for (entry, expected) in [
            (typo(pending.recoveryCode), LdgrClientError.recoveryCodeTypo),
            ("ABC", .recoveryCodeCheck),
        ] {
            do {
                try await client.confirmVaultCreation(pending, recoveryCode: entry)
                XCTFail("\(expected) must not create the vault")
            } catch {
                XCTAssertEqual(error, expected)
            }
        }
        // A valid code that isn't the one shown.
        let otherDir = try emptyFolder()
        defer { try? FileManager.default.removeItem(at: otherDir) }
        let otherClient = try LdgrClient(path: otherDir.path)
        let other = try await otherClient.beginVaultCreation(password: Self.password, name: "Other")
        otherClient.cancelVaultCreation()
        do {
            try await client.confirmVaultCreation(pending, recoveryCode: other.recoveryCode)
            XCTFail("another code must not create the vault")
        } catch {
            XCTAssertEqual(error, .recoveryCodeDoesntOpen)
        }

        let spaced = groups.joined(separator: " ").lowercased()
        let unlocked = try await client.confirmVaultCreation(
            attempt: pending.attempt, recoveryCode: spaced, generation: generation
        )
        XCTAssertEqual(unlocked.remembered.revision, 1)
        XCTAssertEqual(unlocked.remembered.commit.count, 16)
        XCTAssertFalse(unlocked.mustSetPassword)
        XCTAssertTrue(client.isUnlocked)
        let libraryID = try await client.libraryID()
        XCTAssertEqual(libraryID.count, 16)
    }

    /// T020: password unlock with the remembered revision, a wrong password,
    /// a rolled-back header, the biometric vault key and a stale generation.
    func testVaultUnlocksWithPasswordAndVaultKey() async throws {
        let dir = try emptyFolder()
        defer { try? FileManager.default.removeItem(at: dir) }
        let client = try LdgrClient(path: dir.path)
        defer { client.close() }
        let pending = try await client.beginVaultCreation(password: Self.password, name: "Home")
        let created = try await client.confirmVaultCreation(pending, recoveryCode: pending.recoveryCode)
        let vaultKey = try await client.exportVaultKey()
        XCTAssertEqual(vaultKey.count, 32)
        await client.closeAndWait()

        do {
            try await client.unlock(password: "not the password at all", remembered: created.remembered)
            XCTFail("a wrong password must not unlock")
        } catch {
            XCTAssertEqual(error, .invalidPassword)
        }
        let newer = RememberedRevision(revision: created.remembered.revision + 1, commit: Data(count: 16))
        do {
            try await client.unlock(password: Self.password, remembered: newer)
            XCTFail("a header older than the remembered one must be refused")
        } catch {
            XCTAssertEqual(error, .rolledBack)
        }
        XCTAssertFalse(client.isUnlocked)

        let unlocked = try await client.unlock(password: Self.password, remembered: created.remembered)
        XCTAssertEqual(unlocked.remembered, created.remembered)
        XCTAssertFalse(unlocked.mustSetPassword)
        await client.closeAndWait()

        let byKey = try await client.unlock(vaultKey: vaultKey, remembered: created.remembered)
        XCTAssertEqual(byKey.remembered, created.remembered)
        let name = try await client.vaultName()
        XCTAssertEqual(name, "Home")
        await client.closeAndWait()

        do {
            try await client.unlock(vaultKey: Data(repeating: 7, count: 32))
            XCTFail("a stale vault key must not unlock")
        } catch {
            XCTAssertEqual(error, .invalidPassword, "the app turns device unlock off")
        }
        let generation = client.lockGeneration
        client.close()
        do {
            try await client.unlock(vaultKey: vaultKey, generation: generation)
            XCTFail("an unlock queued before a lock must not unlock")
        } catch {
            XCTAssertEqual(error, .cancelled)
        }
        XCTAssertFalse(client.isUnlocked)
    }

    /// T026: the recovery code opens a recovered session that must set a new
    /// password before the ledger opens; afterwards the old password fails.
    func testVaultRecoveryCodeUnlockSetsANewPassword() async throws {
        let dir = try emptyFolder()
        defer { try? FileManager.default.removeItem(at: dir) }
        let client = try LdgrClient(path: dir.path)
        defer { client.close() }
        let code = try await client.createVault(password: Self.password, name: "Home")
        await client.closeAndWait()

        for (entry, expected) in [
            (typo(code), LdgrClientError.recoveryCodeTypo), ("ABC", .recoveryCodeCheck),
        ] {
            do {
                try await client.unlock(recoveryCode: entry)
                XCTFail("\(expected) must not unlock")
            } catch {
                XCTAssertEqual(error, expected)
            }
        }
        let recovered = try await client.unlock(recoveryCode: code.lowercased())
        XCTAssertTrue(recovered.mustSetPassword)
        let name = try await client.vaultName()
        XCTAssertEqual(name, "Home")
        do {
            _ = try await client.listAccounts()
            XCTFail("the ledger stays closed until a new password is set")
        } catch {
            XCTAssertEqual(error, .vaultLocked)
        }
        do {
            _ = try await client.setPasswordAfterRecovery("password1234")
            XCTFail("a weak password is refused")
        } catch {
            guard case .invalidInput = error else { return XCTFail("\(error)") }
        }
        let remembered = try await client.setPasswordAfterRecovery(Self.newPassword)
        XCTAssertEqual(remembered.revision, recovered.remembered.revision + 1)
        _ = try await client.listAccounts()
        await client.closeAndWait()

        do {
            try await client.unlock(password: Self.password, remembered: remembered)
            XCTFail("the old password no longer opens the vault")
        } catch {
            XCTAssertEqual(error, .invalidPassword)
        }
        let unlocked = try await client.unlock(password: Self.newPassword, remembered: remembered)
        XCTAssertEqual(unlocked.remembered, remembered)
    }

    /// T035: change the password and make a new recovery code; the old
    /// credential is refused afterwards and the vault key stays the same.
    func testVaultChangePasswordAndNewRecoveryCode() async throws {
        let dir = try emptyFolder()
        defer { try? FileManager.default.removeItem(at: dir) }
        let client = try LdgrClient(path: dir.path)
        defer { client.close() }
        let oldCode = try await client.createVault(password: Self.password, name: "Home")
        let key = try await client.exportVaultKey()

        do {
            _ = try await client.changePassword(current: "not the password at all", new: Self.newPassword)
            XCTFail("a wrong current password is refused")
        } catch {
            XCTAssertEqual(error, .invalidPassword)
        }
        let changed = try await client.changePassword(current: Self.password, new: Self.newPassword)
        XCTAssertEqual(changed.revision, 2)
        let keyAfter = try await client.exportVaultKey()
        XCTAssertEqual(keyAfter, key, "a password change keeps the vault key")

        // A cancelled code change writes nothing.
        let cancelled = try await client.beginNewRecoveryCode(
            currentPassword: Self.newPassword, generation: client.lockGeneration
        )
        await client.cancelNewRecoveryCode()
        do {
            _ = try await client.confirmNewRecoveryCode(cancelled, recoveryCode: cancelled.recoveryCode)
            XCTFail("a cancelled code change can't be confirmed")
        } catch {
            XCTAssertEqual(error, .cancelled)
        }

        let pending = try await client.beginNewRecoveryCode(
            currentPassword: Self.newPassword, generation: client.lockGeneration
        )
        XCTAssertNotEqual(pending.recoveryCode, oldCode)
        XCTAssertFalse("\(pending) \(String(reflecting: pending))".contains(pending.recoveryCode))
        do {
            _ = try await client.confirmNewRecoveryCode(pending, recoveryCode: typo(pending.recoveryCode))
            XCTFail("a typo is refused")
        } catch {
            XCTAssertEqual(error, .recoveryCodeTypo)
        }
        let newCode = try await client.confirmNewRecoveryCode(
            attempt: pending.attempt, recoveryCode: pending.recoveryCode, generation: pending.generation
        )
        XCTAssertEqual(newCode.revision, 3)
        await client.closeAndWait()

        do {
            try await client.unlock(password: Self.password, remembered: newCode)
            XCTFail("the old password is refused")
        } catch {
            XCTAssertEqual(error, .invalidPassword)
        }
        do {
            try await client.unlock(recoveryCode: oldCode, remembered: newCode)
            XCTFail("the old code is refused")
        } catch {
            XCTAssertEqual(error, .recoveryCodeDoesntOpen)
        }
        let recovered = try await client.unlock(recoveryCode: pending.recoveryCode, remembered: newCode)
        XCTAssertTrue(recovered.mustSetPassword)
        await client.closeAndWait()
        try await client.unlock(vaultKey: key, remembered: newCode)
        XCTAssertTrue(client.isUnlocked)
    }

    /// An earlier build's vault is reported, never opened, and removed by reset.
    func testVaultFromAnEarlierBuildIsUnsupported() async throws {
        let dir = try emptyFolder()
        defer { try? FileManager.default.removeItem(at: dir) }
        try Data("old vault".utf8).write(to: dir.appendingPathComponent("vault.ldgr"))
        let client = try LdgrClient(path: dir.path)
        let state = try await client.storeState()
        XCTAssertEqual(state, .unsupported)
        let reason = try await client.unsupportedReason()
        XCTAssertEqual(reason, .earlierBuild)
        let after = try await client.resetVault()
        XCTAssertEqual(after, .empty)
        let none = try await client.unsupportedReason()
        XCTAssertNil(none)
    }

    /// The library id names the Keychain items before any unlock: it's read
    /// from the key header without a key, and missing when there's no vault.
    func testVaultLibraryIDReadsWhileLocked() async throws {
        let dir = try emptyFolder()
        defer { try? FileManager.default.removeItem(at: dir) }
        let client = try LdgrClient(path: dir.path)
        defer { client.close() }
        do {
            _ = try await client.libraryID()
            XCTFail("no vault, no library id")
        } catch {
            guard case .notFound = error else { return XCTFail("\(error)") }
        }
        _ = try await client.createVault(password: Self.password, name: "Home")
        let open = try await client.libraryID()
        await client.closeAndWait()
        XCTAssertFalse(client.isUnlocked)
        let locked = try await client.libraryID()
        XCTAssertEqual(locked, open)
        XCTAssertEqual(locked.count, 16)
        // A second handle on the same folder reads it too.
        let other = try await LdgrClient(path: dir.path).libraryID()
        XCTAssertEqual(other, open)
    }

    /// The Keychain value of the remembered revision round trips.
    func testRememberedRevisionKeychainValue() {
        let commit = Data((0..<16).map { UInt8($0) })
        let remembered = RememberedRevision(revision: 0x0102_0304, commit: commit)
        XCTAssertEqual(remembered.keychainValue, Data([1, 2, 3, 4]) + commit)
        XCTAssertEqual(RememberedRevision(keychainValue: remembered.keychainValue), remembered)
        XCTAssertNil(RememberedRevision(keychainValue: Data(count: 19)))
    }

    /// FR-023: records that carry a code show only their attempt, and every
    /// new error maps one to one.
    func testVaultRecordsAreRedactedAndErrorsMapOneToOne() {
        let code = "7QK2M-R4XHT-9BWDN-EF3PA-Z6YCV-1GJ8S"
        let vault = FfiPendingVault(attempt: 3, recoveryCode: code)
        let change = FfiPendingCode(attempt: 4, recoveryCode: code)
        var dumped = ""
        dump(vault, to: &dumped)
        dump(change, to: &dumped)
        let printed = "\(vault) \(String(reflecting: change)) \(change)"
        for text in [dumped, printed] {
            XCTAssertFalse(text.contains("7QK2M"), text)
        }
        let pairs: [(LdgrError, LdgrClientError)] = [
            (.RecoveryCodeTypo(message: "x"), .recoveryCodeTypo),
            (.RecoveryCodeCheck(message: "x"), .recoveryCodeCheck),
            (.RecoveryCodeNewerApp(message: "x"), .recoveryCodeNewerApp),
            (.RecoveryCodeDoesntOpen(message: "x"), .recoveryCodeDoesntOpen),
            (.RolledBack(message: "x"), .rolledBack),
            (.StoreDamaged(message: "x"), .storeDamaged),
            (.StoreMismatch(message: "x"), .storeMismatch),
            (.StoreNeedsRepair(message: "x"), .storeNeedsRepair),
            (.StoreBusy(message: "x"), .storeBusy),
            (.StoreUnsafe(message: "x"), .storeUnsafe),
        ]
        for (ffi, expected) in pairs {
            XCTAssertEqual(LdgrClientError(from: ffi), expected)
        }
    }

}

extension LdgrClient {
    /// Test helper: both creation steps, confirming with the shown code.
    func createVault(password: String, name: String) async throws(LdgrClientError) -> String {
        let pending = try await beginVaultCreation(password: password, name: name)
        try await confirmVaultCreation(pending, recoveryCode: pending.recoveryCode)
        return pending.recoveryCode
    }
}
