import SwiftUI
import LdgrSwift

/// Create an account, or rename one (R-04). The vault enforces the naming
/// rules (the name starts with its type's root, hledger-safe segments, no
/// duplicate ignoring case) and its message is shown as is.
struct AccountFormView: View {
    enum Mode {
        case create
        case rename(id: String, name: String)
    }

    let client: LdgrClient
    let store: VaultDataStore
    let mode: Mode
    /// The session the sheet was opened in; saves never reach a later one.
    let session: UInt64

    @Environment(\.dismiss) private var dismiss
    @State private var didAppear = false
    @State private var type: AccountKind = .asset
    @State private var name = ""
    @State private var commodity = ""
    @State private var isSaving = false
    @State private var errorMessage: String?

    private var isRename: Bool {
        if case .rename = mode { return true }
        return false
    }

    private var trimmedName: String { name.trimmingCharacters(in: .whitespaces) }

    var body: some View {
        NavigationStack {
            Form {
                if !isRename {
                    Picker("Type", selection: $type) {
                        ForEach(AccountKind.allCases, id: \.self) { kind in
                            Text(kind.root).tag(kind)
                        }
                    }
                    .onChange(of: type) { old, new in
                        // Keep the name's root in step with the type.
                        if name.isEmpty || name == "\(old.root):" { name = "\(new.root):" }
                    }
                }
                Section {
                    LabeledContent("Name") {
                        TextField("Name", text: $name, prompt: Text("\(type.root):Bank:Checking"))
                            .autocorrectionDisabled()
                            #if os(iOS)
                            .textInputAutocapitalization(.never)
                            #endif
                            .multilineTextAlignment(.trailing)
                            .labelsHidden()
                            .accessibilityIdentifier("accountForm.name")
                    }
                    if !isRename {
                        LabeledContent("Commodity (optional)") {
                            LedgerTextField(
                                placeholder: "USD", text: $commodity, kind: .code,
                                style: .init(alignment: .trailing), accessibilityLabel: "Commodity (optional)"
                            )
                        }
                    }
                } footer: {
                    Text("Use “:” between levels, e.g. \(type.root):Bank:Checking. Renaming keeps the account's history; sub-accounts keep their own names.")
                        .foregroundStyle(Color("LedgerMuted"))
                }
                if let errorMessage {
                    Section {
                        EmberMessage(readableError(errorMessage))
                    }
                }
            }
            .ledgerForm()
            .navigationTitle(isRename ? "Rename Account" : "New Account")
            #if os(iOS)
            .navigationBarTitleDisplayMode(.inline)
            #endif
            .toolbar {
                ToolbarItem(placement: .cancellationAction) {
                    Button("Cancel") { dismiss() }
                }
                ToolbarItem(placement: .confirmationAction) {
                    Button(isRename ? "Rename" : "Add") { Task { await save() } }
                        .disabled(trimmedName.isEmpty || isSaving)
                        .macDefaultAction()
                        .accessibilityIdentifier("accountForm.save")
                }
            }
            .onAppear {
                guard !didAppear else { return }
                didAppear = true
                switch mode {
                case .create: name = "\(type.root):"
                case .rename(_, let current): name = current
                }
            }
            .interactiveDismissDisabled(isSaving)
        }
        .macSheetSize(minHeight: 260)
    }

    private func save() async {
        isSaving = true
        defer { isSaving = false }
        errorMessage = nil
        do {
            switch mode {
            case .create:
                let symbol = commodity.trimmingCharacters(in: .whitespaces)
                _ = try await client.addAccount(
                    name: trimmedName, type: type,
                    commodity: symbol.isEmpty ? nil : symbol, session: session
                )
            case .rename(let id, _):
                try await client.renameAccount(id: id, to: trimmedName, session: session)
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

extension AccountKind {
    /// The name root an account of this type must start with.
    var root: String {
        switch self {
        case .asset: return "Assets"
        case .liability: return "Liabilities"
        case .equity: return "Equity"
        case .income: return "Income"
        case .expense: return "Expenses"
        }
    }
}
