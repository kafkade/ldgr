import SwiftUI
import LdgrSwift

/// Adding or editing a transaction in a sheet (R-05): iPhone, new
/// transactions on the Mac, and edits from a register. An edit sends the
/// version it loaded; if the transaction changed meanwhile the vault refuses
/// it (conflict) and nothing is written.
struct TransactionFormView: View {
    let client: LdgrClient
    let store: VaultDataStore

    init(client: LdgrClient, store: VaultDataStore, editingTransaction: Transaction?, session: UInt64? = nil) {
        self.client = client
        self.store = store
        self.session = session ?? client.session
        _draft = State(initialValue: editingTransaction.map { TransactionDraft(transaction: $0, locale: .current) }
            ?? TransactionDraft())
    }

    @Environment(\.dismiss) private var dismiss
    @Environment(\.locale) private var locale

    /// The session the form was presented in (fixed when it is created): saves
    /// never reach a vault unlocked later, and without one nothing is saved.
    private let session: UInt64?

    @State private var draft: TransactionDraft
    @State private var isSaving = false
    @State private var errorMessage: String?
    @State private var confirmDelete = false
    @State private var confirmDiscard = false

    var body: some View {
        NavigationStack {
            TransactionEditor(
                draft: $draft,
                accounts: store.activeAccounts,
                errorMessage: errorMessage,
                onDelete: draft.isEditing ? { confirmDelete = true } : nil
            )
            .disabled(isSaving)
            .navigationTitle(draft.isEditing ? "Edit Transaction" : "New Transaction")
            #if os(iOS)
            .navigationBarTitleDisplayMode(.inline)
            #endif
            .toolbar {
                ToolbarItem(placement: .cancellationAction) {
                    Button("Cancel") {
                        if draft.hasChanges { confirmDiscard = true } else { dismiss() }
                    }
                    .accessibilityIdentifier("tx.cancel")
                }
                ToolbarItem(placement: .confirmationAction) {
                    Button(draft.isEditing ? "Save" : "Add") {
                        Task { await save() }
                    }
                    .disabled(isSaving || !draft.hasChanges)
                    #if os(macOS)
                    .buttonStyle(.borderedProminent)
                    .tint(Color("AccentFill"))
                    #endif
                    .accessibilityIdentifier("tx.save")
                }
            }
            .interactiveDismissDisabled(isSaving || draft.hasChanges)
            .confirmationDialog("Discard your changes?", isPresented: $confirmDiscard, titleVisibility: .visible) {
                Button("Discard Changes", role: .destructive) { dismiss() }
                Button("Keep Editing", role: .cancel) {}
            }
            .confirmationDialog("Delete this transaction?", isPresented: $confirmDelete, titleVisibility: .visible) {
                Button("Delete Transaction", role: .destructive) { Task { await delete() } }
                    .accessibilityIdentifier("tx.delete.confirm")
                Button("Cancel", role: .cancel) {}
            } message: {
                Text("It's removed from every account. This can't be undone.")
            }
        }
        #if os(macOS)
        .frame(minWidth: 760, minHeight: 440)
        #endif
    }

    private func save() async {
        isSaving = true
        defer { isSaving = false }
        errorMessage = await TransactionWrites.save(draft, client: client, store: store, session: session, locale: locale)
        if errorMessage == nil { dismiss() }
    }

    private func delete() async {
        guard let stored = draft.storedTransaction else { return }
        isSaving = true
        defer { isSaving = false }
        errorMessage = await TransactionWrites.delete(stored, client: client, store: store, session: session)
        if errorMessage == nil { dismiss() }
    }
}

