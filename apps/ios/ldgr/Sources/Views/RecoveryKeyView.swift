import SwiftUI

/// The recovery key, shown once and confirmed by re-entry (R-01). There is no
/// copy or share button: the key should be written down, not left in the
/// clipboard or another app. Nothing is saved until the re-entered key
/// matches; cancelling discards the vault being created.
struct RecoveryKeyView: View {
    let recoveryKey: String
    /// Returns an error to show, or `nil` when done.
    let onConfirm: (String) async -> String?
    let onCancel: () -> Void

    private enum Step { case show, reenter }

    @State private var step = Step.show
    @State private var wroteItDown = false
    @State private var entry = ""
    @State private var isConfirming = false
    @State private var error: String?

    var body: some View {
        NavigationStack {
            Form {
                switch step {
                case .show: showStep
                case .reenter: reenterStep
                }
            }
            .navigationTitle("Recovery Key")
            #if os(iOS)
            .navigationBarTitleDisplayMode(.inline)
            #endif
            .toolbar {
                ToolbarItem(placement: .cancellationAction) {
                    Button("Cancel") {
                        entry = ""
                        onCancel()
                    }
                    .disabled(isConfirming)
                }
            }
        }
    }

    @ViewBuilder
    private var showStep: some View {
        Section {
            Text("If you forget your master password, this key is the only way back into your vault. Write it on paper and keep it somewhere safe. It won't be shown again.")
        }
        Section {
            Text(recoveryKey)
                .font(.system(.title3, design: .monospaced).weight(.medium))
                .textSelection(.disabled)
                .privacySensitive()
                .frame(maxWidth: .infinity, alignment: .center)
                .padding(.vertical, 8)
                .accessibilityLabel(spokenKey)
                .accessibilityIdentifier("recovery.key")
        }
        Section {
            Toggle("I've written it down", isOn: $wroteItDown)
                .accessibilityIdentifier("recovery.wroteItDown")
            Button("Continue") { step = .reenter }
                .disabled(!wroteItDown)
                .accessibilityIdentifier("recovery.continue")
        }
    }

    @ViewBuilder
    private var reenterStep: some View {
        Section {
            Text("Type the recovery key from your copy to confirm it's correct. The characters are hidden as you type; letter case, spaces and dashes don't matter.")
        }
        Section {
            // Secure entry: no autocorrection, suggestions or keyboard learning.
            SecureField("Recovery key", text: $entry)
                .font(.system(.body, design: .monospaced))
                .autocorrectionDisabled()
                #if os(iOS)
                .textInputAutocapitalization(.never)
                .keyboardType(.asciiCapable)
                #endif
                .privacySensitive()
                .accessibilityIdentifier("recovery.entry")
            Text("\(entry.filter { $0.isLetter || $0.isNumber }.count) of 52 characters")
                .font(.caption)
                .foregroundStyle(.secondary)
            Button {
                Task { await confirm() }
            } label: {
                if isConfirming {
                    HStack { ProgressView(); Text("Creating vault…") }
                } else {
                    Text("Confirm and Create Vault")
                }
            }
            .disabled(entry.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty || isConfirming)
            .accessibilityIdentifier("recovery.confirm")
            Button("Show the Key Again") {
                entry = ""
                error = nil
                step = .show
            }
            .disabled(isConfirming)
        }
        if let error {
            Label(error, systemImage: "exclamationmark.triangle").foregroundStyle(.red)
        }
    }

    /// The key read out group by group, character by character.
    private var spokenKey: String {
        recoveryKey.split(separator: "-")
            .map { $0.map(String.init).joined(separator: " ") }
            .joined(separator: ", ")
    }

    private func confirm() async {
        isConfirming = true
        defer { isConfirming = false }
        error = await onConfirm(entry)
        if error == nil { entry = "" }
    }
}
