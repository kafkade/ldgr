import XCTest
import KafkadeKeychain
import KafkadeProtection
import KafkadeTestSupport
import LdgrSwift
import Security
@testable import ldgr

final class AppTests: XCTestCase {
    static let password = "correct horse battery staple wobbly"

    /// N-07: the unsigned test host must not inspect the developer's Documents.
    @MainActor
    func testHostUsesTemporaryVaultDirectory() {
        let state = AppState()
        XCTAssertTrue(state.vaultPath.hasPrefix(FileManager.default.temporaryDirectory.path))
        XCTAssertTrue(URL(fileURLWithPath: state.vaultPath).lastPathComponent
            .hasPrefix("ldgr-test-host-"))
        XCTAssertFalse(FileManager.default.fileExists(atPath: state.vaultPath))
    }

    /// N-07: exercise the app's linked FFI and app state on both destinations.
    @MainActor
    func testVaultLifecycleAndRelaunch() async throws {
        let directory = FileManager.default.temporaryDirectory
            .appendingPathComponent(UUID().uuidString)
        defer { try? FileManager.default.removeItem(at: directory) }

        let state = AppState(vaultDirectory: directory)
        XCTAssertEqual(state.status, .checking)
        let client = try LdgrClient(path: state.vaultPath)
        defer { client.close() }
        await state.refreshStoreState(client: client)
        XCTAssertEqual(state.status, .noVault)
        _ = try await client.createVault(password: Self.password, name: "App Test")
        state.transitionToUnlocked()
        XCTAssertEqual(state.status, .unlocked)

        state.errorMessage = "Previous error"
        let epoch = state.lockEpoch
        state.lock(client: client)
        XCTAssertEqual(state.status, .locked)
        XCTAssertNil(state.errorMessage)
        XCTAssertGreaterThan(state.lockEpoch, epoch)
        XCTAssertFalse(client.isUnlocked)

        let relaunched = AppState(vaultDirectory: directory)
        let reopened = try LdgrClient(path: relaunched.vaultPath)
        defer { reopened.close() }
        await relaunched.refreshStoreState(client: reopened)
        XCTAssertEqual(relaunched.status, .locked)
        // Read from the key header while locked, to name the Keychain items.
        XCTAssertEqual(relaunched.libraryID?.count, 16)
        await client.closeAndWait()
        try await reopened.unlock(password: Self.password)
        relaunched.transitionToUnlocked()
        let name = try await reopened.vaultName()
        XCTAssertEqual(name, "App Test")
        XCTAssertEqual(relaunched.status, .unlocked)
    }

    /// N-02/N-07: unlike package tests, this uses the actual app link step.
    @MainActor
    func testAppWorkingStoreEncryptedAtRest() async throws {
        let directory = FileManager.default.temporaryDirectory
            .appendingPathComponent(UUID().uuidString)
        defer { try? FileManager.default.removeItem(at: directory) }

        let client = try LdgrClient(path: directory.path)
        defer { client.close() }
        _ = try await client.createVault(password: Self.password, name: "App Test")
        _ = try await client.addAccount(
            name: "Assets:AppCiphertextMarker", type: .asset, commodity: "USD"
        )
        let provider = try await client.storageCipherProvider()
        XCTAssertEqual(provider, "commoncrypto")
        await client.closeAndWait()

        let bytes = try Data(contentsOf: directory.appendingPathComponent("library.db"))
        XCTAssertGreaterThan(bytes.count, 16)
        XCTAssertNotEqual(bytes.prefix(16), Data("SQLite format 3\0".utf8))
        XCTAssertNil(bytes.range(of: Data("Assets:AppCiphertextMarker".utf8)))
    }

    /// R-05: posting dates are civil dates and never shift with the time zone.
    func testCivilDatesRoundTripInEveryTimeZone() throws {
        for zone in ["Pacific/Kiritimati", "Pacific/Pago_Pago", "America/Sao_Paulo", "UTC"] {
            let timeZone = try XCTUnwrap(TimeZone(identifier: zone))
            for civil in ["2024-02-29", "2018-11-04", "1999-12-31"] {
                let date = try XCTUnwrap(CivilDate.date(from: civil, timeZone: timeZone), zone)
                XCTAssertEqual(CivilDate.string(from: date, timeZone: timeZone), civil, zone)
            }
            XCTAssertNil(CivilDate.date(from: "2023-02-29", timeZone: timeZone))
            XCTAssertNil(CivilDate.date(from: "2024-13-01", timeZone: timeZone))
        }
        // Samoa skipped 30 December 2011: an edit that doesn't touch the date
        // still saves it, instead of the picker's fallback (today).
        let apia = try XCTUnwrap(TimeZone(identifier: "Pacific/Apia"))
        XCTAssertNil(CivilDate.date(from: "2011-12-30", timeZone: apia))
        XCTAssertEqual(
            CivilDate.toSave(original: "2011-12-30", picked: Date(), edited: false, timeZone: apia),
            "2011-12-30"
        )
        let picked = try XCTUnwrap(CivilDate.date(from: "2024-02-29", timeZone: apia))
        XCTAssertEqual(
            CivilDate.toSave(original: "2011-12-30", picked: picked, edited: true, timeZone: apia),
            "2024-02-29"
        )
        XCTAssertEqual(CivilDate.toSave(original: nil, picked: picked, edited: false, timeZone: apia), "2024-02-29")
    }

