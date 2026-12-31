import SwiftUI

/// The night concourse (DESIGN.md): the navy ground edge to edge with the
/// glyph, the wordmark and a line in board secondary, then the screen's
/// content in a column at most 420 pt wide. It centres when it fits and
/// scrolls when large text makes it taller. Used by the screens before the
/// ledger opens: Unlock, vault creation and the new password after recovery.
struct NightConcourse<Content: View>: View {
    /// A heading under the wordmark, e.g. "Create Your Vault".
    var title: String?
    /// The line under it, e.g. "Locked. Enter your master password."
    var subtitle: String
    @ViewBuilder var content: Content

    @ScaledMetric(relativeTo: .largeTitle) private var wordmarkHeight: CGFloat = 40
    @ScaledMetric(relativeTo: .largeTitle) private var glyphWidth: CGFloat = 84
    @State private var minHeight: CGFloat = 0

    var body: some View {
        ScrollView {
            VStack(spacing: 0) {
                BrandGlyph()
                    .frame(width: glyphWidth)
                Image("Wordmark")
                    .renderingMode(.template)
                    .resizable()
                    .scaledToFit()
                    .frame(height: wordmarkHeight)
                    .foregroundStyle(Color("LedgerPaper"))
                    .padding(.top, 22)
                    .accessibilityLabel("ldgr")
                    .accessibilityAddTraits(.isHeader)
                if let title {
                    Text(title)
                        .font(.title3.weight(.semibold))
                        .foregroundStyle(Color("LedgerPaper"))
                        .multilineTextAlignment(.center)
                        .padding(.top, 14)
                        .accessibilityAddTraits(.isHeader)
                }
                Text(subtitle)
                    .font(.subheadline)
                    .foregroundStyle(Color("LedgerBoardSecondary"))
                    .multilineTextAlignment(.center)
                    .fixedSize(horizontal: false, vertical: true)
                    .padding(.top, 8)

                content
            }
            .frame(maxWidth: 420)
            .padding(.horizontal, 28)
            .padding(.vertical, 48)
            .frame(maxWidth: .infinity, minHeight: minHeight)
        }
        .onGeometryChange(for: CGFloat.self) { $0.size.height } action: { minHeight = $0 }
        .scrollBounceBehavior(.basedOnSize)
        .background(Color("LockGround").ignoresSafeArea())
        #if os(iOS)
        .toolbarBackground(.hidden, for: .navigationBar)
        #else
        .toolbarBackground(.hidden, for: .windowToolbar)
        // The system draws the window title in dark text, unreadable on the
        // navy; the wordmark names the app. The window keeps its title for
        // the Window menu and VoiceOver.
        .toolbar(removing: .title)
        #endif
        // Light status bar, caret and system controls on the navy, whose
        // assets don't change with the appearance.
        .preferredColorScheme(.dark)
    }
}

/// A section label on the navy, e.g. "Master Password".
struct NightLabel: View {
    let title: String
    init(_ title: String) { self.title = title }

    var body: some View {
        Text(title)
            .font(.footnote.weight(.semibold))
            .foregroundStyle(Color("LedgerBoardSecondary"))
            .frame(maxWidth: .infinity, alignment: .leading)
            .accessibilityAddTraits(.isHeader)
    }
}

extension View {
    /// A text or secure field on the navy: Lock Field fill, paper text and
    /// caret. Give it a prompt from `lockPrompt(_:)`.
    func lockField() -> some View {
        textFieldStyle(.plain)
            .font(.body)
            .foregroundStyle(Color("LedgerPaper"))
            .tint(Color("LedgerPaper"))
            .padding(.horizontal, 16)
            .padding(.vertical, 14)
            .background(Color("LockField"), in: RoundedRectangle(cornerRadius: 10))
    }
}

/// A field's placeholder on the navy, in board secondary.
func lockPrompt(_ text: String) -> Text {
    Text(text).foregroundStyle(Color("LedgerBoardSecondary"))
}
