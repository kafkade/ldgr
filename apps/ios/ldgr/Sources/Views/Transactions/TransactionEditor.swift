import SwiftUI
import LdgrSwift

/// The transaction editor (R-05), shared by the sheet (iPhone, and new
/// transactions on the Mac) and the Mac inspector: the amount moved From → To,
/// or the postings, on the navy board with a balance line computed in Rust;
/// payee, date and status; note and tags.
struct TransactionEditor: View {
    @Binding var draft: TransactionDraft
    let accounts: [Account]
    /// Shown under the editor when a save fails.
    var errorMessage: String?
    /// Offered when editing.
    var onDelete: (() -> Void)?

    @Environment(\.locale) private var locale

    var body: some View {
        Form {
            switch draft.mode {
            case .simple: simpleSections
            case .split: splitSection
            }
            detailsSection
            notesSection
            if let errorMessage {
                Section {
                    Label(errorMessage, systemImage: "exclamationmark.triangle")
                        .foregroundStyle(.red)
                        .accessibilityIdentifier("tx.error")
                }
            }
            if let onDelete {
                Section {
                    Button("Delete Transaction…", role: .destructive, action: onDelete)
                        .frame(maxWidth: .infinity)
                        .accessibilityIdentifier("tx.delete")
                }
            }
        }
        .formStyle(.grouped)
    }

    // MARK: - From → To

    @ViewBuilder
    private var simpleSections: some View {
        Section {
            VStack(spacing: 6) {
                Text("Amount")
                    .font(.footnote)
                    .foregroundStyle(.secondary)
                HStack(alignment: .firstTextBaseline, spacing: 8) {
                    LedgerTextField(
                        placeholder: "0\(decimalSeparator)00",
                        text: Binding(get: { draft.amountText }, set: { draft.amountText = $0; draft.amountEdited = true }),
                        kind: .amount, identifier: "tx.amount"
                    )
                    .font(.largeTitle.weight(.light))
                    .multilineTextAlignment(.center)
                    LedgerTextField(
                        placeholder: "Commodity",
                        text: Binding(get: { draft.commodity }, set: { draft.commodity = $0.uppercased(); draft.amountEdited = true }),
                        kind: .code, identifier: "tx.commodity"
                    )
                    .frame(maxWidth: 110)
                }
            }
            .padding(.vertical, 6)
        }
        Section {
            accountRow(label: "From", index: draft.fromIndex, sign: "−", identifier: "tx.from")
            accountRow(label: "To", index: draft.toIndex, sign: "", identifier: "tx.to")
            Button {
                draft.split(locale: locale)
            } label: {
                Label("Split into More Postings…", systemImage: "arrow.triangle.branch")
            }
            .foregroundStyle(Color("LedgerBoardSecondary"))
            .listRowBackground(Color("LedgerBoard"))
            .accessibilityIdentifier("tx.split")
            balanceStrip
        } header: {
            Text("Postings")
        }
    }

    private func accountRow(label: String, index: Int, sign: String, identifier: String) -> some View {
        HStack {
            VStack(alignment: .leading, spacing: 2) {
                Text(label)
                    .font(.caption)
                    .foregroundStyle(Color("LedgerBoardSecondary"))
                AccountPicker(accountId: $draft.legs[index].accountId, accounts: accounts) { account in
                    if draft.commodity.isEmpty, let symbol = account?.commodity { draft.commodity = symbol }
                }
                .accessibilityIdentifier(identifier)
            }
            Spacer()
            if !draft.amountText.isEmpty {
                Text(sign + draft.amountText)
                    .font(.body.monospacedDigit().weight(.semibold))
                    .foregroundStyle(Color("LedgerPaper"))
                    .accessibilityHidden(true)
            }
        }
        .listRowBackground(Color("LedgerBoard"))
    }

    // MARK: - Postings

