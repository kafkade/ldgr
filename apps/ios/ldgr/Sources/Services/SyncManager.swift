import Foundation
import LdgrSwift

/// Manages sync state and operations, observed by the sync UI.
///
/// Sync is a two-phase cycle over **encrypted batch blobs** (issues #200/#201):
/// the vault composes pending events into a blob (`exportPendingBatch`), the
/// transport uploads/downloads opaque blobs, and the vault applies downloaded
/// blobs (`ingestBatch`, which persists conflicts for review). The network seam
/// is the injected ``SyncTransport`` — a real ``ServerSyncTransport`` when the
/// user has configured + authenticated a server, otherwise ``NoSyncTransport``.
///
/// Self-hosted server sync is dormant in alpha builds (ADR-012 D-11): unless the
/// app is compiled with `LDGR_SERVER_SYNC`, the transport is always
/// ``NoSyncTransport`` and ``sync(client:)`` does nothing, so pending changes stay
/// pending until the iCloud transport lands.
@MainActor
@Observable
final class SyncManager {
    private(set) var status: SyncStatus?
    private(set) var conflicts: [SyncConflict] = []
    private(set) var isSyncing = false
    private(set) var isServerConfigured = false
    var errorMessage: String?

    /// Network seam for sync — uploads/downloads opaque encrypted batch blobs.
    ///
    /// Deliberately blob-oriented (not event-oriented): the vault's
    /// `exportPendingBatch`/`ingestBatch` own event composition and conflict
    /// persistence, so the transport only moves bytes. This keeps it trivial to
    /// mock and isolates all networking to ``ServerSyncTransport``.
    protocol SyncTransport: Sendable {
        /// Upload one composed batch blob.
        func push(batchId: String, ciphertext: Data) async throws
        /// List remote batches newer than `since` (excluding our own device),
        /// download each, and return the blobs plus the advanced cursor.
        func fetchRemoteBatches(since: String?) async throws -> (blobs: [Data], cursor: String?)
    }

    /// Transport used when sync is unavailable — never produces or consumes data.
    /// ``sync(client:)`` refuses to run with it, so it can't mark events synced.
    struct NoSyncTransport: SyncTransport {
        func push(batchId: String, ciphertext: Data) async throws {}

        func fetchRemoteBatches(since: String?) async throws -> (blobs: [Data], cursor: String?) {
            ([], since)
        }
    }

    private var transport: SyncTransport
    private var vaultId: String?
    /// Incremented on every `configure`, so a configure that finished after a
    /// newer one doesn't overwrite it.
    private var configuration = 0
    /// Revoked by `invalidate()`, so store writes a cycle has queued against the
    /// retired transport are refused when the store gets to them.
    private var ticket = SyncTicket()

    init(transport: SyncTransport = NoSyncTransport(), vaultId: String? = nil) {
        self.transport = transport
        self.vaultId = vaultId
        self.isServerConfigured = !(transport is NoSyncTransport)
    }

    // MARK: - Configuration

    /// Rebuild the transport from persisted ``ServerConfig`` + the Keychain
    /// session token. Falls back to ``NoSyncTransport`` when the server is not
    /// fully configured or the user is not signed in.
    ///
    /// Call this on appear and after a successful sign-in / sign-out.
    func configure(client: LdgrClient) async {
        // Retire the current transport before suspending: no cycle can start
        // against it, and a running cycle sees a new configuration.
        invalidate()
        #if LDGR_SERVER_SYNC
        let attempt = configuration
        let config = ServerConfigStore.load()
        let token = KeychainManager.retrieveServerAuthToken()
        let deviceId = try? await client.syncStatus().deviceId
        guard attempt == configuration else { return }
        guard config.isComplete,
              let baseURL = config.baseURLValue,
              let token,
              let deviceId
        else {
            transport = NoSyncTransport()
            vaultId = nil
            isServerConfigured = false
            return
        }

        let syncClient = LdgrSync.makeSession(baseURL: baseURL, token: token)
        transport = ServerSyncTransport(
            client: syncClient,
            vaultId: config.vaultId,
            deviceId: deviceId
        )
        vaultId = config.vaultId
        isServerConfigured = true
        #else
        transport = NoSyncTransport()
        vaultId = nil
        isServerConfigured = false
        #endif
    }

    /// Stop syncing with the current transport right away (sign-out, or before
    /// a reconfiguration completes).
    func invalidate() {
        ticket.revoke()
        ticket = SyncTicket()
        configuration += 1
        transport = NoSyncTransport()
        vaultId = nil
        isServerConfigured = false
    }

    // MARK: - Status

    /// Refresh sync status + conflicts from the vault.
    func refreshStatus(client: LdgrClient) async {
        do {
            let newStatus = try await client.syncStatus()
            let newConflicts = try await client.listConflicts()
            status = newStatus
            conflicts = newConflicts
            errorMessage = nil
        } catch {
            errorMessage = error.localizedDescription
        }
    }

