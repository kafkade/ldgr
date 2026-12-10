import SwiftUI
import UniformTypeIdentifiers
import LdgrSwift

// MARK: - Entry point

extension View {
    /// Pick a bank statement (CSV, OFX or QFX) and import it (R-07). The file
    /// is read into memory; copies the system made are removed.
    func statementImporter(isPresented: Binding<Bool>, client: LdgrClient, store: VaultDataStore) -> some View {
        modifier(StatementImporter(isPresented: isPresented, client: client, store: store))
    }
}

private struct StatementImporter: ViewModifier {
    @Binding var isPresented: Bool
    let client: LdgrClient
    let store: VaultDataStore

    @State private var picked: PickedStatement?
    @State private var readError: String?

    static let contentTypes: [UTType] = {
        var types: [UTType] = [.commaSeparatedText, .tabSeparatedText, .plainText]
        for ext in ["ofx", "qfx", "csv"] {
            if let type = UTType(filenameExtension: ext) { types.append(type) }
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
                if presented, let fixture = UITestHooks.importFixture, let session = client.session {
                    isPresented = false
                    picked = PickedStatement(fileName: fixture.name, data: fixture.data, session: session)
                }
                #endif
            }
            .sheet(item: $picked, onDismiss: ImportStaging.purge) { picked in
                StatementImportView(client: client, store: store, picked: picked)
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
        UITestHooks.importFixture != nil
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

/// Set up, preview and commit one statement import.
struct StatementImportView: View {
    let client: LdgrClient
    let store: VaultDataStore

    @State private var model: StatementImportModel
    @State private var showResult = false
    @Environment(\.dismiss) private var dismiss
    @Environment(\.displayPrecisions) private var precisions
    @Environment(\.dynamicTypeSize) private var typeSize

    init(client: LdgrClient, store: VaultDataStore, picked: PickedStatement) {
        self.client = client
        self.store = store
        _model = State(initialValue: StatementImportModel(picked: picked))
    }

    var body: some View {
        NavigationStack {
            Group {
                if model.preview == nil {
                    setupForm
                } else {
                    reviewList
                }
            }
            .navigationTitle(model.preview == nil ? "Import Statement" : "Review Import")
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
        .task { await model.start(client: client) }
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
        // The sheet closes once the alert has: dismissing it from the alert's
        // own button can close only the alert on the Mac, and a binding that
        // ignores the alert's dismissal brought it back over the old sheet.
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
            if model.preview == nil {
                Button("Cancel") { dismiss() }
            } else {
                Button("Back") { model.backToSetup() }
                    .accessibilityIdentifier("import.back")
            }
        }
        ToolbarItem(placement: .confirmationAction) {
            if model.preview == nil {
                Button("Preview") { Task { await preview() } }
                    .disabled(!model.canPreview)
                    .accessibilityIdentifier("import.preview")
            } else {
                Button(model.importCount == 1 ? "Import 1" : "Import \(model.importCount)") {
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
    }

    // MARK: Setup

    private var importAccounts: [Account] {
        store.activeAccounts.filter { $0.type == .asset || $0.type == .liability }.sorted { $0.name < $1.name }
    }

    private var account: Account? { model.accountId.flatMap(store.account(byId:)) }

    /// The commodity most of the account's postings are in.
    private func usualCommodity(_ accountId: String) -> String? {
        let symbols = store.transactions.lazy.flatMap(\.postings)
            .filter { $0.accountId == accountId }
            .compactMap(\.commodity).filter { !$0.isEmpty }
        let counts = Dictionary(symbols.map { ($0, 1) }, uniquingKeysWith: +)
        return counts.max { ($0.value, $1.key) < ($1.value, $0.key) }?.key
    }

    private var setupForm: some View {
        Form {
            Section {
                LabeledContent("File", value: model.picked.fileName)
                LabeledContent("Format", value: model.kind == .ofx ? "OFX / QFX" : "CSV")
            }
            Section {
                Picker("Account", selection: $model.accountId) {
                    Text("Choose…").tag(String?.none)
                    ForEach(importAccounts) { Text($0.name).tag(Optional($0.id)) }
                }
                .accessibilityIdentifier("import.account")
                .onChange(of: model.accountId) { _, id in
                    model.accountChanged(account, usualCommodity: id.flatMap(usualCommodity))
                }
                if let own = account?.commodity, !own.isEmpty {
                    LabeledContent("Currency", value: own)
                } else {
                    LabeledContent("Currency") {
                        LedgerTextField(
                            placeholder: model.kind == .ofx ? "From the file" : "None", text: $model.commodity,
                            kind: .code, style: .trailing, identifier: "import.currency",
                            accessibilityLabel: "Currency"
                        )
                    }
                }
            } header: {
                Text("Import Into")
            } footer: {
                Text("Duplicates are checked against this account in this currency.")
            }
            if model.kind == .csv {
                csvSections
            }
        }
        .formStyle(.grouped)
        .scrollContentBackground(.hidden)
        .background(Color("LedgerGround"))
    }

    @ViewBuilder
    private var csvSections: some View {
        if !model.profiles.isEmpty {
            Section("Profile") {
                Picker("Profile", selection: Binding(
                    get: { model.profileId },
                    set: { id in
                        if let profile = model.profiles.first(where: { $0.id == id }) {
                            model.apply(profile)
                        } else {
                            model.profileId = nil
                        }
                    }
                )) {
                    Text("New Mapping").tag(String?.none)
                    ForEach(model.profiles) { Text($0.name).tag(Optional($0.id)) }
                }
            }
        }
        Section {
            columnPicker("Date", selection: $model.mapping.dateColumn, identifier: "import.column.date")
            columnPicker("Payee", selection: $model.mapping.descriptionColumn, identifier: "import.column.payee")
            Picker("Amounts", selection: amountMode) {
                Text("One Column").tag(false)
                Text("Money Out and In").tag(true)
            }
            switch model.mapping.amount {
            case .single:
                columnPicker("Amount", selection: amountBinding(.single), identifier: "import.column.amount")
            case .split:
                columnPicker("Money Out", selection: amountBinding(.out), identifier: "import.column.out")
                columnPicker("Money In", selection: amountBinding(.into), identifier: "import.column.in")
            }
            Picker(selection: $model.mapping.idColumn) {
                Text("None").tag(Int?.none)
                ForEach(0..<model.columnCount, id: \.self) { Text(model.columnLabel($0)).tag(Optional($0)) }
            } label: {
                Text("Bank ID")
            } currentValueLabel: {
                Text(model.mapping.idColumn.map(model.columnName) ?? "None")
            }
        } header: {
            Text("Columns")
        } footer: {
            Text("A bank ID column lets a re-import find every row exactly.")
        }
        Section("Format") {
            Picker("Date Format", selection: $model.mapping.dateFormat) {
                ForEach(dateFormats) { option in
                    Text(fits(option) ? "\(option.example)  ✓" : option.example).tag(option.format)
                }
            }
            .accessibilityIdentifier("import.dateFormat")
            Toggle("Decimal Comma (1.234,56)", isOn: $model.mapping.decimalComma)
            Toggle("Spending Shown as Positive", isOn: $model.mapping.flipSign)
            Stepper("Heading Rows: \(model.mapping.headerRows)", value: $model.mapping.headerRows, in: 0...10)
        }
        if !model.sampleRows.isEmpty {
            Section("First Rows") {
                ForEach(Array(model.sampleRows.prefix(3).enumerated()), id: \.offset) { _, row in
                    Text(row.joined(separator: " · "))
                        .font(.footnote.monospacedDigit())
                        .foregroundStyle(Color("LedgerMuted"))
                        .lineLimit(2)
                }
            }
        }
    }

    private var dateFormats: [DateFormatOption] {
        let all = LdgrImport.dateFormats
        return all.filter(fits) + all.filter { !fits($0) }
    }

    private func fits(_ option: DateFormatOption) -> Bool {
        model.inspection?.dateFormats.contains(option.format) ?? false
    }

    /// The menu lists each column with its heading and first value; the
    /// chosen one shows only its heading.
    private func columnPicker(_ title: String, selection: Binding<Int>, identifier: String) -> some View {
        Picker(selection: selection) {
            ForEach(0..<model.columnCount, id: \.self) { Text(model.columnLabel($0)).tag($0) }
        } label: {
            Text(title)
        } currentValueLabel: {
            Text(model.columnName(selection.wrappedValue))
        }
        .accessibilityIdentifier(identifier)
    }

    private var amountMode: Binding<Bool> {
        Binding(
            get: { if case .split = model.mapping.amount { true } else { false } },
            set: { split in
                switch (split, model.mapping.amount) {
                case (true, .single(let c)): model.mapping.amount = .split(outColumn: c, inColumn: min(c + 1, model.columnCount - 1))
                case (false, .split(let o, _)): model.mapping.amount = .single(column: o)
                default: break
                }
            }
        )
    }

    private enum AmountPart { case single, out, into }

    private func amountBinding(_ which: AmountPart) -> Binding<Int> {
        Binding(
            get: {
                switch (which, model.mapping.amount) {
                case (.single, .single(let c)): c
                case (.out, .split(let o, _)): o
                case (.into, .split(_, let i)): i
                default: 0
                }
            },
            set: { column in
                switch (which, model.mapping.amount) {
                case (.single, .single): model.mapping.amount = .single(column: column)
                case (.out, .split(_, let i)): model.mapping.amount = .split(outColumn: column, inColumn: i)
                case (.into, .split(let o, _)): model.mapping.amount = .split(outColumn: o, inColumn: column)
                default: break
                }
            }
        )
    }

    // MARK: Review

    private var manifestBoard: some View {
        ManifestBoard(
            route: manifestRoute, figures: manifestFigures,
            ready: model.undecidedCount == 0 && model.importCount > 0, sentence: readiness
        )
    }

    /// iPhone: the board scrolls with the rows. Mac: the board sits above a
    /// grouped form, whose sections draw as cards (a Mac `List` draws none).
    @ViewBuilder
    private var reviewList: some View {
        #if os(macOS)
        VStack(spacing: 0) {
            manifestBoard
                .padding(.horizontal, 20)
                .padding(.top, 16)
            reviewSections
                .formStyle(.grouped)
        }
        .background(Color("LedgerGround"))
        #else
        reviewSections
        #endif
    }

    private var reviewSections: some View {
        #if os(macOS)
        Form { reviewContent }
            .scrollContentBackground(.hidden)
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
        let uncertain = model.rows(.uncertain)
        if !uncertain.isEmpty {
            Section {
                ForEach(uncertain) { uncertainRow($0) }
            } header: {
                Text(uncertain.count == 1 ? "Possible Duplicate" : "Possible Duplicates")
            } footer: {
                Text("Each looks like a transaction already in the ledger. Choose whether to import it.")
            }
        }
        let fresh = model.rows(.new)
        if !fresh.isEmpty {
            Section("New") {
                ForEach(fresh) { rowView($0) }
            }
        }
        let duplicates = model.rows(.duplicate)
        if !duplicates.isEmpty {
            Section {
                ForEach(duplicates) { rowView($0) }
            } header: {
                Text("Already Imported")
            } footer: {
                Text("These match transactions in the ledger and are skipped unless you check them.")
            }
        }
        if let errors = model.preview?.errors, !errors.isEmpty {
            Section {
                ForEach(errors, id: \.line) { error in
                    VStack(alignment: .leading, spacing: 3) {
                        Text("Line \(error.line)").font(.body.weight(.semibold))
                        Text(error.message)
                            .font(.footnote)
                            .foregroundStyle(Color("LedgerMuted"))
                    }
                    .accessibilityElement(children: .combine)
                }
            } header: {
                Text("Rows That Can't Be Read")
            } footer: {
                Text("These rows aren't imported. If there are many, go back and check the columns.")
            }
        }
        if model.kind == .csv {
            Section {
                Toggle(model.profileId == nil ? "Save Mapping as a Profile" : "Update the Profile", isOn: $model.saveProfile)
                if model.saveProfile {
                    LabeledContent("Name") {
                        LedgerTextField(
                            placeholder: "Profile name", text: $model.profileName, style: .trailing,
                            identifier: "import.profileName", accessibilityLabel: "Profile name"
                        )
                    }
                }
            } footer: {
                Text("A profile remembers the columns and account for this bank's next statement.")
            }
        }
    }

    /// "checking-december.csv → Checking · USD"
    private var manifestRoute: String {
        var text = "\(model.picked.fileName) \u{2192} \(leaf(account?.name ?? ""))"
        let symbol = model.commodity.trimmingCharacters(in: .whitespaces)
        if !symbol.isEmpty { text += " · \(symbol)" }
        return text
    }

    /// What the checked rows add up to: how many, and the money out and in.
    private var manifestFigures: [(label: String, value: String)] {
        let chosen = model.rows.filter { model.choices[$0.id]?.include == true }
        let amounts = chosen.compactMap { Decimal(string: $0.amount, locale: Locale(identifier: "en_US_POSIX")) }
        let out = amounts.filter { $0 < 0 }.reduce(0, +)
        let into = amounts.filter { $0 > 0 }.reduce(0, +)
        return [
            ("To import", "\(chosen.count)"),
            ("Money out", signed(magnitude(out), sign: out < 0 ? "\u{2212}" : "")),
            ("Money in", signed(magnitude(into), sign: into > 0 ? "+" : "")),
        ]
    }

    /// The magnitude, padded to the most decimal places among the rows, so
    /// "0.00" sits beside "66.68" rather than "0".
    private func magnitude(_ value: Decimal) -> String {
        let places = model.rows.map { $0.amount.split(separator: ".").dropFirst().first?.count ?? 0 }.max() ?? 0
        var text = "\(value < 0 ? -value : value)"
        let current = text.split(separator: ".").dropFirst().first?.count ?? 0
        if current < places {
            text += (current == 0 ? "." : "") + String(repeating: "0", count: places - current)
        }
        return text
    }

    /// The strip's sentence: what still needs the owner, or that it's ready.
    private var readiness: String {
        let undecided = model.undecidedCount
        if undecided > 0 {
            return undecided == 1
                ? "1 possible duplicate needs a choice"
                : "\(undecided) possible duplicates need a choice"
        }
        let count = model.importCount
        let unreadable = model.preview?.errors.count ?? 0
        var sentence = count == 0 ? "Nothing checked to import" : "Ready to import \(count)"
        if unreadable > 0 {
            sentence += unreadable == 1 ? " · 1 row can't be read" : " · \(unreadable) rows can't be read"
        }
        return sentence
    }

    private var resultMessage: String {
        guard let r = model.result else { return "" }
        var text = r.imported == 1 ? "1 transaction imported" : "\(r.imported) transactions imported"
        if r.skipped > 0 { text += ", \(r.skipped) skipped" }
        text += "."
        if r.accountsCreated > 0 {
            text += r.accountsCreated == 1 ? " 1 account was created." : " \(r.accountsCreated) accounts were created."
        }
        if let note = model.errorMessage { text += "\n\n\(note)" }
        return text
    }

    private func include(_ row: ImportRow) -> Binding<Bool> {
        Binding(
            get: { model.choices[row.id]?.include == true },
            set: { model.choices[row.id, default: .init()].include = $0 }
        )
    }

    /// A row: check, then the transaction list's grammar (payee; date and
    /// "To ← From"; the amount signed by direction) and the account control.
    private func rowView(_ row: ImportRow) -> some View {
        HStack(alignment: .firstTextBaseline, spacing: 10) {
            Toggle(isOn: include(row)) {
                Text("Import \(row.description)")
            }
            .labelsHidden()
            .toggleStyle(CheckToggleStyle())
            .accessibilityIdentifier("import.include.\(row.line)")
            VStack(alignment: .leading, spacing: 3) {
                payeeLine(row)
                Text(row.status == .duplicate
                     ? "\(TransactionListRow.day(row.date)) · already in the ledger"
                     : "\(TransactionListRow.day(row.date)) · \(route(row))")
                    .font(.footnote)
                    .foregroundStyle(Color("LedgerMuted"))
                if model.choices[row.id]?.include == true {
                    counterMenu(row)
                }
            }
        }
        .padding(.vertical, 2)
        .accessibilityElement(children: .contain)
        .accessibilityIdentifier("import.row.\(row.line)")
    }

    private func uncertainRow(_ row: ImportRow) -> some View {
        VStack(alignment: .leading, spacing: 3) {
            payeeLine(row)
            if let match = row.matched {
                Text("\(TransactionListRow.day(row.date)) · looks like \(TransactionListRow.day(match.date)) · \(match.description) · \(amountText(match.amount))")
                    .font(.footnote)
                    .foregroundStyle(Color("LedgerMuted"))
            }
            Picker("Import \(row.description)?", selection: Binding(
                get: { model.choices[row.id]?.include },
                set: { model.choices[row.id, default: .init()].include = $0 }
            )) {
                Text("Import").tag(Bool?.some(true))
                Text("Skip").tag(Bool?.some(false))
            }
            .pickerStyle(.segmented)
            .labelsHidden()
            .padding(.top, 6)
            .accessibilityIdentifier("import.choice.\(row.line)")
            if model.choices[row.id]?.include == true {
                counterMenu(row)
            }
        }
        .padding(.vertical, 2)
        .accessibilityElement(children: .contain)
        .accessibilityIdentifier("import.row.\(row.line)")
    }

    /// Payee in body emphasis with the amount trailing in ink, stacking at
    /// accessibility sizes.
    private func payeeLine(_ row: ImportRow) -> some View {
        let layout = typeSize.isAccessibilitySize
            ? AnyLayout(VStackLayout(alignment: .leading, spacing: 2))
            : AnyLayout(HStackLayout(alignment: .firstTextBaseline, spacing: 12))
        return layout {
            Text(row.description.isEmpty ? "No payee" : row.description)
                .font(.body.weight(.semibold))
                .lineLimit(typeSize.isAccessibilitySize ? nil : 2)
            if !typeSize.isAccessibilitySize { Spacer(minLength: 8) }
            Text(directedAmount(row))
                .font(.body.monospacedDigit().weight(.semibold))
                .foregroundStyle(Color("LedgerInk"))
        }
    }

    /// The account on the other side: the chosen one, else the suggestion.
    private func counterName(_ row: ImportRow) -> String {
        model.choices[row.id]?.counterAccountId.flatMap { store.account(byId: $0)?.name } ?? row.suggestedAccountName
    }

    private func counterKind(_ row: ImportRow) -> AccountKind? {
        if let id = model.choices[row.id]?.counterAccountId ?? row.suggestedAccountId {
            return store.account(byId: id)?.type
        }
        return row.amount.hasPrefix("-") ? .expense : .income
    }

    /// "Unknown ← Checking": where the money went, as leaf names.
    private func route(_ row: ImportRow) -> String {
        let own = leaf(account?.name ?? "")
        let other = leaf(counterName(row))
        return row.amount.hasPrefix("-") ? "\(other) \u{2190} \(own)" : "\(own) \u{2190} \(other)"
    }

    /// Signed like the transaction list: − out of your accounts, + into
    /// them, unsigned between two of your own.
    private func directedAmount(_ row: ImportRow) -> String {
        let kind = counterKind(row)
        let ownOther = kind == .asset || kind == .liability
        let negative = row.amount.hasPrefix("-")
        let sign = ownOther || row.amount.allSatisfy({ $0 == "0" || $0 == "." || $0 == "-" })
            ? "" : (negative ? "\u{2212}" : "+")
        return signed(String(row.amount.drop(while: { $0 == "-" })), sign: sign)
    }

    private func leaf(_ name: String) -> String {
        name.split(separator: ":").last.map(String.init) ?? name
    }

    /// Change the other account, or make a rule from this payee.
    private func counterMenu(_ row: ImportRow) -> some View {
        let chosen = model.choices[row.id]?.counterAccountId
        let effectiveId = chosen ?? row.suggestedAccountId
        return Menu {
            Button(row.ruleId == nil ? "Suggested: \(row.suggestedAccountName)" : "From a Rule: \(row.suggestedAccountName)") {
                model.choices[row.id]?.counterAccountId = nil
            }
            Divider()
            ForEach(counterAccounts) { account in
                Button(account.name) { model.choices[row.id, default: .init()].counterAccountId = account.id }
            }
            if let effectiveId, !row.description.isEmpty, row.ruleId == nil || chosen != nil {
                Divider()
                Button("Always Use \(leaf(store.account(byId: effectiveId)?.name ?? counterName(row))) for This Payee") {
                    Task {
                        await model.addRule(
                            for: row, accountId: effectiveId, client: client, accountCommodity: account?.commodity
                        )
                    }
                }
            }
        } label: {
            HStack(spacing: 3) {
                Text(row.ruleId != nil && chosen == nil ? "Change account · from a rule" : "Change account")
                #if os(iOS)
                Image(systemName: "chevron.up.chevron.down").imageScale(.small)
                #endif
            }
            .font(.footnote)
            #if os(iOS)
            .frame(minHeight: 44, alignment: .leading)
            #endif
        }
        .menuStyle(.button)
        .buttonStyle(.borderless)
        .tint(.brandAccent)
        .accessibilityLabel("Change account for \(row.description), now \(counterName(row))")
        .accessibilityIdentifier("import.counter.\(row.line)")
    }

    private var counterAccounts: [Account] {
        store.activeAccounts.filter { $0.id != model.accountId }.sorted { $0.name < $1.name }
    }

    /// Rounded to the commodity's display precision, in the locale's decimal
    /// separator, with the true minus.
    private func amountText(_ amount: String) -> String {
        let negative = amount.hasPrefix("-")
        return signed(String(amount.drop(while: { $0 == "-" })), sign: negative ? "\u{2212}" : "")
    }

    private func signed(_ magnitude: String, sign: String) -> String {
        let symbol = model.commodity.trimmingCharacters(in: .whitespaces)
        let rounded = precisions.number(magnitude, commodity: symbol)
        let number = sign + (LdgrAmount.localized(rounded, locale: .current) ?? rounded)
        return symbol.isEmpty ? number : "\(number) \(symbol)"
    }

    // MARK: Actions

    private func preview() async {
        await model.runPreview(client: client, accountCommodity: account?.commodity)
    }

    private func commit() async {
        await model.commit(client: client, accountCommodity: account?.commodity)
        if model.result != nil {
            showResult = true
            store.ledgerChanged()
            await store.reload(client: client)
        }
    }
}

/// A circular check that toggles, with a 44-point target on iPhone.
private struct CheckToggleStyle: ToggleStyle {
    func makeBody(configuration: Configuration) -> some View {
        Button {
            configuration.isOn.toggle()
        } label: {
            Image(systemName: configuration.isOn ? "checkmark.circle.fill" : "circle")
                .imageScale(.large)
                .foregroundStyle(configuration.isOn ? Color("AccentFill") : Color("LedgerMuted"))
                #if os(iOS)
                .frame(minWidth: 44, minHeight: 44)
                #endif
                .contentShape(Rectangle())
        }
        .buttonStyle(.plain)
        .accessibilityRepresentation {
            Toggle(isOn: configuration.$isOn) { configuration.label }
        }
    }
}

/// The import's one board: the batch about to post (where from and to, how
/// many, money out and in), with the strip stating in words whether it's
/// ready. The dot repeats the words: light blue when ready, ember when the
/// owner must decide something.
private struct ManifestBoard: View {
    let route: String
    let figures: [(label: String, value: String)]
    let ready: Bool
    let sentence: String

    @Environment(\.dynamicTypeSize) private var typeSize

    var body: some View {
        VStack(alignment: .leading, spacing: 0) {
            VStack(alignment: .leading, spacing: 8) {
                Text(route)
                    .font(.footnote)
                    .foregroundStyle(Color("LedgerBoardSecondary"))
                    .lineLimit(2)
                let layout = typeSize.isAccessibilitySize
                    ? AnyLayout(VStackLayout(alignment: .leading, spacing: 8))
                    : AnyLayout(HStackLayout(alignment: .top, spacing: 12))
                layout {
                    ForEach(figures, id: \.label) { figure in
                        VStack(alignment: .leading, spacing: 2) {
                            Text(figure.label)
                                .font(.caption)
                                .foregroundStyle(Color("LedgerBoardSecondary"))
                            Text(figure.value)
                                .font(.title3.monospacedDigit().weight(.semibold))
                                .foregroundStyle(Color("LedgerPaper"))
                                .lineLimit(1)
                                .minimumScaleFactor(0.7)
                        }
                        .frame(maxWidth: .infinity, alignment: .leading)
                        .accessibilityElement(children: .combine)
                    }
                }
            }
            .padding(.horizontal, 14)
            .padding(.vertical, 12)
            HStack(alignment: .firstTextBaseline, spacing: 8) {
                Image(systemName: "circle.fill")
                    .imageScale(.small)
                    .foregroundStyle(ready ? Color("LedgerBoardSecondary") : Color("Ember"))
                    .accessibilityHidden(true)
                Text(sentence)
                    .foregroundStyle(Color("LedgerPaper"))
                    .accessibilityIdentifier("import.summary")
            }
            .font(.footnote.weight(.medium))
            .padding(.horizontal, 14)
            .padding(.vertical, 9)
            .frame(maxWidth: .infinity, alignment: .leading)
            .background(Color("LedgerBoardStrip"))
        }
        .background(Color("LedgerBoard"))
        .clipShape(RoundedRectangle(cornerRadius: 10))
    }
}