/// Saving and deleting a draft, shared by the sheet and the Mac inspector.
/// Each returns a message to show, or `nil` once written.
@MainActor
enum TransactionWrites {
    static func save(
        _ draft: TransactionDraft, client: LdgrClient, store: VaultDataStore,
        session: UInt64?, locale: Locale
    ) async -> String? {
        guard let session else { return "The vault was locked, so this wasn't saved." }
        let description = draft.payee.trimmingCharacters(in: .whitespaces)
        guard !description.isEmpty else { return TransactionDraft.DraftError.payeeMissing.errorDescription }
        guard draft.tagInput.trimmingCharacters(in: .whitespaces).isEmpty else {
            return "Add the tag you typed, or clear it, before saving."
        }
        let postings: [NewPosting]
        do {
            postings = try draft.postings(locale: locale)
        } catch {
            return error.localizedDescription
        }
        let date = CivilDate.toSave(original: draft.storedTransaction?.date, picked: draft.date, edited: draft.dateEdited)
        let note = draft.note.trimmingCharacters(in: .whitespaces)
        do {
            if let stored = draft.storedTransaction {
                _ = try await client.updateTransaction(
                    id: stored.id, expectedVersion: stored.version, date: date,
                    description: description, status: draft.status, postings: postings,
                    note: note.isEmpty ? nil : note, tags: draft.cleanedTags, session: session
                )
            } else {
                _ = try await client.addTransaction(
                    date: date, description: description, status: draft.status, postings: postings,
                    note: note.isEmpty ? nil : note, tags: draft.cleanedTags, session: session
                )
            }
        } catch {
            return await message(for: error, client: client, store: store)
        }
        store.ledgerChanged()
        await store.reload(client: client)
        return nil
    }

    static func delete(
        _ transaction: Transaction, client: LdgrClient, store: VaultDataStore, session: UInt64?
    ) async -> String? {
        guard let session else { return "The vault was locked, so nothing was deleted." }
        do {
            try await client.deleteTransaction(id: transaction.id, expectedVersion: transaction.version, session: session)
        } catch {
            return await message(for: error, client: client, store: store)
        }
        store.ledgerChanged()
        await store.reload(client: client)
        return nil
    }

    private static func message(for error: LdgrClientError, client: LdgrClient, store: VaultDataStore) async -> String {
        switch error {
        case .cancelled, .vaultLocked:
            return "The vault was locked, so nothing was changed."
        case .conflict:
            // Refresh so reopening loads the current version.
            await store.reload(client: client)
            return "This transaction was changed elsewhere, so nothing was changed. Close it and open it again."
        case .notFound:
            await store.reload(client: client)
            return "This transaction no longer exists."
        default:
            return error.localizedDescription
        }
    }
}

// MARK: - Civil Dates

/// Converts between the picker's `Date` and the vault's civil `YYYY-MM-DD`
/// dates using the Gregorian calendar in the current time zone, whatever the
/// user's calendar or locale.
enum CivilDate {
    private static func calendar(_ timeZone: TimeZone) -> Calendar {
        var calendar = Calendar(identifier: .gregorian)
        calendar.timeZone = timeZone
        return calendar
    }

    static func string(from date: Date, timeZone: TimeZone = .current) -> String {
        let c = calendar(timeZone).dateComponents([.year, .month, .day], from: date)
        return String(format: "%04d-%02d-%02d", c.year ?? 0, c.month ?? 0, c.day ?? 0)
    }

    /// The date to save: an edit keeps its stored date unless the user picked one.
    static func toSave(
        original: String?, picked: Date, edited: Bool, timeZone: TimeZone = .current
    ) -> String {
        if let original, !edited { return original }
        return string(from: picked, timeZone: timeZone)
    }

    /// Noon on that day, so no time-zone transition moves it to another day.
    static func date(from civil: String, timeZone: TimeZone = .current) -> Date? {
        let parts = civil.split(separator: "-").compactMap { Int($0) }
        guard parts.count == 3 else { return nil }
        let components = DateComponents(year: parts[0], month: parts[1], day: parts[2], hour: 12)
        guard let date = calendar(timeZone).date(from: components),
              string(from: date, timeZone: timeZone) == civil
        else { return nil }
        return date
    }
}

