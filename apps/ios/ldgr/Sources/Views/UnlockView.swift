import SwiftUI
import LdgrSwift

/// Unlock screen: the master password, device unlock when it's on, and "Use
/// Recovery Code" (spec 003 `contracts/vault-ui.md`).
struct UnlockView: View {
    @Bindable var appState: AppState
    let client: LdgrClient

    /// Which unlock asked to repair the vault before opening.
    private enum RepairFor { case password, deviceUnlock }

    @State private var password = ""
    @State private var isUnlocking = false
    @State private var showBiometricError = false
    @State private var biometricErrorMessage = ""
    @State private var unlockError: String?
    @State private var repairFor: RepairFor?
    @State private var showRecovery = false
    /// A recovery-code unlock's outcome, handled after its sheet is dismissed.
    @State private var recovery: RecoveryUnlockView.Outcome?

    private var canUnlock: Bool {
        !password.isEmpty && !isUnlocking
    }

    @ScaledMetric(relativeTo: .largeTitle) private var wordmarkHeight: CGFloat = 40
    @ScaledMetric(relativeTo: .largeTitle) private var glyphWidth: CGFloat = 84
    /// The visible height, so the content centres when it fits and scrolls
    /// when large text makes it taller.
    @State private var minHeight: CGFloat = 0

    /// The lock screen is the night concourse: the navy ground with paper type,
    /// the glyph and wordmark, and nothing from the ledger (DESIGN.md).
    var body: some View {
        NavigationStack {
            ScrollView {
                VStack(spacing: 0) {
                    BrandGlyph()
                        .frame(width: glyphWidth)
                    Image("Wordmark")
                        .renderingMode(.template)
                        .resizable()
                        .scaledToFit()
                        .frame(height: wordmarkHeight)
                        .foregroundStyle(Color("LedgerPaper"))
                        .padding(.top, 22)
                        .accessibilityLabel("ldgr")
                        .accessibilityAddTraits(.isHeader)
                    Text("Locked. Enter your master password.")
                        .font(.subheadline)
                        .foregroundStyle(Color("LedgerBoardSecondary"))
                        .multilineTextAlignment(.center)
                        .fixedSize(horizontal: false, vertical: true)
                        .padding(.top, 8)

                    passwordField
                        .padding(.top, 36)
                    unlockButton
                        .padding(.top, 14)

                    if let unlockError {
                        Text(unlockError)
                            .font(.subheadline)
                            .foregroundStyle(Color("LedgerPaper"))
                            .multilineTextAlignment(.center)
                            .fixedSize(horizontal: false, vertical: true)
                            .padding(.top, 14)
                            .accessibilityIdentifier("unlock.error")
                    }

                    if appState.isBiometricEnabled {
                        biometricButton
                            .padding(.top, 22)
                    }

                    recoveryButton
                        .padding(.top, appState.isBiometricEnabled ? 4 : 22)
                }
                .frame(maxWidth: 420)
                .padding(.horizontal, 28)
                .padding(.vertical, 48)
                .frame(maxWidth: .infinity, minHeight: minHeight)
            }
            .onGeometryChange(for: CGFloat.self) { $0.size.height } action: { minHeight = $0 }
            .scrollBounceBehavior(.basedOnSize)
            .background(Color("LockGround").ignoresSafeArea())
            #if os(iOS)
            .toolbarBackground(.hidden, for: .navigationBar)
            #else
            .toolbarBackground(.hidden, for: .windowToolbar)
            // The system draws the window title in dark text, unreadable on the
            // navy; the wordmark names the app. The window keeps its title for
            // the Window menu and VoiceOver.
            .toolbar(removing: .title)
            #endif
            .task {
                // Offer device unlock right away. The attempt is bound to the
                // lock state *before* the delay and the prompt.
                guard appState.isBiometricEnabled, appState.status == .locked else { return }
                let attempt = (epoch: appState.lockEpoch, generation: client.lockGeneration)
                try? await Task.sleep(for: .milliseconds(300))
                guard !Task.isCancelled else { return }
                await unlockWithBiometrics(attempt)
            }
            .alert("Biometric Unlock Unavailable", isPresented: $showBiometricError) {
                Button("OK") {}
            } message: {
                Text(biometricErrorMessage)
            }
            .alert("Repair and Open?", isPresented: Binding(
                get: { repairFor != nil }, set: { if !$0 { repairFor = nil } }
            )) {
                Button("Repair") { repair() }
                    .accessibilityIdentifier("unlock.repair")
                Button("Cancel", role: .cancel) {
                    repairFor = nil
                    password = ""
                }
            } message: {
                Text("ldgr stopped while saving last time. It can finish repairing the vault before opening it.")
            }
            .sheet(isPresented: $showRecovery, onDismiss: finishRecovery) {
                RecoveryUnlockView(appState: appState, client: client) { outcome in
                    recovery = outcome
                    showRecovery = false
                }
            }
        }
        // Night concourse in both appearances: light status bar, caret and
        // system controls on the navy (whose assets don't change with it).
        .preferredColorScheme(.dark)
    }

