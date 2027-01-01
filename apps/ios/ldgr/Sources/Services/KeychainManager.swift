import Foundation
import KafkadeKeychain
import Security

/// ldgr's own Keychain code for the dormant server credentials. The vault's
/// items, the existence check and the reset sweep are ``VaultKeychain``'s,
/// through kafkade-core's `KeychainStore` (spec 007).
///
/// On macOS every query opts into the **data protection keychain** so items
/// behave as on iOS (see `baseQuery`).
enum KeychainManager {
    private static let service = VaultKeychain.service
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
