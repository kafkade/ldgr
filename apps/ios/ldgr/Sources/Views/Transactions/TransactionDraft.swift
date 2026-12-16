import Foundation
import LdgrSwift

/// One posting being edited. A loaded posting keeps its id and what was
/// stored, so an edit that doesn't touch it sends it back unchanged (an
/// inferred amount stays inferred).
struct DraftLeg: Identifiable, Equatable {
    let id = UUID()
    /// The stored posting this row edits; `nil` for a new posting.
    var postingId: String?
    var accountId = ""
    /// As typed, in the user's locale.
    var amountText = ""
    var commodity = ""

    /// Stored values, for telling whether the user changed this posting.
    var storedAmount: String?
    var storedCommodity: String?
}

/// The state of the transaction form (R-05): entry as From → To for the
/// common one-amount transfer, or as postings for anything else.
struct TransactionDraft: Equatable {
    enum Mode: Equatable { case simple, split }

    var payee = ""
    /// Now; a UI test can pin the day (`LDGR_TODAY`, Debug builds only).
    var date: Date = {
        #if DEBUG
        if let pinned = UITestHooks.today, let date = CivilDate.date(from: pinned.string) { return date }
        #endif
        return Date()
    }()
    /// Set once the user picks a date: until then an edit keeps the stored
    /// civil date (see `CivilDate.toSave`).
    var dateEdited = false
    var status: TransactionKind = .unmarked
    var note = ""
    var tags: [TransactionTag] = []
    /// A tag typed but not added yet, and why the last one couldn't be.
    var tagInput = ""
    var tagError: String?
    var mode: Mode = .simple

    /// Simple mode: the amount moved, typed once, and its commodity.
    var amountText = ""
    var commodity = ""
    /// Simple mode: where it comes from and goes to (`legs[fromIndex]`,
    /// `legs[toIndex]`).
    var fromIndex = 1
    var toIndex = 0
    /// Simple mode: the amount or commodity was typed (both legs are then
    /// written explicitly).
    var amountEdited = false

    var legs: [DraftLeg] = [DraftLeg(), DraftLeg()]

    /// What was loaded, for "unsaved changes" and for keeping stored values.
    private(set) var stored: Transaction? {
        get { loaded?.value }
        set { loaded = newValue.map(Loaded.init) }
    }
    private var loaded: Loaded?
    /// The locale amounts were loaded in, to compare edits against.
    private var loadedLocale = Locale.current

    /// A loaded transaction compared by identity and version, which is
    /// what makes two drafts "the same edit".
    private struct Loaded: Equatable {
        let value: Transaction
        static func == (a: Loaded, b: Loaded) -> Bool {
            a.value.id == b.value.id && a.value.version == b.value.version
        }
    }

    init() {}

    /// A draft of `transaction`, in simple mode when it's two postings of
    /// one commodity that Rust resolves to an amount and its opposite.
    init(transaction: Transaction, locale: Locale) {
        stored = transaction
        loadedLocale = locale
        payee = transaction.description
        if let parsed = CivilDate.date(from: transaction.date) { date = parsed }
        status = transaction.status
        note = transaction.note ?? ""
        tags = transaction.tags
        legs = transaction.postings.map { p in
            DraftLeg(
                postingId: p.id, accountId: p.accountId,
                amountText: p.amount.flatMap { LdgrAmount.localized($0, locale: locale) }.map(Self.trueMinus) ?? "",
                commodity: p.commodity ?? "",
                storedAmount: p.amount, storedCommodity: p.commodity
            )
        }
        mode = .split
        guard legs.count == 2, legs[0].accountId != legs[1].accountId,
              let check = try? LdgrPostings.check(transaction.postings.map {
                  NewPosting(accountId: $0.accountId, amount: $0.amount, commodity: $0.commodity)
              }),
              check.balanced,
              let first = check.postings[0].amount, let second = check.postings[1].amount,
              check.postings[0].commodity == check.postings[1].commodity,
              !Self.isZero(first), !Self.isZero(second)
        else { return }
        let toFirst = !first.hasPrefix("-")
        toIndex = toFirst ? 0 : 1
        fromIndex = toFirst ? 1 : 0
        let positive = toFirst ? first : second
        amountText = LdgrAmount.localized(positive, locale: locale) ?? positive
        commodity = check.postings[0].commodity
        mode = .simple
    }

    var isEditing: Bool { stored != nil }

    /// The transaction this draft edits, as it was loaded.
    var storedTransaction: Transaction? { stored }

    /// Whether anything differs from what was loaded (or, for a new
    /// transaction, whether anything was entered).
    var hasChanges: Bool {
        guard let stored else {
            return !payee.isEmpty || !amountText.isEmpty || !note.isEmpty || !tags.isEmpty || !tagInput.isEmpty
                || legs.contains { !$0.accountId.isEmpty || !$0.amountText.isEmpty }
        }
        let fresh = TransactionDraft(transaction: stored, locale: loadedLocale)
        return payee != fresh.payee || dateEdited || status != fresh.status
            || note != fresh.note || tags != fresh.tags || !tagInput.isEmpty || amountEdited
            || legs.map(\.accountId) != fresh.legs.map(\.accountId)
            || legs.map(\.amountText) != fresh.legs.map(\.amountText)
            || legs.map(\.commodity) != fresh.legs.map(\.commodity)
            || legs.map(\.postingId) != fresh.legs.map(\.postingId)
    }