    // MARK: - Accounts and register (#366)

    @MainActor
    private func ledgerVault() async throws -> (LdgrClient, URL, String) {
        let directory = FileManager.default.temporaryDirectory.appendingPathComponent(UUID().uuidString)
        let client = try LdgrClient(path: directory.path)
        _ = try await client.createVault(password: Self.password, name: "Ledger")
        var journal = ""
        for i in 0..<201 {
            let day = 1 + i % 28
            journal += "2024-01-\(String(format: "%02d", day)) Shop \(i)\n"
            journal += "    Expenses:Food  \(i).50 USD\n    Assets:Bank:Checking\n\n"
        }
        _ = try await client.importJournal(source: journal)
        let checking = try await client.listAccounts().first { $0.name == "Assets:Bank:Checking" }
        return (client, directory, try XCTUnwrap(checking).id)
    }

    /// R-06: pages load on demand, filters start over, and a query bound to an
    /// ended session publishes nothing.
    @MainActor
    func testRegisterModelPagesFiltersAndDropsStaleSessions() async throws {
        let (client, directory, checking) = try await ledgerVault()
        defer { client.close(); try? FileManager.default.removeItem(at: directory) }

        let model = RegisterModel(accountId: checking)
        await model.reload(client: client, session: client.session)
        XCTAssertEqual(model.rows.count, Int(RegisterModel.pageSize))
        XCTAssertEqual(model.total, 201)
        XCTAssertTrue(model.canLoadMore)
        await model.loadMore(client: client)
        XCTAssertEqual(model.rows.count, 201)
        XCTAssertEqual(Set(model.rows.map(\.postingId)).count, 201)
        XCTAssertFalse(model.canLoadMore)

        model.search = "shop 200"
        await model.reload(client: client, session: client.session)
        XCTAssertEqual(model.rows.map(\.description), ["Shop 200"])
        XCTAssertEqual(model.rows.first?.amount?.display, "-200.50 USD")

        model.search = ""
        model.statuses = [.cleared]
        await model.reload(client: client, session: client.session)
        XCTAssertEqual(model.total, 0)

        let old = client.session
        await client.closeAndWait()
        try await client.unlock(password: Self.password)
        model.statuses = []
        await model.reload(client: client, session: old)
        XCTAssertTrue(model.rows.isEmpty)
        XCTAssertNil(model.errorMessage)
        XCTAssertFalse(model.hasLoaded)
    }

    /// R-04: the tree has implicit parents and rolls balances up; collapsing a
    /// parent hides its subtree.
    @MainActor
    func testAccountTreeModelHierarchy() async throws {
        let (client, directory, checking) = try await ledgerVault()
        defer { client.close(); try? FileManager.default.removeItem(at: directory) }

        let tree = AccountTreeModel()
        await tree.load(client: client, session: client.session)
        XCTAssertEqual(tree.nodes.map(\.name), [
            "Assets", "Assets:Bank", "Assets:Bank:Checking", "Expenses", "Expenses:Food",
        ])
        let bank = try XCTUnwrap(tree.nodes.first { $0.name == "Assets:Bank" })
        XCTAssertNil(bank.accountId)
        XCTAssertTrue(tree.hasChildren(bank, in: tree.shownNodes))
        XCTAssertEqual(tree.node(accountId: checking)?.total, bank.total)
        XCTAssertEqual(tree.visibleNodes(collapsed: ["Assets"]).map(\.name), [
            "Assets", "Expenses", "Expenses:Food",
        ])

        try await client.archiveAccount(id: checking)
        await tree.load(client: client, session: client.session)
        XCTAssertEqual(tree.shownNodes.map(\.name), ["Expenses", "Expenses:Food"])
        XCTAssertFalse(tree.shownNodes.isEmpty)
        // An open register still finds its archived account.
        XCTAssertEqual(tree.node(accountId: checking)?.isArchived, true)
        tree.showArchived = true
        XCTAssertEqual(tree.shownNodes.count, tree.nodes.count)

        // An archived parent stays as the path to an active child, even after
        // a deeper archived sibling subtree.
        let savings = try await client.addAccount(name: "Assets:Bank:Savings", type: .asset)
        let deep = try await client.addAccount(name: "Assets:Bank:Checking:Old", type: .asset)
        try await client.archiveAccount(id: deep)
        _ = savings
        await tree.load(client: client, session: client.session)
        tree.showArchived = false
        XCTAssertEqual(tree.shownNodes.map(\.name), [
            "Assets", "Assets:Bank", "Assets:Bank:Savings", "Expenses", "Expenses:Food",
        ])
    }

    /// An appended page uses the query of the rows it extends; invalidating
    /// (a filter or ledger change) stops appends until the new query loads.
    @MainActor
    func testRegisterAppendsNeverMixQueries() async throws {
        let (client, directory, checking) = try await ledgerVault()
        defer { client.close(); try? FileManager.default.removeItem(at: directory) }
        let model = RegisterModel(accountId: checking)
        await model.reload(client: client, session: client.session)
        model.search = "shop 1"  // changed, not yet reloaded (debouncing)
        await model.loadMore(client: client)
        XCTAssertEqual(model.rows.count, 201, "the append used the unchanged query")
        model.invalidate()
        XCTAssertTrue(model.rows.isEmpty)
        await model.loadMore(client: client)
        XCTAssertTrue(model.rows.isEmpty)
        XCTAssertFalse(model.canLoadMore)
    }

