import SwiftUI
import LdgrSwift

// MARK: - Model

/// Commodities and their manual prices (R-11), read together in one session.
@MainActor
@Observable
final class CommoditiesModel {
    private(set) var commodities: [Commodity] = []
    private(set) var prices: [Price] = []
    private(set) var hasLoaded = false
    var errorMessage: String?
    private var request = 0

    func load(client: LdgrClient, session: UInt64?) async {
        request += 1
        let current = request
        guard let session else { return clear() }
        do {
            let commodities = try await client.listCommodities(session: session)
            let prices = try await client.listPrices(session: session)
            guard current == request, client.session == session else { return }
            self.commodities = commodities
            self.prices = prices
            hasLoaded = true
            errorMessage = nil
        } catch LdgrClientError.cancelled, LdgrClientError.vaultLocked {
            if current == request { clear() }
        } catch {
            guard current == request, client.session == session else { return }
            errorMessage = error.localizedDescription
        }
    }

    func commodity(_ symbol: String) -> Commodity? {
        commodities.first { $0.symbol == symbol }
    }

    /// Prices of `symbol`, newest first per currency.
    func prices(of symbol: String) -> [Price] {
        prices.filter { $0.commodity == symbol }
    }

    /// The newest price of `symbol` (any currency).
    func latestPrice(of symbol: String) -> Price? {
        prices(of: symbol).max { ($0.date, $0.id) < ($1.date, $1.id) }
    }

    private func clear() {
        commodities = []
        prices = []
        hasLoaded = false
    }
}

// MARK: - Sheets

/// A sheet over the commodity screens, bound to the session it was opened in.
struct CommoditySheet: Identifiable {
    enum Kind {
        case define(symbol: String?)
        case edit(Commodity)
        case addPrice(commodity: String?)
        case editPrice(Price)
    }

    let kind: Kind
    let session: UInt64

    var id: String {
        switch kind {
        case .define(let symbol): return "define-\(symbol ?? "")"
        case .edit(let c): return "edit-\(c.symbol)"
        case .addPrice(let symbol): return "price-\(symbol ?? "")"
        case .editPrice(let p): return "price-\(p.id)"
        }
    }
}

private struct CommoditySheetContent: View {
    let sheet: CommoditySheet
    let client: LdgrClient
    let store: VaultDataStore

    var body: some View {
        switch sheet.kind {
        case .define(let symbol):
            CommodityFormView(client: client, store: store, session: sheet.session, editing: nil, symbol: symbol)
        case .edit(let commodity):
            CommodityFormView(
                client: client, store: store, session: sheet.session, editing: commodity, symbol: commodity.symbol
            )
        case .addPrice(let symbol):
            PriceFormView(client: client, store: store, session: sheet.session, editing: nil, commodity: symbol)
        case .editPrice(let price):
            PriceFormView(
                client: client, store: store, session: sheet.session, editing: price, commodity: price.commodity
            )
        }
    }
}

// MARK: - List

/// Every commodity in use or defined, with its display precision and newest
/// price. Defining a commodity sets how its amounts are shown; stored amounts
/// never change.
struct CommoditiesView: View {
    let store: VaultDataStore
    let client: LdgrClient

    @State private var model = CommoditiesModel()
    @State private var sheet: CommoditySheet?
    @State private var actionError: String?

    var body: some View {
        List {
            if let message = model.errorMessage {
                EmberMessage(message)
            }
            if model.hasLoaded && model.commodities.isEmpty {
                Text("No commodities yet. Amounts you enter, and commodities you define, appear here.")
                    .foregroundStyle(Color("LedgerMuted"))
            }
            ForEach(model.commodities) { commodity in
                NavigationLink {
                    CommodityDetailView(symbol: commodity.symbol, model: model, store: store, client: client)
                } label: {
                    row(commodity)
                }
                .accessibilityIdentifier("commodity.\(commodity.symbol)")
                .contextMenu { actions(commodity) }
                #if os(iOS)
                .swipeActions {
                    if commodity.isDefined {
                        Button("Remove Definition", role: .destructive) { deleteDefinition(commodity) }
                    }
                }
                #endif
            }
        }
        .ledgerGround()
        .navigationTitle("Commodities")
        .toolbar {
            ToolbarItem(placement: .primaryAction) {
                Menu {
                    Button("Define Commodity…", systemImage: "plus") { present(.define(symbol: nil)) }
                    Button("Add Price…", systemImage: "tag") { present(.addPrice(commodity: nil)) }
                } label: {
                    Label("Add", systemImage: "plus")
                }
            }
        }
        .task(id: "\(store.revision)|\(client.session.map(String.init) ?? "-")") {
            await model.load(client: client, session: client.session)
        }
        .sheet(item: $sheet) { CommoditySheetContent(sheet: $0, client: client, store: store) }
        .alert("Couldn't Change Commodity", isPresented: Binding(
            get: { actionError != nil }, set: { if !$0 { actionError = nil } }
        )) {
            Button("OK") { actionError = nil }
        } message: {
            Text(actionError ?? "")
        }
    }

