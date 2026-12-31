import XCTest

/// J1, R-01–R-03 and spec 003 through the UI: create a vault (strong
/// password, the recovery code read from `recovery.code` and typed back),
/// unlock after relaunch, recover with the code, change the password, make a
/// new code, and the store-problem screens (`LDGR_FIXTURE`).
final class VaultUITests: LdgrUITestCase {
    static let newPassword = "violet tugboat marmalade pinwheel"

    @MainActor
    func testCreateVaultThenUnlockAfterRelaunch() throws {
        makeApp("vault")
        app.launch()

        try type("UI Test", into: "setup.name")
        try type(Self.fixturePassword, into: "setup.password")
        try type(Self.fixturePassword, into: "setup.confirm")
        let proceed = element("setup.continue")
        try waitFor(proceed, toBe: "enabled") { $0.isEnabled }
        open(proceed)

        // Six groups of five, 30 characters.
        let code = try readRecoveryCode()
        XCTAssertEqual(code.count, 30)

        // One wrong character is refused as a typo (C1), and nothing is saved.
        let replacement: Character = code.first == "0" ? "1" : "0"
        try typeBackRecoveryCode(String(replacement) + code.dropFirst())
        try waitFor(element("recovery.error"), toShow: "That has a typo. Check each character against your paper.")
        XCTAssertFalse(element("unlock.password").exists)

        let again = dialogButton("Show the Code Again")
        try waitFor(again)
        open(again)
        try typeBackRecoveryCode(code)
        try waitForMainScreen()

        // Relaunch on the same vault folder: it's locked and opens with the password.
        app.terminate()
        app.launch()
        try waitFor(element("unlock.password"))
        XCTAssertFalse(element("setup.continue").exists, "an existing vault never shows setup")
        try unlock(password: Self.fixturePassword)
    }

    /// SC-001: the code opens the vault, the new-password screen comes first;
    /// after relaunch the old password fails and the new one and the code work.
    @MainActor
    func testRecoverWithCodeAndSetNewPassword() throws {
        makeApp("recover")
        app.launch()
        let code = try createVault()

        app.terminate()
        app.launch()
        try unlock(withCode: code)
        XCTAssertFalse(app.tabBars.firstMatch.exists || element("sidebar.reports").exists,
                       "no way to the ledger before a new password is saved")
        try type(Self.newPassword, into: "newPassword.password")
        try type(Self.newPassword, into: "newPassword.confirm")
        let save = element("newPassword.save")
        try waitFor(save, toBe: "enabled") { $0.isEnabled }
        open(save)
        try waitForMainScreen()

        app.terminate()
        app.launch()
        try expectRefused(password: Self.fixturePassword)
        try unlock(password: Self.newPassword)

        app.terminate()
        app.launch()
        try unlock(withCode: code)
    }

    @MainActor
    func testChangePassword() throws {
        makeApp("change", fixture: "demo")
        app.launch()
        try waitFor(element("unlock.password"), timeout: 60)
        try unlock(password: Self.fixturePassword)
        try openSettings()
        let row = element("settings.changePassword")
        try reveal(row)
        open(row)

        try type("not the password at all", into: "changePassword.current")
        try type(Self.newPassword, into: "changePassword.new")
        try type(Self.newPassword, into: "changePassword.confirm")
        let save = actionButton("changePassword.save")
        try waitFor(save, toBe: "enabled") { $0.isEnabled }
        open(save)
        try waitFor(text("That password doesn't open this vault."), timeout: 60)

        try type(Self.fixturePassword, into: "changePassword.current")
        try waitFor(save, toBe: "enabled") { $0.isEnabled }
        open(save)
        try waitFor(text("Master password changed."), timeout: 60)

        app.terminate()
        app.launch()
        try expectRefused(password: Self.fixturePassword)
        try unlock(password: Self.newPassword)
    }

    // MARK: Accessibility

    #if os(iOS)
    /// FR-012, SC-005: setup, the recovery code, unlock, Settings, Change
    /// Master Password and New Recovery Code pass Apple's audit.
    @MainActor
    func testVaultScreensPassAccessibilityAudit() throws {
        makeApp("audit-vault")
        app.launch()
        let log = ScreenAudit()
        try waitFor(element("setup.name"), timeout: 60)
        try audit("setup", into: log)
        try type("UI Test", into: "setup.name")
        try type(Self.fixturePassword, into: "setup.password")
        try type(Self.fixturePassword, into: "setup.confirm")
        let proceed = element("setup.continue")
        try waitFor(proceed, toBe: "enabled") { $0.isEnabled }
        try audit("setup filled", into: log)
        open(proceed)
        let code = try readRecoveryCode()
        try audit("recovery code", into: log)
        try typeBackRecoveryCode(code)
        try waitForMainScreen()

        try openSettings()
        try waitFor(element("settings.changePassword"))
        try audit("settings", into: log)
        open(element("settings.changePassword"))
        try waitFor(element("changePassword.current"))
        try audit("change password", into: log)
        open(dialogButton("Cancel"))
        let newCode = element("settings.newCode")
        try reveal(newCode)
        open(newCode)
        try waitFor(element("newCode.current"))
        try audit("new recovery code", into: log)

        app.terminate()
        app.launch()
        try waitFor(element("unlock.password"), timeout: 60)
        try audit("unlock", into: log)
        finish(log)
    }
    #endif

