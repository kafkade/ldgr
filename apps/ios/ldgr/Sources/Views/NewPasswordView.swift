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
            Form {
                if changed {
                    Section {
                        Label("Master password changed.", systemImage: "checkmark.circle")
                    }
                } else {
                    fields
                }
            }
            .navigationTitle(mode == .afterRecovery ? "New Master Password" : "Change Master Password")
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

    @ViewBuilder
    private var fields: some View {
        if mode == .afterRecovery {
            Section {
                Text("Your recovery code opened the vault. Choose a new master password to continue.")
            }
        }
        Section {
            if mode == .change {
                SecureField("Current password", text: $current)
                    .textContentType(.password)
                    .accessibilityIdentifier("changePassword.current")
            }
            SecureField(mode == .change ? "New password" : "Master password", text: $password)
                .textContentType(.newPassword)
                .accessibilityIdentifier(ids.new)
            SecureField("Confirm password", text: $confirmPassword)
                .textContentType(.newPassword)
                .accessibilityIdentifier(ids.confirm)
            if let check, !password.isEmpty {
                StrengthView(check: check)
            }
            if !confirmPassword.isEmpty && !passwordsMatch {
                Label("Passwords don't match", systemImage: "xmark.circle")
                    .foregroundStyle(.red)
                    .font(.caption)
            }
        } footer: {
            Text(mode == .afterRecovery
                 ? "At least 12 characters and hard to guess. Until you save, your old password still opens the vault. Your recovery code doesn't change."
                 : "At least 12 characters and hard to guess. Your recovery code doesn't change, and device unlock keeps working.")
        }
        Section {
            Button {
                Task { await save() }
            } label: {
                HStack {
                    Spacer()
                    if isSaving {
                        ProgressView().padding(.trailing, 4)
                        Text("Saving…")
                    } else {
                        Text(mode == .afterRecovery ? "Save and Continue" : "Save")
                    }
                    Spacer()
                }
            }
            .disabled(!canSave)
            .accessibilityIdentifier(ids.save)
        }
        if let error {
            Label(error, systemImage: "exclamationmark.triangle").foregroundStyle(.red)
        }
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
                }
            } else {
                ToolbarItem(placement: .cancellationAction) {
                    Button("Cancel") { close() }
                        .disabled(isSaving)
                }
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
