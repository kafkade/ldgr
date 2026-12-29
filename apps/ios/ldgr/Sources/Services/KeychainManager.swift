import Foundation
import KafkadeKeychain
import LocalAuthentication
import Security

/// ldgr's own Keychain code: the dormant server credentials, the existence
/// check and the sweeps that `KafkadeKeychain` doesn't do. The vault's items
/// are ``VaultKeychain``'s.
///
/// On macOS every query opts into the **data protection keychain** so items
/// behave as on iOS (see `baseQuery`).
enum KeychainManager {
    private static let service = VaultKeychain.service
    /// Biometric items of earlier builds, deleted by ``LegacyCleanup``.
    static let legacyAccounts = ["vault-device-key-v1", "vault-session-key"]
    /// Earlier spec 003 builds' per-library items (`vault-key.<hex>`,
    /// `key-header.<hex>`), deleted by ``LegacyCleanup``.
    static let legacyAccountPrefixes = ["vault-key.", "key-header."]
    private static let serverAuthTokenAccount = "server-auth-token"
    private static let serverDeviceIdAccount = "server-device-id"
    private static let serverSecretKeyAccount = "server-secret-key"

    // MARK: - Query base

    /// Attributes shared by every Keychain query.
    ///
    /// On macOS this opts into the **data protection keychain**
    /// (`kSecUseDataProtectionKeychain`) so that generic-password items honor
    /// `kSecAttrAccessible…ThisDeviceOnly` accessibility and access-group
    /// scoping, exactly like iOS. The legacy file-based macOS keychain silently
    /// ignores several of these attributes.
    ///
    /// It must be applied consistently to store, retrieve, and delete queries;
    /// otherwise items written to one keychain can't be found in the other.
    private static func baseQuery(account: String? = nil) -> [String: Any] {
        var query: [String: Any] = [
            kSecClass as String: kSecClassGenericPassword,
            kSecAttrService as String: service,
        ]
        if let account { query[kSecAttrAccount as String] = account }
        #if os(macOS)
        query[kSecUseDataProtectionKeychain as String] = true
        #endif
        return query
    }

    /// A context that never shows a prompt.
    private static func silentContext() -> LAContext {
        let context = LAContext()
        context.interactionNotAllowed = true
        return context
    }

    // MARK: - Existence (no prompt)

    /// Whether `item` is there, asking for its attributes only, never
    /// prompting. `KafkadeKeychain` has no such query (its own probe is
    /// internal), so ldgr keeps this one to decide whether to offer device
    /// unlock.
    @Sendable
    static func itemExists(_ item: KeychainItem) -> Bool {
        let query: [String: Any] = [
            kSecClass as String: kSecClassGenericPassword,
            kSecAttrService as String: item.service,
            kSecAttrAccount as String: item.name,
            kSecAttrAccessGroup as String: item.accessGroup,
            kSecUseDataProtectionKeychain as String: true,
            kSecAttrSynchronizable as String: false,
            kSecReturnAttributes as String: true,
            kSecUseAuthenticationContext as String: silentContext(),
        ]
        let status = SecItemCopyMatching(query as CFDictionary, nil)
        // errSecInteractionNotAllowed means the item exists but needs authentication.
        return status == errSecSuccess || status == errSecInteractionNotAllowed
    }

    /// The accounts of every ldgr item this app can reach, never prompting.
    static func accounts() -> [String] {
        var query = baseQuery()
        query[kSecMatchLimit as String] = kSecMatchLimitAll
        query[kSecReturnAttributes as String] = true
        query[kSecUseAuthenticationContext as String] = silentContext()
        var result: AnyObject?
        guard SecItemCopyMatching(query as CFDictionary, &result) == errSecSuccess,
              let items = result as? [[String: Any]] else { return [] }
        return items.compactMap { $0[kSecAttrAccount as String] as? String }
    }

    // MARK: - Delete

    /// Delete every item of this app (a vault reset): the vault key and
    /// remembered revision of every library, earlier builds' items and the
    /// dormant server credentials. Deleting never prompts.
    @Sendable
    static func deleteAll() throws {
        let status = SecItemDelete(baseQuery() as CFDictionary)
        guard status == errSecSuccess || status == errSecItemNotFound else {
            throw KeychainError.deleteFailed(status)
        }
    }

    /// Delete one item. Deleting never prompts.
    static func deleteItem(account: String) throws {
        let status = SecItemDelete(baseQuery(account: account) as CFDictionary)
        guard status == errSecSuccess || status == errSecItemNotFound else {
            throw KeychainError.deleteFailed(status)
        }
    }