    /// Picking another account replaces a filled-in commodity but never one
    /// the user typed.
    func testOpeningBalanceCommodityFollowsTheAccount() {
        var line = OpeningBalancesView.Line()
        line.select(accountId: "usd", commodity: "USD")
        XCTAssertEqual(line.commodity, "USD")
        line.select(accountId: "eur", commodity: "EUR")
        XCTAssertEqual(line.commodity, "EUR")
        line.select(accountId: "none", commodity: nil)
        XCTAssertEqual(line.commodity, "")
        line.typeCommodity("CHF")
        line.select(accountId: "usd", commodity: "USD")
        XCTAssertEqual(line.commodity, "CHF")
        // Cleared back to the default without reselecting: saves the default.
        line.typeCommodity("")
        XCTAssertEqual(line.commodityToSave(default: "USD"), "USD")
        XCTAssertNil(line.commodityToSave(default: nil))
        line.select(accountId: "usd", commodity: "USD")
        XCTAssertEqual(line.commodity, "USD")
        line.typeCommodity("CHF")
        XCTAssertEqual(line.commodityToSave(default: "USD"), "CHF")
    }

    func testBalanceStateNeverPassesUnavailableOffAsZero() {
        XCTAssertEqual(BalanceState([], incomplete: false).spoken(), "zero")
        XCTAssertEqual(BalanceState([], incomplete: true).spoken(), "unavailable")
        XCTAssertEqual(BalanceState(nil, incomplete: false).spoken(), "not loaded")
        let usd = CommodityAmount(amount: "-5.00", commodity: "USD")
        XCTAssertEqual(BalanceState([usd], incomplete: true).spoken(), "\u{2212}5.00 USD, incomplete")
    }

    // MARK: - Commodities and prices (#371)

    /// R-11: display precision rounds what's shown, never what's stored, and
    /// commodities without a definition show exactly as stored.
    func testDisplayPrecisionOnlyChangesWhatIsShown() {
        let usd = Commodity(symbol: "USD", isDefined: true, name: nil, decimalPlaces: 2, version: 1)
        let btc = Commodity(symbol: "BTC", isDefined: false, name: nil, decimalPlaces: nil, version: nil)
        let precisions = DisplayPrecisions([usd, btc])
        let amount = CommodityAmount(amount: "-0.004", commodity: "USD")
        XCTAssertEqual(amount.display(precisions), "0.00 USD")
        XCTAssertFalse(amount.isNegative(precisions))
        XCTAssertEqual(amount.display, "-0.004 USD")
        XCTAssertEqual(CommodityAmount(amount: "1.005", commodity: "USD").display(precisions), "1.01 USD")
        XCTAssertEqual(CommodityAmount(amount: "0.00012345", commodity: "BTC").display(precisions), "0.00012345 BTC")
        XCTAssertEqual(BalanceState([CommodityAmount(amount: "5", commodity: "USD")], incomplete: false)
            .spoken(precisions), "5.00 USD")
    }

    /// Spec 006: amounts read in the owner's number format on every screen,
    /// from the same exact value; only the text changes.
    func testAmountsFollowTheOwnersNumberFormat() {
        let usd = Commodity(symbol: "USD", isDefined: true, name: nil, decimalPlaces: 2, version: 1)
        let cases: [(String, String, String, String)] = [
            ("en_US", "55182.63", "55,182.63 USD", "\u{2212}1,284.33 USD"),
            ("de_DE", "55182.63", "55.182,63 USD", "\u{2212}1.284,33 USD"),
            ("fr_FR", "55182.63", "55\u{202F}182,63 USD", "\u{2212}1\u{202F}284,33 USD"),
            ("en_IN", "1234567.891", "12,34,567.89 USD", "\u{2212}1,284.33 USD"),
            ("es_ES", "1284.33", "1284,33 USD", "\u{2212}1284,33 USD"),
        ]
        for (id, amount, shown, negative) in cases {
            let precisions = DisplayPrecisions([usd], format: NumberFormat(locale: Locale(identifier: id)))
            XCTAssertEqual(CommodityAmount(amount: amount, commodity: "USD").shown(precisions), shown, id)
            let debt = CommodityAmount(amount: "-1284.33", commodity: "USD")
            XCTAssertEqual(debt.shown(precisions), negative, id)
            XCTAssertTrue(debt.isNegative(precisions), id)
            XCTAssertEqual(debt.display, "-1284.33 USD", "the stored text never changes")
        }
        // No display precision: every stored decimal, only the whole part grouped.
        let de = DisplayPrecisions([], format: NumberFormat(locale: Locale(identifier: "de_DE")))
        XCTAssertEqual(de.number("12345.678901", commodity: "BTC"), "12.345,678901")
        XCTAssertEqual(de.exact("-1950.5"), "\u{2212}1.950,5")
    }

