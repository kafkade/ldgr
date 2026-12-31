import XCTest
import LdgrSwift
@testable import ldgr

/// R-05: the transaction form's draft and writes.
final class TransactionDraftTests: XCTestCase {
    private let us = Locale(identifier: "en_US")
    private let de = Locale(identifier: "de_DE")

    @MainActor
    private func vault(_ journal: String) async throws -> (LdgrClient, URL, [Transaction]) {
        let directory = FileManager.default.temporaryDirectory.appendingPathComponent(UUID().uuidString)
        let client = try LdgrClient(path: directory.path)
        _ = try await client.createVault(password: AppTests.password, name: "Drafts")
        _ = try await client.importJournal(source: journal)
        return (client, directory, try await client.listTransactions())
    }

    private static let journal = """
    2024-03-01 Groceries
        Expenses:Food  12.50 USD
        Assets:Bank:Checking

    2024-03-02 Dinner split
        Expenses:Food  30 USD
        Liabilities:Card  -20 USD
        Assets:Bank:Checking

    2024-03-03 Exchange
        Assets:Bank:Checking  100 EUR
        Equity:Conversion  -100 EUR
        Equity:Conversion  110 USD
        Assets:Bank:Savings  -110 USD

    2024-03-04 Reclass
        Expenses:Food  5 USD
        Expenses:Food  -5 USD

    2024-03-05 Savings
        Assets:Bank:Savings  50 USD
        Assets:Bank:Checking

    """

    /// Two postings of one commodity open as From → To; anything else as
    /// postings. An untouched simple draft sends its postings as stored, so
    /// an inferred amount stays inferred.
    @MainActor
    func testClassifiesAndKeepsUntouchedPostings() async throws {
        let (client, directory, txs) = try await vault(Self.journal)
        defer { client.close(); try? FileManager.default.removeItem(at: directory) }
        let groceries = try XCTUnwrap(txs.first { $0.description == "Groceries" })

        let draft = TransactionDraft(transaction: groceries, locale: us)
        XCTAssertEqual(draft.mode, .simple)
        XCTAssertEqual(draft.amountText, "12.50")
        XCTAssertEqual(draft.commodity, "USD")
        XCTAssertEqual(draft.legs[draft.toIndex].accountId, groceries.postings[0].accountId)
        XCTAssertFalse(draft.hasChanges)
        let postings = try draft.postings(locale: us)
        XCTAssertEqual(postings.map(\.amount), groceries.postings.map(\.amount))
        XCTAssertNil(postings[1].amount)
        XCTAssertEqual(postings.map(\.id), groceries.postings.map(\.id))

        // A pending tag is an unsaved change.
        var typing = draft
        typing.tagInput = "trip"
        XCTAssertTrue(typing.hasChanges)

        for name in ["Dinner split", "Exchange", "Reclass"] {
            let tx = try XCTUnwrap(txs.first { $0.description == name })
            XCTAssertEqual(TransactionDraft(transaction: tx, locale: us).mode, .split, name)
        }

        // Both postings to one account: a note-only edit keeps them as stored.
        let reclass = try XCTUnwrap(txs.first { $0.description == "Reclass" })
        var note = TransactionDraft(transaction: reclass, locale: us)
        note.note = "moved"
        XCTAssertEqual(try note.postings(locale: us).map(\.amount), reclass.postings.map(\.amount))
    }

    /// Spec 006 (FR-005, SC-004): in every region the amount fields hold the
    /// stored amount with only the region's decimal separator, never grouped,
    /// and an untouched draft sends exactly the stored amounts.
    @MainActor
    func testUntouchedDraftsSaveUnchangedInEveryRegion() async throws {
        let journal = Self.journal + """

        2024-03-06 Reserve
            Assets:Bank:Savings  1234567.89 USD
            Equity:Opening

        """
        let (client, directory, txs) = try await vault(journal)
        defer { client.close(); try? FileManager.default.removeItem(at: directory) }
        for id in ["en_US", "de_DE", "fr_FR", "en_IN"] {
            let locale = Locale(identifier: id)
            let grouping = NumberFormat(locale: locale).groupingSeparator ?? ""
            for tx in txs {
                let draft = TransactionDraft(transaction: tx, locale: locale)
                let fields = [draft.amountText] + draft.legs.map(\.amountText)
                XCTAssertFalse(fields.contains { !$0.isEmpty && $0.contains(grouping) }, "\(id) \(tx.description): \(fields)")
                XCTAssertFalse(draft.hasChanges, "\(id) \(tx.description)")
                XCTAssertEqual(try draft.postings(locale: locale).map(\.amount), tx.postings.map(\.amount),
                               "\(id) \(tx.description)")
            }
        }
        let reserve = try XCTUnwrap(txs.first { $0.description == "Reserve" })
        XCTAssertEqual(TransactionDraft(transaction: reserve, locale: de).amountText, "1234567,89")
    }

