import Foundation
import LdgrSwift

/// A picked statement waiting to be imported, bound to the session it was
/// picked in. Its bytes live only in memory.
struct PickedStatement: Identifiable {
    let id = UUID()
    let fileName: String
    let data: Data
    let session: UInt64
}

/// State of one statement import (R-07, R-08): set up (account, currency and,
/// for CSV, the column mapping), preview, choose, commit. Rust does all the
/// reading, matching and writing; this holds the user's choices.
@MainActor
@Observable
final class StatementImportModel {
    /// The user's choice for one previewed row.
    struct Choice: Equatable {
        /// `nil` until decided (uncertain rows start undecided).
        var include: Bool?
        /// The other side's account; `nil` takes the suggestion.
        var counterAccountId: String?
    }

    let picked: PickedStatement
    let kind: StatementKind

    var accountId: String?
    var commodity = ""
    private(set) var inspection: CsvInspection?
    private(set) var profiles: [ImportProfile] = []
    /// The saved profile in use, if any.
    var profileId: String?
    var mapping = CsvMapping()
    var saveProfile = true
    var profileName = ""

    private(set) var preview: ImportPreview?
    var choices: [Int: Choice] = [:]
    private(set) var isWorking = false
    var errorMessage: String?
    private(set) var result: ImportResult?

    init(picked: PickedStatement) {
        self.picked = picked
        kind = LdgrImport.kind(of: picked.data)
        profileName = (picked.fileName as NSString).deletingPathExtension
    }

    // MARK: Setup

    /// Load profiles and, for CSV, a sample and suggested mapping. A saved
    /// profile made from the same headings is applied.
    func start(client: LdgrClient) async {
        await run {
            profiles = try await client.importProfiles(session: picked.session)
            guard kind == .csv else { return }
            let inspection = try await client.inspectCSV(picked.data, session: picked.session)
            self.inspection = inspection
            if let id = inspection.profileId, let profile = profiles.first(where: { $0.id == id }) {
                apply(profile)
            } else if let suggested = inspection.suggested {
                mapping = suggested
            } else if let format = inspection.dateFormats.first {
                mapping.dateFormat = format
            }
        }
    }

    func apply(_ profile: ImportProfile) {
        profileId = profile.id
        profileName = profile.name
        mapping = profile.mapping
        if let account = profile.accountId { accountId = account }
        if let commodity = profile.commodity { self.commodity = commodity }
    }

    /// The account's commodity becomes the import's when it has one;
    /// otherwise, with no currency chosen yet, the one its postings use, so
    /// duplicates are checked against what's already there.
    func accountChanged(_ account: Account?, usualCommodity: String?) {
        if let own = account?.commodity, !own.isEmpty {
            commodity = own
        } else if commodity.trimmingCharacters(in: .whitespaces).isEmpty, let usualCommodity {
            commodity = usualCommodity
        }
    }

    var canPreview: Bool { accountId != nil && !isWorking }

    /// Rows of the sample after the headings.
    var sampleRows: [[String]] {
        Array((inspection?.sample ?? []).dropFirst(mapping.headerRows))
    }

    /// The heading row, if the mapping skips one.
    var headings: [String]? {
        guard mapping.headerRows > 0, let sample = inspection?.sample, sample.count >= mapping.headerRows else {
            return nil
        }
        return sample[mapping.headerRows - 1]
    }

    var columnCount: Int { max(inspection?.columnCount ?? 0, 1) }

    /// "Description", or "Column 2" without headings: a chosen column.
    func columnName(_ column: Int) -> String {
        if let headings, column < headings.count, !headings[column].isEmpty { return headings[column] }
        return "Column \(column + 1)"
    }

    /// "Column 2 · Description — WHOLE FOODS", for column pickers.
    func columnLabel(_ column: Int) -> String {
        func cell(_ row: [String]?) -> String? {
            guard let row, column < row.count, !row[column].isEmpty else { return nil }
            return row[column]
        }
        var label = "Column \(column + 1)"
        if let heading = cell(headings) { label += " · \(heading)" }
        if let example = cell(sampleRows.first) { label += " — \(example)" }
        return label
    }

    private var source: StatementSource? {
        guard let accountId else { return nil }
        let symbol = commodity.trimmingCharacters(in: .whitespaces)
        return StatementSource(
            data: picked.data, kind: kind, mapping: kind == .csv ? mapping : nil,
            accountId: accountId, commodity: symbol.isEmpty ? nil : symbol
        )
    }

    // MARK: Preview

