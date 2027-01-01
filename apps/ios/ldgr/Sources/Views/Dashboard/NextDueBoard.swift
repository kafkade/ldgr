import SwiftUI

/// The Dashboard's "Next due" departure board (spec 008). Scheduled payments
/// aren't in the alpha (release-alpha OD-4), so the board only says so: no
/// rows, no link, no ember dot. It is the screen's one navy board.
struct NextDueBoard: View {
    /// The Mac shows the "From" column; iPhone leaves it out.
    var showsFrom = false

    var body: some View {
        VStack(alignment: .leading, spacing: 8) {
            Text("Next due")
                .font(.headline)
                .foregroundStyle(Color("LedgerInk"))
                .accessibilityAddTraits(.isHeader)
            VStack(alignment: .leading, spacing: 0) {
                header
                Rectangle()
                    .fill(Color("LedgerBoardStrip"))
                    .frame(height: 1)
                Text("Scheduled payments come in a later version.")
                    .font(.footnote)
                    .foregroundStyle(Color("LedgerBoardSecondary"))
                    .frame(maxWidth: .infinity, alignment: .leading)
                    .padding(.horizontal, 14)
                    .padding(.vertical, 12)
                    .accessibilityIdentifier("dashboard.nextDue.empty")
            }
            .background(Color("LedgerBoard"))
            .clipShape(RoundedRectangle(cornerRadius: 10))
        }
        .accessibilityElement(children: .contain)
        .accessibilityIdentifier("dashboard.nextDue")
    }

    /// Column headings; with no rows they'd only be noise to VoiceOver.
    private var header: some View {
        HStack(spacing: 8) {
            Text("Due").frame(minWidth: 56, alignment: .leading)
            Text("Payee").frame(maxWidth: .infinity, alignment: .leading)
            if showsFrom { Text("From").frame(minWidth: 64, alignment: .leading) }
            Text("Amount").frame(minWidth: 64, alignment: .trailing)
        }
        .font(.caption2.weight(.semibold))
        .textCase(.uppercase)
        .tracking(0.8)
        .foregroundStyle(Color("LedgerBoardSecondary"))
        .padding(.horizontal, 14)
        .padding(.vertical, 9)
        .accessibilityHidden(true)
    }
}
