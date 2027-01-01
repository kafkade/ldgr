import SwiftUI
import LdgrSwift

/// The Mac transaction inspector's state (R-05): which transaction is
/// selected and the edit in progress, bound to the session and version it was
/// opened with. Owned by the window, so switching sections keeps an unsaved
/// edit; a lock replaces the window's views and discards it.
@MainActor
@Observable
final class TransactionInspectorModel {
    private(set) var selectedId: String?
    var draft = TransactionDraft()
    var errorMessage: String?
    var isSaving = false
    /// A different transaction the user picked while the edit had changes.
    var pendingSelection: String??
    /// The pending selection's transaction when the caller had it (the
    /// Dashboard), for a store that hasn't read it yet.
    private(set) var pendingTransaction: Transaction?
    private(set) var session: UInt64?

    /// Select `id`, or ask first when the current edit has unsaved changes.
    /// `transaction` is used when the store hasn't loaded it (the Dashboard
    /// opens one before the Transactions list has, spec 008).
    func select(
        _ id: String?, store: VaultDataStore, client: LdgrClient, transaction: Transaction? = nil
    ) {
        guard id != selectedId, !isSaving else { return }
        if draft.hasChanges, selectedId != nil {
            pendingSelection = .some(id)
            pendingTransaction = transaction
            return
        }
        open(id, store: store, client: client, transaction: transaction)
    }

    /// Show `id` in the inspector, dropping any edit in progress.
    func open(
        _ id: String?, store: VaultDataStore, client: LdgrClient, transaction: Transaction? = nil
    ) {
        pendingSelection = nil
        pendingTransaction = nil
        errorMessage = nil
        selectedId = id
        session = client.session
        let given = transaction.flatMap { $0.id == id ? $0 : nil }
        if let id, let tx = store.transactions.first(where: { $0.id == id }) ?? given {
            draft = Self.draft(for: tx)
        } else {
            selectedId = nil
            draft = TransactionDraft()
        }
    }

    /// After a reload: follow the selected transaction if the edit has no
    /// changes, or close it if it's gone. A transaction the store hasn't read
    /// yet (the Dashboard opened it first) stays open until the list is read.
    func refresh(store: VaultDataStore, client: LdgrClient) {
        guard let id = selectedId else { return }
        guard let tx = store.transactions.first(where: { $0.id == id }) else {
            if !draft.hasChanges, store.transactionsAreCurrent { open(nil, store: store, client: client) }
            return
        }
        if !draft.hasChanges, tx.version != draft.storedTransaction?.version {
            draft = Self.draft(for: tx)
        }
    }

    /// The inspector shows the postings as rows, as they're stored.
    private static func draft(for transaction: Transaction) -> TransactionDraft {
        var draft = TransactionDraft(transaction: transaction, locale: .current)
        draft.split(locale: .current)
        return draft
    }

    func save(store: VaultDataStore, client: LdgrClient, locale: Locale) async {
        guard !isSaving else { return }
        isSaving = true
        defer { isSaving = false }
        errorMessage = await TransactionWrites.save(draft, client: client, store: store, session: session, locale: locale)
        if errorMessage == nil, let id = selectedId {
            selectedId = nil
            open(id, store: store, client: client)
        }
    }

    /// Delete `transaction` as it was when the user confirmed.
    func delete(_ transaction: Transaction, store: VaultDataStore, client: LdgrClient) async {
        guard !isSaving else { return }
        isSaving = true
        defer { isSaving = false }
        errorMessage = await TransactionWrites.delete(transaction, client: client, store: store, session: session)
        if errorMessage == nil { open(nil, store: store, client: client) }
    }
}

#if os(macOS)
/// The inspector beside the Mac transaction list: the selected transaction
/// in the editor, with Revert and Save, and Delete….
struct MacInspector: ViewModifier {
    let store: VaultDataStore
    let client: LdgrClient
    let inspector: TransactionInspectorModel?

    @Environment(\.locale) private var locale
    /// The transaction shown when Delete… was chosen.
    @State private var pendingDelete: Transaction?

    func body(content: Content) -> some View {
        if let inspector {
            content
                .inspector(isPresented: Binding(
                    get: { inspector.selectedId != nil },
                    set: { if !$0 { inspector.select(nil, store: store, client: client) } }
                )) {
                    panel(inspector)
                        .inspectorColumnWidth(min: 340, ideal: 380, max: 520)
                }
                .onAppear { inspector.refresh(store: store, client: client) }
                .onChange(of: store.revision) {
                    inspector.refresh(store: store, client: client)
                }
                .onChange(of: store.transactions.map(\.version)) {
                    inspector.refresh(store: store, client: client)
                }
                .confirmationDialog(
                    "Save your changes first?",
                    isPresented: Binding(
                        get: { inspector.pendingSelection != nil },
                        set: { if !$0 { inspector.pendingSelection = nil } }
                    ),
                    titleVisibility: .visible
                ) {
                    Button("Save") {
                        let next = inspector.pendingSelection ?? nil
                        let nextTransaction = inspector.pendingTransaction
                        Task {
                            await inspector.save(store: store, client: client, locale: locale)
                            if inspector.errorMessage == nil {
                                inspector.open(next, store: store, client: client, transaction: nextTransaction)
                            }
                        }
                    }
                    Button("Discard Changes", role: .destructive) {
                        inspector.open(
                            inspector.pendingSelection ?? nil, store: store, client: client,
                            transaction: inspector.pendingTransaction
                        )
                    }
                    .accessibilityIdentifier("tx.discard")
                    Button("Keep Editing", role: .cancel) { inspector.pendingSelection = nil }
                } message: {
                    Text("The transaction you were editing has unsaved changes.")
                }
        } else {
            content
        }
    }

    private func panel(_ inspector: TransactionInspectorModel) -> some View {
        @Bindable var inspector = inspector
        return TransactionEditor(
            draft: $inspector.draft,
            accounts: store.activeAccounts,
            layout: .inspector,
            errorMessage: inspector.errorMessage,
            onDelete: { pendingDelete = inspector.draft.storedTransaction }
        )
        .disabled(inspector.isSaving)
        .toolbar {
            ToolbarItemGroup {
                Button("Revert") {
                    inspector.open(
                        inspector.selectedId, store: store, client: client,
                        transaction: inspector.draft.storedTransaction
                    )
                }
                .disabled(!inspector.draft.hasChanges || inspector.isSaving)
                Button {
                    Task { await inspector.save(store: store, client: client, locale: locale) }
                } label: {
                    Text("Save")
                }
                .keyboardShortcut("s", modifiers: .command)
                // A fill white text reads on in both modes (the dark-mode
                // accent is too light for it).
                .buttonStyle(.borderedProminent)
                .tint(Color("AccentFill"))
                .disabled(!inspector.draft.hasChanges || inspector.isSaving)
                .accessibilityIdentifier("tx.inspector.save")
            }
        }
        .confirmationDialog(
            "Delete this transaction?",
            isPresented: Binding(get: { pendingDelete != nil }, set: { if !$0 { pendingDelete = nil } }),
            titleVisibility: .visible,
            presenting: pendingDelete
        ) { transaction in
            Button("Delete Transaction", role: .destructive) {
                Task { await inspector.delete(transaction, store: store, client: client) }
            }
            .accessibilityIdentifier("tx.delete.confirm")
            Button("Cancel", role: .cancel) {}
        } message: { _ in
            Text("It's removed from every account. This can't be undone.")
        }
    }
}
#endif
