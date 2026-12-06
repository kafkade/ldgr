import SwiftUI
import LdgrSwift

/// Side-by-side comparison of conflicting local and remote versions.
///
/// Shows the JSON payloads in a readable format and provides
/// Keep Local / Keep Remote resolution buttons.
struct ConflictDetailView: View {
    let client: LdgrClient
    let syncManager: SyncManager
    let conflict: SyncConflict

    @Environment(\.dismiss) private var dismiss
    @State private var isResolving = false

    var body: some View {
        ScrollView {
            VStack(alignment: .leading, spacing: 20) {
                header

                HStack(alignment: .top, spacing: 16) {
                    payloadCard(title: "Local", systemImage: "iphone",
                                payload: conflict.localPayload, color: .accentColor)
                    payloadCard(title: "Remote", systemImage: "cloud",
                                payload: conflict.remotePayload, color: .purple)
                }

                resolutionButtons
            }
            .padding()
        }
        .navigationTitle("Conflict Detail")
        #if os(iOS)
        .navigationBarTitleDisplayMode(.inline)
        #endif
    }

    // MARK: - Subviews

    private var header: some View {
        VStack(alignment: .leading, spacing: 4) {
            Label(conflict.entityType.capitalized, systemImage: "exclamationmark.triangle.fill")
                .font(.title3.bold())
                .foregroundStyle(.orange)

            Text("Entity ID: \(conflict.entityId)")
                .font(.caption.monospaced())
                .foregroundStyle(.secondary)

            Text("Detected: \(String(conflict.detectedAt.prefix(19)))")
                .font(.caption)
                .foregroundStyle(.tertiary)
        }
    }

    // Each side keeps its own label and symbol, matching its button, so the two
    // never differ by colour alone; Local takes the app accent.
    private func payloadCard(title: String, systemImage: String, payload: String, color: Color) -> some View {
        VStack(alignment: .leading, spacing: 8) {
            Label(title, systemImage: systemImage)
                .font(.subheadline.bold())
                .foregroundStyle(color)

            Text(formatPayload(payload))
                .font(.caption.monospaced())
                .frame(maxWidth: .infinity, alignment: .leading)
                .padding(8)
                .background(Color.platformGroupedSecondary)
                .clipShape(RoundedRectangle(cornerRadius: 8))
        }
        .frame(maxWidth: .infinity)
    }

    private var resolutionButtons: some View {
        HStack(spacing: 16) {
            Button {
                Task { await resolve(.keepLocal) }
            } label: {
                Label("Keep Local", systemImage: "iphone")
                    .frame(maxWidth: .infinity)
                    .foregroundStyle(isResolving ? Color.secondary : Color.onAccent)
            }
            .buttonStyle(.borderedProminent)
            .tint(.brandAccent)

            Button {
                Task { await resolve(.keepRemote) }
            } label: {
                Label("Keep Remote", systemImage: "cloud")
                    .frame(maxWidth: .infinity)
            }
            .buttonStyle(.borderedProminent)
            .tint(.purple)
        }
        .disabled(isResolving)
    }

    // MARK: - Actions

    private func resolve(_ resolution: ConflictResolution) async {
        isResolving = true
        await syncManager.resolveConflict(
            client: client,
            conflictId: conflict.id,
            resolution: resolution
        )
        isResolving = false
        dismiss()
    }

    // MARK: - Helpers

    private func formatPayload(_ json: String) -> String {
        guard let data = json.data(using: .utf8),
              let obj = try? JSONSerialization.jsonObject(with: data),
              let pretty = try? JSONSerialization.data(withJSONObject: obj, options: .prettyPrinted),
              let str = String(data: pretty, encoding: .utf8) else {
            return json
        }
        return str
    }
}