    /// The list shows "To ← From" and one amount only for a transfer of one
    /// amount in one commodity; anything else names the accounts.
    @MainActor
    func testListRowSummary() async throws {
        let (client, directory, txs) = try await vault(Self.journal)
        defer { client.close(); try? FileManager.default.removeItem(at: directory) }
        let accounts = try await client.listAccounts()
        let name = { (id: String) in accounts.first { $0.id == id }?.name ?? id }
        func summary(_ description: String) throws -> (route: String, amount: String?) {
            let tx = try XCTUnwrap(txs.first { $0.description == description })
            return TransactionListRow.summary(
                tx.postings, precisions: DisplayPrecisions(), name: name,
                kind: { id in accounts.first { $0.id == id }?.type }
            )
        }
        let groceries = try summary("Groceries")
        XCTAssertEqual(groceries.route, "Food \u{2190} Checking")
        // Spending leaves your accounts.
        XCTAssertEqual(groceries.amount, "\u{2212}12.50 USD")
        // Between two of your own accounts: no sign.
        let savings = try summary("Savings")
        XCTAssertEqual(savings.route, "Savings \u{2190} Checking")
        XCTAssertEqual(savings.amount, "50 USD")
        // Two postings in two commodities (a legacy row; imports now refuse
        // it): the Exchange without its conversion legs.
        let exchangeTx = try XCTUnwrap(txs.first { $0.description == "Exchange" })
        let exchange = TransactionListRow.summary(
            exchangeTx.postings.filter { name($0.accountId) != "Equity:Conversion" },
            precisions: DisplayPrecisions(), name: name,
            kind: { id in accounts.first { $0.id == id }?.type }
        )
        XCTAssertEqual(exchange.route, "Checking · Savings")
        XCTAssertNil(exchange.amount)
        XCTAssertEqual(try summary("Exchange").route, "4 postings")
        XCTAssertEqual(try summary("Dinner split").route, "3 postings")
        // Both postings to one account isn't a transfer.
        let reclass = try summary("Reclass")
        XCTAssertEqual(reclass.route, "Food · Food")
        XCTAssertNil(reclass.amount)
    }

    /// An edited amount is parsed in the user's locale and written to both
    /// legs explicitly, To positive and From negative.
    @MainActor
    func testEditedAmountIsLocalizedAndExplicit() async throws {
        let (client, directory, txs) = try await vault(Self.journal)
        defer { client.close(); try? FileManager.default.removeItem(at: directory) }
        let groceries = try XCTUnwrap(txs.first { $0.description == "Groceries" })

        var draft = TransactionDraft(transaction: groceries, locale: de)
        XCTAssertEqual(draft.amountText, "12,50")
        draft.amountText = "1.234,5"
        draft.amountEdited = true
        XCTAssertTrue(draft.hasChanges)
        let postings = try draft.postings(locale: de)
        XCTAssertEqual(postings[draft.toIndex].amount, "1234.5")
        XCTAssertEqual(postings[draft.fromIndex].amount, "-1234.5")
        XCTAssertEqual(postings.map(\.commodity), ["USD", "USD"])

        draft.amountText = "12,5"
        XCTAssertThrowsError(try draft.postings(locale: us)) { error in
            guard case .amount = error as? TransactionDraft.DraftError else {
                return XCTFail("unexpected \(error)")
            }
        }
    }

    /// New drafts check accounts and the amount's sign; splitting carries the
    /// entry over as opposite legs.
    func testNewDraftValidationAndSplit() throws {
        var draft = TransactionDraft()
        XCTAssertFalse(draft.hasChanges)
        XCTAssertThrowsError(try draft.postings(locale: us)) {
            XCTAssertEqual($0 as? TransactionDraft.DraftError, .accountMissing)
        }
        draft.legs[0].accountId = "a"
        draft.legs[1].accountId = "a"
        XCTAssertThrowsError(try draft.postings(locale: us)) {
            XCTAssertEqual($0 as? TransactionDraft.DraftError, .sameAccount)
        }
        draft.legs[1].accountId = "b"
        XCTAssertThrowsError(try draft.postings(locale: us)) {
            XCTAssertEqual($0 as? TransactionDraft.DraftError, .amountMissing)
        }
        for text in ["-5", "0", "0.00"] {
            draft.amountText = text
            XCTAssertThrowsError(try draft.postings(locale: us), text) {
                XCTAssertEqual($0 as? TransactionDraft.DraftError, .amountNotPositive)
            }
        }

        draft.amountText = "42"
        draft.commodity = "EUR"
        draft.split(locale: us)
        XCTAssertEqual(draft.mode, .split)
        XCTAssertEqual(draft.legs[draft.toIndex].amountText, "42")
        XCTAssertEqual(draft.legs[draft.fromIndex].amountText, "\u{2212}42")
        XCTAssertEqual(try draft.postings(locale: us).map(\.amount), ["42", "-42"])
    }

