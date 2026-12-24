import SwiftUI
import LdgrSwift

/// Settings screen: biometrics toggle, auto-lock, lock vault.
struct SettingsView: View {
    @Bindable var appState: AppState
    let client: LdgrClient
    let store: VaultDataStore
    let syncManager: SyncManager
    /// Start the export from the window, after Settings closes. Without it,
    /// Settings presents the export itself.
    var startExport: (() -> Void)?

    @Environment(\.dismiss) private var dismiss
    @State private var biometricEnabled: Bool = false
    @State private var vaultName: String?
    @State private var accountCount: Int?
    @State private var exporting = false

    var body: some View {
        NavigationStack {
            Form {
                // Security section
                Section {
                    let bioType = appState.biometricType
                    if BiometricManager.canAuthenticateOwner() {
                        Toggle(isOn: Binding(
                            get: { biometricEnabled },
                            set: { newValue in
                                biometricEnabled = newValue
                                Task { await toggleBiometric(enabled: newValue) }
                            }
                        )) {
                            Label(
                                "Unlock with \(bioType == .none ? "Device Password" : BiometricManager.label(for: bioType))",
                                systemImage: BiometricManager.systemImage(for: bioType)
                            )
                        }
                    }

                    Picker("Lock After Leaving", selection: $appState.autoLockInterval) {
                        ForEach(AppState.AutoLockInterval.allCases) { interval in
                            Text(interval.label).tag(interval)
                        }
                    }
                    Picker("Lock When Idle For", selection: $appState.inactivityLimit) {
                        ForEach(AppState.InactivityLimit.allCases) { limit in
                            Text(limit.label).tag(limit)
                        }
                    }
                } header: {
                    Text("Security")
                } footer: {
                    Text("Locking closes the vault and clears what's on screen. The master password always works.")
                }

                Section {
                    NavigationLink {
                        ImportRulesView(store: store, client: client)
                    } label: {
                        Label("Payee Rules", systemImage: "arrow.triangle.branch")
                    }
                    .accessibilityIdentifier("settings.rules")
                    NavigationLink {
                        ImportProfilesView(store: store, client: client)
                    } label: {
                        Label("CSV Profiles", systemImage: "tablecells")
                    }
                } header: {
                    Text("Statement Import")
                } footer: {
                    Text("Rules suggest an account for a payee when you import a statement.")
                }

                Section {
                    Button {
                        if let startExport {
                            startExport()
                            dismiss()
                        } else {
                            exporting = true
                        }
                    } label: {
                        Label("Export…", systemImage: "square.and.arrow.up.on.square")
                    }
                    .accessibilityIdentifier("settings.export")
                } header: {
                    Text("Data")
                } footer: {
                    Text("Save an hledger journal or CSV of your ledger where you choose. The file isn't encrypted.")
                }

                Section {
                    NavigationLink {
                        SyncSettingsView(client: client, syncManager: syncManager)
                    } label: {
                        Label("Sync", systemImage: "arrow.triangle.2.circlepath")
                    }
                }

                // Info section
                Section("Vault") {
                    if let name = vaultName {
                        HStack {
                            Text("Name")
                            Spacer()
                            Text(name)
                                .foregroundStyle(.secondary)
                        }
                    }

                    if let cleanup = LegacyCleanup.lastOutcome {
                        LabeledContent("Earlier builds' data", value: {
                            switch cleanup {
                            case .cleaned: return "Removed"
                            case .containerUnavailable: return "Couldn't check"
                            }
                        }())
                    }

                    if let accountCount {
                        HStack {
                            Text("Accounts")
                            Spacer()
                            Text("\(accountCount)")
                                .foregroundStyle(.secondary)
                        }
                    }
                }

                // Actions
                Section {
                    Button(role: .destructive) {
                        dismiss()
                        appState.lock(client: client)
                    } label: {
                        Label("Lock Vault", systemImage: "lock")
                    }
                }
            }
            .navigationTitle("Settings")
            .exportFlow(isPresented: $exporting, client: client, store: store)
            #if os(iOS)
            .navigationBarTitleDisplayMode(.inline)
            #endif
            .toolbar {
                ToolbarItem(placement: .platformTrailing) {
                    Button("Done") { dismiss() }
                }
            }
            .onAppear {
                biometricEnabled = appState.isBiometricEnabled
            }
            .task {
                vaultName = try? await client.vaultName()
                accountCount = try? await client.listAccounts().count
            }
        }
    }

    // MARK: - Biometric Toggle

    private func toggleBiometric(enabled: Bool) async {
        appState.deviceUnlockEnabled = enabled
        if enabled {
            let epoch = appState.lockEpoch
            // Store session key for biometric unlock
            guard let key = try? await client.exportSessionKey(),
                  appState.lockEpoch == epoch, appState.deviceUnlockEnabled else {
                if appState.lockEpoch == epoch {
                    biometricEnabled = false
                    appState.deviceUnlockEnabled = false
                }
                return
            }
            do {
                try KeychainManager.storeSessionKey(key)
            } catch {
                biometricEnabled = false
                appState.deviceUnlockEnabled = false
                appState.setError("Couldn't turn on device unlock: \(error.localizedDescription)")
            }
        } else {
            do {
                try KeychainManager.deleteSessionKey()
            } catch {
                // Still off (the unlock screen honours the setting), but say so.
                appState.setError("Device unlock is off, but its Keychain item couldn't be removed: \(error.localizedDescription)")
            }
        }
    }
}
