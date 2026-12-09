import Foundation

/// Reads a picked statement file into memory and removes the copies the
/// system makes of picked files (release-alpha N-03).
///
/// ldgr never writes a statement to disk: the bytes go straight to Rust and
/// are dropped with the import screen (on cancel, failure, commit or lock).
/// The document picker and "Open in" may still leave copies in the app's
/// container (`tmp/<bundle id>-Inbox`, `Documents/Inbox`); ``read(_:)`` removes
/// the one it read and ``purge()`` removes any left over. Purge runs at launch,
/// on lock and whenever an import ends, so a forced quit is cleaned up at the
/// next launch.
enum ImportStaging {
    /// The largest statement accepted (matches the Rust limit).
    static let maxBytes = 16 * 1024 * 1024

    enum ReadError: LocalizedError {
        case tooLarge
        case unreadable

        var errorDescription: String? {
            switch self {
            case .tooLarge: "The file is larger than 16 MB."
            case .unreadable: "The file couldn't be read."
            }
        }
    }

    /// The file's bytes. A copy inside the app's container is removed.
    static func read(_ url: URL) throws -> Data {
        let scoped = url.startAccessingSecurityScopedResource()
        defer {
            if scoped { url.stopAccessingSecurityScopedResource() }
            removeIfOwned(url)
        }
        var coordinationError: NSError?
        var result: Result<Data, Error> = .failure(ReadError.unreadable)
        NSFileCoordinator().coordinate(readingItemAt: url, options: [.withoutChanges], error: &coordinationError) { file in
            result = Result {
                let size = try file.resourceValues(forKeys: [.fileSizeKey]).fileSize ?? 0
                guard size <= maxBytes else { throw ReadError.tooLarge }
                let data = try Data(contentsOf: file, options: [.uncached])
                guard data.count <= maxBytes else { throw ReadError.tooLarge }
                return data
            }
        }
        if coordinationError != nil { throw ReadError.unreadable }
        return try result.get()
    }

    /// Remove picked-file copies left in the app's container.
    static func purge() {
        let fm = FileManager.default
        guard let documents = fm.urls(for: .documentDirectory, in: .userDomainMask).first else { return }
        purge(documents: documents, temporary: fm.temporaryDirectory)
    }

    /// Remove `documents/Inbox` and every `*-Inbox` folder in `temporary`.
    /// Nothing else is touched.
    static func purge(documents: URL, temporary: URL) {
        let fm = FileManager.default
        try? fm.removeItem(at: documents.appendingPathComponent("Inbox"))
        let entries = (try? fm.contentsOfDirectory(at: temporary, includingPropertiesForKeys: nil)) ?? []
        for entry in entries where entry.lastPathComponent.hasSuffix("-Inbox") {
            try? fm.removeItem(at: entry)
        }
    }

    /// Delete `url` if it's a copy inside this app's temporary or Inbox
    /// folders (never a file the user picked in place).
    private static func removeIfOwned(_ url: URL) {
        let fm = FileManager.default
        let path = url.standardizedFileURL.resolvingSymlinksInPath().path
        var owned = [fm.temporaryDirectory]
        if let documents = fm.urls(for: .documentDirectory, in: .userDomainMask).first {
            owned.append(documents.appendingPathComponent("Inbox"))
        }
        let inside = owned.contains { dir in
            let root = dir.standardizedFileURL.resolvingSymlinksInPath().path
            return path.hasPrefix(root.hasSuffix("/") ? root : root + "/")
        }
        if inside { try? fm.removeItem(at: url) }
    }
}
