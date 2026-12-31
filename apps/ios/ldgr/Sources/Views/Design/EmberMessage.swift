import SwiftUI

/// A message that needs the owner: an error, a refusal, a problem. One
/// accessibility element whose label is the message, so VoiceOver and UI
/// queries never land on the icon alone ("Warning").
///
/// Day: icon and text in Ember Text (The Ember Text Rule). Night, on the navy
/// ground: paper text after an ember dot, the one place the bright Ember goes.
struct EmberMessage: View {
    enum Style { case day, night }

    let text: String
    var systemImage = "exclamationmark.triangle"
    var style: Style = .day
    var font: Font = .subheadline

    init(_ text: String, systemImage: String = "exclamationmark.triangle", style: Style = .day, font: Font = .subheadline) {
        self.text = text
        self.systemImage = systemImage
        self.style = style
        self.font = font
    }

    var body: some View {
        HStack(alignment: .firstTextBaseline, spacing: 6) {
            switch style {
            case .day:
                Image(systemName: systemImage)
                    .foregroundStyle(Color("EmberText"))
            case .night:
                Image(systemName: "circle.fill")
                    .imageScale(.small)
                    .foregroundStyle(Color("Ember"))
            }
            Text(text)
                .foregroundStyle(style == .day ? Color("EmberText") : Color("LedgerPaper"))
                .fixedSize(horizontal: false, vertical: true)
                .frame(maxWidth: .infinity, alignment: .leading)
        }
        .font(font)
        .accessibilityElement(children: .ignore)
        .accessibilityLabel(text)
        .accessibilityAddTraits(.isStaticText)
    }
}
