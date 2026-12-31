import SwiftUI
import LdgrSwift

/// A new master password (spec 003, `contracts/vault-ui.md`), checked against
/// the policy in Rust as it's typed.
///
/// - `afterRecovery`: the only screen after a recovery-code unlock. The ledger
///   stays closed until the password is saved; locking returns to Unlock with
///   the old password still valid (FR-012).
/// - `change`: Settings › Security › Change Master Password…, with the
///   current password. Only the password changes: the recovery code and
///   device unlock keep working.
struct NewPasswordView: View {
    enum Mode { case afterRecovery, change }

    @Bindable var appState: AppState
    let client: LdgrClient
    let mode: Mode
    /// `change`: close the sheet.
    var onClose: () -> Void = {}

    @Environment(\.dismiss) private var dismiss
    @State private var current = ""
    @State private var password = ""
    @State private var confirmPassword = ""
    @State private var vaultName = ""
    @State private var check: PassphraseCheck?
    @State private var isSaving = false
    @State private var error: String?
    @State private var changed = false

    /// Compared as Swift strings (canonical equivalence): the shared format
    /// hashes the NFC form, so two canonically equivalent strings are the same
    /// password.
    private var passwordsMatch: Bool {
        !password.isEmpty && password == confirmPassword
    }

    private var canSave: Bool {
        (mode == .afterRecovery || !current.isEmpty) && check?.isAcceptable == true && passwordsMatch && !isSaving
    }

    private var ids: (new: String, confirm: String, save: String) {
        switch mode {
        case .afterRecovery: ("newPassword.password", "newPassword.confirm", "newPassword.save")
        case .change: ("changePassword.new", "changePassword.confirm", "changePassword.save")
        }
    }

    var body: some View {
        NavigationStack {
            Group {
                switch mode {
                case .afterRecovery: nightBody
                case .change: dayBody
                }
            }
            .navigationTitle(mode == .afterRecovery ? "" : "Change Master Password")
            #if os(iOS)
            .navigationBarTitleDisplayMode(.inline)
            #endif
            .toolbar { toolbar }
            .task(id: "\(password)\u{0}\(vaultName)") {
                guard !password.isEmpty else { return check = nil }
                try? await Task.sleep(for: .milliseconds(150))
                if Task.isCancelled { return }
                let (pw, name) = (password, vaultName)
                let result = await Task.detached { LdgrPassphrase.check(pw, vaultName: name) }.value
                if !Task.isCancelled { check = result }
            }
            .task {
                vaultName = (try? await client.vaultName()) ?? ""
            }
        }
        .interactiveDismissDisabled(isSaving || mode == .afterRecovery)
    }

    /// After a recovery-code unlock the ledger is still closed: the night
    /// concourse, like Unlock and vault creation (spec 005 D1).
    private var nightBody: some View {
        NightConcourse(
            title: "New Master Password",
            subtitle: "Your recovery code opened the vault. Choose a new master password to continue."
        ) {
            VStack(spacing: 8) {
                SecureField("Master password", text: $password, prompt: lockPrompt("Master password"))
                    .textContentType(.newPassword)
                    .accessibilityIdentifier(ids.new)
                    .lockField()
                SecureField("Confirm password", text: $confirmPassword, prompt: lockPrompt("Confirm password"))
                    .textContentType(.newPassword)
                    .accessibilityIdentifier(ids.confirm)
                    .lockField()
                if let check, !password.isEmpty {
                    StrengthMeter(check: check, style: .night)
                        .padding(.top, 2)
                }
                if !confirmPassword.isEmpty && !passwordsMatch {
                    EmberMessage("Passwords don't match", style: .night, font: .footnote)
                }
                Text("At least 12 characters and hard to guess. Until you save, your old password still opens the vault. Your recovery code doesn't change.")
                    .font(.footnote)
                    .foregroundStyle(Color("LedgerBoardSecondary"))
                    .fixedSize(horizontal: false, vertical: true)
                    .frame(maxWidth: .infinity, alignment: .leading)
            }
            .padding(.top, 32)

            saveButton
                .buttonStyle(PaperButtonStyle())
                .padding(.top, 24)

            if let error {
                EmberMessage(error, style: .night)
                    .padding(.top, 14)
            }
        }
    }