    @MainActor
    func testCommoditiesModelLoadsDefinitionsAndPrices() async throws {
        let (client, directory, _) = try await ledgerVault()
        defer { client.close(); try? FileManager.default.removeItem(at: directory) }
        _ = try await client.defineCommodity(symbol: "USD", decimalPlaces: 2)
        _ = try await client.addPrice(commodity: "EUR", currency: "USD", price: "1.08", date: "2024-01-01")
        _ = try await client.addPrice(commodity: "EUR", currency: "USD", price: "1.10", date: "2024-02-01")
        let model = CommoditiesModel()
        await model.load(client: client, session: client.session)
        XCTAssertEqual(model.commodities.map(\.symbol), ["EUR", "USD"])
        XCTAssertEqual(model.latestPrice(of: "EUR")?.price, "1.10")
        XCTAssertEqual(model.prices(of: "EUR").map(\.date), ["2024-02-01", "2024-01-01"])
        let old = client.session
        await client.closeAndWait()
        try await client.unlock(password: Self.password)
        await model.load(client: client, session: old)
        XCTAssertTrue(model.commodities.isEmpty && !model.hasLoaded)
    }

    // MARK: - Statement import (#368, #369)

    /// N-03: picker copies (`Documents/Inbox`, `tmp/*-Inbox`) are removed,
    /// and nothing else is.
    func testImportStagingPurgesOnlyPickerCopies() throws {
        let fm = FileManager.default
        let root = fm.temporaryDirectory.appendingPathComponent(UUID().uuidString)
        defer { try? fm.removeItem(at: root) }
        let documents = root.appendingPathComponent("Documents")
        let temporary = root.appendingPathComponent("tmp")
        let kept = [documents.appendingPathComponent("vault/vault.ldgr"), temporary.appendingPathComponent("ldgr-uitest/x")]
        let removed = [
            documents.appendingPathComponent("Inbox/statement.csv"),
            temporary.appendingPathComponent("com.kafkade.ldgr-Inbox/statement.ofx"),
        ]
        for file in kept + removed {
            try fm.createDirectory(at: file.deletingLastPathComponent(), withIntermediateDirectories: true)
            try Data("x".utf8).write(to: file)
        }
        ImportStaging.purge(documents: documents, temporary: temporary)
        XCTAssertTrue(kept.allSatisfy { fm.fileExists(atPath: $0.path) })
        XCTAssertFalse(removed.contains { fm.fileExists(atPath: $0.deletingLastPathComponent().path) })
    }

    /// R-07: the model previews, commits the chosen rows, saves the mapping as
    /// a profile, and the next import of the bank's file picks the profile and
    /// finds every row already imported.
    @MainActor
    func testStatementImportModelCommitsAndRemembersTheProfile() async throws {
        let directory = FileManager.default.temporaryDirectory.appendingPathComponent(UUID().uuidString)
        let client = try LdgrClient(path: directory.path)
        defer { client.close(); try? FileManager.default.removeItem(at: directory) }
        _ = try await client.createVault(password: Self.password, name: "Ledger")
        let checking = try await client.addAccount(name: "Assets:Checking", type: .asset, commodity: "USD")
        let csv = Data("Date;Payee;Debit;Credit\n15.01.2024;Bakery;4,50;\n16.01.2024;Salary;;2.500,00\n".utf8)
        let session = try XCTUnwrap(client.session)

        let model = StatementImportModel(picked: PickedStatement(fileName: "bank.csv", data: csv, session: session))
        await model.start(client: client)
        XCTAssertEqual(model.mapping.amount, .split(outColumn: 2, inColumn: 3))
        XCTAssertTrue(model.mapping.decimalComma)
        model.accountId = checking
        model.commodity = "USD"
        await model.runPreview(client: client, accountCommodity: "USD")
        XCTAssertEqual(model.rows.map(\.amount), ["-4.50", "2500.00"])
        XCTAssertEqual(model.importCount, 2)
        model.choices[1]?.include = false
        await model.commit(client: client, accountCommodity: "USD")
        XCTAssertNil(model.errorMessage)
        let result = try XCTUnwrap(model.result)
        XCTAssertEqual([result.imported, result.skipped, result.accountsCreated], [1, 1, 1])

        let again = StatementImportModel(picked: PickedStatement(fileName: "bank.csv", data: csv, session: session))
        await again.start(client: client)
        XCTAssertEqual(again.profileName, "bank")
        XCTAssertEqual(again.accountId, checking)
        await again.runPreview(client: client, accountCommodity: "USD")
        XCTAssertEqual(again.rows.map(\.status), [.duplicate, .new])
    }

    /// R-09: a commit after the ledger changed re-previews; problems block it.
    @MainActor
    func testJournalImportModelRepreviewsAfterAConflict() async throws {
        let directory = FileManager.default.temporaryDirectory.appendingPathComponent(UUID().uuidString)
        let client = try LdgrClient(path: directory.path)
        defer { client.close(); try? FileManager.default.removeItem(at: directory) }
        _ = try await client.createVault(password: Self.password, name: "Ledger")
        let journal = Data("2024-01-01 Opening\n    Assets:Cash  10 USD\n    Equity:Opening\n".utf8)
        let session = try XCTUnwrap(client.session)

        let model = JournalImportModel(picked: PickedStatement(fileName: "a.journal", data: journal, session: session))
        await model.runPreview(client: client)
        XCTAssertEqual(model.readiness, "Ready to import 1")
        XCTAssertEqual(model.preview?.newAccounts.count, 2)
        // The ledger changes after the preview: the commit is refused and
        // the preview refreshed.
        _ = try await client.addAccount(name: "Assets:Cash", type: .asset)
        await model.commit(client: client)
        XCTAssertNil(model.result)
        XCTAssertNotNil(model.errorMessage)
        XCTAssertEqual(model.preview?.newAccounts.count, 1)
        await model.commit(client: client)
        XCTAssertEqual(model.result?.transactionsImported, 1)

        let bad = Data("2024-01-02 x\n    Assets:Cash  1 USD\n    Equity:Opening  1 USD\n".utf8)
        let blocked = JournalImportModel(picked: PickedStatement(fileName: "b.journal", data: bad, session: session))
        await blocked.runPreview(client: client)
        XCTAssertEqual(blocked.readiness, "1 problem · nothing will be imported")
        XCTAssertFalse(blocked.canCommit)
    }

