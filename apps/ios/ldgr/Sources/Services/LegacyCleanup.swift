import Foundation

/// Removes plaintext summaries earlier builds left outside the vault (R-03).
///
/// Earlier builds wrote widget data (`widgetData`, `vaultUnlocked`) to the
/// `group.com.kafkade.ldgr` App Group's shared preferences. The app keeps the
/// App Group entitlement only so this cleanup can reach that container; nothing
/// writes there any more (the widget and Siri writers are excluded from the
/// build). It also deletes the Keychain items earlier builds used for
/// biometric unlock (`vault-device-key-v1` and the older `vault-session-key`):
/// they hold a key of the earlier vault format, which this build never opens
/// (spec 003, research R11); and the per-library `vault-key.<hex>` and
/// `key-header.<hex>` items of earlier spec 003 builds, replaced by
/// ``VaultKeychain``'s `vault.<hex>` and `header-seen.<hex>`. An earlier
/// build's vault files are left alone; only the explicit reset removes them.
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
        removeLegacyKeychainItems()
        let container = FileManager.default.containerURL(
            forSecurityApplicationGroupIdentifier: appGroupId
        )
        let outcome = clean(containerURL: container, defaults: UserDefaults(suiteName: appGroupId))
        lastOutcome = outcome
        return outcome
    }

    /// Delete the earlier builds' items: the fixed legacy accounts and, of
    /// `accounts` (every ldgr item there is), those named `vault-key.<hex>` or
    /// `key-header.<hex>`. Listing and deleting never prompt.
    static func removeLegacyKeychainItems(
        accounts: () -> [String] = KeychainManager.accounts,
        delete: (String) -> Void = { try? KeychainManager.deleteItem(account: $0) }
    ) {
        let perLibrary = accounts().filter { account in
            KeychainManager.legacyAccountPrefixes.contains { account.hasPrefix($0) }
        }
        (KeychainManager.legacyAccounts + perLibrary).forEach(delete)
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