    /// Settings › Security › Change Master Password…, inside the open vault.
    private var dayBody: some View {
        Form {
            if changed {
                Section {
                    Label("Master password changed.", systemImage: "checkmark.circle")
                        .font(.body.weight(.semibold))
                        .foregroundStyle(Color("LedgerInk"))
                }
            } else {
                Section {
                    SecureField("Current password", text: $current)
                        .textContentType(.password)
                        .accessibilityIdentifier("changePassword.current")
                    SecureField("New password", text: $password)
                        .textContentType(.newPassword)
                        .accessibilityIdentifier(ids.new)
                    SecureField("Confirm password", text: $confirmPassword)
                        .textContentType(.newPassword)
                        .accessibilityIdentifier(ids.confirm)
                    if let check, !password.isEmpty {
                        StrengthMeter(check: check)
                    }
                    if !confirmPassword.isEmpty && !passwordsMatch {
                        EmberMessage("Passwords don't match", font: .footnote)
                    }
                } footer: {
                    Text("At least 12 characters and hard to guess. Your recovery code doesn't change, and device unlock keeps working.")
                        .foregroundStyle(Color("LedgerMuted"))
                }
                #if os(iOS)
                Section {
                    saveButton
                        .buttonStyle(ProminentFormButtonStyle())
                        .prominentFormRow()
                }
                #endif
                if let error {
                    Section {
                        EmberMessage(error)
                    }
                }
            }
        }
        .ledgerForm()
        .macSheetSize(minHeight: 320)
    }

    private var saveButton: some View {
        Button {
            Task { await save() }
        } label: {
            PrimaryActionLabel(
                title: mode == .afterRecovery ? "Save and Continue" : "Save",
                busyTitle: "Saving…", isBusy: isSaving
            )
        }
        .disabled(!canSave)
        .accessibilityIdentifier(ids.save)
    }

    @ToolbarContentBuilder
    private var toolbar: some ToolbarContent {
        switch mode {
        case .afterRecovery:
            ToolbarItem(placement: .cancellationAction) {
                Button("Lock") { appState.lock(client: client) }
                    .disabled(isSaving)
            }
        case .change:
            if changed {
                ToolbarItem(placement: .confirmationAction) {
                    Button("Done") { close() }
                        .macDefaultAction()
                }
            } else {
                ToolbarItem(placement: .cancellationAction) {
                    Button("Cancel") { close() }
                        .disabled(isSaving)
                }
                #if os(macOS)
                ToolbarItem(placement: .confirmationAction) {
                    saveButton.ledgerDefaultAction()
                }
                #endif
            }
        }
    }

    private func close() {
        onClose()
        dismiss()
    }

    private func save() async {
        let epoch = appState.lockEpoch
        isSaving = true
        defer { isSaving = false }
        error = nil
        do {
            let remembered = switch mode {
            case .afterRecovery: try await client.setPasswordAfterRecovery(password)
            case .change: try await client.changePassword(current: current, new: password)
            }
            guard appState.lockEpoch == epoch else { return }
            appState.saveRemembered(remembered)
            current = ""
            password = ""
            confirmPassword = ""
            switch mode {
            case .afterRecovery:
                if client.isUnlocked { appState.transitionToUnlocked() }
            case .change:
                changed = true
            }
        } catch LdgrClientError.invalidPassword {
            current = ""
            error = "That password doesn't open this vault."
        } catch LdgrClientError.cancelled, LdgrClientError.vaultLocked {
            return
        } catch {
            self.error = error.localizedDescription
        }
    }
}