    // MARK: - Vault lifecycle (#363)

    /// R-03: only an empty folder means "no vault"; anything else the app
    /// won't open is routed to the explicit reset screen.
    func testStoreStatesRoute() {
        let state = AppState(vaultDirectory: FileManager.default.temporaryDirectory)
        state.apply(.empty)
        XCTAssertEqual(state.status, .noVault)
        state.apply(.vault)
        XCTAssertEqual(state.status, .locked)
        state.apply(.missingStore)
        XCTAssertEqual(state.status, .unusable(.missingStore))
        state.apply(.orphanStore)
        XCTAssertEqual(state.status, .unusable(.orphanStore))
        state.apply(.unsupported, reason: .earlierBuild)
        XCTAssertEqual(state.status, .unusable(.earlierBuild))
        state.apply(.unsupported, reason: .tooNew)
        XCTAssertEqual(state.status, .unusable(.tooNew))
        // Updating or reinstalling ldgr opens these: no reset.
        XCTAssertFalse(StoreProblem.tooNew.allowsReset)
        XCTAssertFalse(StoreProblem.unsafe.allowsReset)
        XCTAssertTrue(StoreProblem.earlierBuild.allowsReset)
        XCTAssertTrue(StoreProblem.damaged.allowsReset)
        // Unlock failures that are store problems route there.
        XCTAssertNil(state.unlockMessage(for: .storeMismatch))
        XCTAssertEqual(state.status, .unusable(.mismatch))
        XCTAssertEqual(state.unlockMessage(for: .invalidPassword), "That password doesn't open this vault.")
    }

    /// R-02: lock after inactivity and on return per setting, on a monotonic
    /// clock; locking invalidates in-flight attempts.
    func testAutoLockPolicy() {
        let state = AppState(vaultDirectory: FileManager.default.temporaryDirectory)
        state.inactivityLimit = .oneMinute
        state.autoLockInterval = .fiveMinutes
        let start = ContinuousClock.now
        state.transitionToUnlocked()
        state.noteActivity(at: start)
        XCTAssertFalse(state.shouldLockForInactivity(now: start + .seconds(59)))
        XCTAssertTrue(state.shouldLockForInactivity(now: start + .seconds(60)))
        state.noteActivity(at: start + .seconds(50))
        XCTAssertFalse(state.shouldLockForInactivity(now: start + .seconds(100)))

        XCTAssertFalse(state.didLeaveForeground(at: start + .seconds(100)))
        state.noteActivity(at: start + .seconds(100))
        XCTAssertFalse(state.shouldLockOnReturn(now: start + .seconds(140)))
        XCTAssertFalse(state.didLeaveForeground(at: start + .seconds(140)))
        XCTAssertTrue(state.shouldLockOnReturn(now: start + .seconds(140 + 300)))

        state.autoLockInterval = .immediate
        XCTAssertTrue(state.didLeaveForeground())
        let epoch = state.lockEpoch
        state.lock(client: nil)
        XCTAssertEqual(state.status, .locked)
        XCTAssertNotEqual(state.lockEpoch, epoch)
        XCTAssertFalse(state.shouldLockForInactivity(now: .now + .seconds(3600)))
        state.autoLockInterval = .fiveMinutes
        state.inactivityLimit = .fiveMinutes
    }

    /// Leaving the app during setup always ends it (a recovery code on screen
    /// and a vault being created never outlive the app leaving the foreground).
    func testLeavingDuringSetupCancelsIt() {
        let state = AppState(vaultDirectory: FileManager.default.temporaryDirectory)
        state.apply(.empty)
        state.autoLockInterval = .fifteenMinutes
        XCTAssertTrue(state.didLeaveForeground())
        let epoch = state.lockEpoch
        state.lock(client: nil)
        XCTAssertEqual(state.status, .noVault)
        XCTAssertNotEqual(state.lockEpoch, epoch)
        state.autoLockInterval = .immediate
    }

    /// An unlock attempt that started before a lock never opens the store.
    @MainActor
    func testUnlockStartedBeforeALockStaysClosed() async throws {
        let directory = FileManager.default.temporaryDirectory.appendingPathComponent(UUID().uuidString)
        defer { try? FileManager.default.removeItem(at: directory) }
        let client = try LdgrClient(path: directory.path)
        defer { client.close() }
        _ = try await client.createVault(password: Self.password, name: "Ledger")
        let state = AppState(vaultDirectory: directory)
        state.apply(.vault)
        state.lock(client: client)
        let generation = client.lockGeneration
        state.lock(client: client)  // e.g. the app left the foreground mid-prompt
        do {
            try await client.unlock(password: Self.password, generation: generation)
            XCTFail("a stale unlock must be cancelled")
        } catch {
            XCTAssertEqual(error, .cancelled)
        }
        XCTAssertFalse(client.isUnlocked)
        XCTAssertNil(client.session)
    }

