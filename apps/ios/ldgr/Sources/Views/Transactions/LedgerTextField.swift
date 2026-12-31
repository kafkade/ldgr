import SwiftUI

/// Text entry for financial fields — payee, amounts, notes and tags — with
/// autocorrection, spell checking, predictions, completions and smart
/// substitutions off, so what's typed isn't changed or offered to the keyboard
/// or system dictionaries (release-alpha N-03). SwiftUI's `TextField` can't
/// turn all of these off, so this wraps the platform field.
struct LedgerTextField: View {
    enum Kind {
        /// Words (payee, note): sentence capitalization on iOS.
        case words
        /// Amounts: the decimal keyboard on iOS.
        case amount
        /// Amounts that may be negative (opening balances): digits and
        /// punctuation, so the minus sign is on the keyboard.
        case signedAmount
        /// Tag names and commodity symbols: no capitalization.
        case code
    }

    /// How the field draws its text. SwiftUI's `.font` and alignment don't
    /// reach a wrapped platform field, so they're set here.
    struct Style {
        var size: Size = .body
        var weight: Weight = .regular
        var alignment: TextAlignment = .leading
        /// Asset colour names; `nil` uses the system's.
        var color: String?
        var placeholderColor: String?
        var italicPlaceholder = false
        /// As wide as what's typed (or the placeholder), so a figure and its
        /// commodity can sit centred together.
        var fitsContent = false
        /// The Mac focus ring's asset colour (light blue on the navy board).
        var ring = "AccentColor"

        enum Size { case body, footnote, display }
        enum Weight { case light, regular, semibold }

        static let plain = Style()
        static let trailing = Style(alignment: .trailing)
    }

    let placeholder: String
    @Binding var text: String
    var kind: Kind = .words
    var style: Style = .plain
    var identifier: String?
    /// What VoiceOver calls the field; the placeholder when `nil`. Set on
    /// the platform field itself, so the field stays one element.
    var accessibilityLabel: String?
    /// Return's action. A field with one keeps Return to itself (on the Mac
    /// it doesn't also press the window's default button).
    var onSubmit: (() -> Void)?

    @State private var focused = false

    var body: some View {
        PlatformField(
            placeholder: placeholder, text: $text, kind: kind, style: style,
            identifier: identifier, label: accessibilityLabel ?? placeholder,
            onSubmit: onSubmit, focused: $focused
        )
        #if os(macOS)
        // AppKit's ring hugs the borderless field and clips its text; this one
        // sits just outside it, rounded like the cards. Neighbours keep
        // `ringClearance` from the field so the ring doesn't touch them.
        .overlay {
            if focused {
                RoundedRectangle(cornerRadius: 6)
                    .strokeBorder(Color(style.ring).opacity(0.7), lineWidth: 1.5)
                    .padding(.horizontal, -Self.ringOutset)
                    .padding(.vertical, -4)
                    .allowsHitTesting(false)
            }
        }
        #endif
        .privacySensitive()
    }

    /// How far the Mac focus ring reaches past the field's sides.
    static let ringOutset: CGFloat = 5
    /// The space to leave beside a field so its focus ring clears a
    /// neighbouring label or icon.
    static let ringClearance: CGFloat = ringOutset + 6
}

#if os(iOS)
import UIKit

private struct PlatformField: UIViewRepresentable {
    let placeholder: String
    @Binding var text: String
    let kind: LedgerTextField.Kind
    let style: LedgerTextField.Style
    let identifier: String?
    let label: String
    let onSubmit: (() -> Void)?
    @Binding var focused: Bool

