import SwiftUI
import LdgrSwift

/// "Use Recovery Code" (spec 003 `contracts/vault-ui.md` Recovery): the code
/// opens the vault, then only the new-password screen shows until a new
/// master password is saved. Shown as a sheet over Unlock; `onFinish` closes
/// it, and the unlock screen finishes the unlock (or shows the store problem)
/// once it's gone, so the screen under the sheet never changes while it's up.
struct RecoveryUnlockView: View {
    enum Outcome {
        case unlocked(Unlocked, epoch: UInt64)
        case problem(LdgrClientError)
    }

    @Bindable var appState: AppState
    let client: LdgrClient
    let onFinish: (Outcome) -> Void

    @Environment(\.dismiss) private var dismiss
    @State private var code = ""
    @State private var isUnlocking = false
    @State private var error: String?
    @State private var askRepair = false

    var body: some View {
        NavigationStack {
            Form {
                Section {
                    Text("Type the recovery code you wrote down when you created this vault.")
                }
                Section {
                    // Secure entry: no autocorrection, suggestions or keyboard learning.
                    SecureField("Recovery code", text: $code)
                        .font(.system(.body, design: .monospaced))
                        .autocorrectionDisabled()
                        #if os(iOS)
                        .textInputAutocapitalization(.never)
                        .keyboardType(.asciiCapable)
                        #endif
                        .privacySensitive()
                        .accessibilityIdentifier("recovery.unlockEntry")
                        .onSubmit { Task { await unlock() } }
                    if let error {
                        Label(error, systemImage: "exclamationmark.triangle")
                            .foregroundStyle(.red)
                            // One element whose label is the message: otherwise the icon is its own
                            // element with the label "Warning", and VoiceOver or a query can land on it.
                            .accessibilityElement(children: .ignore)
                            .accessibilityLabel(error)
                            .accessibilityIdentifier("recovery.unlockError")
                    }
                }
                Section {
                    Button {
                        Task { await unlock() }
                    } label: {
                        HStack {
                            Spacer()
                            if isUnlocking {
                                ProgressView().padding(.trailing, 4)
                                Text("Opening…")
                            } else {
                                Text("Open Vault")
                            }
                            Spacer()
                        }
                    }
                    .disabled(code.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty || isUnlocking)
                    .accessibilityIdentifier("recovery.unlock")
                }
            }
            .navigationTitle("Recovery Code")
            #if os(iOS)
            .navigationBarTitleDisplayMode(.inline)
            #endif
            .toolbar {
                ToolbarItem(placement: .cancellationAction) {
                    Button("Cancel") {
                        code = ""
                        dismiss()
                    }
                    .disabled(isUnlocking)
                }
            }
            .alert("Repair and Open?", isPresented: $askRepair) {
                Button("Repair") { Task { await unlock(allowRepair: true) } }
                    .accessibilityIdentifier("unlock.repair")
                Button("Cancel", role: .cancel) { code = "" }
            } message: {
                Text("ldgr stopped while saving last time. It can finish repairing the vault before opening it.")
            }
            .onChange(of: appState.lockEpoch) {
                code = ""
                dismiss()
            }
        }
        .interactiveDismissDisabled(isUnlocking)
    }

    private func unlock(allowRepair: Bool = false) async {
        guard !isUnlocking else { return }
        let attempt = (epoch: appState.lockEpoch, generation: client.lockGeneration)
        isUnlocking = true
        defer { isUnlocking = false }
        error = nil
        do {
            let unlocked = try await client.unlock(
                recoveryCode: code, remembered: await appState.rememberedForUnlock(client: client),
                allowRepair: allowRepair, generation: attempt.generation
            )
            code = ""
            guard appState.lockEpoch == attempt.epoch else { return }
            onFinish(.unlocked(unlocked, epoch: attempt.epoch))
        } catch .storeNeedsRepair where !allowRepair {
            askRepair = true
        } catch .cancelled, .vaultLocked {
            code = ""
        } catch {
            if let message = AppState.message(for: error) {
                self.error = message
            } else {
                code = ""
                onFinish(.problem(error))
            }
        }
    }
}
