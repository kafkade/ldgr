import SwiftUI
import UniformTypeIdentifiers
import LdgrSwift

// MARK: - Entry point

extension View {
    /// Pick an hledger journal and import it after a preview (R-09). The file
    /// is read into memory; copies the system made are removed.
    func journalImporter(isPresented: Binding<Bool>, client: LdgrClient, store: VaultDataStore) -> some View {
        modifier(JournalImporter(isPresented: isPresented, client: client, store: store))
    }
}

private struct JournalImporter: ViewModifier {
    @Binding var isPresented: Bool
    let client: LdgrClient
    let store: VaultDataStore

    @State private var picked: PickedStatement?
    @State private var readError: String?

    /// hledger journals are plain text; `.journal`, `.ledger` and `.hledger`
    /// extensions are matched loosely.
    static let contentTypes: [UTType] = {
        var types: [UTType] = [.plainText, .text]
        for ext in ["journal", "ledger", "hledger"] {
            if let type = UTType(filenameExtension: ext) { types.insert(type, at: 0) }
        }
        return types
    }()

    func body(content: Content) -> some View {
        content
            .fileImporter(
                isPresented: Binding(get: { isPresented && !Self.usesFixture }, set: { isPresented = $0 }),
                allowedContentTypes: Self.contentTypes,
                allowsMultipleSelection: false
            ) { result in
                handle(result)
            }
            .onChange(of: isPresented) { _, presented in
                #if DEBUG
                if presented, let fixture = UITestHooks.journalFixture, let session = client.session {
                    isPresented = false
                    picked = PickedStatement(fileName: fixture.name, data: fixture.data, session: session)
                }
                #endif
            }
            .sheet(item: $picked, onDismiss: ImportStaging.purge) { picked in
                JournalImportView(client: client, store: store, picked: picked)
            }
            .alert("Couldn't Open the File", isPresented: Binding(
                get: { readError != nil }, set: { if !$0 { readError = nil } }
            )) {
                Button("OK") { readError = nil }
            } message: {
                Text(readError ?? "")
            }
    }

    private static var usesFixture: Bool {
        #if DEBUG
        UITestHooks.journalFixture != nil
        #else
        false
        #endif
    }

    private func handle(_ result: Result<[URL], Error>) {
        defer { ImportStaging.purge() }
        switch result {
        case .success(let urls):
            guard let url = urls.first, let session = client.session else { return }
            do {
                let data = try ImportStaging.read(url)
                picked = PickedStatement(fileName: url.lastPathComponent, data: data, session: session)
            } catch {
                readError = error.localizedDescription
            }
        case .failure(let error):
            readError = error.localizedDescription
        }
    }
}

// MARK: - Import screen

/// Preview and commit one hledger journal import: what it adds, or the
/// line-numbered problems that stop it.
struct JournalImportView: View {
    let client: LdgrClient
    let store: VaultDataStore

    @State private var model: JournalImportModel
    @State private var showResult = false
    @Environment(\.dismiss) private var dismiss

    init(client: LdgrClient, store: VaultDataStore, picked: PickedStatement) {
        self.client = client
        self.store = store
        _model = State(initialValue: JournalImportModel(picked: picked))
    }

    var body: some View {
        NavigationStack {
            Group {
                if model.preview == nil {
                    Color("LedgerGround")
                } else {
                    reviewList
                }
            }
            .navigationTitle("Import Journal")
            #if os(iOS)
            .navigationBarTitleDisplayMode(.inline)
            #endif
            .toolbar { toolbar }
            .disabled(model.isWorking)
            .overlay { if model.isWorking { ProgressView() } }
        }
        #if os(macOS)
        .frame(minWidth: 620, minHeight: 560)
        #endif
        .privacySensitive()
        .task { await model.runPreview(client: client) }
        .onChange(of: showResult) { _, shown in
            if !shown, model.result != nil { dismiss() }
        }
        .alert("Import", isPresented: Binding(
            get: { model.errorMessage != nil && model.result == nil },
            set: { if !$0 { model.errorMessage = nil } }
        )) {
            Button("OK") { model.errorMessage = nil }
        } message: {
            Text(model.errorMessage ?? "")
        }
        // The sheet closes once the alert has (see StatementImportView).
        .alert("Imported", isPresented: $showResult) {
            Button("Done") {}
                .accessibilityIdentifier("import.done")
        } message: {
            Text(resultMessage)
        }
    }

