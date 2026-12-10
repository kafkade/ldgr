import SwiftUI

/// An import's one board: the batch about to post (where from and to, and
/// its figures), with the strip stating in words whether it's
/// ready. The dot repeats the words: light blue when ready, ember when the
/// owner must decide something.
struct ManifestBoard: View {
    let route: String
    let figures: [(label: String, value: String)]
    let ready: Bool
    let sentence: String

    @Environment(\.dynamicTypeSize) private var typeSize

    var body: some View {
        VStack(alignment: .leading, spacing: 0) {
            VStack(alignment: .leading, spacing: 8) {
                Text(route)
                    .font(.footnote)
                    .foregroundStyle(Color("LedgerBoardSecondary"))
                    .lineLimit(2)
                let layout = typeSize.isAccessibilitySize
                    ? AnyLayout(VStackLayout(alignment: .leading, spacing: 8))
                    : AnyLayout(HStackLayout(alignment: .top, spacing: 12))
                layout {
                    ForEach(figures, id: \.label) { figure in
                        VStack(alignment: .leading, spacing: 2) {
                            Text(figure.label)
                                .font(.caption)
                                .foregroundStyle(Color("LedgerBoardSecondary"))
                            Text(figure.value)
                                .font(.title3.monospacedDigit().weight(.semibold))
                                .foregroundStyle(Color("LedgerPaper"))
                                .lineLimit(1)
                                .minimumScaleFactor(0.7)
                        }
                        .frame(maxWidth: .infinity, alignment: .leading)
                        .accessibilityElement(children: .combine)
                    }
                }
            }
            .padding(.horizontal, 14)
            .padding(.vertical, 12)
            HStack(alignment: .firstTextBaseline, spacing: 8) {
                Image(systemName: "circle.fill")
                    .imageScale(.small)
                    .foregroundStyle(ready ? Color("LedgerBoardSecondary") : Color("Ember"))
                    .accessibilityHidden(true)
                Text(sentence)
                    .foregroundStyle(Color("LedgerPaper"))
                    .accessibilityIdentifier("import.summary")
            }
            .font(.footnote.weight(.medium))
            .padding(.horizontal, 14)
            .padding(.vertical, 9)
            .frame(maxWidth: .infinity, alignment: .leading)
            .background(Color("LedgerBoardStrip"))
        }
        .background(Color("LedgerBoard"))
        .clipShape(RoundedRectangle(cornerRadius: 10))
    }
}
