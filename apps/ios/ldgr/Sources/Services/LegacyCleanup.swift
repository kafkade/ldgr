import Foundation

/// Removes plaintext summaries earlier builds left outside the vault (R-03).
///
/// Earlier builds wrote widget data (`widgetData`, `vaultUnlocked`) to the
/// `group.com.kafkade.ldgr` App Group's shared preferences. The app keeps the
/// App Group entitlement only so this cleanup can reach that container; nothing
/// writes there any more (the widget and Siri writers are excluded from the
/// build). It also deletes the Keychain item earlier builds used for biometric
/// unlock. The plaintext `vault.db.plaintext.bak` is removed by the vault
/// itself, only after the encrypted store opens with its key.
///
/// Idempotent; runs at every launch. Removes app-owned copies only, not
/// historical OS backups.
enum LegacyCleanup {
    static let appGroupId = "group.com.kafkade.ldgr"
    /// Every key earlier builds wrote to the App Group's preferences.
    static let appGroupKeys = ["widgetData", "vaultUnlocked"]

    enum Outcome: Equatable, Sendable {
        /// Known legacy data was removed (or none was there).
        case cleaned(removedKeys: Int)
        /// The App Group container isn't reachable (missing entitlement or
        /// provisioning); nothing was touched.
        case containerUnavailable
    }

    /// The result of the last run, for Settings (no financial data).
    nonisolated(unsafe) static var lastOutcome: Outcome?

    /// Run against the real App Group and Keychain.
    @discardableResult
    static func run() -> Outcome {
        KeychainManager.deleteLegacySessionKey()
        let container = FileManager.default.containerURL(
            forSecurityApplicationGroupIdentifier: appGroupId
        )
        let outcome = clean(containerURL: container, defaults: UserDefaults(suiteName: appGroupId))
        lastOutcome = outcome
        return outcome
    }

    /// Remove the known keys from `defaults`, but only if `containerURL` shows
    /// the App Group is actually reachable: without the entitlement,
    /// `UserDefaults(suiteName:)` silently falls back to the app's own
    /// container and would "succeed" without reaching the old data.
    static func clean(containerURL: URL?, defaults: UserDefaults?) -> Outcome {
        guard containerURL != nil, let defaults else { return .containerUnavailable }
        var removed = 0
        for key in appGroupKeys where defaults.object(forKey: key) != nil {
            defaults.removeObject(forKey: key)
            removed += 1
        }
        return .cleaned(removedKeys: removed)
    }
}
