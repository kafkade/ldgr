import SwiftUI
import LdgrSwift

/// Vault creation (R-01): name and master password (strength checked in
/// Rust), then the recovery code — shown once, written down, and confirmed by
/// typing it back before anything is saved.
struct VaultSetupView: View {
    @Bindable var appState: AppState
    let client: LdgrClient

    @State private var vaultName = ""
    @State private var password = ""
    @State private var confirmPassword = ""
    @State private var check: PassphraseCheck?
    @State private var isCreating = false
    @State private var pending: PendingVault?
    @State private var error: String?

    /// Compared as Swift strings (canonical equivalence): the shared format
    /// hashes the NFC form, so two canonically equivalent strings are the same
    /// password.
    private var passwordsMatch: Bool {
        !password.isEmpty && password == confirmPassword
    }

    private var canCreate: Bool {
        !vaultName.trimmingCharacters(in: .whitespaces).isEmpty
            && check?.isAcceptable == true
            && passwordsMatch
            && !isCreating
    }

    /// Before the vault exists: the night concourse, like Unlock (spec 005 D1).
    var body: some View {
        NavigationStack {
            NightConcourse(
                title: "Create Your Vault",
                subtitle: "Your ledger is encrypted on this device. Only your master password or recovery code can open it — nobody can reset them for you."
            ) {
                VStack(spacing: 8) {
                    NightLabel("Vault Name")
                    TextField("Vault name", text: $vaultName, prompt: lockPrompt("e.g. Personal Finances"))
                        .autocorrectionDisabled()
                        .accessibilityIdentifier("setup.name")
                        .lockField()

                    NightLabel("Master Password")
                        .padding(.top, 12)
                    SecureField("Master password", text: $password, prompt: lockPrompt("Master password"))
                        .textContentType(.newPassword)
                        .accessibilityIdentifier("setup.password")
                        .lockField()
                    SecureField("Confirm password", text: $confirmPassword, prompt: lockPrompt("Confirm password"))
                        .textContentType(.newPassword)
                        .accessibilityIdentifier("setup.confirm")
                        .lockField()
                    if let check, !password.isEmpty {
                        StrengthMeter(check: check, style: .night)
                            .padding(.top, 2)
                    }
                    if !confirmPassword.isEmpty && !passwordsMatch {
                        EmberMessage("Passwords don't match", style: .night, font: .footnote)
                            .accessibilityIdentifier("setup.mismatch")
                    }
                    Text("At least 12 characters and hard to guess. A few unrelated words work well.")
                        .font(.footnote)
                        .foregroundStyle(Color("LedgerBoardSecondary"))
                        .fixedSize(horizontal: false, vertical: true)
                        .frame(maxWidth: .infinity, alignment: .leading)
                }
                .padding(.top, 32)

                Button {
                    Task { await begin() }
                } label: {
                    PrimaryActionLabel(title: "Continue", busyTitle: "Preparing…", isBusy: isCreating)
                }
                .buttonStyle(PaperButtonStyle())
                .disabled(!canCreate)
                .accessibilityIdentifier("setup.continue")
                .padding(.top, 24)

                if let error {
                    EmberMessage(error, style: .night)
                        .padding(.top, 14)
                }
            }
            .task(id: "\(password)\u{0}\(vaultName)") {
                // Strength is computed in Rust, off the main actor.
                guard !password.isEmpty else { return check = nil }
                try? await Task.sleep(for: .milliseconds(150))
                if Task.isCancelled { return }
                let (pw, name) = (password, vaultName)
                let result = await Task.detached { LdgrPassphrase.check(pw, vaultName: name) }.value
                if !Task.isCancelled { check = result }
            }
            .onChange(of: appState.lockEpoch) {
                // Leaving the app discards a vault being created and what was
                // typed.
                password = ""
                confirmPassword = ""
                check = nil
                if pending != nil {
                    pending = nil
                    error = "Setup was interrupted when you left the app, so nothing was saved. Start again."
                }
            }
            .sheet(item: $pending) { pending in
                RecoveryCodeView(
                    recoveryCode: pending.recoveryCode,
                    onConfirm: { entry in await confirm(pending, entry: entry) },
                    onCancel: { cancel() }
                )
                .interactiveDismissDisabled()
            }
        }
    }

    private func begin() async {
        let epoch = appState.lockEpoch
        isCreating = true
        defer { isCreating = false }
        error = nil
        do {
            let name = vaultName.trimmingCharacters(in: .whitespaces)
            #if DEBUG
            let started = try await UITestHooks.timed(.beginCreation) {
                try await client.beginVaultCreation(password: password, name: name)
            }
            #else
            let started = try await client.beginVaultCreation(password: password, name: name)
            #endif
            // The app left the foreground meanwhile: never show this code.
            guard appState.lockEpoch == epoch else {
                client.cancelVaultCreation()
                return
            }
            pending = started
            // The keys are derived; the password isn't needed on screen.
            password = ""
            confirmPassword = ""
            check = nil
        } catch {
            self.error = error.localizedDescription
        }
    }

    /// Returns an error message to show, or `nil` once the vault exists.
    private func confirm(_ pending: PendingVault, entry: String) async -> String? {
        let epoch = appState.lockEpoch
        let unlocked: Unlocked
        do {
            #if DEBUG
            unlocked = try await UITestHooks.timed(.confirmCreation) { () async throws(LdgrClientError) in
                try await client.confirmVaultCreation(pending, recoveryCode: entry)
            }
            #else
            unlocked = try await client.confirmVaultCreation(pending, recoveryCode: entry)
            #endif
        } catch {
            switch error {
            case .cancelled, .vaultLocked:
                self.pending = nil
                self.error = "Setup was interrupted, so nothing was saved. Start again."
                return nil
            default:
                return recoveryCodeMessage(error)
            }
        }
        self.pending = nil
        // The vault exists. Save its remembered revision and set up device
        // unlock now that its key has opened it, unless a lock happened
        // meanwhile; then it's complete, but locked.
        if await !appState.completeUnlock(unlocked, client: client, epoch: epoch, storeVaultKey: true) {
            appState.apply(.vault)
        }
        return nil
    }

    private func cancel() {
        client.cancelVaultCreation()
        pending = nil
    }
}

extension PendingVault: Identifiable {
    public var id: UInt64 { attempt }
}