    // MARK: Toolbar

    @ToolbarContentBuilder
    private var toolbar: some ToolbarContent {
        ToolbarItem(placement: .cancellationAction) {
            Button("Cancel") { dismiss() }
                .accessibilityIdentifier("import.cancel")
        }
        ToolbarItem(placement: .confirmationAction) {
            let count = model.preview?.transactions ?? 0
            Button(count == 1 ? "Import 1" : "Import \(count)") {
                Task { await commit() }
            }
            .disabled(!model.canCommit)
            #if os(macOS)
            .buttonStyle(.borderedProminent)
            .tint(Color("AccentFill"))
            #endif
            .accessibilityIdentifier("import.commit")
        }
    }

    // MARK: Review

    private var manifestBoard: some View {
        ManifestBoard(
            route: "\(model.picked.fileName) \u{2192} vault", figures: figures,
            ready: model.preview?.importable == true, sentence: model.readiness
        )
    }

    private var figures: [(label: String, value: String)] {
        let preview = model.preview
        return [
            ("Transactions", "\(preview?.transactions ?? 0)"),
            ("New accounts", "\(preview?.newAccounts.count ?? 0)"),
            ("Prices", "\(preview?.pricesAdded ?? 0)"),
        ]
    }

    /// iPhone: the board scrolls with the sections. Mac: the board sits above
    /// a grouped form, whose sections draw as cards.
    @ViewBuilder
    private var reviewList: some View {
        #if os(macOS)
        VStack(spacing: 0) {
            manifestBoard
                .padding(.horizontal, 20)
                .padding(.top, 16)
            Form { reviewContent }
                .formStyle(.grouped)
                .scrollContentBackground(.hidden)
        }
        .background(Color("LedgerGround"))
        #else
        List { reviewContent }
            .listStyle(.insetGrouped)
            .scrollContentBackground(.hidden)
            .background(Color("LedgerGround"))
        #endif
    }

    @ViewBuilder
    private var reviewContent: some View {
        #if os(iOS)
        Section {
            manifestBoard
                .listRowInsets(EdgeInsets())
                .listRowBackground(Color.clear)
        }
        #endif
        if let preview = model.preview {
            problems(preview)
            duplicates(preview)
            accounts(preview)
            commodities(preview)
            details(preview)
        }
    }

    @ViewBuilder
    private func problems(_ preview: JournalPreview) -> some View {
        if !preview.issues.isEmpty {
            Section {
                ForEach(Array(preview.issues.enumerated()), id: \.offset) { _, issue in
                    VStack(alignment: .leading, spacing: 3) {
                        Text("Line \(issue.line)").font(.body.weight(.semibold))
                        Text(issue.message)
                            .font(.footnote)
                            .foregroundStyle(Color("LedgerMuted"))
                        if let failure = model.assertionFailure(at: issue.line) {
                            Text("\(failure.account) · expected \(failure.expected) \(failure.commodity) · would be \(failure.actual) \(failure.commodity)")
                                .font(.footnote.monospacedDigit())
                                .foregroundStyle(Color("LedgerInk"))
                        }
                    }
                    .accessibilityElement(children: .combine)
                    .accessibilityIdentifier("journal.issue.\(issue.line)")
                }
            } header: {
                Text(preview.issues.count == 1 ? "Problem" : "Problems")
                    .foregroundStyle(Color("LedgerMuted"))
            } footer: {
                Text("Fix these lines in the file, then import it again. Nothing is imported until the whole journal checks out.")
                    .foregroundStyle(Color("LedgerMuted"))
            }
        }
    }

    @ViewBuilder
    private func duplicates(_ preview: JournalPreview) -> some View {
        if preview.importable, preview.likelyDuplicates > 0 {
            Section {
                Label {
                    Text(preview.likelyDuplicates == 1
                         ? "1 transaction looks already imported."
                         : "\(preview.likelyDuplicates) transactions look already imported.")
                } icon: {
                    Image(systemName: "exclamationmark.triangle.fill").foregroundStyle(Color("Ember"))
                }
                .accessibilityIdentifier("journal.duplicates")
            } footer: {
                Text("Same date, payee and amounts as transactions in the ledger. Importing adds them again.")
                    .foregroundStyle(Color("LedgerMuted"))
            }
        }
    }

