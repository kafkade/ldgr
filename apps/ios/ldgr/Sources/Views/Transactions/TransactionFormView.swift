import SwiftUI
import LdgrSwift

/// Form for adding a new transaction or editing an existing one in place.
///
/// An edit sends the version it loaded; if the transaction changed meanwhile
/// the vault refuses it (conflict) and nothing is written.
struct TransactionFormView: View {
    let client: LdgrClient
    let store: VaultDataStore
    let editingTransaction: Transaction?

    init(client: LdgrClient, store: VaultDataStore, editingTransaction: Transaction?, session: UInt64? = nil) {
        self.client = client
        self.store = store
        self.editingTransaction = editingTransaction
        self.session = session ?? client.session
    }

    @Environment(\.dismiss) private var dismiss

    /// The session the form was presented in (fixed when it is created): saves
    /// never reach a vault unlocked later, and without one nothing is saved.
    private let session: UInt64?

    @State private var date = Date()
    /// Set once the user picks a date. Until then an edit saves the stored
    /// civil date unchanged, so it never shifts across time zones (even for a
    /// day the current time zone skipped).
    @State private var dateEdited = false
    @State private var txDescription = ""
    @State private var status: TransactionKind = .unmarked
    @State private var postingRows: [PostingRow] = []
    @State private var isSaving = false
    @State private var errorMessage: String?

    private var isEditing: Bool { editingTransaction != nil }

    private var isValid: Bool {
        !txDescription.trimmingCharacters(in: .whitespaces).isEmpty
            && postingRows.count >= 2
            && postingRows.allSatisfy { !$0.accountId.isEmpty }
            && postingRows.allSatisfy { row in
                row.amount.isEmpty || (try? LdgrAmount.normalize(row.amount)) != nil
            }
    }

    var body: some View {
        NavigationStack {
            Form {
                detailsSection
                postingsSection
                if let errorMessage {
                    Section {
                        Label(errorMessage, systemImage: "exclamationmark.triangle")
                            .foregroundStyle(.red)
                            .font(.caption)
                    }
                }
            }
            .navigationTitle(isEditing ? "Edit Transaction" : "New Transaction")
            #if os(iOS)
            .navigationBarTitleDisplayMode(.inline)
            #endif
            .toolbar {
                ToolbarItem(placement: .cancellationAction) {
                    Button("Cancel") { dismiss() }
                }
                ToolbarItem(placement: .confirmationAction) {
                    Button(isEditing ? "Save" : "Add") {
                        Task { await saveTransaction() }
                    }
                    .disabled(!isValid || isSaving)
                }
            }
            .onAppear { prefillFromEditing() }
            .interactiveDismissDisabled(isSaving)
        }
    }

    // MARK: - Details Section

    private var detailsSection: some View {
        Section("Details") {
            DatePicker(
                "Date",
                selection: Binding(get: { date }, set: { date = $0; dateEdited = true }),
                displayedComponents: .date
            )
            if let old = editingTransaction, !dateEdited, CivilDate.date(from: old.date) == nil {
                Text("Saved date: \(old.date)")
                    .font(.caption)
                    .foregroundStyle(.secondary)
            }

            TextField("Description", text: $txDescription)
                .textContentType(.name)
                .autocorrectionDisabled()

            Picker("Status", selection: $status) {
                Text("Unmarked").tag(TransactionKind.unmarked)
                Text("Pending").tag(TransactionKind.pending)
                Text("Cleared").tag(TransactionKind.cleared)
            }
        }
    }

    // MARK: - Postings Section

    private var postingsSection: some View {
        Section {
            ForEach($postingRows) { $row in
                PostingRowView(
                    row: $row,
                    // Archived accounts refuse new postings, so they aren't offered.
                    accounts: store.activeAccounts
                )
            }
            .onDelete { indices in
                postingRows.remove(atOffsets: indices)
            }

            Button {
                postingRows.append(PostingRow())
            } label: {
                Label("Add Posting", systemImage: "plus.circle")
            }
        } header: {
            HStack {
                Text("Postings")
                Spacer()
                if postingRows.count < 2 {
                    Text("At least 2 required")
                        .font(.caption2)
                        .foregroundStyle(.red)
                }
            }
        }
    }