    private var splitSection: some View {
        Section {
            ForEach($draft.legs) { $leg in
                LegRow(leg: $leg, accounts: accounts, inferred: inferredAmount(for: leg.id),
                       index: draft.legs.firstIndex { $0.id == leg.id } ?? 0)
                    .listRowBackground(Color("LedgerBoard"))
            }
            .onDelete { draft.legs.remove(atOffsets: $0) }
            Button {
                draft.legs.append(DraftLeg())
            } label: {
                Label("Add Posting", systemImage: "plus")
            }
            .foregroundStyle(Color("LedgerBoardSecondary"))
            .listRowBackground(Color("LedgerBoard"))
            .accessibilityIdentifier("tx.leg.add")
            balanceStrip
        } header: {
            Text("Postings")
        }
    }

    // MARK: - Balance

    /// Rust's resolution of what's typed: whether it balances, what's
    /// inferred, how far off it is, or which amount it can't read.
    private var balance: (text: String, balanced: Bool, inferred: [UUID: String]) {
        let postings: [NewPosting]
        do {
            postings = try draft.postings(locale: locale).map {
                NewPosting(accountId: $0.accountId.isEmpty ? "-" : $0.accountId, amount: $0.amount, commodity: $0.commodity)
            }
        } catch TransactionDraft.DraftError.accountMissing {
            return balanceIgnoringAccounts()
        } catch {
            return (error.localizedDescription, false, [:])
        }
        return describe(postings)
    }

    private func balanceIgnoringAccounts() -> (text: String, balanced: Bool, inferred: [UUID: String]) {
        var filled = draft
        for i in filled.legs.indices where filled.legs[i].accountId.isEmpty {
            filled.legs[i].accountId = "-\(i)"
        }
        do {
            let result = describe(try filled.postings(locale: locale))
            return result.balanced ? ("Choose an account for every posting", false, result.inferred) : result
        } catch {
            return (error.localizedDescription, false, [:])
        }
    }

    private func describe(_ postings: [NewPosting]) -> (text: String, balanced: Bool, inferred: [UUID: String]) {
        guard let check = try? LdgrPostings.check(postings) else {
            return ("Can't check these amounts", false, [:])
        }
        var inferred: [UUID: String] = [:]
        for (i, p) in check.postings.enumerated() where p.inferred && i < draft.legs.count {
            if let amount = p.amount {
                inferred[draft.legs[i].id] = shown(amount, p.commodity)
            }
        }
        if check.balanced {
            if let amount = inferred.values.first, draft.mode == .split {
                return ("Balanced · one amount inferred: \(amount)", true, inferred)
            }
            return ("Balanced", true, inferred)
        }
        if !check.residuals.isEmpty {
            let off = check.residuals.map { shown($0.amount, $0.commodity) }.joined(separator: ", ")
            return ("Doesn't balance: off by \(off)", false, inferred)
        }
        return (check.problem.map { $0.prefix(1).uppercased() + $0.dropFirst() } ?? "Doesn't balance", false, inferred)
    }

    private func shown(_ amount: String, _ commodity: String) -> String {
        let text = LdgrAmount.localized(amount, locale: locale) ?? amount
        return commodity.isEmpty ? text : "\(text) \(commodity)"
    }

    private func inferredAmount(for leg: UUID) -> String? { balance.inferred[leg] }

    private var balanceStrip: some View {
        let state = balance
        return HStack(spacing: 8) {
            Circle()
                .fill(state.balanced ? Color("LedgerBoardSecondary") : Color("Ember"))
                .frame(width: 8, height: 8)
                .accessibilityHidden(true)
            Text(state.text)
                .font(.footnote.weight(.medium))
                .foregroundStyle(Color("LedgerPaper"))
        }
        .listRowBackground(Color("LedgerBoardStrip"))
        .accessibilityElement(children: .combine)
        .accessibilityIdentifier("tx.balance")
    }

    // MARK: - Details