    @MainActor
    func testNewRecoveryCode() throws {
        makeApp("newcode")
        app.launch()
        let oldCode = try createVault()
        try openSettings()
        let row = element("settings.newCode")
        try reveal(row)
        open(row)

        try type(Self.fixturePassword, into: "newCode.current")
        let proceed = actionButton("newCode.continue")
        try waitFor(proceed, toBe: "enabled") { $0.isEnabled }
        open(proceed)
        let newCode = try readRecoveryCode()
        XCTAssertNotEqual(newCode, oldCode)
        try typeBackRecoveryCode(newCode)
        let saved = element("newCode.saved")
        try waitFor(saved, toShow: "New recovery code saved.", timeout: 60)
        try waitFor(saved, toShow: "Your old code no longer opens this vault, but someone who saw it could still open an older copy of it. A new code doesn't change the vault's key.")
        XCTAssertTrue(element("newCode.done").exists)

        app.terminate()
        app.launch()
        try waitFor(element("unlock.useCode"))
        open(element("unlock.useCode"))
        try type(oldCode, into: "recovery.unlockEntry")
        open(actionButton("recovery.unlock"))
        try waitFor(element("recovery.unlockError"), toShow: "This code doesn't open this vault.", timeout: 60)
        let cancel = dialogButton("Cancel")
        try waitFor(cancel)
        open(cancel)
        try unlock(withCode: newCode)
    }

    /// The store-problem screens (spec 003 `contracts/vault-ui.md`): reset
    /// only where it helps, and only after typing RESET; repair after asking.
    @MainActor
    func testStoreProblems() throws {
        makeApp("v1", fixture: "v1-vault")
        app.launch()
        try expectProblem("This vault was made by an earlier test build of ldgr and can't be opened. ldgr hasn't changed it.")
        let reset = element("storeProblem.reset")
        try waitFor(reset)
        open(reset)
        let delete = element("storeProblem.delete")
        try waitFor(delete)
        XCTAssertFalse(delete.isEnabled, "reset needs RESET typed first")
        try type("RESET", into: "storeProblem.confirmReset")
        try waitFor(delete, toBe: "enabled") { $0.isEnabled }
        open(delete)
        try waitFor(element("setup.continue"), timeout: 30)
        app.terminate()

        makeApp("damaged", fixture: "damaged-library")
        app.launch()
        try waitFor(element("unlock.password"), timeout: 60)
        try type(Self.fixturePassword, into: "unlock.password")
        open(element("unlock.submit"))
        try expectProblem("The vault's data looks damaged. ldgr hasn't changed it.")
        XCTAssertTrue(element("storeProblem.reset").exists)
        app.terminate()

        makeApp("repair", fixture: "needs-repair")
        app.launch()
        try waitFor(element("unlock.password"), timeout: 60)
        try type(Self.fixturePassword, into: "unlock.password")
        open(element("unlock.submit"))
        let repair = dialogButton("Repair")
        try waitFor(repair, timeout: 60)
        XCTAssertTrue(text("Repair and Open?").exists || app.alerts["Repair and Open?"].exists)
        open(repair)
        try waitForMainScreen()
        app.terminate()

        makeApp("newer", fixture: "newer-header")
        app.launch()
        try expectProblem("This vault was made by a newer version of ldgr. Update ldgr to open it.")
        XCTAssertFalse(element("storeProblem.reset").exists, "updating ldgr opens it: no reset")
    }

    // MARK: Helpers

    /// From the unlock screen: "Use Recovery Code", type `code`, open; ends on
    /// the new-password screen.
    @MainActor
    private func unlock(withCode code: String, file: StaticString = #filePath, line: UInt = #line) throws {
        let useCode = element("unlock.useCode")
        try waitFor(useCode, timeout: 60, file: file, line: line)
        open(useCode)
        try type(code, into: "recovery.unlockEntry", file: file, line: line)
        let openVault = actionButton("recovery.unlock")
        try waitFor(openVault, toBe: "enabled", file: file, line: line) { $0.isEnabled }
        open(openVault)
        try waitFor(element("newPassword.password"), timeout: 60, file: file, line: line)
    }

    /// The password is refused on the unlock screen with K2's message.
    @MainActor
    private func expectRefused(password: String, file: StaticString = #filePath, line: UInt = #line) throws {
        try waitFor(element("unlock.password"), timeout: 60, file: file, line: line)
        try type(password, into: "unlock.password", file: file, line: line)
        let submit = element("unlock.submit")
        try waitFor(submit, toBe: "enabled", file: file, line: line) { $0.isEnabled }
        open(submit)
        try waitFor(element("unlock.error"), toShow: "That password doesn't open this vault.", timeout: 60,
                    file: file, line: line)
    }

    @MainActor
    private func expectProblem(_ message: String, file: StaticString = #filePath, line: UInt = #line) throws {
        try waitFor(element("storeProblem.message"), toShow: message, timeout: 60, file: file, line: line)
    }
}
