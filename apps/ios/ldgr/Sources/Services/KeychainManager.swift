import Foundation
import LdgrSwift
import LocalAuthentication
import Security

/// The vault's device-only Keychain items (spec 003, research R11) and the
/// dormant server credentials.
///
/// Two items per library, both `ThisDeviceOnly` and never synced, named by the
/// library id (hex) so a reset-and-recreate never finds the previous
/// library's items:
///
/// | Account | Value | Access |
/// | --- | --- | --- |
/// | `vault-key.<library id>` | The vault key, 32 bytes | `WhenUnlockedThisDeviceOnly`, ``vaultKeyAccessControlFlags`` |
/// | `key-header.<library id>` | The remembered revision, 20 bytes | `AfterFirstUnlockThisDeviceOnly`, no access control |
///
/// The library id comes from ``LdgrClient/libraryID()``, which reads the key
/// header without a key, so the app names both items before every unlock.
///
/// The Keychain gates the vault key itself: reading it triggers Face ID,
/// Touch ID or the device passcode. We never call `LAContext.evaluatePolicy`
/// separately. On macOS every query opts into the **data protection
/// keychain** so items behave as on iOS (see `baseQuery`).
enum KeychainManager {
    private static let service = "com.kafkade.ldgr"
    static let vaultKeyPrefix = "vault-key."
    static let keyHeaderPrefix = "key-header."
    /// Biometric items of earlier builds, deleted by ``LegacyCleanup``.
    static let legacyAccounts = ["vault-device-key-v1", "vault-session-key"]
    private static let serverAuthTokenAccount = "server-auth-token"
    private static let serverDeviceIdAccount = "server-device-id"
    private static let serverSecretKeyAccount = "server-secret-key"

    // MARK: - Query base

    /// Attributes shared by every Keychain query.
    ///
    /// On macOS this opts into the **data protection keychain**
    /// (`kSecUseDataProtectionKeychain`) so that generic-password items honor
    /// `kSecAttrAccessible…ThisDeviceOnly` accessibility, biometric /
    /// user-presence access control, and access-group scoping — exactly like iOS.
    /// The legacy file-based macOS keychain silently ignores several of these
    /// attributes. Using the data protection keychain requires the app-group
    /// (or keychain-access-group) entitlement; the app uses the prefixed
    /// `com.kafkade.ldgr` Keychain group, not a financial App Group.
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

    // MARK: - Item names and access

    static func hex(_ data: Data) -> String {
        data.map { String(format: "%02x", $0) }.joined()
    }

    static func vaultKeyAccount(libraryID: Data) -> String { vaultKeyPrefix + hex(libraryID) }
    static func keyHeaderAccount(libraryID: Data) -> String { keyHeaderPrefix + hex(libraryID) }

    /// Access-control flags for the vault key item (ADR-013 §5, provisional):
    /// the currently enrolled Face ID / Touch ID **or** the device passcode
    /// (the Mac's login password on Macs without Touch ID). Changing the
    /// enrolled biometrics invalidates the item, so the next unlock needs the
    /// master password and writes a new one.
    static let vaultKeyAccessControlFlags: SecAccessControlCreateFlags = [
        .biometryCurrentSet, .or, .devicePasscode,
    ]
    static var vaultKeyAccessibility: CFString { kSecAttrAccessibleWhenUnlockedThisDeviceOnly }
    static var keyHeaderAccessibility: CFString { kSecAttrAccessibleAfterFirstUnlockThisDeviceOnly }

    /// The attributes `storeVaultKey` adds (without the value).
    static func vaultKeyAttributes(libraryID: Data) throws -> [String: Any] {
        var error: Unmanaged<CFError>?
        guard let access = SecAccessControlCreateWithFlags(
            nil, vaultKeyAccessibility, vaultKeyAccessControlFlags, &error
        ) else {
            throw KeychainError.accessControlFailed(
                error?.takeRetainedValue().localizedDescription ?? "unknown"
            )
        }
        var query = baseQuery(account: vaultKeyAccount(libraryID: libraryID))
        query[kSecAttrAccessControl as String] = access
        return query
    }

    /// The attributes `storeRemembered` adds (without the value).
    static func keyHeaderAttributes(libraryID: Data) -> [String: Any] {
        var query = baseQuery(account: keyHeaderAccount(libraryID: libraryID))
        query[kSecAttrAccessible as String] = keyHeaderAccessibility
        return query
    }

    // MARK: - Vault key (biometric)

