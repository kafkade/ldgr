import Foundation

/// The one app-owned place a plaintext export touches disk (R-13, N-03;
/// spec 002 FR-009, FR-010).
///
/// The iPhone's document picker needs a file to export, so the bytes are
/// written to `Library/Caches/ExportStaging/` — not shown in Files, never in
/// `Documents` (so no Quick Look or thumbnails), excluded from backups, and
/// readable only while the device is unlocked — and deleted as soon as the
/// picker finishes. ``purge()`` empties the folder at launch, on lock and
/// when an export ends, so a forced quit is cleaned up at the next launch.
/// The Mac writes straight to the file the owner chose and stages nothing:
/// ``stage(_:named:)`` exists on iPhone only, and ``purge()`` is a no-op there
/// unless an older build left a folder behind.
enum ExportStaging {
    enum StagingError: LocalizedError {
        case unwritable

        var errorDescription: String? { "The export couldn't be prepared for saving." }
    }

    /// `Library/Caches/ExportStaging/`.
    static var folder: URL {
        let caches = FileManager.default.urls(for: .cachesDirectory, in: .userDomainMask).first
            ?? FileManager.default.temporaryDirectory
        return caches.appendingPathComponent("ExportStaging", isDirectory: true)
    }

    #if os(iOS)
    /// Write `data` as `name` in the staging folder, protected and excluded
    /// from backups. Any earlier staged file is removed first.
    static func stage(_ data: Data, named name: String) throws -> URL {
        purge()
        var dir = folder
        do {
            try FileManager.default.createDirectory(at: dir, withIntermediateDirectories: true)
            try excludeFromBackup(&dir)
            var file = dir.appendingPathComponent(name, isDirectory: false)
            try data.write(to: file, options: [.completeFileProtection, .withoutOverwriting])
            try excludeFromBackup(&file)
            return file
        } catch {
            purge()
            throw StagingError.unwritable
        }
    }
    #endif

    /// Remove every staged file. Nothing else is touched.
    static func purge() {
        try? FileManager.default.removeItem(at: folder)
    }

    /// The files in the staging folder (UI tests and the cleanup checks).
    static func stagedCount() -> Int {
        (try? FileManager.default.contentsOfDirectory(atPath: folder.path).count) ?? 0
    }

    #if os(iOS)
    private static func excludeFromBackup(_ url: inout URL) throws {
        var values = URLResourceValues()
        values.isExcludedFromBackup = true
        try url.setResourceValues(values)
    }
    #endif
}