    /// R-03 upgrade fixture: the summaries earlier builds left in the App
    /// Group are removed, and only when the container is reachable.
    func testLegacyCleanupRemovesOnlyKnownSummaries() throws {
        let suite = "ldgr-test-\(UUID().uuidString)"
        let defaults = try XCTUnwrap(UserDefaults(suiteName: suite))
        defer { defaults.removePersistentDomain(forName: suite) }
        defaults.set(Data("{\"netWorth\":\"12345.67\"}".utf8), forKey: "widgetData")
        defaults.set(true, forKey: "vaultUnlocked")
        defaults.set("keep", forKey: "unrelated")
        let container = FileManager.default.temporaryDirectory

        XCTAssertEqual(LegacyCleanup.clean(containerURL: nil, defaults: defaults), .containerUnavailable)
        XCTAssertNotNil(defaults.object(forKey: "widgetData"), "nothing touched without the container")

        XCTAssertEqual(LegacyCleanup.clean(containerURL: container, defaults: defaults), .cleaned(removedKeys: 2))
        XCTAssertNil(defaults.object(forKey: "widgetData"))
        XCTAssertNil(defaults.object(forKey: "vaultUnlocked"))
        XCTAssertEqual(defaults.string(forKey: "unrelated"), "keep")
        XCTAssertEqual(LegacyCleanup.clean(containerURL: container, defaults: defaults), .cleaned(removedKeys: 0))
    }

    // MARK: - Keychain items (spec 003, plan Revisions 2026-12-29)

    static let group = "TEAMID1234.com.kafkade.ldgr"
    static let id = Data((0..<16).map { UInt8($0) })

    /// A keychain over KafkadeTestSupport's double; `swept` counts sweeps.
    final class Sweeps: @unchecked Sendable { var count = 0 }
    static func doubleKeychain(
        _ double: KeychainDouble = KeychainDouble(), group: String? = AppTests.group, sweeps: Sweeps = Sweeps()
    ) -> VaultKeychain {
        VaultKeychain(store: double, accessGroup: group,
                      exists: { double.read($0, prompt: nil) != .missing },
                      sweep: { sweeps.count += 1 })
    }

    /// The two items per library: named by the library id in ldgr's group and
    /// service, device-only, the vault key behind Face ID, Touch ID or the
    /// passcode, the remembered revision readable after first unlock.
    func testKeychainItemNamesAndProtection() throws {
        let keychain = Self.doubleKeychain()
        let vaultKey = try XCTUnwrap(keychain.vaultKeyItem(libraryID: Self.id))
        XCTAssertEqual(vaultKey.name, "vault.000102030405060708090a0b0c0d0e0f")
        XCTAssertEqual(vaultKey.service, "com.kafkade.ldgr")
        XCTAssertEqual(vaultKey.accessGroup, Self.group)
        XCTAssertEqual(vaultKey.availability, .whileUnlocked)
        XCTAssertEqual(vaultKey.faceID, .userPresence)

        let header = try XCTUnwrap(keychain.headerSeenItem(libraryID: Self.id))
        XCTAssertEqual(header.name, "header-seen.000102030405060708090a0b0c0d0e0f")
        XCTAssertEqual(header.service, "com.kafkade.ldgr")
        XCTAssertEqual(header.accessGroup, Self.group)
        XCTAssertEqual(header.availability, .afterFirstUnlock)
        XCTAssertEqual(header.faceID, .none)

        XCTAssertNil(keychain.vaultKeyItem(libraryID: Data(count: 15)), "a library id has 16 bytes")
        let noGroup = Self.doubleKeychain(group: nil)
        XCTAssertNil(noGroup.vaultKeyItem(libraryID: Self.id), "no item without the app's group")
        XCTAssertEqual(noGroup.saveVaultKey(Data(repeating: 1, count: 32), libraryID: Self.id),
                       .failed(errSecMissingEntitlement))
        XCTAssertFalse(noGroup.hasVaultKey(libraryID: Self.id))
    }

    /// The build writes the entitlement's group, with its signing prefix, to
    /// the Info.plist.
    func testAccessGroupComesFromTheBuild() throws {
        let group = try XCTUnwrap(VaultKeychain.accessGroup(in: .main))
        XCTAssertTrue(group.hasSuffix("com.kafkade.ldgr"))
        XCTAssertFalse(group.contains("$("))
    }

    /// Swift only moves bytes: what Rust returns is saved as it is, lower
    /// revisions included (Rust never returns one lower than it was given).
    func testVaultKeyAndRememberedRevisionRoundTrip() {
        let keychain = Self.doubleKeychain()
        XCTAssertFalse(keychain.hasVaultKey(libraryID: Self.id))
        XCTAssertEqual(keychain.readVaultKey(libraryID: Self.id), .missing)
        let key = Data(repeating: 7, count: 32)
        XCTAssertEqual(keychain.saveVaultKey(key, libraryID: Self.id), .saved)
        XCTAssertTrue(keychain.hasVaultKey(libraryID: Self.id))
        XCTAssertEqual(keychain.readVaultKey(libraryID: Self.id), .found(key))
        XCTAssertEqual(keychain.saveVaultKey(Data(repeating: 8, count: 32), libraryID: Self.id), .saved, "replaced")

        XCTAssertNil(keychain.readRemembered(libraryID: Self.id))
        let two = RememberedRevision(revision: 2, commit: Data(repeating: 2, count: 16))
        let one = RememberedRevision(revision: 1, commit: Data(repeating: 1, count: 16))
        XCTAssertEqual(keychain.saveRemembered(two, libraryID: Self.id), .saved)
        XCTAssertEqual(keychain.readRemembered(libraryID: Self.id), two)
        XCTAssertEqual(keychain.saveRemembered(one, libraryID: Self.id), .saved)
        XCTAssertEqual(keychain.readRemembered(libraryID: Self.id), one, "no comparison in Swift")
    }