    @ViewBuilder
    private func accounts(_ preview: JournalPreview) -> some View {
        if !preview.newAccounts.isEmpty {
            Section {
                ForEach(preview.newAccounts, id: \.name) { account in
                    accountRow(account, note: account.spellings.isEmpty
                        ? nil : "Also written as \(account.spellings.joined(separator: ", "))")
                }
            } header: {
                Text("New Accounts")
                    .foregroundStyle(Color("LedgerMuted"))
            }
        }
        if !preview.matchedAccounts.isEmpty {
            Section {
                ForEach(preview.matchedAccounts, id: \.name) { account in
                    accountRow(account, note: "Written as \(account.spellings.joined(separator: ", "))")
                }
            } header: {
                Text("Existing Accounts")
                    .foregroundStyle(Color("LedgerMuted"))
            } footer: {
                Text("The journal spells these differently; its postings go to the existing accounts.")
                    .foregroundStyle(Color("LedgerMuted"))
            }
        }
    }

    private func accountRow(_ account: JournalAccount, note: String?) -> some View {
        VStack(alignment: .leading, spacing: 3) {
            HStack(alignment: .firstTextBaseline) {
                Text(account.name)
                Spacer(minLength: 8)
                Text(account.accountType.capitalized)
                    .font(.footnote)
                    .foregroundStyle(Color("LedgerMuted"))
            }
            if let note {
                Text(note)
                    .font(.footnote)
                    .foregroundStyle(Color("LedgerMuted"))
            }
        }
        .accessibilityElement(children: .combine)
    }

    @ViewBuilder
    private func commodities(_ preview: JournalPreview) -> some View {
        if !preview.commodities.isEmpty {
            Section {
                ForEach(preview.commodities, id: \.symbol) { commodity in
                    LabeledContent(
                        commodity.symbol,
                        value: commodity.kept
                            ? "Already defined"
                            : (commodity.precision == 1 ? "1 decimal" : "\(commodity.precision) decimals")
                    )
                }
            } header: {
                Text("Commodities")
                    .foregroundStyle(Color("LedgerMuted"))
            }
        }
    }

    private func details(_ preview: JournalPreview) -> some View {
        Section {
            if let first = preview.firstDate, let last = preview.lastDate {
                LabeledContent(
                    "Dates",
                    value: first == last
                        ? TransactionListRow.day(first)
                        : "\(TransactionListRow.day(first)) – \(TransactionListRow.day(last))"
                )
            }
            LabeledContent("Balance Assertions Checked", value: "\(preview.assertionsChecked)")
            LabeledContent(
                "Prices",
                value: preview.pricesExisting > 0
                    ? "\(preview.pricesAdded) new · \(preview.pricesExisting) already there"
                    : "\(preview.pricesAdded) new"
            )
        } header: {
            Text("Details")
                .foregroundStyle(Color("LedgerMuted"))
        }
    }

    private var resultMessage: String {
        guard let r = model.result else { return "" }
        var parts = [r.transactionsImported == 1 ? "1 transaction imported" : "\(r.transactionsImported) transactions imported"]
        if r.accountsCreated > 0 {
            parts.append(r.accountsCreated == 1 ? "1 account created" : "\(r.accountsCreated) accounts created")
        }
        if r.pricesAdded > 0 {
            parts.append(r.pricesAdded == 1 ? "1 price added" : "\(r.pricesAdded) prices added")
        }
        if r.commoditiesDefined > 0 {
            parts.append(r.commoditiesDefined == 1 ? "1 commodity defined" : "\(r.commoditiesDefined) commodities defined")
        }
        return parts.joined(separator: ", ") + "."
    }

    // MARK: Actions

    private func commit() async {
        await model.commit(client: client)
        if model.result != nil {
            showResult = true
            store.ledgerChanged()
            await store.reload(client: client)
        }
    }
}
