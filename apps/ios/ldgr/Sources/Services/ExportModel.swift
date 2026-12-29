import Foundation
import LdgrSwift

/// The plaintext export flow (R-13, spec `specs/002-export`): options, a
/// prepared export held in memory, and saving. Bound to the session it started
/// in; a lock or Cancel drops everything (FR-011).
@MainActor
@Observable
final class ExportModel: Identifiable {
    enum Step: Equatable {
        case options
        case preparing
        case review
        case saving
        case done
    }

    private(set) var step: Step = .options
    var format: ExportFormat = .journal {
        didSet { if oldValue != format { dropPrepared() } }
    }
    /// "Choose dates and accounts" instead of everything.
    var choosing = false {
        didSet { if oldValue != choosing { dropPrepared() } }
    }
    var hasBegin = false
    var hasEnd = false
    var begin: Date
    var end: Date
    /// Selected account id → include its subaccounts.
    private(set) var selected: [String: Bool] = [:]
    private(set) var result: LedgerExport?
    var errorMessage: String?
    let session: UInt64?
    let vaultName: String
    private let today: CivilDay
    private var request = 0

    init(session: UInt64?, vaultName: String, today: CivilDay = .reportsToday) {
        self.session = session
        self.vaultName = vaultName
        self.today = today
        end = CivilDate.date(from: today.string) ?? Date()
        begin = CivilDate.date(from: CivilDay(year: today.year, month: 1, day: 1).string) ?? Date()
    }

    // MARK: Options

    var beginString: String? { choosing && hasBegin ? CivilDate.string(from: begin) : nil }
    var endString: String? { choosing && hasEnd ? CivilDate.string(from: end) : nil }

    /// Why the range can't be exported, or `nil`.
    var rangeError: String? {
        guard let b = beginString, let e = endString, b > e else { return nil }
        return "The start date is after the end date."
    }

    var canPrepare: Bool { rangeError == nil && step == .options }

    func isSelected(_ accountId: String) -> Bool { selected[accountId] != nil }
    func includesSubaccounts(_ accountId: String) -> Bool { selected[accountId] ?? false }

    func toggle(_ accountId: String) {
        if selected[accountId] == nil {
            selected[accountId] = false
        } else {
            selected[accountId] = nil
        }
        dropPrepared()
    }

    func setIncludesSubaccounts(_ accountId: String, _ include: Bool) {
        guard selected[accountId] != nil else { return }
        selected[accountId] = include
        dropPrepared()
    }

    /// Select or clear every account in `ids` (an implicit parent's accounts).
    func toggleAll(_ ids: [String]) {
        let allSelected = !ids.isEmpty && ids.allSatisfy { selected[$0] != nil }
        for id in ids { selected[id] = allSelected ? nil : false }
        dropPrepared()
    }

    var exportRequest: ExportRequest {
        ExportRequest(
            format: format,
            beginDate: beginString,
            endDate: endString,
            accounts: choosing
                ? selected.sorted { $0.key < $1.key }.map {
                    ExportAccount(accountId: $0.key, includeSubaccounts: $0.value)
                }
                : [],
            exportDate: today.string
        )
    }

    // MARK: Preparing

    /// Build the export from one snapshot (FR-012). A result from an older
    /// request, a cancel or an ended session is dropped.
    func prepare(client: LdgrClient) async {
        guard canPrepare, let session, client.session == session else { return }
        request += 1
        let mine = request
        step = .preparing
        errorMessage = nil
        #if DEBUG
        // Held until the test cancels (or a lock ends it), not for a fixed time a
        // slow runner can outlast before its tap lands.
        while UITestHooks.slowsExport, mine == request, step == .preparing {
            do { try await Task.sleep(for: .milliseconds(100)) } catch { break }
        }
        #endif
        guard mine == request, step == .preparing else { return }
        do {
            let export = try await client.exportLedger(exportRequest, session: session)
            guard mine == request, step == .preparing, client.session == session else { return }
            result = export
            step = .review
        } catch LdgrClientError.cancelled, LdgrClientError.vaultLocked {
            guard mine == request else { return }
            step = .options
        } catch {
            guard mine == request else { return }
            errorMessage = error.localizedDescription
            step = .options
        }
    }

    /// Stop preparing: the core stops at its next check (FR-015).
    func cancelPreparing(client: LdgrClient) {
        guard step == .preparing else { return }
        request += 1
        client.cancelExport()
        step = .options
    }

    /// Back to the options; the prepared bytes are dropped.
    func back() {
        dropPrepared()
    }

    // MARK: Saving

    /// The bytes to save: only when nothing stops the export.
    var content: Data? { result?.content }

    var fileExtension: String { format == .journal ? "journal" : "csv" }

    /// `<vault name> <date>.journal`, with characters file names can't hold
    /// replaced by `-`.
    var suggestedFileName: String {
        let name = vaultName.isEmpty ? "ldgr" : vaultName
        let safe = String(name.map { "/\\:?*\"<>|".contains($0) || $0.isNewline ? "-" : $0 })
        return "\(safe) \(today.string).\(fileExtension)"
    }

    func savingStarted() {
        guard step == .review, content != nil else { return }
        step = .saving
    }

    /// The save interface finished: `saved` when the file was written.
    func savingFinished(saved: Bool, error: String? = nil) {
        guard step == .saving else { return }
        errorMessage = error
        step = saved ? .done : .review
    }

    /// Drop everything read (Cancel, lock, or the sheet closing).
    func discard(client: LdgrClient) {
        if step == .preparing { client.cancelExport() }
        request += 1
        result = nil
        step = .options
    }

    private func dropPrepared() {
        guard step == .review || step == .done else { return }
        result = nil
        step = .options
    }
}

extension ExportProblem {
    /// The reason in words, for the review screen.
    var reason: String {
        switch kind {
        case .description: Self.descriptionReason(description ?? "")
        case .code: "The bank's transaction id contains a closing parenthesis or a line break."
        case .amount: "An amount can't be read, or the transaction doesn't balance."
        case .accountName: "This account's name would merge with another account, or doesn't match its type."
        case .total: "A total in \(commodity ?? "a commodity") is too large or too precise to write exactly."
        case .price: "A price for \(commodity ?? "a commodity") can't be read, or there are two on the same day."
        case .other: "This can't be exported exactly."
        }
    }

    static func descriptionReason(_ text: String) -> String {
        if text.isEmpty { return "The description is empty." }
        if text.contains(";") { return "The description contains a semicolon (;)." }
        if text.contains(where: \.isNewline) { return "The description contains a line break." }
        if text.first?.isWhitespace == true || text.last?.isWhitespace == true {
            return "The description starts or ends with a space."
        }
        if text.hasPrefix("*") || text.hasPrefix("!") || text.hasPrefix("(") {
            return "The description starts with \(text.prefix(1)), which would be read as a status or code."
        }
        return "The description or note can't be written exactly."
    }
}