    /// The list row's grammar: the symbol, then its precision (and name) in
    /// muted text; the latest price trailing in ink with its date.
    private func row(_ c: Commodity) -> some View {
        HStack(alignment: .firstTextBaseline) {
            VStack(alignment: .leading, spacing: 2) {
                Text(c.symbol).font(.body.weight(.semibold))
                Text([c.name, precisionLabel(c)].compactMap { $0 }.joined(separator: " · "))
                    .font(.footnote)
                    .foregroundStyle(Color("LedgerMuted"))
            }
            Spacer()
            if let price = model.latestPrice(of: c.symbol) {
                VStack(alignment: .trailing, spacing: 2) {
                    AmountText(amount: CommodityAmount(amount: price.price, commodity: price.currency), mutedCommodity: true)
                    Text(CivilDateText.string(price.date, style: .full))
                        .font(.footnote)
                        .foregroundStyle(Color("LedgerMuted"))
                }
            }
        }
        .accessibilityElement(children: .combine)
    }

    @ViewBuilder
    private func actions(_ c: Commodity) -> some View {
        if c.isDefined {
            Button("Edit Definition…", systemImage: "pencil") { present(.edit(c)) }
            Button("Remove Definition", systemImage: "trash", role: .destructive) { deleteDefinition(c) }
        } else {
            Button("Define…", systemImage: "plus") { present(.define(symbol: c.symbol)) }
        }
        Button("Add Price…", systemImage: "tag") { present(.addPrice(commodity: c.symbol)) }
    }

    private func present(_ kind: CommoditySheet.Kind) {
        guard let session = client.session else { return }
        sheet = CommoditySheet(kind: kind, session: session)
    }

    private func deleteDefinition(_ c: Commodity) {
        guard let session = client.session else { return }
        Task {
            do {
                try await client.deleteCommodity(symbol: c.symbol, session: session)
                store.ledgerChanged()
                await store.reload(client: client)
            } catch LdgrClientError.cancelled, LdgrClientError.vaultLocked {
            } catch {
                actionError = error.localizedDescription
            }
        }
    }
}

func precisionLabel(_ c: Commodity) -> String {
    guard c.isDefined, let p = c.decimalPlaces else { return "Shown as entered" }
    return p == 1 ? "1 decimal place" : "\(p) decimal places"
}

// MARK: - Detail

/// One commodity: its definition and its manual prices.
struct CommodityDetailView: View {
    let symbol: String
    let model: CommoditiesModel
    let store: VaultDataStore
    let client: LdgrClient

    @State private var sheet: CommoditySheet?
    @State private var actionError: String?

    private var commodity: Commodity? { model.commodity(symbol) }

    var body: some View {
        List {
            Section {
                LabeledContent("Display", value: commodity.map(precisionLabel) ?? "Shown as entered")
                if let name = commodity?.name { LabeledContent("Name", value: name) }
                if let c = commodity, c.isDefined {
                    Button("Edit Definition…") { present(.edit(c)) }
                        .foregroundStyle(Color("LedgerInk"))
                    Button("Remove Definition", role: .destructive) { deleteDefinition() }
                        .foregroundStyle(Color("EmberText"))
                } else {
                    Button("Define…") { present(.define(symbol: symbol)) }
                        .foregroundStyle(Color("LedgerInk"))
                }
            } header: {
                Text("Definition")
                    .foregroundStyle(Color("LedgerMuted"))
            } footer: {
                Text("The display precision rounds amounts on screen only; stored amounts never change.")
                    .foregroundStyle(Color("LedgerMuted"))
            }
            Section {
                let prices = model.prices(of: symbol)
                if prices.isEmpty {
                    Text("No prices").foregroundStyle(Color("LedgerMuted"))
                }
                ForEach(prices) { price in
                    Button { present(.editPrice(price)) } label: {
                        HStack {
                            Text(CivilDateText.string(price.date, style: .full))
                            Spacer()
                            AmountText(amount: CommodityAmount(amount: price.price, commodity: price.currency), mutedCommodity: true)
                        }
                        .contentShape(Rectangle())
                    }
                    .buttonStyle(.plain)
                    .accessibilityLabel("\(price.date), 1 \(symbol) = \(price.price) \(price.currency)")
                    .accessibilityHint("Edits the price")
                    .contextMenu {
                        Button("Edit…", systemImage: "pencil") { present(.editPrice(price)) }
                        Button("Delete", systemImage: "trash", role: .destructive) { delete(price) }
                    }
                    #if os(iOS)
                    .swipeActions {
                        Button("Delete", role: .destructive) { delete(price) }
                    }
                    #endif
                    .accessibilityAction(named: "Delete") { delete(price) }
                }
                Button("Add Price…", systemImage: "plus") { present(.addPrice(commodity: symbol)) }
                    .foregroundStyle(Color("LedgerInk"))
            } header: {
                Text("Prices")
                    .foregroundStyle(Color("LedgerMuted"))
            }
            if let actionError {
                EmberMessage(actionError)
            }
        }
        .ledgerGround()
        .navigationTitle(symbol)
        .sheet(item: $sheet) { CommoditySheetContent(sheet: $0, client: client, store: store) }
    }

