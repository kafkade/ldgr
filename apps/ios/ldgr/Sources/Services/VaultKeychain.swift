import Foundation
import KafkadeKeychain
import LdgrSwift
import Security

/// The vault's two device-only Keychain items, kept through kafkade-core's
/// `KafkadeKeychain` (spec 003, plan Revisions 2026-12-29):
///
/// | Item | Value | Protection |
/// | --- | --- | --- |
/// | `vault.<library id>` | The vault key, 32 bytes | `whileUnlocked`, `FaceID.userPresence` |
/// | `header-seen.<library id>` | The remembered revision, 20 bytes | `afterFirstUnlock` |
///
/// Both are in ldgr's access group, service `com.kafkade.ldgr`, and named by
/// the library id, which ``LdgrClient/libraryID()`` reads from the key header
/// without a key. Swift only moves the bytes: what they mean is Rust's.
/// Reading the vault key shows Face ID, Touch ID or the passcode; nothing calls
/// `LAContext.evaluatePolicy` separately.
struct VaultKeychain: Sendable {
    static let service = "com.kafkade.ldgr"
    /// The Info.plist key holding `$(AppIdentifierPrefix)com.kafkade.ldgr`:
    /// the build fills in the same prefix as the entitlement's Keychain group.
    static let accessGroupInfoKey = "LdgrKeychainAccessGroup"
    static let unlockPrompt = "Unlock your vault"

    let store: any KeychainStore
    /// `nil` when the build names no group: no item is read or written.
    let accessGroup: String?

    /// The device's Keychain.
    static let system = VaultKeychain(store: SystemKeychain(), accessGroup: accessGroup(in: .main))

    static func accessGroup(in bundle: Bundle) -> String? {
        guard let group = bundle.object(forInfoDictionaryKey: accessGroupInfoKey) as? String,
              !group.isEmpty, !group.contains("$(") else { return nil }
        return group
    }

    // MARK: - Items

    func vaultKeyItem(libraryID: Data) -> KeychainItem? {
        guard let accessGroup, let library = LibraryID(bytes: libraryID) else { return nil }
        return .vaultKey(library: library, service: Self.service, accessGroup: accessGroup,
                         availability: .whileUnlocked, faceID: .userPresence)
    }

    func headerSeenItem(libraryID: Data) -> KeychainItem? {
        guard let accessGroup, let library = LibraryID(bytes: libraryID) else { return nil }
        return .headerSeen(library: library, service: Self.service, accessGroup: accessGroup,
                           availability: .afterFirstUnlock)
    }

    // MARK: - Vault key

    /// Whether the vault key is there, never prompting (spec 007): an item
    /// that needs Face ID, or that the device's state hides for now, is there.
    func hasVaultKey(libraryID: Data) -> Bool {
        guard let item = vaultKeyItem(libraryID: libraryID) else { return false }
        switch store.exists(item) {
        case .exists, .notAvailableNow: return true
        case .missing, .failed: return false
        }
    }

    /// Shows the Face ID / Touch ID / passcode prompt.
    func readVaultKey(libraryID: Data, prompt: String = unlockPrompt) -> ReadResult {
        guard let item = vaultKeyItem(libraryID: libraryID) else { return .failed(errSecMissingEntitlement) }
        return store.read(item, prompt: prompt)
    }

    /// Call only after the key opened the vault.
    func saveVaultKey(_ key: Data, libraryID: Data) -> SaveResult {
        guard let item = vaultKeyItem(libraryID: libraryID) else { return .failed(errSecMissingEntitlement) }
        return store.save(key, as: item, replacing: true)
    }

    func deleteVaultKey(libraryID: Data) -> DeleteResult {
        guard let item = vaultKeyItem(libraryID: libraryID) else { return .deleted }
        return store.delete(item)
    }

    // MARK: - Remembered revision

    /// The remembered revision saved for this library, or `nil` when there is
    /// none or it can't be read now.
    func readRemembered(libraryID: Data) -> RememberedRevision? {
        guard let item = headerSeenItem(libraryID: libraryID),
              case .found(let bytes) = store.read(item, prompt: nil) else { return nil }
        return RememberedRevision(keychainValue: bytes)
    }

    /// Saves what Rust returned, as it is: Rust never returns a revision lower
    /// than the Keychain copy it was given.
    @discardableResult
    func saveRemembered(_ remembered: RememberedRevision, libraryID: Data) -> SaveResult {
        guard let item = headerSeenItem(libraryID: libraryID) else { return .failed(errSecMissingEntitlement) }
        return store.save(remembered.keychainValue, as: item, replacing: true)
    }

    // MARK: - Reset

    /// Deletes both items of this library. Deleting never prompts.
    func deleteItems(libraryID: Data) throws {
        for item in [vaultKeyItem(libraryID: libraryID), headerSeenItem(libraryID: libraryID)].compactMap({ $0 }) {
            if case .failed(let status) = store.delete(item) { throw KeychainError.deleteFailed(status) }
        }
    }

    /// After a reset the person confirmed: every other item of ldgr's service
    /// and group (other libraries', the dormant server credentials), listed
    /// and deleted by name through kafkade-core's `list` (spec 007, S13).
    /// Neither lists nor deletes prompt.
    func sweep() throws {
        guard let accessGroup else { return }
        switch store.list(service: Self.service, accessGroup: accessGroup) {
        case .listed(let names):
            for name in names {
                // A delete matches the service, name and group only.
                let item = KeychainItem(service: Self.service, name: name, accessGroup: accessGroup,
                                        availability: .afterFirstUnlock)
                if case .failed(let status) = store.delete(item) { throw KeychainError.deleteFailed(status) }
            }
        case .notAvailableNow:
            throw KeychainError.deleteFailed(errSecInteractionNotAllowed)
        case .failed(let status):
            throw KeychainError.deleteFailed(status)
        }
    }
}