    // MARK: - Server credentials (auth token + device id)
    //
    // Unlike the vault key, these are NOT biometric-gated: background
    // sync must be able to read them without a user-presence prompt. They are
    // still device-only and only readable after first unlock. The user's server
    // password is NEVER persisted — only the session token derived from it.

    /// Store the server session token (replacing any existing value).
    static func storeServerAuthToken(_ token: String) throws {
        try storeServerValue(Data(token.utf8), account: serverAuthTokenAccount)
    }

    /// Retrieve the server session token, or `nil` if none is stored.
    static func retrieveServerAuthToken() -> String? {
        guard let data = retrieveServerValue(account: serverAuthTokenAccount) else { return nil }
        return String(data: data, encoding: .utf8)
    }

    /// Remove the stored server session token.
    static func deleteServerAuthToken() throws {
        try deleteServerValue(account: serverAuthTokenAccount)
    }

    /// Whether a server session token is stored.
    static func hasServerAuthToken() -> Bool {
        retrieveServerValue(account: serverAuthTokenAccount) != nil
    }

    /// Store the server-registered device id (replacing any existing value).
    static func storeServerDeviceId(_ deviceId: String) throws {
        try storeServerValue(Data(deviceId.utf8), account: serverDeviceIdAccount)
    }

    /// Retrieve the server-registered device id, or `nil` if none is stored.
    static func retrieveServerDeviceId() -> String? {
        guard let data = retrieveServerValue(account: serverDeviceIdAccount) else { return nil }
        return String(data: data, encoding: .utf8)
    }

    /// Remove the stored server device id.
    static func deleteServerDeviceId() throws {
        try deleteServerValue(account: serverDeviceIdAccount)
    }

    // MARK: - Account Secret Key (two-secret auth, ADR-008)
    //
    // The account Secret Key is the second factor for server auth. Like the
    // token/device-id, it is NOT biometric-gated so background sync can derive
    // `MK_auth` without a user-presence prompt; it is device-only and readable
    // only after first unlock. It is shown once (in the Emergency Kit) and never
    // leaves the device except as the SRP proof. The master password is never
    // stored — only the Secret Key, which is useless without it.

    /// Store the account Secret Key (replacing any existing value).
    static func storeSecretKey(_ secretKey: String) throws {
        try storeServerValue(Data(secretKey.utf8), account: serverSecretKeyAccount)
    }

    /// Retrieve the account Secret Key, or `nil` if none is stored.
    static func retrieveSecretKey() -> String? {
        guard let data = retrieveServerValue(account: serverSecretKeyAccount) else { return nil }
        return String(data: data, encoding: .utf8)
    }

    /// Remove the stored account Secret Key.
    static func deleteSecretKey() throws {
        try deleteServerValue(account: serverSecretKeyAccount)
    }

    /// Whether an account Secret Key is stored on this device.
    static func hasSecretKey() -> Bool {
        retrieveServerValue(account: serverSecretKeyAccount) != nil
    }

    // MARK: - Server credential helpers

    private static func storeServerValue(_ value: Data, account: String) throws {
        try? deleteServerValue(account: account)

        var query = baseQuery(account: account)
        query[kSecValueData as String] = value
        query[kSecAttrAccessible as String] = kSecAttrAccessibleAfterFirstUnlockThisDeviceOnly

        let status = SecItemAdd(query as CFDictionary, nil)
        guard status == errSecSuccess else {
            throw KeychainError.storeFailed(status)
        }
    }

    private static func retrieveServerValue(account: String) -> Data? {
        var query = baseQuery(account: account)
        query[kSecReturnData as String] = true

        var result: AnyObject?
        let status = SecItemCopyMatching(query as CFDictionary, &result)
        guard status == errSecSuccess else { return nil }
        return result as? Data
    }

    private static func deleteServerValue(account: String) throws {
        let query = baseQuery(account: account)

        let status = SecItemDelete(query as CFDictionary)
        guard status == errSecSuccess || status == errSecItemNotFound else {
            throw KeychainError.deleteFailed(status)
        }
    }
}

// MARK: - Errors

enum KeychainError: LocalizedError {
    case storeFailed(OSStatus)
    case deleteFailed(OSStatus)

    var errorDescription: String? {
        switch self {
        case .storeFailed(let status):
            return "Failed to store in Keychain (status: \(status))"
        case .deleteFailed(let status):
            return "Failed to delete from Keychain (status: \(status))"
        }
    }
}
