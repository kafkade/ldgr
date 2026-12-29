import Foundation
import SwiftUI
import KafkadeKeychain
import KafkadeProtection
import LdgrSwift

/// What the store-problem screen explains (R-03, spec 003 `contracts/vault-ui.md`).
enum StoreProblem: Equatable, Sendable {
    /// Vault v1 files from an earlier test build.
    case earlierBuild
    /// Made by a newer ldgr: update, never reset.
    case tooNew
    /// The database is probably damaged.
    case damaged
    /// The database doesn't belong to the key file.
    case mismatch
    /// The key file without its data, or data that can't be read.
    case missingStore
    /// Data without a key file.
    case orphanStore
    /// This build can't open encrypted data safely: reinstall, never reset.
    case unsafe

    /// Whether resetting is offered: not when updating or reinstalling ldgr
    /// would open the vault.
    var allowsReset: Bool { self != .tooNew && self != .unsafe }
}

/// Central application state machine for the vault lifecycle (R-01…R-03).
///
/// Drives which screen shows, owns the lock (one place that closes the store,
/// cancels a vault being created and invalidates in-flight unlock attempts),
/// and decides auto-lock: on leaving the foreground per setting, and after
/// inactivity in the foreground.
@Observable
final class AppState {
    // MARK: - Vault State

    enum VaultStatus: Equatable, Sendable {
        /// Reading the vault directory.
        case checking
        /// No vault — show setup.
        case noVault
        /// A vault that can be unlocked — show unlock.
        case locked
        /// Unlocking (password or device authentication in progress).
        case unlocking
        /// Opened with the recovery code: only the new-password screen shows
        /// until a new master password is saved (FR-012).
        case recovered
        /// Open and ready.
        case unlocked
        /// Something the app won't open: an earlier build's vault, damaged or
        /// unsupported. Left untouched until the user explicitly resets it.
        case unusable(StoreProblem)
    }

    private(set) var status: VaultStatus = .checking

    /// The vault directory path (Documents/vault).
    let vaultPath: String

    /// Bumped by every lock. An unlock, prompt or delayed action captures it
    /// first and drops its result if it changed.
    private(set) var lockEpoch: UInt64 = 0

    /// Whether biometrics are available on this device.
    var biometricType: BiometricManager.BiometricType {
        BiometricManager.availableType()
    }

    /// The library id, which names its Keychain items: read from the key
    /// header (no key needed) when the store is checked and before every
    /// unlock.
    private(set) var libraryID: Data?

    /// Whether device unlock is offered: the user hasn't turned it off and the
    /// library's device-only vault key item exists.
    var isBiometricEnabled: Bool {
        guard deviceUnlockEnabled, let libraryID else { return false }
        return keychain.hasVaultKey(libraryID: libraryID)
    }

    /// The vault's Keychain items; tests pass `KafkadeTestSupport`'s double.
    let keychain: VaultKeychain

    /// Last error message for display.
    var errorMessage: String?

    /// Monotonic times for auto-lock (not affected by clock changes).
    private(set) var lastActivity = ContinuousClock.now
    private(set) var leftForeground: ContinuousClock.Instant?

    // MARK: - Settings

    /// How long after leaving the app it locks.
    enum AutoLockInterval: Double, CaseIterable, Identifiable {
        case immediate = 0
        case oneMinute = 60
        case fiveMinutes = 300
        case fifteenMinutes = 900

        var id: Double { rawValue }

        var label: String {
            switch self {
            case .immediate: return "Immediately"
            case .oneMinute: return "After 1 minute"
            case .fiveMinutes: return "After 5 minutes"
            case .fifteenMinutes: return "After 15 minutes"
            }
        }
    }

    /// How long without any interaction it locks while in the foreground.
    enum InactivityLimit: Double, CaseIterable, Identifiable {
        case oneMinute = 60
        case fiveMinutes = 300
        case fifteenMinutes = 900

        var id: Double { rawValue }

        var label: String {
            switch self {
            case .oneMinute: return "1 minute"
            case .fiveMinutes: return "5 minutes"
            case .fifteenMinutes: return "15 minutes"
            }
        }
    }

