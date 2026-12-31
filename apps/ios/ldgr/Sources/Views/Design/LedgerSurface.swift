import SwiftUI

// The Departure Board's surfaces (DESIGN.md): Concourse Grey behind white
// cards, separated by tone rather than shadow.

extension View {
    /// Concourse Grey behind a scrolling container (list, form or scroll view).
    func ledgerGround() -> some View {
        scrollContentBackground(.hidden)
            .background(Color("LedgerGround"))
    }

    /// A form on the ground. On the Mac it's grouped: the default columns
    /// style clips labels at the sheet's edge and shows placeholders as labels.
    func ledgerForm() -> some View {
        #if os(macOS)
        formStyle(.grouped).ledgerGround()
        #else
        ledgerGround()
        #endif
    }
}

#if os(macOS)
/// A white card of rows with hairlines between them (Mac).
struct MacCard<Content: View>: View {
    @ViewBuilder var content: Content

    var body: some View {
        VStack(alignment: .leading, spacing: 0) {
            Group(subviews: content) { rows in
                ForEach(Array(rows.enumerated()), id: \.element.id) { offset, row in
                    if offset > 0 { Divider() }
                    row.padding(.horizontal, 12).padding(.vertical, 9)
                }
            }
        }
        .background(Color(nsColor: .controlBackgroundColor), in: RoundedRectangle(cornerRadius: 10))
        .overlay(RoundedRectangle(cornerRadius: 10).strokeBorder(Color(nsColor: .separatorColor).opacity(0.5)))
    }
}

/// A Mac card row: the label leading, its value or control trailing, as in a
/// grouped form (outside a Form, LabeledContent sets them side by side).
struct MacRowLabeledContentStyle: LabeledContentStyle {
    func makeBody(configuration: Configuration) -> some View {
        HStack(alignment: .firstTextBaseline) {
            configuration.label
            Spacer(minLength: 12)
            configuration.content
                .foregroundStyle(.secondary)
                .multilineTextAlignment(.trailing)
        }
    }
}

/// A switch at the trailing edge of a Mac card row.
struct MacRowSwitchStyle: ToggleStyle {
    func makeBody(configuration: Configuration) -> some View {
        HStack {
            configuration.label
            Spacer(minLength: 12)
            Toggle("", isOn: configuration.$isOn)
                .labelsHidden()
                .toggleStyle(.switch)
        }
    }
}

/// A section label over Mac cards: Subheadline semibold, secondary.
struct MacSectionHeader: View {
    let title: String
    init(_ title: String) { self.title = title }

    var body: some View {
        Text(title)
            .font(.subheadline.weight(.semibold))
            .foregroundStyle(.secondary)
            .padding(.leading, 4)
            .padding(.bottom, -6)
            .accessibilityAddTraits(.isHeader)
    }
}

/// A Mac sheet's bottom bar: actions trailing, the default one last.
struct MacSheetBar<Content: View>: View {
    @ViewBuilder var content: Content

    var body: some View {
        VStack(spacing: 0) {
            Divider()
            HStack(spacing: 8) {
                content
            }
            .padding(.horizontal, 16)
            .padding(.vertical, 12)
        }
        .background(.bar)
    }
}
#endif
