import SwiftUI
import LdgrSwift

/// The transaction editor (R-05), shared by the sheet (iPhone, and new
/// transactions on the Mac) and the Mac inspector: the amount moved From → To,
/// or the postings, on the navy board with a balance line computed in Rust;
/// payee, date and status; note and tags.
struct TransactionEditor: View {
    enum Layout {
        /// Entry first: the amount and the board, then the details.
        case sheet
        /// The Mac inspector: details first, then the postings.
        case inspector
    }

    @Binding var draft: TransactionDraft
    let accounts: [Account]
    var layout: Layout = .sheet
    /// Shown under the editor when a save fails.
    var errorMessage: String?
    /// Offered when editing.
    var onDelete: (() -> Void)?

    @Environment(\.locale) private var locale
    @Environment(\.dynamicTypeSize) private var typeSize

    var body: some View {
        // One balance check per update, shared by the strip and the legs.
        let state = balance
        #if os(macOS)
        macBody(state)
        #else
        formBody(state)
        #endif
    }

    // MARK: - iPhone: a grouped form

    private func formBody(_ state: BalanceState) -> some View {
        Form {
            if layout == .inspector { Section { detailsRows } }
            switch draft.mode {
            case .simple:
                Section { amountContent.padding(.vertical, 8) }
                Section {
                    fromToContent
                        .padding(.vertical, 6)
                        .listRowBackground(Color("LedgerBoard"))
                    splitButton
                        .listRowBackground(Color("LedgerBoard"))
                    balanceStrip(state)
                        .padding(.vertical, 2)
                        .listRowBackground(Color("LedgerBoardStrip"))
                }
                .listRowSeparatorTint(Color("LedgerBoardStrip"))
            case .split:
                Section {
                    ForEach($draft.legs) { $leg in
                        legRow($leg, state)
                            .listRowBackground(Color("LedgerBoard"))
                            // A transaction keeps at least two postings.
                            .deleteDisabled(draft.legs.count <= 2)
                    }
                    .onDelete { offsets in
                        guard draft.legs.count - offsets.count >= 2 else { return }
                        draft.legs.remove(atOffsets: offsets)
                    }
                    addPostingButton
                        .listRowBackground(Color("LedgerBoard"))
                    balanceStrip(state)
                        .padding(.vertical, 2)
                        .listRowBackground(Color("LedgerBoardStrip"))
                } header: {
                    Text("Postings")
                }
                .listRowSeparatorTint(Color("LedgerBoardStrip"))
            }
            if layout == .sheet { Section { detailsRows } }
            Section {
                notesRows
            } header: {
                Text("Note and tags")
            }
            if let errorMessage {
                Section { errorLabel(errorMessage) }
            }
            if let onDelete {
                Section { deleteButton(onDelete) }
                    .listRowBackground(Color.clear)
            }
        }
        .formStyle(.grouped)
        .scrollContentBackground(.hidden)
        .background(Color("LedgerGround"))
    }

    // MARK: - Mac: cards on the window, the board drawn as one

    #if os(macOS)
    @ViewBuilder
    private func macBody(_ state: BalanceState) -> some View {
        switch layout {
        case .sheet:
            // As in the chosen sketch: the entry on the left, the details on
            // the right, so nothing scrolls at the sheet's size.
            ScrollView {
                HStack(alignment: .top, spacing: 16) {
                    VStack(alignment: .leading, spacing: 14) {
                        macEntry(state)
                    }
                    .frame(maxWidth: .infinity)
                    VStack(alignment: .leading, spacing: 14) {
                        MacCard { detailsRows }
                        MacSectionHeader("Note and tags")
                        MacCard { notesRows }
                        if let errorMessage { errorLabel(errorMessage) }
                        if let onDelete { deleteButton(onDelete) }
                    }
                    .frame(maxWidth: .infinity)
                }
                .padding(16)
            }
            .background(Color("LedgerGround"))
        case .inspector:
            ScrollView {
                VStack(alignment: .leading, spacing: 14) {
                    MacCard { detailsRows }
                    macEntry(state)
                    MacSectionHeader("Note and tags")
                    MacCard { notesRows }
                    if let errorMessage { errorLabel(errorMessage) }
                    if let onDelete { deleteButton(onDelete) }
                }
                .padding(16)
            }
            .background(Color("LedgerGround"))
        }
    }