    var autoLockInterval: AutoLockInterval {
        get {
            access(keyPath: \.autoLockInterval)
            let raw = UserDefaults.standard.double(forKey: "autoLockInterval")
            return AutoLockInterval(rawValue: raw) ?? .immediate
        }
        set {
            withMutation(keyPath: \.autoLockInterval) {
                UserDefaults.standard.set(newValue.rawValue, forKey: "autoLockInterval")
            }
        }
    }

    var inactivityLimit: InactivityLimit {
        get {
            access(keyPath: \.inactivityLimit)
            let raw = UserDefaults.standard.double(forKey: "inactivityLock")
            return InactivityLimit(rawValue: raw) ?? .fiveMinutes
        }
        set {
            withMutation(keyPath: \.inactivityLimit) {
                UserDefaults.standard.set(newValue.rawValue, forKey: "inactivityLock")
            }
        }
    }

    /// Whether to set up and offer Face ID / Touch ID / device-password unlock.
    var deviceUnlockEnabled: Bool {
        get {
            access(keyPath: \.deviceUnlockEnabled)
            // `bool(forKey:)` also reads a launch argument (`-deviceUnlockEnabled NO`),
            // which arrives as a string.
            let defaults = UserDefaults.standard
            return defaults.object(forKey: "deviceUnlockEnabled") == nil || defaults.bool(forKey: "deviceUnlockEnabled")
        }
        set {
            withMutation(keyPath: \.deviceUnlockEnabled) {
                UserDefaults.standard.set(newValue, forKey: "deviceUnlockEnabled")
            }
        }
    }

    // MARK: - Init

    static var defaultVaultDirectory: URL {
        #if DEBUG
        if let directory = UITestHooks.vaultDirectory { return directory }
        // The unsigned test host has no sandbox: never inspect real Documents.
        if ProcessInfo.processInfo.environment["XCTestConfigurationFilePath"] != nil {
            return FileManager.default.temporaryDirectory
                .appendingPathComponent("ldgr-test-host-\(UUID().uuidString)")
        }
        #endif
        return FileManager.default.urls(for: .documentDirectory, in: .userDomainMask)[0]
            .appendingPathComponent("vault")
    }

    init(vaultDirectory: URL = AppState.defaultVaultDirectory, keychain: VaultKeychain = .system) {
        self.vaultPath = vaultDirectory.path
        self.keychain = keychain
    }

    // MARK: - File protection (ADR-013 §8)

    /// Gives the vault folder, and everything in it, iOS's complete file
    /// protection, once the folder exists. It stays in device backups (ADR-013
    /// §8). `nil` without a folder; `notSupported` on macOS, which has no
    /// protection classes.
    @discardableResult
    func protectVaultFolder() -> ProtectionResult? {
        var isFolder: ObjCBool = false
        guard FileManager.default.fileExists(atPath: vaultPath, isDirectory: &isFolder), isFolder.boolValue else {
            return nil
        }
        return FileProtector().protect(URL(fileURLWithPath: vaultPath), with: .complete)
    }

    // MARK: - Store state (R-03)

    /// Route from what's on disk. Only `.vault` can be unlocked; anything
    /// other than `.empty` is never treated as "no vault".
    func apply(_ state: StoreState, reason: UnsupportedReason? = nil) {
        switch state {
        case .empty: status = .noVault
        case .vault:
            status = .locked
        case .missingStore: status = .unusable(.missingStore)
        case .orphanStore: status = .unusable(.orphanStore)
        case .unsupported: status = .unusable(reason == .earlierBuild ? .earlierBuild : .tooNew)
        }
    }

    func showProblem(_ problem: StoreProblem) {
        status = .unusable(problem)
        errorMessage = nil
    }

    /// Read the vault directory and route accordingly. A read error is shown
    /// and leaves the app on the checking screen (never as "no vault").
    @MainActor
    func refreshStoreState(client: LdgrClient) async {
        do {
            let state = try await client.storeState()
            let reason = state == .unsupported ? try await client.unsupportedReason() : nil
            if state == .vault { await refreshLibraryID(client: client) }
            protectVaultFolder()
            apply(state, reason: reason)
        } catch {
            errorMessage = "Couldn't read the vault folder: \(error.localizedDescription)"
        }
    }

