import XCTest

/// Shared helpers for the app's UI tests on iPhone and Mac (#426).
///
/// Every test launches the app on a fresh vault folder in the app's temporary
/// directory (`LDGR_DATA_DIR`, Debug builds only), so no test sees the
/// developer's vault. `fixture: "demo"` seeds the demo ledger behind
/// `fixturePassword` (`UITestHooks` in the app). Launch arguments pin the
/// settings that would otherwise make a run depend on earlier ones: device
/// unlock is off (no Keychain or biometric prompts) and leaving the app doesn't
/// lock it (a Mac runner can take focus away mid-test).
class LdgrUITestCase: XCTestCase {
    static let fixturePassword = "correct horse battery staple wobbly"

    var app: XCUIApplication!

    func makeApp(_ prefix: String, fixture: String? = nil) {
        continueAfterFailure = false
        app = XCUIApplication()
        app.launchEnvironment["LDGR_DATA_DIR"] = "ldgr-uitest-\(prefix)-\(UUID().uuidString)"
        if let fixture { app.launchEnvironment["LDGR_FIXTURE"] = fixture }
        app.launchArguments += [
            "-deviceUnlockEnabled", "NO",
            "-autoLockInterval", "900",
            "-inactivityLock", "900",
            "-ApplePersistenceIgnoreState", "YES",
        ]
        #if os(macOS)
        // The hosted runners' screen is 1024×768: open the window at that size
        // everywhere, so layouts that only break in a small window fail here too.
        app.launchEnvironment["LDGR_WINDOW_SIZE"] = "1024x674"
        #endif
    }

    override func tearDownWithError() throws {
        app?.terminate()
    }

    // MARK: - Elements

    func element(_ identifier: String) -> XCUIElement {
        app.descendants(matching: .any)[identifier].firstMatch
    }

    /// A button in a dialog or sheet, by title. On a Mac with a Touch Bar
    /// (hosted CI runners have one) the dialog's buttons are mirrored there,
    /// and those copies can't be clicked, so only the windows are searched.
    func dialogButton(_ title: String) -> XCUIElement {
        #if os(macOS)
        app.windows.buttons[title].firstMatch
        #else
        app.buttons[title].firstMatch
        #endif
    }

    /// Static text is exposed as `label` on iOS and as `value` on macOS.
    func text(_ text: String) -> XCUIElement {
        app.staticTexts.matching(NSPredicate(format: "label == %@ OR value == %@", text, text))
            .firstMatch
    }

    /// The text an element shows or speaks: its label, else its value.
    func shown(_ element: XCUIElement) -> String {
        if !element.label.isEmpty { return element.label }
        return element.value as? String ?? ""
    }

    // MARK: - Navigation

    /// Open a top-level section: the tab (iPhone) or the sidebar item (Mac).
    @MainActor
    func openSection(_ title: String, file: StaticString = #filePath, line: UInt = #line) throws {
        #if os(iOS)
        let item = app.tabBars.buttons[title]
        #else
        let item = element("sidebar.\(title.lowercased())")
        #endif
        try waitFor(item, file: file, line: line)
        open(item)
    }

    /// Pick a report from the Reports segmented control (toolbar on the Mac).
    @MainActor
    func chooseReport(iPhone: String, mac: String, file: StaticString = #filePath, line: UInt = #line) throws {
        #if os(iOS)
        let segment = app.buttons[iPhone].firstMatch
        #else
        let segment = app.radioButtons[mac].exists ? app.radioButtons[mac].firstMatch : app.buttons[mac].firstMatch
        #endif
        try waitFor(segment, file: file, line: line)
        open(segment)
    }

    /// Wait for the unlocked app: its navigation is on screen.
    @MainActor
    func waitForMainScreen(file: StaticString = #filePath, line: UInt = #line) throws {
        #if os(iOS)
        let navigation = app.tabBars.buttons["Reports"]
        #else
        let navigation = element("sidebar.reports")
        #endif
        try waitFor(navigation, timeout: 60, file: file, line: line)
    }

    /// Unlock with the master password from the unlock screen.
    @MainActor
    func unlock(password: String, file: StaticString = #filePath, line: UInt = #line) throws {
        try type(password, into: "unlock.password", file: file, line: line)
        let submit = element("unlock.submit")
        try waitFor(submit, toBe: "enabled", file: file, line: line) { $0.isEnabled }
        open(submit)
        try waitForMainScreen(file: file, line: line)
    }

