import SwiftUI
import LdgrSwift

/// Record starting balances for several accounts as one balanced transaction
/// against an equity account (R-04). All or nothing: if any line is invalid,
/// nothing is recorded.
struct OpeningBalancesView: View {
    let client: LdgrClient
    let store: VaultDataStore
    /// The session the sheet was opened in; saves never reach a later one.
    let session: UInt64

    @Environment(\.dismiss) private var dismiss
    @State private var date = Date()
    @State private var lines: [Line] = [Line()]
    @State private var equityAccountId = ""
    @State private var isSaving = false
    @State private var errorMessage: String?

    struct Line: Identifiable {
        let id = UUID()
        var accountId = ""
        var amount = ""
        var commodity = ""
        /// The commodity was filled in from the account (not typed), so it
        /// follows the account when another one is picked.
        var commodityIsDefault = true

        /// Pick an account whose default commodity is `commodity`.
        mutating func select(accountId: String, commodity defaultCommodity: String?) {
            self.accountId = accountId
            if commodityIsDefault { commodity = defaultCommodity ?? "" }
        }

        /// The user typed a commodity (clearing it returns to the default).
        mutating func typeCommodity(_ text: String) {
            commodity = text
            commodityIsDefault = text.isEmpty
        }

        /// The commodity to save: what's in the field, or the account's
        /// default when the field was cleared back to it.
        func commodityToSave(default defaultCommodity: String?) -> String? {
            let typed = commodity.trimmingCharacters(in: .whitespaces)
            if !typed.isEmpty { return typed }
            return commodityIsDefault ? defaultCommodity : nil
        }
    }

    /// Accounts that can take an opening balance: active, not equity.
    private var accounts: [Account] {
        store.activeAccounts.filter { $0.type != .equity }.sorted { $0.name < $1.name }
    }

    /// Offsets offered: active equity accounts.
    private var equityAccounts: [Account] {
        store.activeAccounts.filter { $0.type == .equity }.sorted { $0.name < $1.name }
    }

    private var isValid: Bool {
        !lines.isEmpty && lines.allSatisfy { line in
            !line.accountId.isEmpty && (try? LdgrAmount.normalize(line.amount)) != nil
        }
    }

    var body: some View {
        NavigationStack {
            Form {
                Section {
                    DatePicker("Date", selection: $date, displayedComponents: .date)
                    Picker("Offset Account", selection: $equityAccountId) {
                        Text("Equity:Opening Balances").tag("")
                        ForEach(equityAccounts) { Text($0.name).tag($0.id) }
                    }
                } footer: {
                    Text("Balances are offset against this equity account; “Equity:Opening Balances” is created if needed. If it's archived, restore it or choose another.")
                }

                Section {
                    ForEach($lines) { $line in
                        lineEditor($line)
                    }
                    .onDelete { lines.remove(atOffsets: $0) }
                    Button("Add Account", systemImage: "plus.circle") { lines.append(Line()) }
                } header: {
                    Text("Balances")
                } footer: {
                    Text("Enter what each account holds: positive for money you have (assets), negative for what you owe (liabilities, e.g. -250.00). Use digits and “.” only.")
                }

                if let errorMessage {
                    Label(errorMessage, systemImage: "exclamationmark.triangle")
                        .foregroundStyle(.red)
                }
            }
            .navigationTitle("Opening Balances")
            #if os(iOS)
            .navigationBarTitleDisplayMode(.inline)
            #endif
            .toolbar {
                ToolbarItem(placement: .cancellationAction) {
                    Button("Cancel") { dismiss() }
                }
                ToolbarItem(placement: .confirmationAction) {
                    Button("Save") { Task { await save() } }
                        .disabled(!isValid || isSaving)
                }
            }
            .interactiveDismissDisabled(isSaving)
        }
    }

    private func lineEditor(_ line: Binding<Line>) -> some View {
        VStack(spacing: 8) {
            Picker("Account", selection: Binding(
                get: { line.wrappedValue.accountId },
                set: { id in
                    line.wrappedValue.select(accountId: id, commodity: store.account(byId: id)?.commodity)
                }
            )) {
                Text("Select account…").tag("")
                ForEach(accounts) { Text($0.name).tag($0.id) }
            }
            HStack {
                TextField("Amount", text: line.amount, prompt: Text("0.00"))
                    .autocorrectionDisabled()
                    #if os(iOS)
                    .keyboardType(.numbersAndPunctuation)
                    .textInputAutocapitalization(.never)
                    #endif
                    .monospacedDigit()
                TextField("Commodity", text: Binding(
                    get: { line.wrappedValue.commodity },
                    set: { line.wrappedValue.typeCommodity($0) }
                ), prompt: Text("USD"))
                    .autocorrectionDisabled()
                    #if os(iOS)
                    .textInputAutocapitalization(.characters)
                    #endif
                    .frame(maxWidth: 90)
            }
        }
    }

    private func save() async {
        isSaving = true
        defer { isSaving = false }
        errorMessage = nil
        do {
            let balances = try lines.map { line in
                OpeningBalance(
                    accountId: line.accountId,
                    amount: try LdgrAmount.normalize(line.amount),
                    commodity: line.commodityToSave(default: store.account(byId: line.accountId)?.commodity)
                )
            }
            _ = try await client.addOpeningBalances(
                date: CivilDate.string(from: date),
                balances: balances,
                equityAccount: equityAccountId.isEmpty ? nil : equityAccountId,
                session: session
            )
            store.ledgerChanged()
            await store.reload(client: client)
            dismiss()
        } catch LdgrClientError.cancelled, LdgrClientError.vaultLocked {
            errorMessage = "The vault was locked, so nothing was recorded."
        } catch {
            errorMessage = error.localizedDescription
        }
    }
}
