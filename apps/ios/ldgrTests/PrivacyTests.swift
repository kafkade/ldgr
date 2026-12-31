import SwiftUI
import XCTest
@testable import ldgr

/// N-03 containment checks that need the running app: the app-switcher cover
/// (iPhone), what the ledger's text fields let the keyboard keep (iPhone), and
/// no window state saved for restoration (Mac). The static checks (no logs,
/// Spotlight, Handoff, scene storage, clipboard or sharing in shipped code)
/// are in `scripts/check-apple-artifacts.sh project`.
@MainActor
final class PrivacyTests: XCTestCase {
    #if os(iOS)
    func testCoverHidesEveryScene() throws {
        let scenes = UIApplication.shared.connectedScenes.compactMap { $0 as? UIWindowScene }
        XCTAssertFalse(scenes.isEmpty, "the host app has a scene")
        let cover = PrivacyCover()
        cover.show()
        for scene in scenes {
            let covers = scene.windows.filter { $0.windowLevel == .alert + 1 && !$0.isHidden }
            XCTAssertEqual(covers.count, 1, "one cover per scene, above alerts and sheets")
            XCTAssertEqual(covers.first?.isUserInteractionEnabled, false)
        }
        cover.hide()
        for scene in scenes {
            XCTAssertTrue(scene.windows.filter { $0.windowLevel == .alert + 1 }.allSatisfy(\.isHidden))
        }
    }

    func testLedgerFieldsKeepNothingForTheKeyboard() throws {
        let scene = try XCTUnwrap(UIApplication.shared.connectedScenes.compactMap { $0 as? UIWindowScene }.first)
        let window = UIWindow(windowScene: scene)
        defer { window.isHidden = true }
        for kind in [LedgerTextField.Kind.words, .amount, .signedAmount, .code] {
            let host = UIHostingController(rootView: LedgerTextField(placeholder: "Payee", text: .constant(""), kind: kind))
            window.rootViewController = host
            window.isHidden = false
            host.view.layoutIfNeeded()
            let field = try XCTUnwrap(Self.textField(in: host.view), "\(kind)")
            XCTAssertEqual(field.autocorrectionType, .no, "\(kind)")
            XCTAssertEqual(field.spellCheckingType, .no, "\(kind)")
            XCTAssertEqual(field.inlinePredictionType, .no, "\(kind)")
            XCTAssertEqual(field.smartInsertDeleteType, .no, "\(kind)")
            XCTAssertNil(field.textContentType, "\(kind)")
        }
    }

    private static func textField(in view: UIView) -> UITextField? {
        if let field = view as? UITextField { return field }
        return view.subviews.lazy.compactMap { textField(in: $0) }.first
    }
    #else
    func testWindowsAreNeverRestored() throws {
        let windows = NSApplication.shared.windows.filter { $0.isVisible && $0.canBecomeMain }
        XCTAssertFalse(windows.isEmpty, "the host app shows a window")
        for window in windows {
            XCTAssertFalse(window.isRestorable, "\(type(of: window)) would save its state for restoration")
        }
    }
    #endif
}