    func makeUIView(context: Context) -> UITextField {
        let field = UITextField()
        field.font = font
        field.adjustsFontForContentSizeCategory = true
        field.autocorrectionType = .no
        field.spellCheckingType = .no
        field.smartQuotesType = .no
        field.smartDashesType = .no
        field.smartInsertDeleteType = .no
        field.inlinePredictionType = .no
        field.mathExpressionCompletionType = .no
        field.textContentType = nil
        field.autocapitalizationType = kind == .words ? .sentences : .none
        field.keyboardType = switch kind {
        case .amount: .decimalPad
        case .signedAmount: .numbersAndPunctuation
        case .words, .code: .default
        }
        field.returnKeyType = .done
        field.clearButtonMode = style.fitsContent ? .never : .whileEditing
        field.accessibilityIdentifier = identifier
        field.setContentHuggingPriority(.defaultLow, for: .horizontal)
        field.setContentCompressionResistancePriority(.defaultLow, for: .horizontal)
        field.addTarget(context.coordinator, action: #selector(Coordinator.changed(_:)), for: .editingChanged)
        field.delegate = context.coordinator
        return field
    }

    func updateUIView(_ field: UITextField, context: Context) {
        context.coordinator.parent = self
        if field.text != text { field.text = text }
        // Both follow the row: a posting's number changes when one above it
        // is removed.
        field.accessibilityLabel = label
        field.accessibilityIdentifier = identifier
        field.font = font
        field.textAlignment = style.alignment.platform
        field.textColor = style.color.map { UIColor(named: $0) } ?? .label
        var attributes: [NSAttributedString.Key: Any] = [
            .foregroundColor: style.placeholderColor.flatMap { UIColor(named: $0) } ?? UIColor.placeholderText,
        ]
        if style.italicPlaceholder, let italic = font.fontDescriptor.withSymbolicTraits(.traitItalic) {
            attributes[.font] = UIFont(descriptor: italic, size: 0)
        }
        field.attributedPlaceholder = NSAttributedString(string: placeholder, attributes: attributes)
    }

    func sizeThatFits(_ proposal: ProposedViewSize, uiView: UITextField, context: Context) -> CGSize? {
        guard style.fitsContent else { return nil }
        let shown = text.isEmpty ? placeholder : text
        let width = (shown as NSString).size(withAttributes: [.font: font]).width.rounded(.up) + 8
        return CGSize(width: min(width, proposal.width ?? .infinity), height: font.lineHeight.rounded(.up) + 4)
    }

    private var font: UIFont {
        let (textStyle, size): (UIFont.TextStyle, CGFloat) = switch style.size {
        case .body: (.body, 17)
        case .footnote: (.footnote, 13)
        case .display: (.largeTitle, 44)
        }
        let weight: UIFont.Weight = switch style.weight {
        case .light: .light
        case .regular: .regular
        case .semibold: .semibold
        }
        let base = UIFont.monospacedDigitSystemFont(ofSize: size, weight: weight)
        return UIFontMetrics(forTextStyle: textStyle).scaledFont(for: base)
    }

    func makeCoordinator() -> Coordinator { Coordinator(parent: self) }

    final class Coordinator: NSObject, UITextFieldDelegate {
        var parent: PlatformField
        init(parent: PlatformField) { self.parent = parent }

        @objc func changed(_ field: UITextField) { parent.text = field.text ?? "" }

        func textFieldShouldReturn(_ field: UITextField) -> Bool {
            parent.onSubmit?()
            field.resignFirstResponder()
            return true
        }
    }
}
#else
import AppKit

private struct PlatformField: NSViewRepresentable {
    let placeholder: String
    @Binding var text: String
    let kind: LedgerTextField.Kind
    let style: LedgerTextField.Style
    let identifier: String?
    let label: String
    let onSubmit: (() -> Void)?
    @Binding var focused: Bool

    func makeNSView(context: Context) -> NSTextField {
        let field = FocusReportingField()
        field.placeholderString = placeholder
        field.isBordered = false
        field.drawsBackground = false
        field.focusRingType = .none
        field.onFocus = { [weak coordinator = context.coordinator] in coordinator?.parent.focused = true }
        field.isAutomaticTextCompletionEnabled = false
        field.allowsEditingTextAttributes = false
        field.setAccessibilityIdentifier(identifier)
        field.setContentHuggingPriority(.defaultLow, for: .horizontal)
        field.setContentCompressionResistancePriority(.defaultLow, for: .horizontal)
        field.delegate = context.coordinator
        return field
    }

