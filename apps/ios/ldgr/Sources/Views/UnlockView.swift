import SwiftUI
import LdgrSwift

/// Unlock screen with password entry and optional biometric button.
struct UnlockView: View {
    @Bindable var appState: AppState
    let client: LdgrClient

    @State private var password = ""
    @State private var isUnlocking = false
    @State private var showBiometricError = false
    @State private var biometricErrorMessage = ""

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

                    if appState.isBiometricEnabled {
                        biometricButton
                            .padding(.top, 22)
                    }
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

    private func unlockWithPassword() async {
        let attempt = (epoch: appState.lockEpoch, generation: client.lockGeneration)
        isUnlocking = true
        appState.transitionToUnlocking()
        defer {
            isUnlocking = false
            password = ""
        }
        do {
            try await client.unlock(password: password, generation: attempt.generation)
            guard appState.lockEpoch == attempt.epoch, client.isUnlocked else {
                return appState.unlockFailed()
            }
            // The key just opened the vault: (re)write the device-only item,
            // e.g. after a biometry change invalidated the old one.
            if appState.deviceUnlockEnabled, BiometricManager.canAuthenticateOwner(),
               let key = try? await client.exportSessionKey(),
               appState.lockEpoch == attempt.epoch, appState.deviceUnlockEnabled {
                try? KeychainManager.storeSessionKey(key)
            }
            // Rechecked after the last suspension: a lock meanwhile wins.
            guard appState.lockEpoch == attempt.epoch, client.isUnlocked else {
                return appState.unlockFailed()
            }
            appState.transitionToUnlocked()
        } catch LdgrClientError.cancelled, LdgrClientError.vaultLocked {
            appState.unlockFailed()
        } catch LdgrClientError.storeUnreadable {
            appState.apply(.missingStore)
        } catch LdgrClientError.storeTooNew {
            appState.apply(.unsupported)
        } catch LdgrClientError.invalidPassword {
            appState.unlockFailed("That password isn't right.")
        } catch {
            appState.unlockFailed(error.localizedDescription)
        }
    }

    // MARK: - Device Unlock

    private func unlockWithBiometrics(_ attempt: (epoch: UInt64, generation: UInt64)) async {
        guard appState.lockEpoch == attempt.epoch else { return }
        isUnlocking = true
        appState.transitionToUnlocking()
        defer { isUnlocking = false }

        do {
            // Reading the item shows the Face ID / Touch ID / passcode prompt.
            let keyData = try KeychainManager.retrieveSessionKey()
            guard appState.lockEpoch == attempt.epoch else { return appState.unlockFailed() }
            // Bound to the generation read before the prompt: a lock while it
            // was showing cancels this, and the store stays closed.
            try await client.unlock(sessionKey: keyData, generation: attempt.generation)
            guard appState.lockEpoch == attempt.epoch, client.isUnlocked else {
                return appState.unlockFailed()
            }
            appState.transitionToUnlocked()
        } catch let error as KeychainError {
            switch error {
            case .biometricFailed:
                appState.unlockFailed()
            case .notFound:
                // Biometrics changed, which invalidates the item.
                biometricErrorMessage = "Your Face ID or Touch ID settings changed. Unlock with your master password to turn device unlock back on."
                showBiometricError = true
                appState.unlockFailed()
            default:
                appState.unlockFailed(error.localizedDescription)
            }
        } catch LdgrClientError.cancelled, LdgrClientError.vaultLocked {
            appState.unlockFailed()
        } catch LdgrClientError.storeUnreadable {
            appState.apply(.missingStore)
        } catch LdgrClientError.storeTooNew {
            appState.apply(.unsupported)
        } catch {
            appState.unlockFailed(error.localizedDescription)
        }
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