    /// The amount and board, or the postings.
    @ViewBuilder
    private func macEntry(_ state: BalanceState) -> some View {
        switch draft.mode {
        case .simple:
            MacCard { amountContent }
            MacBoard {
                fromToContent
                splitButton
            } strip: {
                balanceStrip(state)
            }
        case .split:
            MacSectionHeader("Postings")
            MacBoard {
                ForEach($draft.legs) { $leg in
                    legRow($leg, state)
                }
                addPostingButton
            } strip: {
                balanceStrip(state)
            }
        }
    }
    #endif

    // MARK: - Pieces shared by both

    private var amountContent: some View {
        VStack(spacing: 2) {
            Text("Amount")
                .font(.footnote)
                .foregroundStyle(.secondary)
            HStack(alignment: .firstTextBaseline, spacing: 6) {
                LedgerTextField(
                    placeholder: "0\(decimalSeparator)00",
                    text: Binding(get: { draft.amountText }, set: { draft.amountText = $0; draft.amountEdited = true }),
                    kind: .amount,
                    style: .init(size: .display, weight: .light, alignment: .trailing, color: "LedgerInk", fitsContent: true),
                    identifier: "tx.amount",
                    accessibilityLabel: "Amount"
                )
                .layoutPriority(1)
                LedgerTextField(
                    placeholder: "Commodity",
                    text: Binding(get: { draft.commodity }, set: { draft.commodity = $0.uppercased(); draft.amountEdited = true }),
                    kind: .code,
                    style: .init(size: .body, color: "LedgerMuted", fitsContent: true),
                    identifier: "tx.commodity"
                )
            }
            .frame(maxWidth: .infinity)
        }
    }

    private var fromToContent: some View {
        VStack(alignment: .leading, spacing: 4) {
            accountRow(label: "From", index: draft.fromIndex, sign: "\u{2212}", identifier: "tx.from")
            Image(systemName: "arrow.down")
                .font(.footnote.weight(.semibold))
                .foregroundStyle(Color("LedgerBoardSecondary"))
                .frame(maxWidth: .infinity)
                .accessibilityHidden(true)
            accountRow(label: "To", index: draft.toIndex, sign: "", identifier: "tx.to")
        }
    }

    private var splitButton: some View {
        Button {
            draft.split(locale: locale)
        } label: {
            Text("Split into more postings…")
                .multilineTextAlignment(.leading)
                .frame(maxWidth: .infinity, alignment: .leading)
                .contentShape(Rectangle())
        }
        .buttonStyle(.borderless)
        .foregroundStyle(Color("LedgerBoardSecondary"))
        .accessibilityIdentifier("tx.split")
    }

    private func legRow(_ leg: Binding<DraftLeg>, _ state: BalanceState) -> some View {
        // Captured now: the binding indexes into the array the removal changes.
        let id = leg.wrappedValue.id
        let index = draft.legs.firstIndex { $0.id == id } ?? 0
        return LegRow(
            leg: leg, accounts: accounts, inferred: state.inferred[id], index: index,
            onRemove: draft.legs.count > 2 ? { draft.legs.removeAll { $0.id == id } } : nil
        )
    }

    private var addPostingButton: some View {
        Button {
            draft.legs.append(DraftLeg())
        } label: {
            Label("Add posting", systemImage: "plus")
                .frame(maxWidth: .infinity, alignment: .leading)
                .contentShape(Rectangle())
        }
        .buttonStyle(.borderless)
        .foregroundStyle(Color("LedgerBoardSecondary"))
        .accessibilityIdentifier("tx.leg.add")
    }

    private func errorLabel(_ message: String) -> some View {
        Label(message, systemImage: "exclamationmark.triangle")
            .foregroundStyle(Color("EmberText"))
            .accessibilityIdentifier("tx.error")
    }

    private func deleteButton(_ action: @escaping () -> Void) -> some View {
        Button("Delete Transaction…", role: .destructive, action: action)
            .buttonStyle(.borderless)
            .foregroundStyle(Color("EmberText"))
            .frame(maxWidth: .infinity)
            .accessibilityIdentifier("tx.delete")
    }