    // MARK: - Save

    private func saveTransaction() async {
        isSaving = true
        defer { isSaving = false }
        errorMessage = nil
        guard let session else {
            errorMessage = "The vault was locked, so this wasn't saved."
            return
        }

        let dateString = CivilDate.toSave(
            original: editingTransaction?.date, picked: date, edited: dateEdited
        )
        do {
            // Amounts go to the vault as the exact text Rust validated (N-08).
            let postings = try postingRows.map { row in
                NewPosting(
                    accountId: row.accountId,
                    amount: row.amount.isEmpty ? nil : try LdgrAmount.normalize(row.amount),
                    commodity: row.commodity.isEmpty ? nil : row.commodity,
                    id: row.postingId
                )
            }

            let description = txDescription.trimmingCharacters(in: .whitespaces)
            if let old = editingTransaction {
                _ = try await client.updateTransaction(
                    id: old.id,
                    expectedVersion: old.version,
                    date: dateString,
                    description: description,
                    status: status,
                    postings: postings,
                    session: session
                )
            } else {
                _ = try await client.addTransaction(
                    date: dateString,
                    description: description,
                    status: status,
                    postings: postings,
                    session: session
                )
            }

            store.ledgerChanged()
            await store.reload(client: client)
            dismiss()
        } catch LdgrClientError.cancelled, LdgrClientError.vaultLocked {
            errorMessage = "The vault was locked, so this wasn't saved."
        } catch LdgrClientError.conflict {
            // Refresh so reopening the form loads the current version.
            await store.reload(client: client)
            errorMessage = "This transaction was changed elsewhere, so your edit wasn't saved. Close the form and open it again."
        } catch {
            errorMessage = error.localizedDescription
        }
    }

    // MARK: - Prefill

    private func prefillFromEditing() {
        if postingRows.isEmpty && editingTransaction == nil {
            // New transaction: start with 2 empty rows
            postingRows = [PostingRow(), PostingRow()]
        }

        guard let tx = editingTransaction else { return }

        if let parsed = CivilDate.date(from: tx.date) {
            date = parsed
        }

        txDescription = tx.description
        status = tx.status

        postingRows = tx.postings.map { p in
            PostingRow(
                postingId: p.id,
                accountId: p.accountId,
                amount: p.amount ?? "",
                commodity: p.commodity ?? ""
            )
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

// MARK: - Posting Row Model

struct PostingRow: Identifiable {
    let id = UUID()
    /// The stored posting this row edits; `nil` for a new posting.
    var postingId: String?
    var accountId: String = ""
    var amount: String = ""
    var commodity: String = ""
}

// MARK: - Posting Row View

private struct PostingRowView: View {
    @Binding var row: PostingRow
    let accounts: [Account]

    var body: some View {
        VStack(spacing: 8) {
            // Account picker
            Picker("Account", selection: $row.accountId) {
                Text("Select account…").tag("")
                ForEach(accountsByType, id: \.type) { group in
                    Section(group.type.rawValue.capitalized) {
                        ForEach(group.accounts) { account in
                            Text(account.name).tag(account.id)
                        }
                    }
                }
            }
            .pickerStyle(.menu)

            HStack(spacing: 8) {
                TextField("Amount", text: $row.amount)
                    .autocorrectionDisabled()
                    #if os(iOS)
                    .keyboardType(.decimalPad)
                    #endif
                    .font(.body.monospacedDigit())
                    .frame(maxWidth: .infinity)

                TextField("Commodity", text: $row.commodity)
                    .autocorrectionDisabled()
                    #if os(iOS)
                    .textInputAutocapitalization(.characters)
                    #endif
                    .frame(width: 60)
            }
        }
        .padding(.vertical, 4)
    }

    private var accountsByType: [(type: AccountKind, accounts: [Account])] {
        let grouped = Dictionary(grouping: accounts) { $0.type }
        let order: [AccountKind] = [.asset, .liability, .income, .expense, .equity]
        return order.compactMap { kind in
            guard let accts = grouped[kind], !accts.isEmpty else { return nil }
            return (type: kind, accounts: accts.sorted { $0.name < $1.name })
        }
    }
}
