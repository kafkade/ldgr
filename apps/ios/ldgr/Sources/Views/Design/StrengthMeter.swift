import SwiftUI
import LdgrSwift

/// Password strength from Rust's check, stated in words with four segments
/// that only repeat them (The Words First Rule; no green or orange).
struct StrengthMeter: View {
    enum Style { case day, night }

    let check: PassphraseCheck
    var style: Style = .day

    /// "Too short", "Too easy to guess", "Good" or "Strong".
    nonisolated static func word(for check: PassphraseCheck) -> String {
        if check.isAcceptable { return check.score >= 4 ? "Strong" : "Good" }
        return check.length < 12 ? "Too short" : "Too easy to guess"
    }

    var body: some View {
        let word = Self.word(for: check)
        VStack(alignment: .leading, spacing: 4) {
            HStack(spacing: 8) {
                HStack(spacing: 4) {
                    ForEach(0..<4, id: \.self) { index in
                        Capsule()
                            .fill(index < filled ? on : off)
                            .frame(height: 4)
                    }
                }
                .accessibilityHidden(true)
                HStack(spacing: 4) {
                    if !check.isAcceptable && style == .night {
                        Image(systemName: "circle.fill")
                            .imageScale(.small)
                            .foregroundStyle(Color("Ember"))
                    }
                    Text(word)
                        .font(.caption.weight(.semibold))
                        .foregroundStyle(wordColor)
                }
                .fixedSize()
            }
            if let warning = check.warning {
                Text(warning).font(.caption).foregroundStyle(secondary)
            }
            ForEach(check.suggestions, id: \.self) {
                Text($0).font(.caption).foregroundStyle(secondary)
            }
        }
        .accessibilityElement(children: .combine)
        .accessibilityLabel("Password strength: \(word)")
    }

    /// At least one segment once anything is typed; all four only when strong.
    private var filled: Int {
        if check.isAcceptable { return check.score >= 4 ? 4 : 3 }
        return max(1, min(check.score, 2))
    }

    private var on: Color { style == .day ? Color("LedgerInk") : Color("LedgerPaper") }
    private var off: Color { style == .day ? Color("LedgerChip") : Color("LockField") }
    private var secondary: Color { style == .day ? Color("LedgerMuted") : Color("LedgerBoardSecondary") }

    private var wordColor: Color {
        switch style {
        case .day: check.isAcceptable ? Color("LedgerInk") : Color("EmberText")
        case .night: Color("LedgerPaper")
        }
    }
}
