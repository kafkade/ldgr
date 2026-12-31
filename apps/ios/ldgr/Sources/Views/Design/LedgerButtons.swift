import SwiftUI

// ldgr's prominent actions (DESIGN.md, Buttons). Never `Color.accentColor`:
// a Mac's system accent must not replace navy (The Brand Accent Rule).

/// iPhone: a form's primary action, full width in Accent Fill with the white
/// label. Unavailable, it steps down in fill and label tone, not only opacity;
/// the reason is written nearby (FR-008).
struct ProminentFormButtonStyle: ButtonStyle {
    @Environment(\.isEnabled) private var isEnabled

    func makeBody(configuration: Configuration) -> some View {
        configuration.label
            .font(.body.weight(.semibold))
            .multilineTextAlignment(.center)
            .frame(maxWidth: .infinity, minHeight: 50)
            .padding(.horizontal, 16)
            .foregroundStyle(isEnabled ? Color.white : Color("LedgerMuted"))
            .background(
                isEnabled ? Color("AccentFill") : Color("LedgerChip"),
                in: RoundedRectangle(cornerRadius: 12)
            )
            .opacity(configuration.isPressed ? 0.85 : 1)
            .contentShape(RoundedRectangle(cornerRadius: 12))
    }
}

/// The prominent action on the navy ground: a paper capsule with a navy label.
/// Disabled, it steps down to the field tone with a light-blue label, so the
/// state reads in tone, not only opacity.
struct PaperButtonStyle: ButtonStyle {
    @Environment(\.isEnabled) private var isEnabled

    func makeBody(configuration: Configuration) -> some View {
        configuration.label
            .font(.body.weight(.semibold))
            .frame(maxWidth: .infinity, minHeight: 50)
            .foregroundStyle(isEnabled ? Color("LockGround") : Color("LedgerBoardSecondary"))
            .background(
                isEnabled ? Color("LedgerPaper") : Color("LockField"),
                in: Capsule()
            )
            .opacity(configuration.isPressed ? 0.85 : 1)
            .contentShape(Capsule())
    }
}

extension View {
    /// The row that holds a form's prominent action: no cell behind it, full
    /// width (iPhone).
    func prominentFormRow() -> some View {
        listRowBackground(Color.clear)
            .listRowInsets(EdgeInsets())
    }

    /// A Mac sheet's default button: bordered prominent in Accent Fill with
    /// the system white label (readable in both appearances, #432), on Return.
    func ledgerDefaultAction() -> some View {
        buttonStyle(.borderedProminent)
            .tint(Color("AccentFill"))
            .keyboardShortcut(.defaultAction)
    }
}

/// A form's primary action label: its title, or a spinner and the busy title
/// while it works ("Saving…").
struct PrimaryActionLabel: View {
    let title: String
    var busyTitle: String?
    var isBusy = false

    var body: some View {
        HStack(spacing: 8) {
            if isBusy {
                ProgressView().controlSize(.small)
                Text(busyTitle ?? title)
            } else {
                Text(title)
            }
        }
    }
}

extension View {
    /// The fixed size of a short Mac sheet (a password, a code, one account):
    /// 480 pt wide (D11), tall enough for its content to show without
    /// collapsing. No effect on iPhone.
    func macSheetSize(width: CGFloat = 480, minHeight: CGFloat) -> some View {
        #if os(macOS)
        frame(width: width).frame(minHeight: minHeight)
        #else
        self
        #endif
    }
}

extension View {
    /// The Mac sheet's default button style; iPhone sheets keep the system's
    /// toolbar button (DESIGN.md, Buttons).
    func macDefaultAction() -> some View {
        #if os(macOS)
        ledgerDefaultAction()
        #else
        self
        #endif
    }

    /// A segmented picker whose selected segment is filled: on the Mac, Accent
    /// Fill, since white on the dark-mode accent is about 2.8:1 (#432).
    func ledgerSegments() -> some View {
        #if os(macOS)
        tint(Color("AccentFill"))
        #else
        self
        #endif
    }
}

/// An error from the core as the person reads it: without a technical prefix
/// such as "Conflict:" or the binding's `InvalidInput(message: "…")` wrapping,
/// starting with a capital (spec 005 copy changes).
func readableError(_ message: String) -> String {
    var text = message
    func dropPrefixes() {
        for prefix in ["conflict: ", "invalid input: ", "not found: "]
        where text.lowercased().hasPrefix(prefix) {
            text.removeFirst(prefix.count)
        }
    }
    dropPrefixes()
    if let open = text.range(of: "(message: \""), text.hasSuffix("\")"),
       text[..<open.lowerBound].allSatisfy({ $0.isLetter }) {
        text = String(text[open.upperBound..<text.index(text.endIndex, offsetBy: -2)])
            .replacingOccurrences(of: "\\\"", with: "\"")
            .replacingOccurrences(of: "\\'", with: "'")
            .replacingOccurrences(of: "\\\\", with: "\\")
        dropPrefixes()
    }
    return text.prefix(1).uppercased() + text.dropFirst()
}