    private func accountRow(label: String, index: Int, sign: String, identifier: String) -> some View {
        // At accessibility sizes the amount goes under the account, so the
        // name isn't broken mid-word.
        let layout = typeSize.isAccessibilitySize
            ? AnyLayout(VStackLayout(alignment: .leading, spacing: 2))
            : AnyLayout(HStackLayout(alignment: .lastTextBaseline))
        return layout {
            VStack(alignment: .leading, spacing: 1) {
                Text(label)
                    .font(.caption)
                    .foregroundStyle(Color("LedgerBoardSecondary"))
                AccountPicker(label: label, accountId: $draft.legs[index].accountId, accounts: accounts) { account in
                    if draft.commodity.isEmpty, let symbol = account?.commodity { draft.commodity = symbol }
                }
                .accessibilityIdentifier(identifier)
            }
            if !typeSize.isAccessibilitySize { Spacer(minLength: 12) }
            if !draft.amountText.isEmpty {
                Text(sign + draft.amountText)
                    .font(.body.monospacedDigit().weight(.semibold))
                    .foregroundStyle(Color("LedgerPaper"))
                    .accessibilityHidden(true)
            }
        }
    }

    // MARK: - Balance

    /// Rust's resolution of what's typed: whether it balances, what's
    /// inferred, how far off it is, or which amount it can't read.
    typealias BalanceState = (text: String, balanced: Bool, inferred: [UUID: InferredAmount])