    /// Store the vault key, device-only, gated by ``vaultKeyAccessControlFlags``.
    /// Call only after the key opened the vault.
    static func storeVaultKey(_ key: Data, libraryID: Data) throws {
        try? deleteVaultKey(libraryID: libraryID)
        var query = try vaultKeyAttributes(libraryID: libraryID)
        query[kSecValueData as String] = key
        let status = SecItemAdd(query as CFDictionary, nil)
        guard status == errSecSuccess else { throw KeychainError.storeFailed(status) }
    }

    /// Read the vault key. This shows the Face ID / Touch ID / passcode prompt.
    static func retrieveVaultKey(libraryID: Data, prompt: String = "Unlock your vault") throws -> Data {
        let context = LAContext()
        context.localizedReason = prompt

        var query = baseQuery(account: vaultKeyAccount(libraryID: libraryID))
        query[kSecReturnData as String] = true
        query[kSecUseAuthenticationContext as String] = context

        var result: AnyObject?
        let status = SecItemCopyMatching(query as CFDictionary, &result)

        switch status {
        case errSecSuccess:
            guard let data = result as? Data else {
                throw KeychainError.unexpectedData
            }
            return data
        case errSecItemNotFound:
            throw KeychainError.notFound
        case errSecAuthFailed, errSecUserCanceled:
            throw KeychainError.biometricFailed
        default:
            throw KeychainError.retrieveFailed(status)
        }
    }

    static func deleteVaultKey(libraryID: Data) throws {
        try deleteItem(account: vaultKeyAccount(libraryID: libraryID))
    }

    /// Whether the vault key item exists, without authenticating or prompting.
    static func hasVaultKey(libraryID: Data) -> Bool {
        let context = LAContext()
        context.interactionNotAllowed = true

        var query = baseQuery(account: vaultKeyAccount(libraryID: libraryID))
        query[kSecUseAuthenticationContext as String] = context

        let status = SecItemCopyMatching(query as CFDictionary, nil)
        // errSecInteractionNotAllowed means the item exists but needs authentication.
        return status == errSecSuccess || status == errSecInteractionNotAllowed
    }

    // MARK: - Remembered revision

    /// Save the remembered revision for this library. Never lowers it: a copy
    /// with a higher revision is kept (an unlock that finished late can't undo
    /// a newer one, research R5). Rust has already refused the same revision
    /// with another commit.
    ///
    /// An existing item is updated in place, never deleted first, so a failed
    /// write leaves the previous copy; the same revision with another commit is
    /// left alone (Rust refuses it as a rollback).
    static func storeRemembered(_ remembered: RememberedRevision, libraryID: Data) throws {
        if let saved = retrieveRemembered(libraryID: libraryID) {
            guard remembered.revision > saved.revision else { return }
            let update = [kSecValueData as String: remembered.keychainValue] as CFDictionary
            let status = SecItemUpdate(baseQuery(account: keyHeaderAccount(libraryID: libraryID)) as CFDictionary, update)
            guard status == errSecSuccess else { throw KeychainError.storeFailed(status) }
            return
        }
        var query = keyHeaderAttributes(libraryID: libraryID)
        query[kSecValueData as String] = remembered.keychainValue
        let status = SecItemAdd(query as CFDictionary, nil)
        guard status == errSecSuccess else { throw KeychainError.storeFailed(status) }
    }

    /// The remembered revision saved for this library, or `nil`.
    static func retrieveRemembered(libraryID: Data) -> RememberedRevision? {
        var query = baseQuery(account: keyHeaderAccount(libraryID: libraryID))
        query[kSecReturnData as String] = true
        var result: AnyObject?
        guard SecItemCopyMatching(query as CFDictionary, &result) == errSecSuccess,
              let data = result as? Data else { return nil }
        return RememberedRevision(keychainValue: data)
    }

    // MARK: - Delete

    /// Delete every item of this app (a vault reset): the vault key and
    /// remembered revision of every library, earlier builds' items and the
    /// dormant server credentials. Deleting never prompts.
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
    // Unlike the vault session key, these are NOT biometric-gated: background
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
    case accessControlFailed(String)
    case storeFailed(OSStatus)
    case retrieveFailed(OSStatus)
    case deleteFailed(OSStatus)
    case notFound
    case biometricFailed
    case unexpectedData

    var errorDescription: String? {
        switch self {
        case .accessControlFailed(let msg):
            return "Failed to create access control: \(msg)"
        case .storeFailed(let status):
            return "Failed to store in Keychain (status: \(status))"
        case .retrieveFailed(let status):
            return "Failed to retrieve from Keychain (status: \(status))"
        case .deleteFailed(let status):
            return "Failed to delete from Keychain (status: \(status))"
        case .notFound:
            return "No vault key found in Keychain"
        case .biometricFailed:
            return "Biometric authentication failed or was cancelled"
        case .unexpectedData:
            return "Unexpected data format in Keychain"
        }
    }
}
