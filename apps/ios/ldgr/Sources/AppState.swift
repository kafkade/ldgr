import Foundation
import SwiftUI
import LdgrSwift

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
        /// Open and ready.
        case unlocked
        /// Something the app won't open: legacy, damaged or unsupported. Left
        /// untouched until the user explicitly resets it.
        case unusable(StoreState)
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

    /// Whether device unlock is offered: the user hasn't turned it off and the
    /// device-only Keychain item exists.
    var isBiometricEnabled: Bool {
        deviceUnlockEnabled && KeychainManager.hasSessionKey()
    }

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

    init(vaultDirectory: URL = AppState.defaultVaultDirectory) {
        self.vaultPath = vaultDirectory.path
    }

    // MARK: - Store state (R-03)

    /// Route from what's on disk. Only `.vault` can be unlocked; anything
    /// other than `.empty` is never treated as "no vault".
    func apply(_ state: StoreState) {
        switch state {
        case .empty: status = .noVault
        case .vault: status = .locked
        default: status = .unusable(state)
        }
    }

    /// Read the vault directory and route accordingly. A read error is shown
    /// and leaves the app on the checking screen (never as "no vault").
    @MainActor
    func refreshStoreState(client: LdgrClient) async {
        do {
            apply(try await client.storeState())
        } catch {
            errorMessage = "Couldn't read the vault folder: \(error.localizedDescription)"
        }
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
        if status == .unlocked || status == .unlocking {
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
        guard status == .unlocked else { return false }
        return now - lastActivity >= .seconds(inactivityLimit.rawValue)
    }

    /// The app left the foreground. Returns `true` if it should lock now:
    /// per setting when a vault is open, and always during setup, so a
    /// recovery key on screen and a vault being created never outlive the app
    /// leaving the foreground.
    func didLeaveForeground(at now: ContinuousClock.Instant = .now) -> Bool {
        leftForeground = now
        if status == .noVault { return true }
        return autoLockInterval == .immediate && (status == .unlocked || status == .unlocking)
    }

    /// The app came back. Returns `true` if it should lock before showing
    /// anything (checked before the privacy cover is removed).
    func shouldLockOnReturn(now: ContinuousClock.Instant = .now) -> Bool {
        defer { leftForeground = nil }
        guard status == .unlocked || status == .unlocking else { return false }
        if autoLockInterval == .immediate { return true }
        guard let left = leftForeground else { return shouldLockForInactivity(now: now) }
        return now - left >= .seconds(autoLockInterval.rawValue) || shouldLockForInactivity(now: now)
    }
}
