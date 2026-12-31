import SwiftUI
import LdgrSwift

/// Shown when the vault folder holds something the app won't open (R-03, spec
/// 003 `contracts/vault-ui.md` Store problem): an earlier build's vault,
/// damaged or mismatched data, missing data, data without a key file, a vault
/// from a newer ldgr, or a build that can't open encrypted data safely.
/// Nothing is changed until the user explicitly resets, which deletes the
/// vault folder's contents and every ldgr Keychain item. Updating or
/// reinstalling ldgr is the answer for the last two, so they offer no reset.
struct StoreProblemView: View {
    @Bindable var appState: AppState
    let client: LdgrClient
    let problem: StoreProblem

    @State private var confirming = false
    @State private var typed = ""
    @State private var isResetting = false
    @State private var error: String?

    private static let phrase = "RESET"

    var body: some View {
        NavigationStack {
            Form {
                Section {
                    VStack(alignment: .leading, spacing: 12) {
                        EmberMessage(message, font: .body)
                            .accessibilityIdentifier("storeProblem.message")
                        if let detail {
                            Text(detail)
                                .foregroundStyle(Color("LedgerMuted"))
                                .font(.subheadline)
                        }
                    }
                    .padding(.vertical, 4)
                }

                if problem.allowsReset {
                    Section {
                        if confirming {
                            TextField("Type \(Self.phrase) to confirm", text: $typed)
                                .autocorrectionDisabled()
                                #if os(iOS)
                                .textInputAutocapitalization(.characters)
                                #endif
                                .accessibilityIdentifier("storeProblem.confirmReset")
                            Button("Delete Vault Data", role: .destructive) {
                                Task { await reset() }
                            }
                            .foregroundStyle(Color("EmberText"))
                            .disabled(typed != Self.phrase || isResetting)
                            .accessibilityIdentifier("storeProblem.delete")
                            Button("Cancel") {
                                confirming = false
                                typed = ""
                            }
                            .foregroundStyle(Color("LedgerInk"))
                        } else {
                            Button("Reset…", role: .destructive) { confirming = true }
                                .foregroundStyle(Color("EmberText"))
                                .accessibilityIdentifier("storeProblem.reset")
                        }
                    } footer: {
                        Text("Reset permanently deletes everything in this app's vault folder. Type \(Self.phrase) to confirm.")
                            .foregroundStyle(Color("LedgerMuted"))
                    }
                }

                if let error {
                    Section {
                        EmberMessage(error, systemImage: "xmark.octagon")
                    }
                }
            }
            .ledgerForm()
            #if os(macOS)
            // A column of cards in the window, not controls floating in it.
            .frame(maxWidth: 520)
            .frame(maxWidth: .infinity)
            .background(Color("LedgerGround"))
            #endif
            .navigationTitle("Vault Can't Be Opened")
            #if os(iOS)
            .navigationBarTitleDisplayMode(.inline)
            #endif
        }
    }

    private var message: String {
        switch problem {
        case .earlierBuild:
            "This vault was made by an earlier test build of ldgr and can't be opened. ldgr hasn't changed it."
        case .damaged:
            "The vault's data looks damaged. ldgr hasn't changed it."
        case .mismatch:
            "The vault's data doesn't belong to its key file. ldgr hasn't changed it."
        case .missingStore:
            "The vault header is here but its encrypted data is missing, empty or doesn't match it, so there is nothing to unlock."
        case .orphanStore:
            "There is ledger data here but no vault header, so it can't be decrypted."
        case .tooNew:
            "This vault was made by a newer version of ldgr. Update ldgr to open it."
        case .unsafe:
            "This build of ldgr can't open encrypted data safely. Install ldgr again."
        }
    }

    /// The cases kept from before spec 003 keep their second paragraph.
    private var detail: String? {
        switch problem {
        case .missingStore, .orphanStore:
            "ldgr hasn't changed anything. Alpha vaults can't be recovered or upgraded, so the only way forward is to reset and start a new vault (or restore a backup later)."
        default: nil
        }
    }

    private func reset() async {
        isResetting = true
        defer { isResetting = false }
        error = nil
        do {
            let after = try await client.resetVault()
            typed = ""
            confirming = false
            do {
                try appState.didReset()
            } catch {
                self.error = "The vault was deleted, but its Keychain items couldn't be removed: \(error.localizedDescription)"
            }
            appState.apply(after)
            if after != .empty {
                self.error = "Some files couldn't be deleted. Try again."
            }
        } catch {
            self.error = error.localizedDescription
        }
    }
}