    // MARK: - Keychain items (spec 003, research R5, R11)

    /// Read the library id from the key header (no key needed); `nil` when
    /// there is no readable header, so no Keychain item is used.
    @MainActor
    @discardableResult
    func refreshLibraryID(client: LdgrClient) async -> Data? {
        libraryID = try? await client.libraryID()
        return libraryID
    }

    /// The Keychain's remembered revision for this vault's library, passed
    /// into every unlock. Reads the library id first.
    @MainActor
    func rememberedForUnlock(client: LdgrClient) async -> RememberedRevision? {
        await refreshLibraryID(client: client).flatMap { keychain.readRemembered(libraryID: $0) }
    }

    /// Save the remembered revision Rust returned, as it is. A Keychain
    /// failure is not fatal: the vault keeps its own copy.
    func saveRemembered(_ remembered: RememberedRevision) {
        guard let libraryID else { return }
        keychain.saveRemembered(remembered, libraryID: libraryID)
    }

    /// What reading the vault key item means for a device unlock.
    enum VaultKeyRead: Equatable {
        case key(Data)
        /// No item: unlock with the password; nothing changes.
        case noSavedKey
        /// The item can't be used again: delete it, turn device unlock off,
        /// ask for the password.
        case noLongerUsable
        /// Cancelled or not recognised: back to the unlock screen.
        case notAuthenticated
        /// The device is locked: nothing changes.
        case notAvailableNow
        case failed(OSStatus)
    }

    static func vaultKeyRead(_ result: ReadResult) -> VaultKeyRead {
        switch result {
        case .found(let key): .key(key)
        case .missing: .noSavedKey
        case .noLongerUsable: .noLongerUsable
        case .cancelled, .authenticationFailed: .notAuthenticated
        case .notAvailableNow: .notAvailableNow
        case .failed(let status): .failed(status)
        }
    }

    /// After any unlock or creation: learn the library id, save the returned
    /// remembered revision and, after a password or code (`storeVaultKey`),
    /// write the device unlock item. Then show the ledger, or only the
    /// new-password screen after a recovery-code unlock. Returns `false` if a
    /// lock meanwhile won (the store stays as the lock left it).
    @MainActor
    @discardableResult
    func completeUnlock(
        _ unlocked: Unlocked, client: LdgrClient, epoch: UInt64, storeVaultKey: Bool
    ) async -> Bool {
        // The id of the library that opened (bound to this unlock). The id read
        // before unlocking was only a hint for finding the Keychain copy; if
        // the header changed in between, that copy belonged to another library,
        // so the returned revision isn't saved.
        let hint = libraryID
        if let id = try? await client.libraryID(), lockEpoch == epoch {
            libraryID = id
            if hint == nil || hint == id { saveRemembered(unlocked.remembered) }
            // The key just opened the vault: (re)write the device-only item,
            // e.g. after a biometry change invalidated the old one.
            if storeVaultKey, deviceUnlockEnabled, BiometricManager.canAuthenticateOwner(),
               let key = try? await client.exportVaultKey(),
               lockEpoch == epoch, deviceUnlockEnabled {
                _ = keychain.saveVaultKey(key, libraryID: id)
            }
        }
        // A new vault's folder exists from now on.
        protectVaultFolder()
        // Rechecked after the last suspension: a lock meanwhile wins.
        guard lockEpoch == epoch, client.isUnlocked else {
            unlockFailed()
            return false
        }
        if unlocked.mustSetPassword {
            status = .recovered
            errorMessage = nil
        } else {
            transitionToUnlocked()
        }
        return true
    }

    /// The stored vault key no longer opens the vault: delete it and turn
    /// device unlock off, so the password is asked for.
    func forgetStaleVaultKey() {
        if let libraryID { _ = keychain.deleteVaultKey(libraryID: libraryID) }
        deviceUnlockEnabled = false
    }

    /// After a reset: the vault key and remembered revision of the library
    /// last read, then every other ldgr Keychain item (other libraries',
    /// earlier builds', the dormant server credentials).
    func didReset() throws {
        let previous = libraryID
        libraryID = nil
        if let previous { try keychain.deleteItems(libraryID: previous) }
        try keychain.sweep()
    }