    /// Read and classify the statement. Choices already made for rows that
    /// read the same are kept.
    func runPreview(client: LdgrClient, accountCommodity: String?) async {
        await run {
            guard var source else { return }
            var preview = try await client.previewStatement(source, session: picked.session)
            // An OFX file names its currency: use it when nothing else says.
            if let currency = preview.statementCurrency, source.commodity == nil,
               (accountCommodity ?? "").isEmpty {
                commodity = currency
                source.commodity = currency
                preview = try await client.previewStatement(source, session: picked.session)
            }
            let old = self.preview
            var choices: [Int: Choice] = [:]
            for row in preview.rows {
                if let previous = old?.rows.first(where: { $0.id == row.id }), Self.same(previous, row),
                   let kept = self.choices[row.id] {
                    choices[row.id] = kept
                } else {
                    choices[row.id] = Choice(include: row.status == .uncertain ? nil : row.status == .new)
                }
            }
            self.choices = choices
            self.preview = preview
        }
    }

    private static func same(_ a: ImportRow, _ b: ImportRow) -> Bool {
        a.line == b.line && a.status == b.status && a.matched?.transactionId == b.matched?.transactionId
    }

    func backToSetup() {
        preview = nil
        choices = [:]
    }

    var rows: [ImportRow] { preview?.rows ?? [] }

    func rows(_ status: ImportRowStatus) -> [ImportRow] { rows.filter { $0.status == status } }

    var undecidedCount: Int { rows.filter { $0.status == .uncertain && choices[$0.id]?.include == nil }.count }

    var importCount: Int { rows.filter { choices[$0.id]?.include == true }.count }

    var canCommit: Bool { preview != nil && undecidedCount == 0 && importCount > 0 && !isWorking }

    // MARK: Rules (R-08)

    /// Always use `accountId` for this payee: a "contains" rule, then preview
    /// again so it applies (the row's own choice is cleared so the rule shows).
    func addRule(for row: ImportRow, accountId: String, client: LdgrClient, accountCommodity: String?) async {
        await run {
            _ = try await client.addImportRule(
                pattern: row.description, matchType: .contains, account: accountId, session: picked.session
            )
        }
        guard errorMessage == nil else { return }
        choices[row.id]?.counterAccountId = nil
        await runPreview(client: client, accountCommodity: accountCommodity)
    }

    // MARK: Commit

    /// Import the chosen rows, then save the CSV mapping as a profile if
    /// asked. A ledger changed since the preview is previewed again.
    func commit(client: LdgrClient, accountCommodity: String?) async {
        guard let source, let preview else { return }
        let decisions = preview.rows.map { row in
            let choice = choices[row.id] ?? Choice()
            let action: ImportAction = switch choice.include {
            case .none: .automatic
            case .some(true): .include
            case .some(false): .skip
            }
            return ImportDecision(row: row, action: action, counterAccount: choice.counterAccountId)
        }
        isWorking = true
        errorMessage = nil
        let outcome: Result<ImportResult, LdgrClientError>
        do {
            outcome = .success(try await client.commitStatement(source, decisions: decisions, session: picked.session))
        } catch {
            outcome = .failure(error)
        }
        isWorking = false
        switch outcome {
        case .success(let result):
            await saveProfileIfNeeded(client: client, header: preview.header)
            self.result = result
        case .failure(.conflict):
            await runPreview(client: client, accountCommodity: accountCommodity)
            errorMessage = "The ledger changed since the preview. Check the rows again, then import."
        case .failure(.cancelled), .failure(.vaultLocked):
            break
        case .failure(let error):
            errorMessage = error.localizedDescription
        }
    }

    private func saveProfileIfNeeded(client: LdgrClient, header: [String]?) async {
        guard kind == .csv, saveProfile, let accountId else { return }
        let symbol = commodity.trimmingCharacters(in: .whitespaces)
        let commodity = symbol.isEmpty ? nil : symbol
        do {
            if let id = profileId, let current = profiles.first(where: { $0.id == id }) {
                guard current.mapping != mapping || current.accountId != accountId
                    || current.commodity != commodity || current.name != profileName else { return }
                _ = try await client.updateImportProfile(
                    id: id, expectedVersion: current.version, name: profileName, accountId: accountId,
                    commodity: commodity, mapping: mapping, header: header ?? current.header,
                    session: picked.session
                )
            } else {
                _ = try await client.addImportProfile(
                    name: profileName, accountId: accountId, commodity: commodity, mapping: mapping,
                    header: header, session: picked.session
                )
            }
        } catch .cancelled, .vaultLocked {
        } catch {
            errorMessage = "Imported, but the profile wasn't saved: \(error.localizedDescription)"
        }
    }

    private func run(_ body: () async throws -> Void) async {
        isWorking = true
        errorMessage = nil
        defer { isWorking = false }
        do {
            try await body()
        } catch LdgrClientError.cancelled, LdgrClientError.vaultLocked {
        } catch {
            errorMessage = error.localizedDescription
        }
    }
}
