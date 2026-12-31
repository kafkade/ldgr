import SwiftUI
import LdgrSwift

/// Settings screen: biometrics toggle, auto-lock, the master password and
/// recovery code, lock vault.
struct SettingsView: View {
    /// The Security section's sheets.
    private enum SecuritySheet: String, Identifiable {
        case changePassword, newCode
        var id: String { rawValue }
    }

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
    @State private var securitySheet: SecuritySheet?

    var body: some View {
        NavigationStack {
            content
                .navigationTitle("Settings")
                #if os(iOS)
                .navigationBarTitleDisplayMode(.inline)
                #endif
                .exportFlow(isPresented: $exporting, client: client, store: store)
                .sheet(item: $securitySheet) { sheet in
                    switch sheet {
                    case .changePassword:
                        NewPasswordView(appState: appState, client: client, mode: .change) { securitySheet = nil }
                    case .newCode:
                        NewRecoveryCodeFlow(appState: appState, client: client) { securitySheet = nil }
                    }
                }
                .toolbar {
                    #if os(iOS)
                    ToolbarItem(placement: .platformTrailing) {
                        Button("Done") { dismiss() }
                    }
                    #else
                    ToolbarItem(placement: .confirmationAction) {
                        Button("Done") { dismiss() }
                            .ledgerDefaultAction()
                    }
                    #endif
                }
                .onAppear {
                    biometricEnabled = appState.isBiometricEnabled
                }
                .task {
                    vaultName = try? await client.vaultName()
                    accountCount = try? await client.listAccounts().count
                }
        }
        #if os(macOS)
        // One size for Settings and the screens it opens (Payee Rules, CSV
        // Profiles), so a pushed screen never collapses (spec 005 R5, D11).
        .frame(width: 760, height: 560)
        #endif
    }

    // MARK: - Layout

    #if os(iOS)
    private var content: some View {
        Form {
            Section {
                securityRows
            } header: {
                Text("Security")
                    .foregroundStyle(Color("LedgerMuted"))
            } footer: {
                Text(Self.securityFooter)
                    .foregroundStyle(Color("LedgerMuted"))
            }
            Section {
                importRows
            } header: {
                Text("Statement Import")
                    .foregroundStyle(Color("LedgerMuted"))
            } footer: {
                Text(Self.importFooter)
                    .foregroundStyle(Color("LedgerMuted"))
            }
            Section {
                exportButton
            } header: {
                Text("Data")
                    .foregroundStyle(Color("LedgerMuted"))
            } footer: {
                Text(Self.dataFooter)
                    .foregroundStyle(Color("LedgerMuted"))
            }
            #if LDGR_SERVER_SYNC
            Section {
                syncLink
            }
            #endif
            Section {
                vaultRows
            } header: {
                Text("Vault")
                    .foregroundStyle(Color("LedgerMuted"))
            }
            Section {
                lockButton
            }
        }
        .ledgerForm()
    }
    #else
    /// Two columns of cards on the ground, so everything shows at once.
    private var content: some View {
        ScrollView {
            HStack(alignment: .top, spacing: 16) {
                VStack(alignment: .leading, spacing: 14) {
                    MacSectionHeader("Security")
                    MacCard { securityRows }
                    footer(Self.securityFooter)
                    MacSectionHeader("Statement Import")
                    MacCard { importRows }
                    footer(Self.importFooter)
                }
                VStack(alignment: .leading, spacing: 14) {
                    MacSectionHeader("Data")
                    MacCard { exportButton }
                    footer(Self.dataFooter)
                    #if LDGR_SERVER_SYNC
                    MacCard { syncLink }
                    #endif
                    MacSectionHeader("Vault")
                    MacCard { vaultRows }
                    MacCard { lockButton }
                        .padding(.top, 4)
                }
            }
            .padding(16)
            .labeledContentStyle(MacRowLabeledContentStyle())
        }
        .background(Color("LedgerGround"))
    }

    private func footer(_ text: String) -> some View {
        Text(text)
            .font(.footnote)
            .foregroundStyle(Color("LedgerMuted"))
            .fixedSize(horizontal: false, vertical: true)
            .padding(.horizontal, 4)
            .padding(.top, -6)
    }
    #endif

    private static let securityFooter = "Locking closes the vault and clears what's on screen. The master password always works."
    private static let importFooter = "Rules suggest an account for a payee when you import a statement."
    private static let dataFooter = "Save an hledger journal or CSV of your ledger where you choose. The file isn't encrypted."

    // MARK: - Rows

