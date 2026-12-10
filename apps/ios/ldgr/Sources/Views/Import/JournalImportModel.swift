import Foundation
import LdgrSwift

/// State of one hledger journal import (R-09): preview, then commit the same
/// bytes with the preview's fingerprint. Rust does all the reading, checking
/// and writing; this holds what the screen shows.
@MainActor
@Observable
final class JournalImportModel {
    let picked: PickedStatement

    private(set) var preview: JournalPreview?
    private(set) var isWorking = false
    var errorMessage: String?
    private(set) var result: JournalImportResult?

    init(picked: PickedStatement) {
        self.picked = picked
    }

    var canCommit: Bool { preview?.importable == true && !isWorking && result == nil }

    /// Issues and assertion failures, in line order.
    var problemCount: Int { preview?.issues.count ?? 0 }

    /// The strip's sentence: ready, or why nothing will be imported.
    var readiness: String {
        guard let preview else { return "Checking the journal…" }
        guard preview.importable else {
            let n = preview.issues.count
            if n == 0 { return "Nothing to import" }
            return n == 1 ? "1 problem · nothing will be imported" : "\(n) problems · nothing will be imported"
        }
        var sentence = preview.transactions == 1 ? "Ready to import 1" : "Ready to import \(preview.transactions)"
        let duplicates = preview.likelyDuplicates
        if duplicates > 0 {
            sentence += duplicates == 1 ? " · 1 looks already imported" : " · \(duplicates) look already imported"
        }
        return sentence
    }

    /// The assertion failure reported on `line`, if the issue there is one.
    func assertionFailure(at line: Int) -> JournalAssertionFailure? {
        preview?.assertionFailures.first { $0.line == line }
    }

    func runPreview(client: LdgrClient) async {
        isWorking = true
        defer { isWorking = false }
        do {
            preview = try await client.previewJournal(picked.data, session: picked.session)
        } catch LdgrClientError.cancelled, LdgrClientError.vaultLocked {
        } catch {
            errorMessage = error.localizedDescription
        }
    }

    func commit(client: LdgrClient) async {
        guard let preview, preview.importable else { return }
        isWorking = true
        errorMessage = nil
        let outcome: Result<JournalImportResult, LdgrClientError>
        do {
            outcome = .success(
                try await client.commitJournal(picked.data, fingerprint: preview.fingerprint, session: picked.session)
            )
        } catch {
            outcome = .failure(error)
        }
        isWorking = false
        switch outcome {
        case .success(let result):
            self.result = result
        case .failure(.conflict):
            await runPreview(client: client)
            errorMessage = "The ledger changed since the preview. Check the import again, then import."
        case .failure(.cancelled), .failure(.vaultLocked):
            break
        case .failure(let error):
            errorMessage = error.localizedDescription
        }
    }
}