    /// Create a vault through setup from an empty folder: the name, the
    /// password twice, then the recovery code read from `recovery.code` and
    /// typed back. Returns the code's 30 characters (tests only keep it in
    /// memory). Ends on the main screen.
    @MainActor
    @discardableResult
    func createVault(
        name: String = "UI Test", password: String = LdgrUITestCase.fixturePassword,
        file: StaticString = #filePath, line: UInt = #line
    ) throws -> String {
        try type(name, into: "setup.name", file: file, line: line)
        try type(password, into: "setup.password", file: file, line: line)
        try type(password, into: "setup.confirm", file: file, line: line)
        // Strength is checked in Rust after a short pause; Continue enables then.
        let proceed = element("setup.continue")
        try waitFor(proceed, toBe: "enabled", file: file, line: line) { $0.isEnabled }
        open(proceed)
        let code = try readRecoveryCode(file: file, line: line)
        try typeBackRecoveryCode(code, file: file, line: line)
        try waitForMainScreen(file: file, line: line)
        return code
    }

    /// Read the recovery code on screen: six groups of five characters.
    @MainActor
    func readRecoveryCode(file: StaticString = #filePath, line: UInt = #line) throws -> String {
        let shownCode = element("recovery.code")
        try waitFor(shownCode, timeout: 60, file: file, line: line)
        // Its spoken label reads it group by group, character by character.
        let groups = shown(shownCode).components(separatedBy: ", ")
            .map { $0.filter { $0.isLetter || $0.isNumber } }
        XCTAssertEqual(groups.map(\.count), [5, 5, 5, 5, 5, 5],
                       "six groups of five, got \"\(shown(shownCode))\"", file: file, line: line)
        return groups.joined()
    }

    /// From the code on screen: "I've written it down", Continue, type `code`
    /// and confirm.
    @MainActor
    func typeBackRecoveryCode(_ code: String, file: StaticString = #filePath, line: UInt = #line) throws {
        let wroteItDown = element("recovery.wroteItDown")
        try waitFor(wroteItDown, file: file, line: line)
        if !isOn(wroteItDown) { try turnOn(wroteItDown, file: file, line: line) }
        let next = element("recovery.continue")
        try waitFor(next, toBe: "enabled", file: file, line: line) { $0.isEnabled }
        open(next)
        try type(code, into: "recovery.entry", file: file, line: line)
        let confirm = element("recovery.confirm")
        try waitFor(confirm, toBe: "enabled", file: file, line: line) { $0.isEnabled }
        open(confirm)
    }

    /// Open Settings from the main screen.
    @MainActor
    func openSettings(file: StaticString = #filePath, line: UInt = #line) throws {
        #if os(iOS)
        let settings = app.buttons["toolbar.settings"].firstMatch
        #else
        let settings = app.windows.buttons["toolbar.settings"].firstMatch
        #endif
        try waitFor(settings, file: file, line: line)
        open(settings)
    }

    // MARK: - Actions

    /// Scroll until a lazily built row exists (lists only create visible rows):
    /// down the list, or back `up` it.
    @MainActor
    func reveal(
        _ element: XCUIElement, up: Bool = false,
        file: StaticString = #filePath, line: UInt = #line
    ) throws {
        scroll(to: element, up: up)
        try waitFor(element, timeout: 5, file: file, line: line)
    }

    /// Scroll one way until `element` is on screen; whether it is.
    @discardableResult
    func scroll(to element: XCUIElement, up: Bool) -> Bool {
        for _ in 0..<8 where !(element.exists && element.isHittable) {
            #if os(iOS)
            if up { app.swipeDown() } else { app.swipeUp() }
            #else
            app.windows.firstMatch.scroll(byDeltaX: 0, deltaY: up ? 400 : -400)
            #endif
        }
        return element.exists && element.isHittable
    }

    func open(_ element: XCUIElement) {
        #if os(iOS)
        element.tap()
        #else
        element.click()
        #endif
    }

    /// Open `element` and wait for `opened` (a field of the form it opens). On
    /// a slow runner a list can drop a row's tap without acting on it, so the
    /// tap is repeated while nothing opened and `element` can still be tapped.
    @MainActor
    func open(
        _ element: XCUIElement, showing opened: XCUIElement,
        file: StaticString = #filePath, line: UInt = #line
    ) throws {
        for _ in 0..<3 {
            open(element)
            if opened.waitForExistence(timeout: 10) { return }
            guard element.exists && element.isHittable else { break }
        }
        try waitFor(opened, timeout: 5, file: file, line: line)
    }

