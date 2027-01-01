import Foundation
#if os(iOS)
import SwiftUI
import UIKit
#else
import AppKit
#endif

/// Reports user interaction in the foreground so the vault can lock after
/// inactivity (R-02). Observes without consuming anything.
///
/// - iOS: a recognizer on every app window that sees touches but never
///   recognizes or cancels them, plus text edits (typing happens in the
///   keyboard's own window) and VoiceOver focus changes.
/// - macOS: a local monitor for key, mouse and scroll events.
@MainActor
final class ActivityMonitor {
    private let onActivity: @MainActor () -> Void
    private var tokens: [NSObjectProtocol] = []
    #if os(macOS)
    private var monitor: Any?
    #endif

    init(onActivity: @escaping @MainActor () -> Void) {
        self.onActivity = onActivity
    }

    func start() {
        #if os(iOS)
        attachToWindows()
        let center = NotificationCenter.default
        for name in [
            UITextField.textDidChangeNotification,
            UITextView.textDidChangeNotification,
            UIAccessibility.elementFocusedNotification,
            UIScene.didActivateNotification,
        ] {
            let isSceneActivation = name == UIScene.didActivateNotification
            tokens.append(center.addObserver(forName: name, object: nil, queue: .main) { [weak self] _ in
                MainActor.assumeIsolated {
                    // Coming back isn't activity: the inactivity deadline is
                    // checked against the last real interaction.
                    if isSceneActivation {
                        self?.attachToWindows()
                    } else {
                        self?.onActivity()
                    }
                }
            })
        }
        #else
        if monitor == nil {
            monitor = NSEvent.addLocalMonitorForEvents(
                matching: [.keyDown, .leftMouseDown, .rightMouseDown, .otherMouseDown, .scrollWheel, .mouseMoved]
            ) { [weak self] event in
                self?.onActivity()
                return event
            }
        }
        #endif
    }

    #if os(iOS)
    private func attachToWindows() {
        // kafkade-core's cover window shows only while the scene is inactive, when there is no input to see.
        for case let scene as UIWindowScene in UIApplication.shared.connectedScenes {
            for window in scene.windows
            where !(window.gestureRecognizers ?? []).contains(where: { $0 is TouchObserver }) {
                window.addGestureRecognizer(TouchObserver { [weak self] in self?.onActivity() })
            }
        }
    }
    #endif
}

#if os(iOS)
/// Sees every touch in its window and immediately fails, so it never delays,
/// cancels or competes with any other gesture.
private final class TouchObserver: UIGestureRecognizer {
    private let touched: @MainActor () -> Void

    init(touched: @escaping @MainActor () -> Void) {
        self.touched = touched
        super.init(target: nil, action: nil)
        cancelsTouchesInView = false
        delaysTouchesBegan = false
        delaysTouchesEnded = false
    }

    override func touchesBegan(_ touches: Set<UITouch>, with event: UIEvent) {
        touched()
        state = .failed
    }

    override func canPrevent(_ preventedGestureRecognizer: UIGestureRecognizer) -> Bool { false }
    override func canBePrevented(by preventingGestureRecognizer: UIGestureRecognizer) -> Bool { false }
}
#endif
