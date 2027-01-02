import SwiftUI
import LdgrSwift

// MARK: - Rules (R-08)

/// Payee → account rules: create, edit and delete. Rules suggest the other
/// account in an import preview; the user's choice there always wins. Rules
/// are vault data and sync.
struct ImportRulesView: View {
    let store: VaultDataStore
    let client: LdgrClient

    @State private var rules: [ImportRule] = []
    @State private var loaded = false
    @State private var editing: RuleEdit?
    @State private var errorMessage: String?

    struct RuleEdit: Identifiable {
        let rule: ImportRule?
        let session: UInt64
        var id: String { rule?.id ?? "new" }
    }

    var body: some View {
        List {
            if loaded && rules.isEmpty {
                Text("No rules yet. Add one here, or choose “Always Use…” for a payee while reviewing an import.")
                    .foregroundStyle(.secondary)
            }
            ForEach(rules) { rule in
                Button { edit(rule) } label: { row(rule) }
                    .buttonStyle(.plain)
                    .contextMenu {
                        Button("Edit Rule…", systemImage: "pencil") { edit(rule) }
                        Button("Delete Rule", systemImage: "trash", role: .destructive) { delete(rule) }
                    }
                    #if os(iOS)
                    .swipeActions {
                        Button("Delete", role: .destructive) { delete(rule) }
                    }
                    #endif
                    .accessibilityIdentifier("rule.row.\(rule.pattern)")
            }
        }
        .scrollContentBackground(.hidden)
        .background(Color("LedgerGround"))
        .navigationTitle("Payee Rules")
        #if os(iOS)
        .toolbar {
            ToolbarItem(placement: .primaryAction) {
                Button("Add Rule", systemImage: "plus") { edit(nil) }
                    .accessibilityIdentifier("rule.add")
            }
        }
        #else
        // Inside the Settings sheet a pushed screen's toolbar items don't
        // show, so Add Rule sits in the sheet's bottom bar.
        .safeAreaInset(edge: .bottom, spacing: 0) {
            MacSheetBar {
                Button("Add Rule", systemImage: "plus") { edit(nil) }
                    .accessibilityIdentifier("rule.add")
                Spacer()
            }
        }
        #endif
        .task(id: "\(store.revision)|\(client.session.map(String.init) ?? "-")") { await load() }
        .sheet(item: $editing, onDismiss: { Task { await load() } }) { edit in
            ImportRuleForm(store: store, client: client, rule: edit.rule, session: edit.session)
        }
        .alert("Couldn't Change Rule", isPresented: Binding(
            get: { errorMessage != nil }, set: { if !$0 { errorMessage = nil } }
        )) {
            Button("OK") { errorMessage = nil }
        } message: {
            Text(errorMessage ?? "")
        }
        .privacySensitive()
    }

    private func row(_ rule: ImportRule) -> some View {
        VStack(alignment: .leading, spacing: 3) {
            Text(rule.pattern).font(.body.weight(.semibold))
            Text("\(ImportRuleForm.label(rule.matchType)) \u{2192} \(store.account(byId: rule.accountId)?.name ?? "Missing account")")
                .font(.footnote)
                .foregroundStyle(Color("LedgerMuted"))
        }
        .frame(maxWidth: .infinity, alignment: .leading)
        .contentShape(Rectangle())
        .accessibilityElement(children: .combine)
    }

    private func edit(_ rule: ImportRule?) {
        guard let session = client.session else { return }
        editing = RuleEdit(rule: rule, session: session)
    }

    private func load() async {
        guard let session = client.session else { return }
        do {
            let rules = try await client.importRules(session: session)
            guard client.session == session else { return }
            self.rules = rules
            loaded = true
        } catch LdgrClientError.cancelled, LdgrClientError.vaultLocked {
        } catch {
            errorMessage = error.localizedDescription
        }
    }

    private func delete(_ rule: ImportRule) {
        guard let session = client.session else { return }
        Task {
            do {
                try await client.deleteImportRule(id: rule.id, session: session)
                await load()
            } catch LdgrClientError.cancelled, LdgrClientError.vaultLocked {
            } catch {
                errorMessage = error.localizedDescription
            }
        }
    }
}

/// Add or edit one rule.
struct ImportRuleForm: View {
    let store: VaultDataStore
    let client: LdgrClient
    let rule: ImportRule?
    let session: UInt64

    @State private var pattern: String
    @State private var matchType: RuleMatchType
    @State private var accountId: String?
    @State private var errorMessage: String?
    @State private var saving = false
    @Environment(\.dismiss) private var dismiss

    init(store: VaultDataStore, client: LdgrClient, rule: ImportRule?, session: UInt64) {
        self.store = store
        self.client = client
        self.rule = rule
        self.session = session
        _pattern = State(initialValue: rule?.pattern ?? "")
        _matchType = State(initialValue: rule?.matchType ?? .contains)
        _accountId = State(initialValue: rule?.accountId)
    }

    static func label(_ type: RuleMatchType) -> String {
        switch type {
        case .contains: "Payee contains"
        case .startsWith: "Payee starts with"
        case .exact: "Payee is exactly"
        }
    }

