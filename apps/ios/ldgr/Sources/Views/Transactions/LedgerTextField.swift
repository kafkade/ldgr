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
        /// Tag names and commodity symbols: no capitalization.
        case code
    }

    let placeholder: String
    @Binding var text: String
    var kind: Kind = .words
    var identifier: String?
    var onSubmit: () -> Void = {}

    var body: some View {
        PlatformField(
            placeholder: placeholder, text: $text, kind: kind,
            identifier: identifier, onSubmit: onSubmit
        )
        .privacySensitive()
        .accessibilityLabel(placeholder)
    }
}

#if os(iOS)
import UIKit

private struct PlatformField: UIViewRepresentable {
    let placeholder: String
    @Binding var text: String
    let kind: LedgerTextField.Kind
    let identifier: String?
    let onSubmit: () -> Void

    func makeUIView(context: Context) -> UITextField {
        let field = UITextField()
        field.placeholder = placeholder
        field.font = .preferredFont(forTextStyle: kind == .amount ? .title3 : .body)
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
        field.keyboardType = kind == .amount ? .decimalPad : .default
        field.returnKeyType = .done
        field.clearButtonMode = .whileEditing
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
        field.placeholder = placeholder
    }

    func makeCoordinator() -> Coordinator { Coordinator(parent: self) }

    final class Coordinator: NSObject, UITextFieldDelegate {
        var parent: PlatformField
        init(parent: PlatformField) { self.parent = parent }

        @objc func changed(_ field: UITextField) { parent.text = field.text ?? "" }

        func textFieldShouldReturn(_ field: UITextField) -> Bool {
            parent.onSubmit()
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
    let identifier: String?
    let onSubmit: () -> Void

    func makeNSView(context: Context) -> NSTextField {
        let field = NSTextField()
        field.placeholderString = placeholder
        field.isBordered = false
        field.drawsBackground = false
        field.focusRingType = .default
        field.isAutomaticTextCompletionEnabled = false
        field.allowsEditingTextAttributes = false
        field.font = .preferredFont(forTextStyle: kind == .amount ? .title3 : .body)
        field.setAccessibilityIdentifier(identifier)
        field.setContentHuggingPriority(.defaultLow, for: .horizontal)
        field.setContentCompressionResistancePriority(.defaultLow, for: .horizontal)
        field.delegate = context.coordinator
        return field
    }

    func updateNSView(_ field: NSTextField, context: Context) {
        context.coordinator.parent = self
        if field.stringValue != text { field.stringValue = text }
        field.placeholderString = placeholder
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

        func controlTextDidChange(_ note: Notification) {
            guard let field = note.object as? NSTextField else { return }
            parent.text = field.stringValue
        }

        func control(_ control: NSControl, textView: NSTextView, doCommandBy selector: Selector) -> Bool {
            if selector == #selector(NSResponder.insertNewline(_:)) {
                parent.onSubmit()
            }
            return false
        }
    }
}
#endif