    private var passwordField: some View {
        SecureField(
            "Master password", text: $password,
            prompt: Text("Master password").foregroundStyle(Color("LedgerBoardSecondary"))
        )
        .textContentType(.password)
        .accessibilityIdentifier("unlock.password")
        .submitLabel(.go)
        .textFieldStyle(.plain)
        .font(.body)
        .foregroundStyle(Color("LedgerPaper"))
        .tint(Color("LedgerPaper"))
        .padding(.horizontal, 16)
        .padding(.vertical, 14)
        .background(Color("LockField"), in: RoundedRectangle(cornerRadius: 10))
        .onSubmit {
            if canUnlock {
                Task { await unlockWithPassword() }
            }
        }
    }

    private var unlockButton: some View {
        Button {
            Task { await unlockWithPassword() }
        } label: {
            HStack(spacing: 8) {
                if isUnlocking && !appState.isBiometricEnabled {
                    ProgressView()
                        .tint(Color("LockGround"))
                    Text("Unlocking…")
                } else {
                    Text("Unlock")
                }
            }
        }
        .buttonStyle(PaperButtonStyle())
        .accessibilityIdentifier("unlock.submit")
        .disabled(!canUnlock)
    }

    private var recoveryButton: some View {
        Button("Use Recovery Code") {
            unlockError = nil
            showRecovery = true
        }
        .font(.subheadline)
        .underline()
        .foregroundStyle(Color("LedgerBoardSecondary"))
        .frame(minHeight: 44)
        .buttonStyle(.plain)
        .disabled(isUnlocking)
        .accessibilityIdentifier("unlock.useCode")
    }

    private var biometricButton: some View {
        let bioType = appState.biometricType
        return Button {
            let attempt = (epoch: appState.lockEpoch, generation: client.lockGeneration)
            Task { await unlockWithBiometrics(attempt) }
        } label: {
            Label(
                BiometricManager.unlockLabel(for: bioType),
                systemImage: BiometricManager.systemImage(for: bioType)
            )
            .font(.body.weight(.medium))
            .foregroundStyle(Color("LedgerBoardSecondary"))
            .frame(minHeight: 44)
        }
        .buttonStyle(.plain)
        .disabled(isUnlocking)
    }

    // MARK: - Password Unlock

    private func unlockWithPassword(allowRepair: Bool = false) async {
        let attempt = (epoch: appState.lockEpoch, generation: client.lockGeneration)
        isUnlocking = true
        unlockError = nil
        appState.transitionToUnlocking()
        var keepPassword = false
        defer {
            isUnlocking = false
            if !keepPassword { password = "" }
        }
        do {
            let remembered = await appState.rememberedForUnlock(client: client)
            #if DEBUG
            let unlocked = try await UITestHooks.timed(.unlock) { () async throws(LdgrClientError) in
                try await client.unlock(
                    password: password, remembered: remembered,
                    allowRepair: allowRepair, generation: attempt.generation
                )
            }
            #else
            let unlocked = try await client.unlock(
                password: password, remembered: remembered,
                allowRepair: allowRepair, generation: attempt.generation
            )
            #endif
            guard appState.lockEpoch == attempt.epoch else { return appState.unlockFailed() }
            await appState.completeUnlock(unlocked, client: client, epoch: attempt.epoch, storeVaultKey: true)
        } catch .storeNeedsRepair where !allowRepair {
            // Kept until the person answers; cleared either way.
            keepPassword = true
            appState.unlockFailed()
            repairFor = .password
        } catch {
            unlockError = appState.unlockMessage(for: error)
            appState.unlockFailed()
        }
    }

