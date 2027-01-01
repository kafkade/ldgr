import Foundation
import LdgrSwift

/// The Dashboard's state (spec 008): the figures at today from one snapshot,
/// computed in Rust. Nothing is persisted (N-03); the model is discarded
/// with the unlocked UI when the vault locks.
@MainActor
@Observable
final class DashboardModel {
    private(set) var result: Dashboard?
    private(set) var isLoading = false
    var errorMessage: String?
    /// Changes with every published result, so the view can report it shown.
    private(set) var shownLoad = 0

    private var request = 0

    #if DEBUG
    /// For `ReportsPerformanceUITests` (`LDGR_PERF=1`): the last dashboard
    /// drawn, as "load|ms" from its request to the main-queue turn after the
    /// update that shows it. No amounts or names.
    private(set) var debugShown = ""
    private var debugRequested: ContinuousClock.Instant?
    #endif

    /// Load the Dashboard at `today`. A result for an older request, or from
    /// a session that has since ended, is dropped; a lock clears it.
    func load(client: LdgrClient, today: CivilDay = .reportsToday) async {
        request += 1
        let mine = request
        let session = client.session
        guard session != nil else {
            result = nil
            return
        }
        isLoading = true
        defer { if mine == request { isLoading = false } }
        #if DEBUG
        if debugRequested == nil { debugRequested = .now }
        #endif
        do {
            let loaded = try await client.dashboard(today: today.string, session: session)
            guard mine == request, !Task.isCancelled, client.session == session else { return }
            result = loaded
            errorMessage = nil
            shownLoad = mine
        } catch LdgrClientError.cancelled, LdgrClientError.vaultLocked {
            if mine == request { result = nil }
        } catch {
            guard mine == request, !Task.isCancelled else { return }
            errorMessage = error.localizedDescription
        }
    }

    /// The view drew load `load`.
    func markShown(load: Int) {
        #if DEBUG
        guard load == shownLoad, let start = debugRequested else { return }
        debugRequested = nil
        let elapsed = ContinuousClock.now - start
        let ms = Double(elapsed.components.seconds) * 1000
            + Double(elapsed.components.attoseconds) / 1e15
        debugShown = "\(load)|\(String(format: "%.1f", ms))"
        #endif
    }
}