    /// Turn a toggle on and wait until it reports on. On iOS the identifier
    /// names the whole row; the control is the switch inside it, whose place in
    /// the row depends on the device's width, so it's tapped directly.
    @MainActor
    func turnOn(_ toggle: XCUIElement, file: StaticString = #filePath, line: UInt = #line) throws {
        #if os(iOS)
        let inner = toggle.switches.firstMatch
        open(inner.exists ? inner : toggle)
        #else
        open(toggle)
        #endif
        try waitFor(toggle, toBe: "on", timeout: 10, file: file, line: line) {
            ($0.value as? String) == "1" || ($0.value as? Int) == 1 || ($0.value as? Bool) == true
        }
    }

    func isOn(_ toggle: XCUIElement) -> Bool {
        (toggle.value as? String) == "1" || (toggle.value as? Int) == 1 || (toggle.value as? Bool) == true
    }

    /// Pick `option` in the menu `identifier`.
    @MainActor
    func choose(_ option: String, in identifier: String, file: StaticString = #filePath, line: UInt = #line) throws {
        let picker = element(identifier)
        // The form may have scrolled past it either way.
        if !scroll(to: picker, up: false) { scroll(to: picker, up: true) }
        try waitFor(picker, timeout: 5, file: file, line: line)
        #if os(iOS)
        let item = app.buttons[option].firstMatch
        #else
        let item = app.menuItems[option].firstMatch
        #endif
        // A click while the form is still settling can leave the menu shut.
        for _ in 0..<3 {
            open(picker)
            if item.waitForExistence(timeout: 5) { break }
        }
        try waitFor(item, timeout: 1, file: file, line: line)
        open(item)
    }

    /// Focus a field and type into it. A field under the keyboard isn't
    /// hittable yet; tapping it scrolls it into view. A screen that's still
    /// settling can drop the first tap's focus, so focus (only) is retried.
    @MainActor
    func type(
        _ text: String, into identifier: String,
        file: StaticString = #filePath, line: UInt = #line
    ) throws {
        let field = element(identifier)
        try waitFor(field, toBe: "enabled", file: file, line: line) { $0.isEnabled }
        try focusForTyping(field, file: file, line: line)
        let before = field.elementType == .secureTextField ? "" : shownText(field)
        field.typeText(text)
        // A slow runner can drop keys. In a text field, type what's missing
        // once and fail if it's still wrong.
        if field.elementType != .secureTextField {
            let expected = before + text
            let typed = shownText(field)
            if typed != expected, expected.hasPrefix(typed) {
                try focusForTyping(field, file: file, line: line)
                field.typeText(String(expected.dropFirst(typed.count)))
            }
            let final = shownText(field)
            if final != expected {
                throw failure("Typed \"\(text)\" into \(identifier), it shows \"\(final)\"",
                              file: file, line: line)
            }
            return
        }
        // A secure field's value is one bullet per character. Typing into it
        // can drop keys (on iOS 27 simulators, 7 of 35 in about one run in
        // six), and a batch of deletes can lose keys too, so a retype on top
        // of a partial clear left 44 or 52. When the count is off, empty the
        // field, checking it's empty, then type one key at a time, checking
        // each one lands.
        if !poll(timeout: 2, { self.typedCount(field) == text.count }) {
            try focusForTyping(field, file: file, line: line)
            for _ in 0..<5 where typedCount(field) > 0 {
                field.typeText(String(repeating: XCUIKeyboardKey.delete.rawValue, count: typedCount(field)))
                _ = poll(timeout: 1) { self.typedCount(field) == 0 }
            }
            for (index, character) in text.enumerated() {
                for _ in 0..<3 where typedCount(field) == index {
                    field.typeText(String(character))
                    _ = poll(timeout: 1) { self.typedCount(field) > index }
                }
            }
        }
        if !poll(timeout: 2, { self.typedCount(field) == text.count }) {
            throw failure("Typed \(text.count) characters into \(identifier), it has \(typedCount(field))",
                          file: file, line: line)
        }
    }

