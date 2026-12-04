import SwiftUI
import LdgrSwift

/// Shown when the vault folder holds something the app won't open (R-03): a
/// legacy plaintext store, missing or empty data, data without a vault, or a
/// vault this version can't read. Nothing is changed until the user
/// explicitly resets, which deletes the vault folder's contents.
struct StoreProblemView: View {
    @Bindable var appState: AppState
    let client: LdgrClient
    let state: StoreState

    @State private var confirming = false
    @State private var typed = ""
    @State private var isResetting = false
    @State private var error: String?

    private static let phrase = "DELETE"

    var body: some View {
        NavigationStack {
            Form {
                Section {
                    VStack(alignment: .leading, spacing: 12) {
                        Label(title, systemImage: "exclamationmark.triangle.fill")
                            .font(.title3.weight(.semibold))
                            .foregroundStyle(.orange)
                        Text(explanation)
                        Text("ldgr hasn't changed anything. Alpha vaults can't be recovered or upgraded, so the only way forward is to reset and start a new vault (or restore a backup later).")
                            .foregroundStyle(.secondary)
                            .font(.subheadline)
                    }
                    .padding(.vertical, 4)
                }

                Section {
                    if confirming {
                        TextField("Type \(Self.phrase) to confirm", text: $typed)
                            .autocorrectionDisabled()
                            #if os(iOS)
                            .textInputAutocapitalization(.characters)
                            #endif
                        Button("Delete Vault Data", role: .destructive) {
                            Task { await reset() }
                        }
                        .disabled(typed != Self.phrase || isResetting)
                        Button("Cancel") {
                            confirming = false
                            typed = ""
                        }
                    } else {
                        Button("Reset…", role: .destructive) { confirming = true }
                    }
                } footer: {
                    Text("Reset permanently deletes everything in this app's vault folder, including any old unencrypted copy.")
                }

                if let error {
                    Label(error, systemImage: "xmark.octagon").foregroundStyle(.red)
                }
            }
            .navigationTitle("Vault Can't Be Opened")
            #if os(iOS)
            .navigationBarTitleDisplayMode(.inline)
            #endif
        }
    }

    private var title: String {
        switch state {
        case .legacyPlaintext: return "Unencrypted data from an earlier build"
        case .missingStore: return "The vault's data is missing or damaged"
        case .orphanStore: return "Data without a vault"
        case .unsupported: return "This vault can't be read"
        case .empty, .vault: return "The vault can't be opened"
        }
    }

    private var explanation: String {
        switch state {
        case .legacyPlaintext:
            return "This folder contains an unencrypted ledger written by an earlier build of ldgr. This version only opens encrypted vaults."
        case .missingStore:
            return "The vault header is here but its encrypted data is missing, empty or doesn't match it, so there is nothing to unlock."
        case .orphanStore:
            return "There is ledger data here but no vault header, so it can't be decrypted."
        case .unsupported:
            return "The vault header is damaged or was written by a different version of ldgr."
        case .empty, .vault:
            return "The vault folder is in an unexpected state."
        }
    }

    private func reset() async {
        isResetting = true
        defer { isResetting = false }
        error = nil
        do {
            let after = try await client.resetVault()
            try? KeychainManager.deleteSessionKey()
            typed = ""
            confirming = false
            appState.apply(after)
            if after != .empty {
                error = "Some files couldn't be deleted. Try again."
            }
        } catch {
            self.error = error.localizedDescription
        }
    }
}