    /// The message an unlock failure shows on the unlock screen
    /// (`unlock.error`), or `nil` when it routes to the store-problem screen
    /// (``unlockMessage(for:)``) or needs no message. Changes nothing.
    static func message(for error: LdgrClientError) -> String? {
        switch error {
        case .cancelled, .vaultLocked: nil
        case .invalidPassword: "That password doesn't open this vault."
        case .storeBusy: "ldgr is open somewhere else. Close it there and try again."
        case .rolledBack: "This vault's key file is older than one this device has used, so ldgr won't open it."
        case .recoveryCodeTypo: "That has a typo. Check each character against your paper."
        case .recoveryCodeCheck: "A recovery code has 30 characters."
        case .recoveryCodeNewerApp: "This code needs a newer version of ldgr."
        case .recoveryCodeDoesntOpen: "This code doesn't open this vault."
        case .storeDamaged, .storeMismatch, .storeUnreadable, .storeTooNew, .storeUnsafe: nil
        default: error.localizedDescription
        }
    }

    /// The store problem an unlock failure shows, if any.
    static func problem(for error: LdgrClientError) -> StoreProblem? {
        switch error {
        case .storeDamaged: .damaged
        case .storeMismatch: .mismatch
        case .storeUnreadable: .missingStore
        case .storeTooNew: .tooNew
        case .storeUnsafe: .unsafe
        default: nil
        }
    }

    /// ``message(for:)``, routing to the store-problem screen when the
    /// failure is one.
    func unlockMessage(for error: LdgrClientError) -> String? {
        if let problem = Self.problem(for: error) { showProblem(problem) }
        return Self.message(for: error)
    }

    // MARK: - State Transitions

    func transitionToUnlocked() {
        status = .unlocked
        errorMessage = nil
        lastActivity = .now
    }

    func transitionToUnlocking() {
        status = .unlocking
        errorMessage = nil
    }

    /// After a failed or cancelled unlock: back to the unlock screen.
    func unlockFailed(_ message: String? = nil) {
        if status == .unlocking { status = .locked }
        errorMessage = message
    }

    func setError(_ message: String) {
        errorMessage = message
        if status == .unlocking {
            status = .locked
        }
    }

    /// Lock (R-02): close the store (cancelling work in flight), discard a
    /// vault being created, invalidate pending unlock attempts and return to
    /// the unlock screen. Views are replaced, which drops their state.
    func lock(client: LdgrClient?) {
        lockEpoch &+= 1
        client?.cancelVaultCreation()
        client?.close()
        ImportStaging.purge()
        ExportStaging.purge()
        errorMessage = nil
        if status == .unlocked || status == .unlocking || status == .recovered {
            status = .locked
        }
    }

    // MARK: - Auto-Lock

    /// Any user interaction in the foreground.
    func noteActivity(at now: ContinuousClock.Instant = .now) {
        lastActivity = now
    }

    /// Whether the unlocked vault has been idle past the inactivity limit.
    func shouldLockForInactivity(now: ContinuousClock.Instant = .now) -> Bool {
        guard status == .unlocked || status == .recovered else { return false }
        return now - lastActivity >= .seconds(inactivityLimit.rawValue)
    }

    /// The app left the foreground. Returns `true` if it should lock now:
    /// per setting when a vault is open, and always during setup, so a
    /// recovery code on screen and a vault being created never outlive the app
    /// leaving the foreground.
    func didLeaveForeground(at now: ContinuousClock.Instant = .now) -> Bool {
        leftForeground = now
        if status == .noVault { return true }
        return autoLockInterval == .immediate && (status == .unlocked || status == .unlocking || status == .recovered)
    }

    /// The app came back. Returns `true` if it should lock before showing
    /// anything (checked before the privacy cover is removed).
    func shouldLockOnReturn(now: ContinuousClock.Instant = .now) -> Bool {
        defer { leftForeground = nil }
        guard status == .unlocked || status == .unlocking || status == .recovered else { return false }
        if autoLockInterval == .immediate { return true }
        guard let left = leftForeground else { return shouldLockForInactivity(now: now) }
        return now - left >= .seconds(autoLockInterval.rawValue) || shouldLockForInactivity(now: now)
    }
}