    var body: some View {
        NavigationStack {
            Form {
                Section {
                    Picker("Match", selection: $matchType) {
                        ForEach(RuleMatchType.allCases, id: \.self) { Text(Self.label($0)).tag($0) }
                    }
                    LedgerTextField(
                        placeholder: "Payee text, e.g. WHOLE FOODS", text: $pattern,
                        identifier: "rule.pattern", accessibilityLabel: "Payee text"
                    )
                } footer: {
                    Text("Case and spacing don't matter. When several rules match, the most specific wins.")
                        .foregroundStyle(Color("LedgerMuted"))
                }
                Section {
                    Picker("Account", selection: $accountId) {
                        Text("Choose…").tag(String?.none)
                        ForEach(store.activeAccounts.sorted { $0.name < $1.name }) { Text($0.name).tag(Optional($0.id)) }
                    }
                    .accessibilityIdentifier("rule.account")
                } header: {
                    Text("Use Account")
                        .foregroundStyle(Color("LedgerMuted"))
                }
                if let errorMessage {
                    Section {
                        Label(errorMessage, systemImage: "exclamationmark.triangle")
                            .foregroundStyle(Color("EmberText"))
                            .accessibilityIdentifier("rule.error")
                    }
                }
            }
            .formStyle(.grouped)
            .scrollContentBackground(.hidden)
            .background(Color("LedgerGround"))
            .navigationTitle(rule == nil ? "New Rule" : "Edit Rule")
            #if os(iOS)
            .navigationBarTitleDisplayMode(.inline)
            #endif
            .toolbar {
                ToolbarItem(placement: .cancellationAction) {
                    Button("Cancel") { dismiss() }
                }
                ToolbarItem(placement: .confirmationAction) {
                    Button(rule == nil ? "Add" : "Save") { Task { await save() } }
                        .disabled(saving || accountId == nil || pattern.trimmingCharacters(in: .whitespaces).isEmpty)
                        #if os(macOS)
                        .buttonStyle(.borderedProminent)
                        .tint(Color("AccentFill"))
                        #endif
                        .accessibilityIdentifier("rule.save")
                }
            }
        }
        #if os(macOS)
        .frame(minWidth: 440, minHeight: 300)
        #endif
        .privacySensitive()
    }

    private func save() async {
        guard let accountId else { return }
        saving = true
        defer { saving = false }
        do {
            if let rule {
                _ = try await client.updateImportRule(
                    id: rule.id, expectedVersion: rule.version, pattern: pattern, matchType: matchType,
                    account: accountId, session: session
                )
            } else {
                _ = try await client.addImportRule(
                    pattern: pattern, matchType: matchType, account: accountId, session: session
                )
            }
            dismiss()
        } catch LdgrClientError.cancelled, LdgrClientError.vaultLocked {
            dismiss()
        } catch {
            errorMessage = error.localizedDescription
        }
    }
}

// MARK: - Profiles (R-07)

/// Saved CSV mappings. They're made and updated while importing; here they
/// can be reviewed and deleted.
struct ImportProfilesView: View {
    let store: VaultDataStore
    let client: LdgrClient

    @State private var profiles: [ImportProfile] = []
    @State private var loaded = false
    @State private var errorMessage: String?

    var body: some View {
        List {
            if loaded && profiles.isEmpty {
                Text("No profiles yet. Importing a CSV statement offers to save its column mapping.")
                    .foregroundStyle(.secondary)
            }
            ForEach(profiles) { profile in
                VStack(alignment: .leading, spacing: 3) {
                    Text(profile.name).font(.body.weight(.semibold))
                    Text(detail(profile))
                        .font(.footnote)
                        .foregroundStyle(Color("LedgerMuted"))
                }
                .accessibilityElement(children: .combine)
                .contextMenu {
                    Button("Delete Profile", systemImage: "trash", role: .destructive) { delete(profile) }
                }
                #if os(iOS)
                .swipeActions {
                    Button("Delete", role: .destructive) { delete(profile) }
                }
                #endif
            }
        }
        .scrollContentBackground(.hidden)
        .background(Color("LedgerGround"))
        .navigationTitle("CSV Profiles")
        .task(id: client.session.map(String.init) ?? "-") { await load() }
        .alert("Couldn't Delete Profile", isPresented: Binding(
            get: { errorMessage != nil }, set: { if !$0 { errorMessage = nil } }
        )) {
            Button("OK") { errorMessage = nil }
        } message: {
            Text(errorMessage ?? "")
        }
    }

    private func detail(_ profile: ImportProfile) -> String {
        let account = profile.accountId.flatMap { store.account(byId: $0)?.name } ?? "No account"
        let date = LdgrImport.dateFormats.first { $0.format == profile.mapping.dateFormat }?.example ?? ""
        return [account, profile.commodity, date].compactMap { $0 }.filter { !$0.isEmpty }.joined(separator: " · ")
    }

    private func load() async {
        guard let session = client.session else { return }
        do {
            let profiles = try await client.importProfiles(session: session)
            guard client.session == session else { return }
            self.profiles = profiles
            loaded = true
        } catch LdgrClientError.cancelled, LdgrClientError.vaultLocked {
        } catch {
            errorMessage = error.localizedDescription
        }
    }

    private func delete(_ profile: ImportProfile) {
        guard let session = client.session else { return }
        Task {
            do {
                try await client.deleteImportProfile(id: profile.id, session: session)
                await load()
            } catch LdgrClientError.cancelled, LdgrClientError.vaultLocked {
            } catch {
                errorMessage = error.localizedDescription
            }
        }
    }
}