    private var detailsSection: some View {
        Section {
            LabeledContent("Payee") {
                LedgerTextField(placeholder: "Payee or description", text: $draft.payee, identifier: "tx.payee")
                    .multilineTextAlignment(.trailing)
            }
            DatePicker(
                "Date",
                selection: Binding(get: { draft.date }, set: { draft.date = $0; draft.dateEdited = true }),
                displayedComponents: .date
            )
            if let stored = draft.storedDate, !draft.dateEdited, CivilDate.date(from: stored) == nil {
                Text("Saved date: \(stored)")
                    .font(.caption)
                    .foregroundStyle(.secondary)
            }
            Picker("Status", selection: $draft.status) {
                Text("Unmarked").tag(TransactionKind.unmarked)
                Text("Pending").tag(TransactionKind.pending)
                Text("Cleared").tag(TransactionKind.cleared)
            }
            .accessibilityIdentifier("tx.status")
        }
    }

    // MARK: - Note and tags

    private var notesSection: some View {
        Section {
            LedgerTextField(placeholder: "Note", text: $draft.note, identifier: "tx.note")
            if !draft.tags.isEmpty {
                TagChips(tags: $draft.tags)
            }
            HStack {
                LedgerTextField(placeholder: "Add tag (name: value)", text: $draft.tagInput, kind: .code, identifier: "tx.tag.add") {
                    addTag()
                }
                Button("Add", action: addTag)
                    .disabled(draft.tagInput.trimmingCharacters(in: .whitespaces).isEmpty)
                    .accessibilityLabel("Add tag")
            }
            if let tagError = draft.tagError {
                Text(tagError).font(.caption).foregroundStyle(.red)
            }
        } header: {
            Text("Note and Tags")
        } footer: {
            Text("A tag is a name (letters, digits, _ and -) with an optional value, like trip: paris.")
        }
    }

    private func addTag() {
        let text = draft.tagInput.trimmingCharacters(in: .whitespaces)
        guard !text.isEmpty else { return }
        let (key, value) = text.split(separator: ":", maxSplits: 1)
            .map { $0.trimmingCharacters(in: .whitespaces) }
            .pair
        guard !draft.tags.contains(where: { $0.key == key }) else {
            draft.tagError = "There's already a tag named \(key)."
            return
        }
        draft.tagError = nil
        draft.tags.append(TransactionTag(key: key, value: value))
        draft.tagInput = ""
    }

    private var decimalSeparator: String { locale.decimalSeparator ?? "." }
}

private extension Array where Element == String {
    var pair: (String, String) { (first ?? "", count > 1 ? self[1] : "") }
}

extension TransactionDraft {
    /// The stored civil date, when editing.
    var storedDate: String? { storedTransaction?.date }
}

// MARK: - Pieces

/// An account menu grouped by type. Archived accounts refuse new postings, so
/// they aren't offered (an existing posting to one keeps showing its name).
struct AccountPicker: View {
    @Binding var accountId: String
    let accounts: [Account]
    var onChange: (Account?) -> Void = { _ in }

    var body: some View {
        Picker("Account", selection: Binding(get: { accountId }, set: { id in
            accountId = id
            onChange(accounts.first { $0.id == id })
        })) {
            Text("Choose account…").tag("")
            if !accountId.isEmpty, !groups.contains(where: { $0.accounts.contains { $0.id == accountId } }) {
                Text(accountId).tag(accountId)
            }
            ForEach(groups, id: \.type) { group in
                Section(group.type.rawValue.capitalized) {
                    ForEach(group.accounts) { account in
                        Text(account.name).tag(account.id)
                    }
                }
            }
        }
        .labelsHidden()
        .pickerStyle(.menu)
        .tint(Color("LedgerPaper"))
    }

    private var groups: [(type: AccountKind, accounts: [Account])] {
        let grouped = Dictionary(grouping: accounts.filter { !$0.isArchived }) { $0.type }
        let order: [AccountKind] = [.asset, .liability, .income, .expense, .equity]
        return order.compactMap { kind in
            guard let list = grouped[kind], !list.isEmpty else { return nil }
            return (type: kind, accounts: list.sorted { $0.name < $1.name })
        }
    }
}

