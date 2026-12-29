import SwiftUI
import LdgrSwift

/// Settings › Security › New Recovery Code… (spec 003 `contracts/vault-ui.md`):
/// the current password, then the new code shown once and typed back as when
/// creating a vault, then what a new code does and doesn't change. Nothing is
/// written until the code is typed back; cancelling or locking discards it.
struct NewRecoveryCodeFlow: View {
    @Bindable var appState: AppState
    let client: LdgrClient
    let onClose: () -> Void

    private enum Step {
        case password
        case code(PendingCode)
        case done
    }

    @Environment(\.dismiss) private var dismiss
    @State private var step = Step.password
    @State private var current = ""
    @State private var isWorking = false
    @State private var error: String?

    var body: some View {
        Group {
            switch step {
            case .password: passwordStep
            case .code(let pending):
                RecoveryCodeView(
                    recoveryCode: pending.recoveryCode,
                    confirmTitle: "Save New Code",
                    confirmingTitle: "Saving…",
                    onConfirm: { entry in await confirm(pending, entry: entry) },
                    onCancel: { cancel() }
                )
            case .done: doneStep
            }
        }
        .interactiveDismissDisabled()
        .onChange(of: appState.lockEpoch) {
            current = ""
            close()
        }
    }

    private var passwordStep: some View {
        NavigationStack {
            Form {
                Section {
                    Text("Enter your master password to make a new recovery code.")
                }
                Section {
                    SecureField("Current password", text: $current)
                        .textContentType(.password)
                        .accessibilityIdentifier("newCode.current")
                        .onSubmit { Task { await begin() } }
                    if let error {
                        Label(error, systemImage: "exclamationmark.triangle").foregroundStyle(.red)
                    }
                }
                Section {
                    Button {
                        Task { await begin() }
                    } label: {
                        HStack {
                            Spacer()
                            if isWorking {
                                ProgressView().padding(.trailing, 4)
                                Text("Checking…")
                            } else {
                                Text("Continue")
                            }
                            Spacer()
                        }
                    }
                    .disabled(current.isEmpty || isWorking)
                    .accessibilityIdentifier("newCode.continue")
                }
            }
            .navigationTitle("New Recovery Code")
            #if os(iOS)
            .navigationBarTitleDisplayMode(.inline)
            #endif
            .toolbar {
                ToolbarItem(placement: .cancellationAction) {
                    Button("Cancel") { cancel() }
                        .disabled(isWorking)
                }
            }
        }
    }

    private var doneStep: some View {
        NavigationStack {
            Form {
                Section {
                    VStack(alignment: .leading, spacing: 8) {
                        Text("New recovery code saved.").font(.headline)
                        Text("Your old code no longer opens this vault, but someone who saw it could still open an older copy of it. A new code doesn't change the vault's key.")
                    }
                    .accessibilityElement(children: .combine)
                    .accessibilityIdentifier("newCode.saved")
                }
            }
            .navigationTitle("New Recovery Code")
            #if os(iOS)
            .navigationBarTitleDisplayMode(.inline)
            #endif
            .toolbar {
                ToolbarItem(placement: .confirmationAction) {
                    Button("Done") { close() }
                        .accessibilityIdentifier("newCode.done")
                }
            }
        }
    }

    private func begin() async {
        guard !isWorking, !current.isEmpty else { return }
        let generation = client.lockGeneration
        let epoch = appState.lockEpoch
        isWorking = true
        defer { isWorking = false }
        error = nil
        do {
            let pending = try await client.beginNewRecoveryCode(currentPassword: current, generation: generation)
            current = ""
            // Never show a code after the app locked meanwhile.
            guard appState.lockEpoch == epoch else {
                await client.cancelNewRecoveryCode()
                return
            }
            step = .code(pending)
        } catch .invalidPassword {
            current = ""
            error = "That password doesn't open this vault."
        } catch .cancelled, .vaultLocked {
            current = ""
        } catch {
            self.error = error.localizedDescription
        }
    }

    /// Returns an error message to show, or `nil` once the code is saved.
    private func confirm(_ pending: PendingCode, entry: String) async -> String? {
        let epoch = appState.lockEpoch
        do {
            let remembered = try await client.confirmNewRecoveryCode(pending, recoveryCode: entry)
            if appState.lockEpoch == epoch {
                appState.saveRemembered(remembered)
                step = .done
            }
            return nil
        } catch {
            switch error {
            case .cancelled, .vaultLocked:
                close()
                return nil
            default:
                return recoveryCodeMessage(error)
            }
        }
    }

    private func cancel() {
        Task { await client.cancelNewRecoveryCode() }
        current = ""
        close()
    }

    private func close() {
        onClose()
        dismiss()
    }
}