    /// Without a device passcode the vault key can't be saved (device unlock
    /// stays off); the remembered revision needs none.
    func testVaultKeyNeedsAPasscode() {
        let keychain = Self.doubleKeychain(KeychainDouble(passcodeSet: false))
        XCTAssertEqual(keychain.saveVaultKey(Data(repeating: 7, count: 32), libraryID: Self.id), .passcodeNotSet)
        XCTAssertFalse(keychain.hasVaultKey(libraryID: Self.id))
        let remembered = RememberedRevision(revision: 1, commit: Data(repeating: 1, count: 16))
        XCTAssertEqual(keychain.saveRemembered(remembered, libraryID: Self.id), .saved)
    }

    /// What each read result means for a device unlock.
    func testVaultKeyReadMapping() {
        let key = Data(repeating: 7, count: 32)
        XCTAssertEqual(AppState.vaultKeyRead(.found(key)), .key(key))
        XCTAssertEqual(AppState.vaultKeyRead(.missing), .noSavedKey)
        XCTAssertEqual(AppState.vaultKeyRead(.noLongerUsable), .noLongerUsable)
        XCTAssertEqual(AppState.vaultKeyRead(.cancelled), .notAuthenticated)
        XCTAssertEqual(AppState.vaultKeyRead(.authenticationFailed), .notAuthenticated)
        XCTAssertEqual(AppState.vaultKeyRead(.notAvailableNow), .notAvailableNow)
        XCTAssertEqual(AppState.vaultKeyRead(.failed(errSecIO)), .failed(errSecIO))

        // A remembered revision that can't be read now is passed as none.
        let double = KeychainDouble()
        let keychain = Self.doubleKeychain(double)
        let remembered = RememberedRevision(revision: 1, commit: Data(repeating: 1, count: 16))
        keychain.saveRemembered(remembered, libraryID: Self.id)
        double.failNextRead(with: .notAvailableNow)
        XCTAssertNil(keychain.readRemembered(libraryID: Self.id))
        XCTAssertEqual(keychain.readRemembered(libraryID: Self.id), remembered)
    }

    /// An unlock saves the returned revision and the vault key under the
    /// library's id; a stale or unusable key is deleted and device unlock
    /// turned off.
    @MainActor
    func testUnlockSavesItemsAndStaleKeyTurnsDeviceUnlockOff() async throws {
        let defaults = UserDefaults.standard
        let saved = defaults.object(forKey: "deviceUnlockEnabled")
        defer { defaults.set(saved, forKey: "deviceUnlockEnabled") }
        let directory = FileManager.default.temporaryDirectory.appendingPathComponent(UUID().uuidString)
        defer { try? FileManager.default.removeItem(at: directory) }
        let double = KeychainDouble()
        let state = AppState(vaultDirectory: directory, keychain: Self.doubleKeychain(double))
        let client = try LdgrClient(path: state.vaultPath)
        defer { client.close() }
        let pending = try await client.beginVaultCreation(password: Self.password, name: "Ledger")
        let unlocked = try await client.confirmVaultCreation(pending, recoveryCode: pending.recoveryCode)
        let completed = await state.completeUnlock(unlocked, client: client, epoch: state.lockEpoch, storeVaultKey: false)
        XCTAssertTrue(completed)
        let libraryID = try XCTUnwrap(state.libraryID)
        XCTAssertEqual(state.keychain.readRemembered(libraryID: libraryID), unlocked.remembered)

        state.deviceUnlockEnabled = true
        let key = try await client.exportVaultKey()
        XCTAssertEqual(state.keychain.saveVaultKey(key, libraryID: libraryID), .saved)
        XCTAssertTrue(state.isBiometricEnabled)
        state.forgetStaleVaultKey()
        XCTAssertFalse(state.deviceUnlockEnabled)
        XCTAssertEqual(state.keychain.readVaultKey(libraryID: libraryID), .missing)
        XCTAssertFalse(state.isBiometricEnabled)
        XCTAssertNotNil(state.keychain.readRemembered(libraryID: libraryID), "the remembered revision stays")
    }

    /// R-03 / FR-021: a reset deletes the library's vault key and remembered
    /// revision, then sweeps every other ldgr item.
    @MainActor
    func testResetDeletesKeychainItems() async throws {
        let directory = FileManager.default.temporaryDirectory.appendingPathComponent(UUID().uuidString)
        defer { try? FileManager.default.removeItem(at: directory) }
        let sweeps = Sweeps()
        let state = AppState(vaultDirectory: directory, keychain: Self.doubleKeychain(sweeps: sweeps))
        let client = try LdgrClient(path: state.vaultPath)
        defer { client.close() }
        let pending = try await client.beginVaultCreation(password: Self.password, name: "Ledger")
        let unlocked = try await client.confirmVaultCreation(pending, recoveryCode: pending.recoveryCode)
        let read = await state.refreshLibraryID(client: client)
        let libraryID = try XCTUnwrap(read)
        state.saveRemembered(unlocked.remembered)
        XCTAssertEqual(state.keychain.saveVaultKey(Data(repeating: 1, count: 32), libraryID: libraryID), .saved)

        await client.closeAndWait()
        let after = try await client.resetVault()
        XCTAssertEqual(after, .empty)
        try state.didReset()
        XCTAssertNil(state.libraryID)
        XCTAssertNil(state.keychain.readRemembered(libraryID: libraryID))
        XCTAssertEqual(state.keychain.readVaultKey(libraryID: libraryID), .missing)
        XCTAssertEqual(sweeps.count, 1, "other libraries', earlier builds' and server items")
    }