/// One posting on the board: account, amount (with a sign button, since the
/// decimal keypad has no minus) and commodity; an inferred amount is shown in
/// words as well as in italics.
private struct LegRow: View {
    @Binding var leg: DraftLeg
    let accounts: [Account]
    let inferred: String?
    let index: Int

    var body: some View {
        VStack(alignment: .leading, spacing: 6) {
            AccountPicker(accountId: $leg.accountId, accounts: accounts) { account in
                if leg.commodity.isEmpty, let symbol = account?.commodity { leg.commodity = symbol }
            }
            .accessibilityIdentifier("tx.leg.\(index).account")
            HStack(spacing: 8) {
                Button {
                    leg.amountText = TransactionDraft.negated(leg.amountText)
                } label: {
                    Image(systemName: "plus.forwardslash.minus")
                }
                .buttonStyle(.borderless)
                .foregroundStyle(Color("LedgerBoardSecondary"))
                .accessibilityLabel("Change sign")
                .disabled(leg.amountText.isEmpty)
                LedgerTextField(
                    placeholder: inferred.map { "\($0) (inferred)" } ?? "Amount",
                    text: $leg.amountText, kind: .amount, identifier: "tx.leg.\(index).amount"
                )
                LedgerTextField(
                    placeholder: "Commodity",
                    text: Binding(get: { leg.commodity }, set: { leg.commodity = $0.uppercased() }),
                    kind: .code, identifier: "tx.leg.\(index).commodity"
                )
                .frame(maxWidth: 90)
            }
        }
        .foregroundStyle(Color("LedgerPaper"))
        .padding(.vertical, 2)
    }
}

/// Tags as removable chips.
private struct TagChips: View {
    @Binding var tags: [TransactionTag]

    var body: some View {
        FlowLayout(spacing: 6) {
            ForEach(tags, id: \.key) { tag in
                HStack(spacing: 4) {
                    Text(tag.value.isEmpty ? tag.key : "\(tag.key): \(tag.value)")
                    Button {
                        tags.removeAll { $0.key == tag.key }
                    } label: {
                        Image(systemName: "xmark.circle.fill")
                    }
                    .buttonStyle(.borderless)
                    .accessibilityLabel("Remove tag \(tag.key)")
                }
                .font(.subheadline)
                .padding(.horizontal, 10)
                .padding(.vertical, 4)
                .background(Color.accentColor.opacity(0.12), in: Capsule())
                .foregroundStyle(Color.accentColor)
                .accessibilityElement(children: .combine)
                .accessibilityIdentifier("tx.tag.\(tag.key)")
            }
        }
    }
}

/// Lays out views left to right, wrapping to new lines.
struct FlowLayout: Layout {
    var spacing: CGFloat = 8

    func sizeThatFits(proposal: ProposedViewSize, subviews: Subviews, cache: inout ()) -> CGSize {
        let width = proposal.width ?? .infinity
        var x: CGFloat = 0, y: CGFloat = 0, line: CGFloat = 0, widest: CGFloat = 0
        for view in subviews {
            let size = view.sizeThatFits(.unspecified)
            if x > 0, x + size.width > width { x = 0; y += line + spacing; line = 0 }
            x += size.width + spacing
            line = max(line, size.height)
            widest = max(widest, x - spacing)
        }
        return CGSize(width: min(widest, width), height: y + line)
    }

    func placeSubviews(in bounds: CGRect, proposal: ProposedViewSize, subviews: Subviews, cache: inout ()) {
        var x = bounds.minX, y = bounds.minY, line: CGFloat = 0
        for view in subviews {
            let size = view.sizeThatFits(.unspecified)
            if x > bounds.minX, x + size.width > bounds.maxX { x = bounds.minX; y += line + spacing; line = 0 }
            view.place(at: CGPoint(x: x, y: y), proposal: ProposedViewSize(size))
            x += size.width + spacing
            line = max(line, size.height)
        }
    }
}