    private func present(_ kind: CommoditySheet.Kind) {
        guard let session = client.session else { return }
        sheet = CommoditySheet(kind: kind, session: session)
    }

    private func delete(_ price: Price) {
        perform { (session: UInt64) async throws(LdgrClientError) in try await client.deletePrice(id: price.id, session: session) }
    }

    private func deleteDefinition() {
        perform { (session: UInt64) async throws(LdgrClientError) in try await client.deleteCommodity(symbol: symbol, session: session) }
    }

    private func perform(_ action: @escaping @MainActor (UInt64) async throws(LdgrClientError) -> Void) {
        guard let session = client.session else { return }
        actionError = nil
        Task {
            do {
                try await action(session)
                store.ledgerChanged()
                await store.reload(client: client)
            } catch LdgrClientError.cancelled, LdgrClientError.vaultLocked {
            } catch {
                actionError = error.localizedDescription
            }
        }
    }
}

// MARK: - Forms

/// Define a commodity, or edit its name and display precision. The symbol is
/// its identity and can't be renamed.
struct CommodityFormView: View {
    let client: LdgrClient
    let store: VaultDataStore
    let session: UInt64
    let editing: Commodity?

    @Environment(\.dismiss) private var dismiss
    @State private var symbol: String
    @State private var name: String
    @State private var places: Int
    @State private var isSaving = false
    @State private var errorMessage: String?

    init(client: LdgrClient, store: VaultDataStore, session: UInt64, editing: Commodity?, symbol: String?) {
        self.client = client
        self.store = store
        self.session = session
        self.editing = editing
        _symbol = State(initialValue: symbol ?? "")
        _name = State(initialValue: editing?.name ?? "")
        _places = State(initialValue: Int(editing?.decimalPlaces ?? 2))
    }

    private var trimmedSymbol: String { symbol.trimmingCharacters(in: .whitespaces) }

    @Environment(\.displayPrecisions) private var precisions

    var body: some View {
        NavigationStack {
            Form {
                Section {
                    TextField("Symbol", text: $symbol, prompt: Text("EUR"))
                        .autocorrectionDisabled()
                        #if os(iOS)
                        .textInputAutocapitalization(.characters)
                        #endif
                        .disabled(editing != nil)
                    TextField("Name (optional)", text: $name, prompt: Text("Euro"))
                        .autocorrectionDisabled()
                    Stepper("Decimal places: \(places)", value: $places, in: 0...28)
                } footer: {
                    Text("Amounts in \(trimmedSymbol.isEmpty ? "this commodity" : trimmedSymbol) are shown with \(places) decimal places, e.g. \(LdgrAmount.shown("1234.5", decimalPlaces: UInt32(places), format: precisions.format) ?? ""). Stored amounts never change.")
                        .foregroundStyle(Color("LedgerMuted"))
                }
                if let errorMessage {
                    EmberMessage(readableError(errorMessage))
                }
            }
            .ledgerForm()
            .navigationTitle(editing == nil ? "Define Commodity" : "Edit \(trimmedSymbol)")
            #if os(iOS)
            .navigationBarTitleDisplayMode(.inline)
            #endif
            .toolbar {
                ToolbarItem(placement: .cancellationAction) { Button("Cancel") { dismiss() } }
                ToolbarItem(placement: .confirmationAction) {
                    Button("Save") { Task { await save() } }
                        .disabled(trimmedSymbol.isEmpty || isSaving)
                        .macDefaultAction()
                }
            }
            .interactiveDismissDisabled(isSaving)
        }
    }

