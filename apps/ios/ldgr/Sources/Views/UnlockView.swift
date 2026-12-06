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

    var body: some View {
        NavigationStack {
            VStack(spacing: 32) {
                Spacer()

                // App icon
                VStack(spacing: 12) {
                    Image(systemName: "lock.shield.fill")
                        .font(.system(size: 64))
                        .foregroundStyle(.tint)
                    Text("ldgr")
                        .font(.largeTitle.weight(.bold))
                    Text("Enter your master password")
                        .font(.subheadline)
                        .foregroundStyle(.secondary)
                }

                // Password field
                VStack(spacing: 12) {
                    SecureField("Master password", text: $password)
                        .textContentType(.password)
                        .accessibilityIdentifier("unlock.password")
                        .submitLabel(.go)
                        .padding()
                        .background(.ultraThinMaterial)
                        .clipShape(RoundedRectangle(cornerRadius: 12))
                        .onSubmit {
                            if canUnlock {
                                Task { await unlockWithPassword() }
                            }
                        }

                    Button {
                        Task { await unlockWithPassword() }
                    } label: {
                        HStack {
                            Spacer()
                            if isUnlocking && !appState.isBiometricEnabled {
                                ProgressView()
                                    .padding(.trailing, 4)
                                Text("Unlocking…")
                            } else {
                                Text("Unlock")
                            }
                            Spacer()
                        }
                        .foregroundStyle(canUnlock ? Color.onAccent : Color.secondary)
                    }
                    .buttonStyle(.borderedProminent)
                    .tint(.brandAccent)
                    .accessibilityIdentifier("unlock.submit")
                    .controlSize(.large)
                    .disabled(!canUnlock)
                }
                .padding(.horizontal)

                // Biometric button
                if appState.isBiometricEnabled {
                    let bioType = appState.biometricType
                    Button {
                        let attempt = (epoch: appState.lockEpoch, generation: client.lockGeneration)
                        Task { await unlockWithBiometrics(attempt) }
                    } label: {
                        Label(
                            BiometricManager.unlockLabel(for: bioType),
                            systemImage: BiometricManager.systemImage(for: bioType)
                        )
                        .font(.title2)
                    }
                    .disabled(isUnlocking)
                }

                Spacer()
                Spacer()
            }
            .padding()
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