    // MARK: - Sync

    /// Perform a full sync cycle: push the pending batch, then pull + apply
    /// remote batches.
    ///
    /// Push: compose pending events into one encrypted blob; if non-empty,
    /// upload it and mark those events synced. Pull: list/fetch remote blobs
    /// (excluding our own device) and ingest each — ingest persists any
    /// conflicts into the vault, which ``refreshStatus(client:)`` then surfaces.
    func sync(client: LdgrClient) async {
        // Never export with no real transport: the push would "succeed" without
        // uploading anything and the events would be marked synced and lost.
        guard !isSyncing, isServerConfigured, !(transport is NoSyncTransport) else { return }
        isSyncing = true
        defer { isSyncing = false }

        // The batch calls exist only in the dormant server-sync build.
        #if LDGR_SERVER_SYNC
        // Pin the cycle to this configuration and store session: a sign-out or
        // lock while a step is awaited must not let the cycle acknowledge,
        // ingest or advance the cursor against a different one.
        let transport = self.transport
        let cycleVault = vaultId
        let cycleConfiguration = configuration
        let ticket = self.ticket
        guard let session = client.session else { return }
        let stillCurrent = { [weak self] in
            self?.configuration == cycleConfiguration && client.session == session
        }

        do {
            // ── Push ──────────────────────────────────────────────────────────
            if let batch = try await client.exportPendingBatch(session: session, ticket: ticket) {
                guard stillCurrent() else { return }
                try await transport.push(batchId: batch.batchId, ciphertext: batch.ciphertext)
                guard stillCurrent() else { return }
                let eventIds = batch.eventIds
                try await client.markEventsSynced(eventIds: eventIds, session: session, ticket: ticket)
            }

            // ── Pull ──────────────────────────────────────────────────────────
            guard stillCurrent() else { return }
            let (blobs, cursor) = try await transport.fetchRemoteBatches(since: currentCursor)
            for blob in blobs {
                guard stillCurrent() else { return }
                _ = try await client.ingestBatch(ciphertext: blob, session: session, ticket: ticket)
            }
            guard stillCurrent(), vaultId == cycleVault else { return }
            currentCursor = cursor

            await refreshStatus(client: client)
        } catch {
            errorMessage = error.localizedDescription
        }
        #endif
    }

    /// Resolve a conflict and refresh status.
    func resolveConflict(
        client: LdgrClient,
        conflictId: String,
        resolution: ConflictResolution
    ) async {
        do {
            try await client.resolveConflict(id: conflictId, resolution: resolution)
            await refreshStatus(client: client)
        } catch {
            errorMessage = error.localizedDescription
        }
    }

    // MARK: - Pull cursor (per-vault, persisted)

    private var currentCursor: String? {
        get {
            #if LDGR_SERVER_SYNC
            vaultId.flatMap { ServerConfigStore.sinceCursor(vaultId: $0) }
            #else
            nil
            #endif
        }
        set {
            #if LDGR_SERVER_SYNC
            guard let vaultId else { return }
            ServerConfigStore.setSinceCursor(newValue, vaultId: vaultId)
            #endif
        }
    }
}

#if LDGR_SERVER_SYNC

/// Real network transport backed by the authenticated ``LdgrSyncClient``.
///
/// Holds the vault id and our *local* device id. The device id is used both as
/// the path segment when uploading our batches and to exclude our own batches
/// when pulling (a device never needs to re-ingest what it produced).
struct ServerSyncTransport: SyncManager.SyncTransport {
    let client: LdgrSyncSession
    let vaultId: String
    let deviceId: String

    func push(batchId: String, ciphertext: Data) async throws {
        _ = try await client.putBatch(
            vaultId: vaultId,
            deviceId: deviceId,
            batchId: batchId,
            ciphertext: ciphertext
        )
    }

    func fetchRemoteBatches(since: String?) async throws -> (blobs: [Data], cursor: String?) {
        let metas = try await client.listRemoteBatches(
            vaultId: vaultId,
            since: since,
            deviceId: nil,
            limit: nil
        )

        var blobs: [Data] = []
        var cursor = since
        for meta in metas {
            // Advance the cursor past every batch we observe (including our own)
            // so we don't re-list them next time.
            if let modifiedAt = meta.modifiedAt,
               cursor == nil || modifiedAt > cursor! {
                cursor = modifiedAt
            }
            // Skip batches this device produced — already applied locally.
            guard meta.deviceId != deviceId else { continue }

            let blob = try await client.getBatch(
                vaultId: vaultId,
                deviceId: meta.deviceId,
                batchId: meta.batchId
            )
            blobs.append(blob)
        }
        return (blobs, cursor)
    }
}
#endif