    func updateNSView(_ field: NSTextField, context: Context) {
        context.coordinator.parent = self
        if field.stringValue != text { field.stringValue = text }
        // Both follow the row: a posting's number changes when one above it
        // is removed.
        field.setAccessibilityLabel(label)
        field.setAccessibilityIdentifier(identifier)
        let font = self.font
        field.font = font
        field.alignment = style.alignment.platform
        field.textColor = style.color.flatMap { NSColor(named: $0) } ?? .labelColor
        var attributes: [NSAttributedString.Key: Any] = [
            .foregroundColor: style.placeholderColor.flatMap { NSColor(named: $0) } ?? NSColor.placeholderTextColor,
            .font: font,
        ]
        if style.italicPlaceholder {
            attributes[.font] = NSFontManager.shared.convert(font, toHaveTrait: .italicFontMask)
        }
        let paragraph = NSMutableParagraphStyle()
        paragraph.alignment = style.alignment.platform
        attributes[.paragraphStyle] = paragraph
        field.placeholderAttributedString = NSAttributedString(string: placeholder, attributes: attributes)
    }

    func sizeThatFits(_ proposal: ProposedViewSize, nsView: NSTextField, context: Context) -> CGSize? {
        guard style.fitsContent else { return nil }
        let shown = text.isEmpty ? placeholder : text
        let width = (shown as NSString).size(withAttributes: [.font: font]).width.rounded(.up) + 10
        let height = (font.ascender - font.descender + font.leading).rounded(.up) + 4
        return CGSize(width: min(width, proposal.width ?? .infinity), height: height)
    }

    private var font: NSFont {
        let size: CGFloat = switch style.size {
        case .body: NSFont.systemFontSize
        case .footnote: NSFont.smallSystemFontSize
        case .display: 34
        }
        let weight: NSFont.Weight = switch style.weight {
        case .light: .light
        case .regular: .regular
        case .semibold: .semibold
        }
        return .monospacedDigitSystemFont(ofSize: size, weight: weight)
    }

    func makeCoordinator() -> Coordinator { Coordinator(parent: self) }

    final class Coordinator: NSObject, NSTextFieldDelegate {
        var parent: PlatformField
        init(parent: PlatformField) { self.parent = parent }

        /// The shared field editor does the typing: turn its corrections,
        /// completion and substitutions off each time it takes this field.
        func controlTextDidBeginEditing(_ note: Notification) {
            guard let editor = (note.object as? NSTextField)?.currentEditor() as? NSTextView else { return }
            editor.isAutomaticSpellingCorrectionEnabled = false
            editor.isContinuousSpellCheckingEnabled = false
            editor.isGrammarCheckingEnabled = false
            editor.isAutomaticTextCompletionEnabled = false
            editor.isAutomaticTextReplacementEnabled = false
            editor.isAutomaticQuoteSubstitutionEnabled = false
            editor.isAutomaticDashSubstitutionEnabled = false
            editor.isAutomaticDataDetectionEnabled = false
            editor.isAutomaticLinkDetectionEnabled = false
            editor.smartInsertDeleteEnabled = false
            editor.inlinePredictionType = .no
        }

        func controlTextDidEndEditing(_ note: Notification) {
            parent.focused = false
        }

        func controlTextDidChange(_ note: Notification) {
            guard let field = note.object as? NSTextField else { return }
            parent.text = field.stringValue
        }

        func control(_ control: NSControl, textView: NSTextView, doCommandBy selector: Selector) -> Bool {
            if selector == #selector(NSResponder.insertNewline(_:)), let onSubmit = parent.onSubmit {
                onSubmit()
                return true
            }
            return false
        }
    }
}
#endif

#if os(macOS)
/// Reports when it takes keyboard focus (AppKit only tells the delegate once
/// typing starts).
private final class FocusReportingField: NSTextField {
    var onFocus: () -> Void = {}

    override func becomeFirstResponder() -> Bool {
        let accepted = super.becomeFirstResponder()
        if accepted { onFocus() }
        return accepted
    }
}
#endif

private extension TextAlignment {
    var platform: NSTextAlignment {
        switch self {
        case .leading: return .natural
        case .center: return .center
        case .trailing: return Locale.current.language.characterDirection == .rightToLeft ? .left : .right
        }
    }
}
