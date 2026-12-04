import XCTest
import LdgrSwift
@testable import ldgr

final class AppTests: XCTestCase {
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
        XCTAssertEqual(state.status, .noVault)
        let client = try LdgrClient(path: state.vaultPath)
        defer { client.close() }
        state.pendingRecoveryKey = try await client.createVault(
            password: "app-test-password", name: "App Test"
        )
        state.transitionToUnlocked()
        XCTAssertEqual(state.status, .unlocked)

        await client.closeAndWait()
        state.errorMessage = "Previous error"
        state.transitionToLocked()
        XCTAssertEqual(state.status, .locked)
        XCTAssertNil(state.pendingRecoveryKey)
        XCTAssertNil(state.errorMessage)

        let relaunched = AppState(vaultDirectory: directory)
        XCTAssertEqual(relaunched.status, .locked)
        let reopened = try LdgrClient(path: relaunched.vaultPath)
        defer { reopened.close() }
        try await reopened.open(password: "app-test-password")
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
        _ = try await client.createVault(password: "app-test-password", name: "App Test")
        _ = try await client.addAccount(
            name: "Assets:AppCiphertextMarker", type: .asset, commodity: "USD"
        )
        let provider = try await client.storageCipherProvider()
        XCTAssertEqual(provider, "commoncrypto")
        await client.closeAndWait()

        let bytes = try Data(contentsOf: directory.appendingPathComponent("vault.db"))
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
        _ = try await client.createVault(password: "app-test-password", name: "Ledger")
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
        try await client.unlock(password: "app-test-password")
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
        XCTAssertEqual(BalanceState([usd], incomplete: true).spoken(), "-5.00 USD, incomplete")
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
        try await client.unlock(password: "app-test-password")
        await model.load(client: client, session: old)
        XCTAssertTrue(model.commodities.isEmpty && !model.hasLoaded)
    }
}