    /// Saving writes the note and tags; a delete against an old version is
    /// refused, and one against the current version removes it.
    @MainActor
    func testSaveAndVersionedDelete() async throws {
        let (client, directory, txs) = try await vault(Self.journal)
        defer { client.close(); try? FileManager.default.removeItem(at: directory) }
        let store = VaultDataStore()
        // As the transaction list does, which these writes come from.
        store.beginUsingTransactions(client: client)
        await store.reload(client: client)
        let groceries = try XCTUnwrap(txs.first { $0.description == "Groceries" })

        var draft = TransactionDraft(transaction: groceries, locale: us)
        draft.note = "weekly shop"
        // A tag typed but not added stops the save rather than being dropped.
        draft.tagInput = "trip: lisbon"
        let refused = await TransactionWrites.save(draft, client: client, store: store, session: client.session, locale: us)
        XCTAssertNotNil(refused)
        XCTAssertNil(store.transactions.first { $0.id == groceries.id }?.note)
        draft.tagInput = ""
        draft.tags = [TransactionTag(key: "trip", value: "lisbon")]
        let saved = await TransactionWrites.save(draft, client: client, store: store, session: client.session, locale: us)
        XCTAssertNil(saved)
        let updated = try XCTUnwrap(store.transactions.first { $0.id == groceries.id })
        XCTAssertEqual(updated.note, "weekly shop")
        XCTAssertEqual(updated.tags, [TransactionTag(key: "trip", value: "lisbon")])
        XCTAssertEqual(updated.postings.map(\.amount), groceries.postings.map(\.amount))

        let stale = await TransactionWrites.delete(groceries, client: client, store: store, session: client.session)
        XCTAssertNotNil(stale)
        XCTAssertNotNil(store.transactions.first { $0.id == groceries.id })

        let deleted = await TransactionWrites.delete(updated, client: client, store: store, session: client.session)
        XCTAssertNil(deleted)
        XCTAssertNil(store.transactions.first { $0.id == groceries.id })
    }

    /// Unlock reads no transactions (N-09); a screen that lists them loads
    /// them, and a reload while none is shown leaves them for the next one.
    @MainActor
    func testTransactionsLoadOnlyWhileAScreenListsThem() async throws {
        let (client, directory, txs) = try await vault(Self.journal)
        defer { client.close(); try? FileManager.default.removeItem(at: directory) }
        let store = VaultDataStore()
        await store.reload(client: client)
        XCTAssertFalse(store.accounts.isEmpty)
        XCTAssertFalse(store.transactionsLoaded)
        XCTAssertTrue(store.transactions.isEmpty)
        XCTAssertEqual(store.revision, 0, "the first load doesn't make screens query again")

        store.beginUsingTransactions(client: client)
        XCTAssertTrue(store.isLoadingTransactions)
        try await waitUntil { store.transactionsLoaded && !store.isLoadingTransactions }
        XCTAssertEqual(store.transactions.map(\.id), txs.map(\.id))
        store.endUsingTransactions()

        store.beginUsingTransactions(client: client)
        XCTAssertFalse(store.isLoadingTransactions, "current transactions aren't read again")
        store.endUsingTransactions()

        await store.reload(client: client)
        XCTAssertEqual(store.revision, 1)
        store.beginUsingTransactions(client: client)
        XCTAssertTrue(store.isLoadingTransactions, "a reload with no list shown makes them stale")
        try await waitUntil { !store.isLoadingTransactions }
        store.endUsingTransactions()
    }

    @MainActor
    private func waitUntil(_ condition: () -> Bool) async throws {
        let deadline = ContinuousClock.now + .seconds(10)
        while !condition() {
            guard ContinuousClock.now < deadline else { return XCTFail("timed out") }
            try await Task.sleep(for: .milliseconds(10))
        }
    }

    /// The list's month groups are Gregorian civil months: their headers, and
    /// the rows' days, name that month in the user's language, whatever their
    /// calendar or zone.
    func testListDatesNameTheGregorianMonth() {
        let islamic = Locale(identifier: "en_US@calendar=islamic-umalqura")
        let kiritimati = TimeZone(identifier: "Pacific/Kiritimati")!
        XCTAssertEqual(TransactionListView.monthHeader("2026-12", locale: us), "December 2026")
        XCTAssertEqual(TransactionListView.monthHeader("2026-12", locale: islamic), "December 2026")
        XCTAssertEqual(TransactionListView.monthHeader("2026-01", locale: de, timeZone: kiritimati), "Januar 2026")
        XCTAssertEqual(TransactionListView.monthHeader("2026-13", locale: us), "2026-13")
        XCTAssertEqual(TransactionListRow.day("2026-12-05", locale: islamic), "Dec 5")
        XCTAssertEqual(TransactionListRow.day("2026-12-05", locale: us, timeZone: kiritimati), "Dec 5")
        XCTAssertEqual(TransactionListRow.day("bad", locale: us), "bad")
    }
}
