import XCTest

/// J1 / R-01, R-02 through the UI: create a vault (strong password, the
/// recovery key read and typed back), reach the main screen, relaunch, unlock
/// with the master password.
final class VaultUITests: LdgrUITestCase {
    @MainActor
    func testCreateVaultThenUnlockAfterRelaunch() throws {
        makeApp("vault")
        app.launch()

        try type("UI Test", into: "setup.name")
        try type(Self.fixturePassword, into: "setup.password")
        try type(Self.fixturePassword, into: "setup.confirm")
        // Strength is checked in Rust after a short pause; Continue enables then.
        let proceed = element("setup.continue")
        try waitFor(proceed, toBe: "enabled") { $0.isEnabled }
        open(proceed)

        // The key is shown once; its spoken label reads it character by character.
        let keyText = element("recovery.key")
        try waitFor(keyText, timeout: 60)
        let key = String(shown(keyText).filter { $0.isLetter || $0.isNumber })
        XCTAssertEqual(key.count, 52, "a 52-character recovery key, got \"\(shown(keyText))\"")

        let wroteItDown = element("recovery.wroteItDown")
        try waitFor(wroteItDown)
        #if os(iOS)
        // Tap the switch itself, at the row's trailing edge.
        wroteItDown.coordinate(withNormalizedOffset: CGVector(dx: 0.95, dy: 0.5)).tap()
        #else
        wroteItDown.click()
        #endif
        let next = element("recovery.continue")
        try waitFor(next, toBe: "enabled") { $0.isEnabled }
        open(next)

        try type(key, into: "recovery.entry")
        let confirm = element("recovery.confirm")
        try waitFor(confirm, toBe: "enabled") { $0.isEnabled }
        open(confirm)
        try waitForMainScreen()

        // Relaunch on the same vault folder: it's locked and opens with the password.
        app.terminate()
        app.launch()
        try waitFor(element("unlock.password"))
        XCTAssertFalse(element("setup.continue").exists, "an existing vault never shows setup")
        try unlock(password: Self.fixturePassword)
    }
}