    // MARK: - Repair (L12)

    private func repair() {
        let what = repairFor
        repairFor = nil
        switch what {
        case .password:
            Task { await unlockWithPassword(allowRepair: true) }
        case .deviceUnlock:
            let attempt = (epoch: appState.lockEpoch, generation: client.lockGeneration)
            Task { await unlockWithBiometrics(attempt, allowRepair: true) }
        case nil:
            break
        }
    }

    // MARK: - Recovery code

    /// After the recovery sheet is gone: save what the unlock returned and
    /// show the new-password screen.
    private func finishRecovery() {
        guard let outcome = recovery else { return }
        recovery = nil
        switch outcome {
        case .unlocked(let unlocked, let epoch):
            Task { await appState.completeUnlock(unlocked, client: client, epoch: epoch, storeVaultKey: true) }
        case .problem(let error):
            unlockError = appState.unlockMessage(for: error)
        }
    }

    // MARK: - Device Unlock

    private func unlockWithBiometrics(
        _ attempt: (epoch: UInt64, generation: UInt64), allowRepair: Bool = false
    ) async {
        guard appState.lockEpoch == attempt.epoch,
              let libraryID = await appState.refreshLibraryID(client: client),
              appState.lockEpoch == attempt.epoch else { return }
        isUnlocking = true
        unlockError = nil
        appState.transitionToUnlocking()
        defer { isUnlocking = false }

        // Reading the item shows the Face ID / Touch ID / passcode prompt.
        let key: Data
        switch AppState.vaultKeyRead(appState.keychain.readVaultKey(libraryID: libraryID)) {
        case .key(let found):
            key = found
        case .noLongerUsable:
            forgetDeviceUnlock()
            return
        case .noSavedKey, .notAuthenticated, .notAvailableNow:
            return appState.unlockFailed()
        case .failed(let status):
            appState.unlockFailed()
            unlockError = "Couldn't read device unlock from the Keychain (status \(status)). Unlock with your master password."
            return
        }

        do {
            guard appState.lockEpoch == attempt.epoch else { return appState.unlockFailed() }
            // Bound to the generation read before the prompt: a lock while it
            // was showing cancels this, and the store stays closed.
            let unlocked = try await client.unlock(
                vaultKey: key, remembered: appState.keychain.readRemembered(libraryID: libraryID),
                allowRepair: allowRepair, generation: attempt.generation
            )
            guard appState.lockEpoch == attempt.epoch else { return appState.unlockFailed() }
            await appState.completeUnlock(unlocked, client: client, epoch: attempt.epoch, storeVaultKey: false)
        } catch .invalidPassword {
            // The stored vault key no longer opens this vault.
            forgetDeviceUnlock()
        } catch .storeNeedsRepair where !allowRepair {
            appState.unlockFailed()
            repairFor = .deviceUnlock
        } catch {
            unlockError = appState.unlockMessage(for: error)
            appState.unlockFailed()
        }
    }

    /// The vault key item can't be used again, or no longer opens the vault:
    /// delete it, turn device unlock off and ask for the password.
    private func forgetDeviceUnlock() {
        appState.forgetStaleVaultKey()
        biometricErrorMessage = "Device unlock no longer opens this vault, so it's turned off. Unlock with your master password, then turn it on again in Settings."
        showBiometricError = true
        appState.unlockFailed()
    }
}

/// The prominent action on the navy ground: a paper capsule with a navy label.
/// Disabled, it steps down to the strip tone with a light-blue label, so the
/// state reads in tone and words, not only opacity.
private struct PaperButtonStyle: ButtonStyle {
    @Environment(\.isEnabled) private var isEnabled

    func makeBody(configuration: Configuration) -> some View {
        configuration.label
            .font(.body.weight(.semibold))
            .frame(maxWidth: .infinity, minHeight: 50)
            .foregroundStyle(isEnabled ? Color("LockGround") : Color("LedgerBoardSecondary"))
            .background(
                isEnabled ? Color("LedgerPaper") : Color("LockField"),
                in: Capsule()
            )
            .opacity(configuration.isPressed ? 0.85 : 1)
            .contentShape(Capsule())
    }
}