    @ViewBuilder
    private var securityRows: some View {
        let bioType = appState.biometricType
        if BiometricManager.canAuthenticateOwner() {
            Toggle(
                "Unlock with \(bioType == .none ? "Device Password" : BiometricManager.label(for: bioType))",
                isOn: Binding(
                    get: { biometricEnabled },
                    set: { newValue in
                        biometricEnabled = newValue
                        Task { await toggleBiometric(enabled: newValue) }
                    }
                )
            )
            #if os(macOS)
            .toggleStyle(MacRowSwitchStyle())
            #else
            .toggleStyle(.switch)
            #endif
            .tint(Color("AccentFill"))
        }
        settingPicker("Lock After Leaving", selection: $appState.autoLockInterval) {
            ForEach(AppState.AutoLockInterval.allCases) { interval in
                Text(interval.label).tag(interval)
            }
        }
        settingPicker("Lock When Idle For", selection: $appState.inactivityLimit) {
            ForEach(AppState.InactivityLimit.allCases) { limit in
                Text(limit.label).tag(limit)
            }
        }
        actionRow("Change Master Password…") { securitySheet = .changePassword }
            .accessibilityIdentifier("settings.changePassword")
        actionRow("New Recovery Code…") { securitySheet = .newCode }
            .accessibilityIdentifier("settings.newCode")
    }

    /// A menu picker; on the Mac its menu sits at the row's trailing edge.
    @ViewBuilder
    private func settingPicker<Value: Hashable, Choices: View>(
        _ title: String, selection: Binding<Value>, @ViewBuilder choices: () -> Choices
    ) -> some View {
        #if os(macOS)
        LabeledContent(title) {
            Picker(title, selection: selection) { choices() }
                .labelsHidden()
                .fixedSize()
        }
        #else
        Picker(title, selection: selection) { choices() }
        #endif
    }

    @ViewBuilder
    private var importRows: some View {
        linkRow("Payee Rules") { ImportRulesView(store: store, client: client) }
            .accessibilityIdentifier("settings.rules")
        linkRow("CSV Profiles") { ImportProfilesView(store: store, client: client) }
    }

    private var exportButton: some View {
        actionRow("Export…") {
            if let startExport {
                startExport()
                dismiss()
            } else {
                exporting = true
            }
        }
        .accessibilityIdentifier("settings.export")
    }

    #if LDGR_SERVER_SYNC
    private var syncLink: some View {
        linkRow("Sync") { SyncSettingsView(client: client, syncManager: syncManager) }
    }
    #endif

    @ViewBuilder
    private var vaultRows: some View {
        if let name = vaultName {
            LabeledContent("Name", value: name)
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
            LabeledContent("Accounts", value: "\(accountCount)")
        }
    }

    /// Lock Vault: an attention action, in Ember Text (The Ember Text Rule).
    private var lockButton: some View {
        Button(role: .destructive) {
            dismiss()
            appState.lock(client: client)
        } label: {
            Text("Lock Vault")
                .foregroundStyle(Color("EmberText"))
                .frame(maxWidth: .infinity, alignment: .leading)
                .contentShape(Rectangle())
        }
        .buttonStyle(.plain)
    }

    /// A row that does something: ink text, the whole row clickable.
    private func actionRow(_ title: String, action: @escaping () -> Void) -> some View {
        Button(action: action) {
            Text(title)
                .foregroundStyle(Color("LedgerInk"))
                .frame(maxWidth: .infinity, alignment: .leading)
                .contentShape(Rectangle())
        }
        .buttonStyle(.plain)
    }

    /// A row that opens a screen inside Settings.
    private func linkRow<Destination: View>(_ title: String, @ViewBuilder destination: @escaping () -> Destination) -> some View {
        NavigationLink {
            destination()
        } label: {
            #if os(macOS)
            HStack {
                Text(title)
                Spacer()
                Image(systemName: "chevron.right")
                    .font(.footnote.weight(.semibold))
                    .foregroundStyle(.tertiary)
            }
            .contentShape(Rectangle())
            #else
            Text(title)
            #endif
        }
        #if os(macOS)
        .buttonStyle(.plain)
        #endif
    }

    // MARK: - Biometric Toggle

    private func toggleBiometric(enabled: Bool) async {
        appState.deviceUnlockEnabled = enabled
        let epoch = appState.lockEpoch
        if enabled {
            // Store the vault key in the library's device-only biometric item.
            guard let libraryID = try? await client.libraryID(),
                  let key = try? await client.exportVaultKey(),
                  appState.lockEpoch == epoch, appState.deviceUnlockEnabled else {
                if appState.lockEpoch == epoch {
                    biometricEnabled = false
                    appState.deviceUnlockEnabled = false
                }
                return
            }
            let message: String? = switch appState.keychain.saveVaultKey(key, libraryID: libraryID) {
            case .saved: nil
            case .passcodeNotSet: "Device unlock needs a device passcode. Set one in the system settings, then try again."
            case .alreadyExists, .failed: "Couldn't turn on device unlock: the Keychain refused to save it."
            }
            if let message {
                biometricEnabled = false
                appState.deviceUnlockEnabled = false
                appState.setError(message)
            }
        } else {
            let libraryID = (try? await client.libraryID()) ?? appState.libraryID
            if let libraryID, case .failed(let status) = appState.keychain.deleteVaultKey(libraryID: libraryID) {
                // Still off (the unlock screen honours the setting), but say so.
                appState.setError("Device unlock is off, but its Keychain item couldn't be removed (status \(status)).")
            }
        }
    }
}