    private func save() async {
        isSaving = true
        defer { isSaving = false }
        errorMessage = nil
        let cleanName = name.trimmingCharacters(in: .whitespaces)
        do {
            if let editing, let version = editing.version {
                _ = try await client.updateCommodity(
                    symbol: editing.symbol, expectedVersion: version,
                    name: cleanName.isEmpty ? nil : cleanName, decimalPlaces: UInt32(places), session: session
                )
            } else {
                _ = try await client.defineCommodity(
                    symbol: trimmedSymbol, name: cleanName.isEmpty ? nil : cleanName,
                    decimalPlaces: UInt32(places), session: session
                )
            }
            store.ledgerChanged()
            await store.reload(client: client)
            dismiss()
        } catch LdgrClientError.cancelled, LdgrClientError.vaultLocked {
            errorMessage = "The vault was locked, so this wasn't saved."
        } catch LdgrClientError.conflict {
            store.ledgerChanged()
            errorMessage = editing == nil
                ? "This commodity is already defined; edit it instead."
                : "This commodity was changed elsewhere. Close the form and open it again."
        } catch {
            errorMessage = error.localizedDescription
        }
    }
}

/// Add or edit a manual price: 1 unit of a commodity costs an amount of
/// another on a date.
struct PriceFormView: View {
    let client: LdgrClient
    let store: VaultDataStore
    let session: UInt64
    let editing: Price?

    @Environment(\.dismiss) private var dismiss
    @State private var commodity: String
    @State private var currency: String
    @State private var price: String
    @State private var date: Date
    @State private var dateEdited = false
    @State private var isSaving = false
    @State private var errorMessage: String?

    init(client: LdgrClient, store: VaultDataStore, session: UInt64, editing: Price?, commodity: String?) {
        self.client = client
        self.store = store
        self.session = session
        self.editing = editing
        _commodity = State(initialValue: commodity ?? "")
        _currency = State(initialValue: editing?.currency ?? "")
        _price = State(initialValue: editing?.price ?? "")
        _date = State(initialValue: editing.flatMap { CivilDate.date(from: $0.date) } ?? Date())
    }

    private var isValid: Bool {
        !commodity.trimmingCharacters(in: .whitespaces).isEmpty
            && !currency.trimmingCharacters(in: .whitespaces).isEmpty
            && (try? LdgrAmount.normalize(price)) != nil
    }

    var body: some View {
        NavigationStack {
            Form {
                Section {
                    TextField("Commodity", text: $commodity, prompt: Text("EUR"))
                        .autocorrectionDisabled()
                        #if os(iOS)
                        .textInputAutocapitalization(.characters)
                        #endif
                    // An amount: no autocorrection, predictions or keyboard
                    // learning (N-03).
                    LabeledContent("Price") {
                        LedgerTextField(
                            placeholder: "1.0850", text: $price, kind: .amount,
                            style: .init(alignment: .trailing), accessibilityLabel: "Price"
                        )
                    }
                    TextField("In", text: $currency, prompt: Text("USD"))
                        .autocorrectionDisabled()
                        #if os(iOS)
                        .textInputAutocapitalization(.characters)
                        #endif
                    DatePicker(
                        "Date",
                        selection: Binding(get: { date }, set: { date = $0; dateEdited = true }),
                        displayedComponents: .date
                    )
                } footer: {
                    Text("1 \(commodity.isEmpty ? "unit" : commodity) = \(price.isEmpty ? "…" : price) \(currency). Use digits and “.” only; one price per pair and day.")
                        .foregroundStyle(Color("LedgerMuted"))
                }
                if let errorMessage {
                    EmberMessage(readableError(errorMessage))
                }
            }
            .ledgerForm()
            .navigationTitle(editing == nil ? "Add Price" : "Edit Price")
            #if os(iOS)
            .navigationBarTitleDisplayMode(.inline)
            #endif
            .toolbar {
                ToolbarItem(placement: .cancellationAction) { Button("Cancel") { dismiss() } }
                ToolbarItem(placement: .confirmationAction) {
                    Button("Save") { Task { await save() } }
                        .disabled(!isValid || isSaving)
                        .macDefaultAction()
                }
            }
            .interactiveDismissDisabled(isSaving)
        }
    }

    private func save() async {
        isSaving = true
        defer { isSaving = false }
        errorMessage = nil
        let symbol = commodity.trimmingCharacters(in: .whitespaces)
        let quote = currency.trimmingCharacters(in: .whitespaces)
        let civil = CivilDate.toSave(original: editing?.date, picked: date, edited: dateEdited)
        do {
            let amount = try LdgrAmount.normalize(price)
            if let editing {
                _ = try await client.updatePrice(
                    id: editing.id, expectedVersion: editing.version, commodity: symbol, currency: quote,
                    price: amount, date: civil, session: session
                )
            } else {
                _ = try await client.addPrice(
                    commodity: symbol, currency: quote, price: amount, date: civil, session: session
                )
            }
            store.ledgerChanged()
            await store.reload(client: client)
            dismiss()
        } catch LdgrClientError.cancelled, LdgrClientError.vaultLocked {
            errorMessage = "The vault was locked, so this wasn't saved."
        } catch {
            errorMessage = error.localizedDescription
        }
    }
}