    // MARK: - Mode changes

    /// Open the postings for editing, carrying the From → To entry over.
    mutating func split(locale: Locale) {
        guard mode == .simple else { return }
        if amountEdited || stored == nil {
            let amount = amountText
            legs[toIndex].amountText = amount
            legs[fromIndex].amountText = amount.isEmpty ? "" : Self.negated(amount)
            legs[toIndex].commodity = commodity
            legs[fromIndex].commodity = commodity
        }
        mode = .split
    }

    // MARK: - Writing

    enum DraftError: LocalizedError, Equatable {
        case payeeMissing
        case accountMissing
        case sameAccount
        case amountMissing
        case amountNotPositive
        case amount(String)

        var errorDescription: String? {
            switch self {
            case .payeeMissing: return "Enter a payee or description."
            case .accountMissing: return "Choose an account for every posting."
            case .sameAccount: return "From and To are the same account."
            case .amountMissing: return "Enter an amount."
            case .amountNotPositive: return "Enter the amount moved as a positive number; From and To set the direction."
            case .amount(let message): return message
            }
        }
    }

    /// The postings to write, with amounts as canonical text parsed in Rust
    /// from the user's locale. Postings the user didn't change are sent as
    /// they were stored.
    func postings(locale: Locale) throws -> [NewPosting] {
        if legs.contains(where: { $0.accountId.isEmpty }) { throw DraftError.accountMissing }
        switch mode {
        case .simple:
            if legs[fromIndex].accountId == legs[toIndex].accountId { throw DraftError.sameAccount }
            guard amountEdited || stored == nil else {
                return legs.map(Self.unchanged)
            }
            let amount = try Self.amount(amountText, locale: locale)
            guard let amount else { throw DraftError.amountMissing }
            guard !amount.hasPrefix("-"), !Self.isZero(amount) else { throw DraftError.amountNotPositive }
            let symbol = commodity.trimmingCharacters(in: .whitespaces)
            return legs.indices.map { i in
                NewPosting(
                    accountId: legs[i].accountId,
                    amount: i == toIndex ? amount : "-" + amount,
                    commodity: symbol.isEmpty ? nil : symbol,
                    id: legs[i].postingId
                )
            }
        case .split:
            return try legs.map { leg in
                if leg.postingId != nil, leg.amountText == Self.storedText(leg, locale: locale),
                   leg.commodity == (leg.storedCommodity ?? "") {
                    return Self.unchanged(leg)
                }
                let symbol = leg.commodity.trimmingCharacters(in: .whitespaces)
                return NewPosting(
                    accountId: leg.accountId,
                    amount: try Self.amount(leg.amountText, locale: locale),
                    commodity: symbol.isEmpty ? nil : symbol,
                    id: leg.postingId
                )
            }
        }
    }

    /// Tags as entered, without blank rows.
    var cleanedTags: [TransactionTag] {
        tags.filter { !$0.key.trimmingCharacters(in: .whitespaces).isEmpty }
    }

    // MARK: - Helpers

    private static func unchanged(_ leg: DraftLeg) -> NewPosting {
        NewPosting(accountId: leg.accountId, amount: leg.storedAmount, commodity: leg.storedCommodity, id: leg.postingId)
    }

    private static func storedText(_ leg: DraftLeg, locale: Locale) -> String {
        leg.storedAmount.flatMap { LdgrAmount.localized($0, locale: locale) }.map(trueMinus) ?? ""
    }

    /// Canonical text for an amount typed in `locale`; `nil` when empty.
    static func amount(_ text: String, locale: Locale) throws -> String? {
        let trimmed = text.trimmingCharacters(in: .whitespaces)
        guard !trimmed.isEmpty else { return nil }
        do {
            return try LdgrAmount.normalize(trimmed, locale: locale)
        } catch {
            throw DraftError.amount(error.localizedDescription)
        }
    }

    /// `12.50` ↔ `-12.50` on text as typed.
    static func negated(_ text: String) -> String {
        let t = text.trimmingCharacters(in: .whitespaces)
        if t.hasPrefix("-") || t.hasPrefix("\u{2212}") { return String(t.dropFirst()) }
        return "\u{2212}" + t
    }

    /// Amount text as shown: a leading hyphen-minus written as the true
    /// minus sign (U+2212), which amount parsing also accepts.
    static func trueMinus(_ text: String) -> String {
        text.hasPrefix("-") ? "\u{2212}" + text.dropFirst() : text
    }

    private static func isZero(_ canonical: String) -> Bool {
        !canonical.contains { $0.isNumber && $0 != "0" }
    }
}