    /// The earlier builds' items: the old vault format's biometric items and
    /// earlier spec 003 builds' `vault-key.<hex>` and `key-header.<hex>`;
    /// today's items and the server credentials stay.
    func testLegacyCleanupRemovesOldKeyItems() throws {
        var deleted: [String] = []
        LegacyCleanup.removeLegacyKeychainItems(
            accounts: { ["vault-key.ab", "key-header.ab", "vault.ab", "header-seen.ab", "server-auth-token"] },
            delete: { deleted.append($0) }
        )
        XCTAssertEqual(deleted, ["vault-device-key-v1", "vault-session-key", "vault-key.ab", "key-header.ab"])

        // Against the real Keychain, where the test host can reach it.
        let hex = "000102030405060708090a0b0c0d0e0f"
        let accounts = ["vault-device-key-v1", "vault-key.\(hex)", "key-header.\(hex)"]
        for account in accounts {
            var item = Self.itemQuery(account: account)
            item[kSecValueData as String] = Data(repeating: 1, count: 32)
            let added = SecItemAdd(item as CFDictionary, nil)
            try XCTSkipIf(added == errSecMissingEntitlement, "this test host has no Keychain access")
            XCTAssertTrue(added == errSecSuccess || added == errSecDuplicateItem)
        }
        LegacyCleanup.removeLegacyKeychainItems()
        for account in accounts {
            XCTAssertEqual(SecItemCopyMatching(Self.itemQuery(account: account) as CFDictionary, nil),
                           errSecItemNotFound, account)
        }
    }

    /// The real Keychain, where the test host can reach it (signed or ad-hoc
    /// signed): the items are written in the build's group and found again.
    func testSystemKeychainItems() throws {
        let keychain = VaultKeychain.system
        try XCTSkipIf(keychain.accessGroup == nil, "this build names no Keychain group")
        let id = Data((0..<16).map { _ in UInt8.random(in: 0...255) })
        defer { try? keychain.deleteItems(libraryID: id) }
        let remembered = RememberedRevision(revision: 3, commit: Data(repeating: 3, count: 16))
        let saved = keychain.saveRemembered(remembered, libraryID: id)
        try XCTSkipIf(saved == .failed(errSecMissingEntitlement), "this test host has no Keychain access")
        XCTAssertEqual(saved, .saved)
        XCTAssertEqual(keychain.readRemembered(libraryID: id), remembered)

        switch keychain.saveVaultKey(Data(repeating: 5, count: 32), libraryID: id) {
        case .saved:
            XCTAssertTrue(keychain.hasVaultKey(libraryID: id), "found without a prompt")
            XCTAssertEqual(keychain.deleteVaultKey(libraryID: id), .deleted)
            XCTAssertFalse(keychain.hasVaultKey(libraryID: id))
        case .passcodeNotSet:
            XCTAssertFalse(keychain.hasVaultKey(libraryID: id))
        case let other:
            XCTFail("saving the vault key: \(other)")
        }
        try keychain.deleteItems(libraryID: id)
        XCTAssertNil(keychain.readRemembered(libraryID: id))
    }

    // MARK: - File protection (ADR-013 §8)

    /// The vault folder gets complete protection on iOS (nothing to apply on
    /// macOS) and stays in device backups. The Simulator reports no class
    /// back, so the class is read back only on a device.
    @MainActor
    func testVaultFolderIsProtectedAndBackedUp() async throws {
        let directory = FileManager.default.temporaryDirectory.appendingPathComponent(UUID().uuidString)
        defer { try? FileManager.default.removeItem(at: directory) }
        let state = AppState(vaultDirectory: directory, keychain: Self.doubleKeychain())
        XCTAssertNil(state.protectVaultFolder(), "no folder yet")
        let client = try LdgrClient(path: state.vaultPath)
        defer { client.close() }
        _ = try await client.createVault(password: Self.password, name: "Ledger")

        #if os(iOS)
        XCTAssertEqual(state.protectVaultFolder(), .applied)
        #else
        XCTAssertEqual(state.protectVaultFolder(), .notSupported)
        #endif
        let report = FileProtector().inspect(directory)
        XCTAssertGreaterThan(report.count, 1)
        XCTAssertTrue(report.values.allSatisfy { !$0.excludedFromBackup }, "kept in device backups")
        #if os(iOS) && !targetEnvironment(simulator)
        XCTAssertTrue(report.values.allSatisfy { $0.protection == .complete })
        #endif
    }

    private static func itemQuery(account: String) -> [String: Any] {
        var query: [String: Any] = [
            kSecClass as String: kSecClassGenericPassword,
            kSecAttrService as String: "com.kafkade.ldgr",
            kSecAttrAccount as String: account,
        ]
        #if os(macOS)
        query[kSecUseDataProtectionKeychain as String] = true
        #endif
        return query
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