    private var balance: BalanceState {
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

    private func balanceIgnoringAccounts() -> BalanceState {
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

    private func describe(_ postings: [NewPosting]) -> BalanceState {
        guard let check = try? LdgrPostings.check(postings) else {
            return ("Can't check these amounts", false, [:])
        }
        // The leg shows the inferred number beside its commodity field; the
        // strip names both.
        var inferred: [UUID: InferredAmount] = [:]
        var inferredText: String?
        for (i, p) in check.postings.enumerated() where p.inferred && i < draft.legs.count {
            if let amount = p.amount {
                inferred[draft.legs[i].id] = InferredAmount(
                    number: TransactionDraft.trueMinus(LdgrAmount.localized(amount, locale: locale) ?? amount),
                    commodity: p.commodity
                )
                inferredText = inferredText ?? shown(amount, p.commodity)
            }
        }
        if check.balanced {
            if let amount = inferredText, draft.mode == .split {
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
        let text = TransactionDraft.trueMinus(LdgrAmount.localized(amount, locale: locale) ?? amount)
        return commodity.isEmpty ? text : "\(text) \(commodity)"
    }

    private func balanceStrip(_ state: BalanceState) -> some View {
        // The dot is a symbol in the text's font, so it scales with Dynamic
        // Type and sits on the first line when the text wraps.
        return HStack(alignment: .firstTextBaseline, spacing: 8) {
            Image(systemName: "circle.fill")
                .font(.footnote)
                .imageScale(.small)
                .foregroundStyle(state.balanced ? Color("LedgerBoardSecondary") : Color("Ember"))
                .accessibilityHidden(true)
            Text(state.text)
                .font(.footnote.weight(.medium))
                .foregroundStyle(Color("LedgerPaper"))
        }
        .frame(maxWidth: .infinity, alignment: .leading)
        .accessibilityElement(children: .combine)
        .accessibilityIdentifier("tx.balance")
    }

    // MARK: - Details

    @ViewBuilder
    private var detailsRows: some View {
        #if os(macOS)
        macRow("Payee") { payeeField }
        #else
        LabeledContent("Payee") { payeeField }
        #endif
        #if os(macOS)
        macRow("Date") { datePicker.labelsHidden().fixedSize() }
        #else
        datePicker
        #endif
        if let stored = draft.storedDate, !draft.dateEdited, CivilDate.date(from: stored) == nil {
            Text("Saved date: \(stored)")
                .font(.caption)
                .foregroundStyle(.secondary)
        }
        #if os(macOS)
        macRow("Status") { statusPicker.labelsHidden().fixedSize() }
        #else
        statusPicker
        #endif
    }

    private var payeeField: some View {
        LedgerTextField(
            placeholder: "Payee or description", text: $draft.payee, style: .trailing,
            identifier: "tx.payee", accessibilityLabel: "Payee"
        )
    }

    #if os(macOS)
    /// A label with its control at the trailing edge, as in a grouped form,
    /// far enough apart that a field's focus ring clears the label.
    private func macRow(_ title: String, @ViewBuilder control: () -> some View) -> some View {
        HStack(spacing: 0) {
            Text(title)
            Spacer(minLength: LedgerTextField.ringClearance)
            control()
        }
    }
    #endif

    private var datePicker: some View {
        DatePicker(
            "Date",
            selection: Binding(get: { draft.date }, set: { draft.date = $0; draft.dateEdited = true }),
            displayedComponents: .date
        )
    }

    private var statusPicker: some View {
        Picker("Status", selection: $draft.status) {
            Text("Unmarked").tag(TransactionKind.unmarked)
            Text("Pending").tag(TransactionKind.pending)
            Text("Cleared").tag(TransactionKind.cleared)
        }
        .accessibilityIdentifier("tx.status")
    }

    // MARK: - Note and tags

    @ViewBuilder
    private var notesRows: some View {
        LedgerTextField(placeholder: "Note", text: $draft.note, identifier: "tx.note")
        VStack(alignment: .leading, spacing: 8) {
            if !draft.tags.isEmpty {
                TagChips(tags: $draft.tags)
            }
            HStack(spacing: Self.fieldSpacing) {
                Image(systemName: "tag")
                    .font(.footnote)
                    .foregroundStyle(.secondary)
                    .accessibilityHidden(true)
                LedgerTextField(
                    placeholder: "Add a tag, like trip: paris", text: $draft.tagInput, kind: .code,
                    identifier: "tx.tag.add", accessibilityLabel: "New tag"
                ) {
                    addTag()
                }
                if !draft.tagInput.trimmingCharacters(in: .whitespaces).isEmpty {
                    Button("Add", action: addTag)
                        .buttonStyle(.borderless)
                        .accessibilityLabel("Add tag")
                }
            }
        }
        .padding(.vertical, 2)
        if let tagError = draft.tagError {
            Text(tagError).font(.caption).foregroundStyle(Color("EmberText"))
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

    /// Space beside a field: on the Mac, room for its focus ring.
    #if os(macOS)
    static let fieldSpacing = LedgerTextField.ringClearance
    #else
    static let fieldSpacing: CGFloat = 6
    #endif
}

private extension Array where Element == String {
    var pair: (String, String) { (first ?? "", count > 1 ? self[1] : "") }
}

extension TransactionDraft {
    /// The stored civil date, when editing.
    var storedDate: String? { storedTransaction?.date }
}

// MARK: - Pieces

/// An account menu grouped by type, labelled with the chosen account in the
/// board's type. Archived accounts refuse new postings, so they aren't offered
/// (an existing posting to one keeps showing its name).
struct AccountPicker: View {
    /// What the account is for, for VoiceOver ("From", "To", "Posting 2").
    var label = "Account"
    @Binding var accountId: String
    let accounts: [Account]
    var onChange: (Account?) -> Void = { _ in }

    var body: some View {
        Menu {
            Picker(label, selection: Binding(get: { accountId }, set: { id in
                accountId = id
                onChange(accounts.first { $0.id == id })
            })) {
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
            .pickerStyle(.inline)
        } label: {
            HStack(spacing: 4) {
                Text(Self.breakable(chosen?.name ?? (accountId.isEmpty ? "Choose account" : accountId)))
                    .font(.body.weight(.semibold))
                    .foregroundStyle(accountId.isEmpty ? Color("LedgerBoardSecondary") : Color("LedgerPaper"))
                    .multilineTextAlignment(.leading)
                #if os(iOS)
                Image(systemName: "chevron.up.chevron.down")
                    .font(.caption2.weight(.semibold))
                    .foregroundStyle(Color("LedgerBoardSecondary"))
                #endif
            }
        }
        .menuStyle(.button)
        .buttonStyle(.borderless)
        #if os(iOS)
        .menuIndicator(.hidden)
        #else
        .menuIndicator(.visible)
        .tint(Color("LedgerBoardSecondary"))
        #endif
        .fixedSize(horizontal: false, vertical: true)
        .accessibilityLabel(label)
        .accessibilityValue(chosen?.name ?? "None")
    }

    private var chosen: Account? { accounts.first { $0.id == accountId } }

    /// The name with a line-break opportunity after each ":", so a long name
    /// wraps between segments rather than hyphenating one. Display only.
    static func breakable(_ name: String) -> String {
        name.replacingOccurrences(of: ":", with: ":\u{200B}")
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

/// An amount Rust inferred for a posting left blank, as shown.
struct InferredAmount: Equatable {
    let number: String
    let commodity: String
}

/// One posting on the board: account and its type, then the amount (with a
/// sign button, since the decimal keypad has no minus) and commodity. An
/// inferred amount shows in italic light blue, with "inferred" in words.
private struct LegRow: View {
    @Binding var leg: DraftLeg
    let accounts: [Account]
    let inferred: InferredAmount?
    let index: Int
    /// Offered while the transaction has more than two postings.
    var onRemove: (() -> Void)?

    @Environment(\.dynamicTypeSize) private var typeSize
    @ScaledMetric(relativeTo: .footnote) private var commodityWidth: CGFloat = 72

    var body: some View {
        VStack(alignment: .leading, spacing: Self.lineSpacing) {
            HStack(alignment: .firstTextBaseline) {
                VStack(alignment: .leading, spacing: 1) {
                    AccountPicker(label: "Posting \(index + 1)", accountId: $leg.accountId, accounts: accounts) { account in
                        if leg.commodity.isEmpty, let symbol = account?.commodity { leg.commodity = symbol }
                    }
                    .accessibilityIdentifier("tx.leg.\(index).account")
                    if let kind = accounts.first(where: { $0.id == leg.accountId })?.type {
                        Text(kind.rawValue.capitalized)
                            .font(.caption)
                            .foregroundStyle(Color("LedgerBoardSecondary"))
                    }
                }
                if let onRemove {
                    Spacer()
                    Button(action: onRemove) {
                        Image(systemName: "minus.circle")
                            .modifier(TouchTarget())
                    }
                    .buttonStyle(.borderless)
                    .foregroundStyle(Color("LedgerBoardSecondary"))
                    .accessibilityLabel("Remove posting \(index + 1)")
                    .accessibilityIdentifier("tx.leg.\(index).remove")
                }
            }
            // At accessibility sizes the commodity goes under the amount, so
            // neither is cut short.
            if typeSize.isAccessibilitySize {
                HStack(spacing: TransactionEditor.fieldSpacing) {
                    signButton
                    amountField
                }
                commodityField
            } else {
                HStack(spacing: TransactionEditor.fieldSpacing) {
                    signButton
                    amountField
                    commodityField.frame(width: commodityWidth)
                }
            }
        }
        .padding(.vertical, Self.rowPadding)
    }

    /// On iPhone the 44 pt targets already space the lines.
    #if os(iOS)
    private static let lineSpacing: CGFloat = 0
    private static let rowPadding: CGFloat = 0
    #else
    private static let lineSpacing: CGFloat = 6
    private static let rowPadding: CGFloat = 4
    #endif

    private var signButton: some View {
        Button {
            leg.amountText = TransactionDraft.negated(leg.amountText)
        } label: {
            Image(systemName: "plus.forwardslash.minus")
                .modifier(TouchTarget())
        }
        .buttonStyle(.borderless)
        .foregroundStyle(Color("LedgerBoardSecondary"))
        .accessibilityLabel("Change sign of posting \(index + 1)")
        .disabled(leg.amountText.isEmpty)
    }

    private var amountField: some View {
        LedgerTextField(
            placeholder: inferred.map { "\($0.number) inferred" } ?? "Amount",
            text: $leg.amountText, kind: .amount,
            style: .init(weight: .semibold, alignment: .trailing, color: "LedgerPaper",
                         placeholderColor: "LedgerBoardSecondary", italicPlaceholder: inferred != nil,
                         ring: "LedgerBoardSecondary"),
            identifier: "tx.leg.\(index).amount",
            accessibilityLabel: "Posting \(index + 1) amount"
        )
    }

    /// An inferred leg's commodity shows as the placeholder; it isn't
    /// written back.
    private var commodityField: some View {
        LedgerTextField(
            placeholder: inferred.map(\.commodity).flatMap { $0.isEmpty ? nil : $0 } ?? "Commodity",
            text: Binding(get: { leg.commodity }, set: { leg.commodity = $0.uppercased() }),
            kind: .code,
            style: .init(size: .footnote, color: "LedgerBoardSecondary", placeholderColor: "LedgerBoardSecondary",
                         italicPlaceholder: inferred != nil, ring: "LedgerBoardSecondary"),
            identifier: "tx.leg.\(index).commodity",
            accessibilityLabel: "Posting \(index + 1) commodity"
        )
    }
}

/// A small icon button's hit area: 44 pt on iPhone (the icon stays its
/// size), as drawn on the Mac.
private struct TouchTarget: ViewModifier {
    func body(content: Content) -> some View {
        #if os(iOS)
        content
            .frame(minWidth: 44, minHeight: 44)
            .contentShape(Rectangle())
        #else
        content
        #endif
    }
}

/// Tags as removable chips. VoiceOver reads each chip as one element with a
/// Remove action.
private struct TagChips: View {
    @Binding var tags: [TransactionTag]

    var body: some View {
        FlowLayout(spacing: 6) {
            ForEach(tags, id: \.key) { tag in
                let name = tag.value.isEmpty ? tag.key : "\(tag.key): \(tag.value)"
                HStack(spacing: 0) {
                    Text(name)
                        .padding(.trailing, 2)
                    Button {
                        remove(tag)
                    } label: {
                        Image(systemName: "xmark.circle.fill")
                            .foregroundStyle(Color("LedgerMuted"))
                            .modifier(TouchTarget())
                    }
                    .buttonStyle(.borderless)
                }
                .font(.subheadline)
                .padding(.leading, 10)
                #if os(macOS)
                .padding(.trailing, 8)
                .padding(.vertical, 4)
                #endif
                .background(Color("LedgerChip"), in: Capsule())
                .foregroundStyle(Color("LedgerInk"))
                .accessibilityElement(children: .ignore)
                .accessibilityLabel("Tag \(name)")
                .accessibilityAction(named: "Remove") { remove(tag) }
                .accessibilityIdentifier("tx.tag.\(tag.key)")
            }
        }
    }

    private func remove(_ tag: TransactionTag) {
        tags.removeAll { $0.key == tag.key }
    }
}

/// Lays out views left to right, wrapping to new lines.
struct FlowLayout: Layout {
    var spacing: CGFloat = 8

    func sizeThatFits(proposal: ProposedViewSize, subviews: Subviews, cache: inout ()) -> CGSize {
        let width = proposal.width ?? .infinity
        var x: CGFloat = 0, y: CGFloat = 0, line: CGFloat = 0, widest: CGFloat = 0
        for view in subviews {
            let size = Self.size(of: view, within: width)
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
            let size = Self.size(of: view, within: bounds.width)
            if x > bounds.minX, x + size.width > bounds.maxX { x = bounds.minX; y += line + spacing; line = 0 }
            view.place(at: CGPoint(x: x, y: y), proposal: ProposedViewSize(size))
            x += size.width + spacing
            line = max(line, size.height)
        }
    }

    /// A view's ideal size, or, when that's wider than a line, its size
    /// wrapped to the line's width (a long tag keeps its remove button).
    private static func size(of view: LayoutSubview, within width: CGFloat) -> CGSize {
        let ideal = view.sizeThatFits(.unspecified)
        guard ideal.width > width else { return ideal }
        return view.sizeThatFits(ProposedViewSize(width: width, height: nil))
    }
}

#if os(macOS)
/// A white card of rows with hairlines between them.
private struct MacCard<Content: View>: View {
    @ViewBuilder var content: Content

    var body: some View {
        VStack(alignment: .leading, spacing: 0) {
            Group(subviews: content) { rows in
                ForEach(Array(rows.enumerated()), id: \.element.id) { offset, row in
                    if offset > 0 { Divider() }
                    row.padding(.horizontal, 12).padding(.vertical, 9)
                }
            }
        }
        .background(Color(nsColor: .controlBackgroundColor), in: RoundedRectangle(cornerRadius: 10))
        .overlay(RoundedRectangle(cornerRadius: 10).strokeBorder(Color(nsColor: .separatorColor).opacity(0.5)))
    }
}

/// The navy board: rows in paper type, then the balance strip.
private struct MacBoard<Rows: View, Strip: View>: View {
    @ViewBuilder var rows: Rows
    @ViewBuilder var strip: Strip

    var body: some View {
        VStack(alignment: .leading, spacing: 0) {
            Group(subviews: rows) { rows in
                ForEach(Array(rows.enumerated()), id: \.element.id) { offset, row in
                    if offset > 0 {
                        Rectangle().fill(Color("LedgerBoardStrip")).frame(height: 1)
                    }
                    row.padding(.horizontal, 14).padding(.vertical, 10)
                }
            }
            strip
                .padding(.horizontal, 14)
                .padding(.vertical, 9)
                .background(Color("LedgerBoardStrip"))
        }
        .background(Color("LedgerBoard"))
        .clipShape(RoundedRectangle(cornerRadius: 10))
    }
}

private struct MacSectionHeader: View {
    let title: String
    init(_ title: String) { self.title = title }

    var body: some View {
        Text(title)
            .font(.subheadline.weight(.semibold))
            .foregroundStyle(.secondary)
            .padding(.leading, 4)
            .padding(.bottom, -6)
            .accessibilityAddTraits(.isHeader)
    }
}
#endif

