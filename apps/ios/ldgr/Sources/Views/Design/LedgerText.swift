import SwiftUI
import LdgrSwift

/// An amount as shown: the true minus, tabular figures, semibold, in ink
/// (paper on the board) whatever its sign (The Ink, Not Red Rule). The
/// commodity can be muted.
struct AmountText: View {
    enum Tone { case ink, paper }

    let amount: CommodityAmount
    /// `nil`: the environment's (the owner's number format).
    var precisions: DisplayPrecisions?
    var tone: Tone = .ink
    var mutedCommodity = false
    var font: Font = .body

    @Environment(\.displayPrecisions) private var environmentPrecisions

    var body: some View {
        let precisions = self.precisions ?? environmentPrecisions
        let shown = amount.shown(precisions)
        Group {
            if mutedCommodity && !amount.commodity.isEmpty {
                Text("\(Text(amount.shownNumber(precisions)).foregroundStyle(color)) \(Text(amount.commodity).fontWeight(.regular).foregroundStyle(Color("LedgerMuted")))")
            } else {
                Text(shown).foregroundStyle(color)
            }
        }
        .font(font.monospacedDigit().weight(.semibold))
        .accessibilityLabel(shown)
    }

    private var color: Color {
        tone == .ink ? Color("LedgerInk") : Color("LedgerPaper")
    }
}

/// A civil date (`YYYY-MM-DD`) as shown, in the user's language and the
/// Gregorian calendar it's stored in: `.day` "Dec 10" for lists and
/// registers, `.full` "Dec 1, 2026" where nothing else gives the year.
enum CivilDateText {
    enum Style { case day, full }

    nonisolated static func string(
        _ civil: String, style: Style = .day, locale: Locale = .current, timeZone: TimeZone = .current
    ) -> String {
        guard let date = CivilDate.date(from: civil, timeZone: timeZone) else { return civil }
        let format = Date.FormatStyle(
            date: .omitted, time: .omitted, locale: locale,
            calendar: Calendar(identifier: .gregorian), timeZone: timeZone
        )
        switch style {
        case .day: return date.formatted(format.month(.abbreviated).day())
        case .full: return date.formatted(format.month(.abbreviated).day().year())
        }
    }
}