    @MainActor
    private func focusForTyping(_ field: XCUIElement, file: StaticString, line: UInt) throws {
        func ready() -> Bool {
            #if os(iOS)
            // Check focus after the keyboard appears: its transition can steal the first tap.
            guard app.keyboards.firstMatch.exists else { return false }
            #endif
            return hasFocus(field)
        }
        for _ in 0..<3 {
            if ready() { return }
            open(field)
            if poll(timeout: 3, ready) { return }
        }
        try waitFor(field, toBe: "ready for typing", timeout: 5, file: file, line: line) { _ in ready() }
    }

    /// A text field's text (empty while it shows its placeholder).
    private func shownText(_ field: XCUIElement) -> String {
        guard let value = field.value as? String, value != field.placeholderValue else { return "" }
        return value
    }

    private func typedCount(_ field: XCUIElement) -> Int {
        guard let value = field.value as? String,
              value != field.placeholderValue else { return 0 }
        return value.count
    }

    func hasFocus(_ element: XCUIElement) -> Bool {
        (element.value(forKey: "hasKeyboardFocus") as? Bool) == true
    }

    // MARK: - Waiting

    /// Wait for `element`; on timeout, attach the accessibility tree and fail.
    @MainActor
    func waitFor(
        _ element: XCUIElement, timeout: TimeInterval = 30,
        file: StaticString = #filePath, line: UInt = #line
    ) throws {
        if element.waitForExistence(timeout: timeout) { return }
        throw failure("Timed out waiting for \(element)\(screenState())", file: file, line: line)
    }

    /// Wait until `condition` holds for `element`; on timeout, attach the tree and fail.
    @MainActor
    func waitFor(
        _ element: XCUIElement, toBe description: String, timeout: TimeInterval = 30,
        file: StaticString = #filePath, line: UInt = #line,
        _ condition: @escaping (XCUIElement) -> Bool
    ) throws {
        if poll(timeout: timeout, { element.exists && condition(element) }) { return }
        throw failure("Not \(description) after \(Int(timeout)) s: \(element)\(screenState())",
                      file: file, line: line)
    }

    /// Wait until `element` shows `expected` in its label or value.
    @MainActor
    func waitFor(
        _ element: XCUIElement, toShow expected: String, timeout: TimeInterval = 30,
        file: StaticString = #filePath, line: UInt = #line
    ) throws {
        if poll(timeout: timeout, { element.exists && self.shown(element).contains(expected) }) {
            return
        }
        let actual = element.exists ? "\"\(shown(element))\"" : "nothing (no such element)"
        throw failure("Expected \(element) to show \"\(expected)\"; it shows \(actual)\(screenState())",
                      file: file, line: line)
    }

    /// Which screen is up, for failure messages.
    func screenState() -> String {
        // The recovery code is a sheet over setup: check it first.
        if element("recovery.code").exists || element("recovery.entry").exists {
            return " (on the recovery code)"
        }
        if element("recovery.unlockEntry").exists { return " (on recovery)" }
        if element("newPassword.save").exists { return " (on the new master password)" }
        if element("storeProblem.message").exists { return " (on the store problem)" }
        if element("setup.continue").exists { return " (on vault setup)" }
        if element("unlock.password").exists { return " (on unlock)" }
        if app.tabBars.firstMatch.exists || element("sidebar.reports").exists {
            return " (on the main screen)"
        }
        return " (on an unknown screen)"
    }

    /// Re-check `condition` until it holds or `timeout` passes.
    func poll(timeout: TimeInterval, _ condition: () -> Bool) -> Bool {
        let deadline = Date().addingTimeInterval(timeout)
        while !condition() {
            if Date() > deadline { return false }
            RunLoop.current.run(until: Date().addingTimeInterval(0.2))
        }
        return true
    }

    /// Record the failure with the accessibility tree and a screenshot, and
    /// return an error that stops the test.
    func failure(_ message: String, file: StaticString, line: UInt) -> Error {
        let tree = XCTAttachment(string: app.debugDescription)
        tree.name = "Accessibility tree"
        tree.lifetime = .keepAlways
        add(tree)
        // The app's window only: a Mac screen shows other apps too.
        #if os(iOS)
        let shot = XCTAttachment(screenshot: app.screenshot())
        #else
        let shot = XCTAttachment(screenshot: app.windows.firstMatch.screenshot())
        #endif
        shot.lifetime = .keepAlways
        add(shot)
        print(app.debugDescription)
        XCTFail(message, file: file, line: line)
        return UITestFailure(message: message)
    }
}

struct UITestFailure: Error, CustomStringConvertible {
    let message: String
    var description: String { message }
}
