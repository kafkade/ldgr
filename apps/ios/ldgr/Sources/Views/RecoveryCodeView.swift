import SwiftUI
import LdgrSwift

/// The recovery code, shown once and confirmed by typing it back (R-01, spec
/// 003 `contracts/vault-ui.md`). Used when creating a vault and for a new code
/// in Settings. There is no copy or share button, and the code can't be
/// selected: it should be written on paper, not left in the clipboard or
/// another app. Nothing is saved until the typed code matches; cancelling
/// discards it.
struct RecoveryCodeView: View {
    /// Six groups of five characters, joined by `-`.
    let recoveryCode: String
    var confirmTitle = "Confirm and Create Vault"
    var confirmingTitle = "Creating vault…"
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
            .ledgerForm()
            .navigationTitle("Recovery Code")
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
                #if os(macOS)
                ToolbarItem(placement: .confirmationAction) {
                    switch step {
                    case .show: continueButton.ledgerDefaultAction()
                    case .reenter: confirmButton.ledgerDefaultAction()
                    }
                }
                #endif
            }
        }
        .macSheetSize(minHeight: 420)
    }

    private var continueButton: some View {
        Button("Continue") { step = .reenter }
            .disabled(!wroteItDown)
            .accessibilityIdentifier("recovery.continue")
    }

    private var confirmButton: some View {
        Button {
            Task { await confirm() }
        } label: {
            PrimaryActionLabel(title: confirmTitle, busyTitle: confirmingTitle, isBusy: isConfirming)
        }
        .disabled(entry.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty || isConfirming)
        .accessibilityIdentifier("recovery.confirm")
    }

    private var groups: [String] {
        recoveryCode.split(separator: "-").map(String.init)
    }

    @ViewBuilder
    private var showStep: some View {
        Section {
            Text("If you forget your master password, this code is the only way back into your vault. Write it on paper and keep it somewhere safe.")
                .listRowBackground(Color.clear)
        }
        Section {
            Grid(horizontalSpacing: 18, verticalSpacing: 10) {
                ForEach(Array(stride(from: 0, to: groups.count, by: 3)), id: \.self) { start in
                    GridRow {
                        ForEach(start..<min(start + 3, groups.count), id: \.self) { index in
                            Text(groups[index])
                        }
                    }
                }
            }
            .font(.system(.title3, design: .monospaced).weight(.medium))
            .foregroundStyle(Color("LedgerInk"))
            .textSelection(.disabled)
            .privacySensitive()
            .frame(maxWidth: .infinity, alignment: .center)
            .padding(.vertical, 8)
            .accessibilityElement(children: .ignore)
            .accessibilityLabel(spokenCode)
            .accessibilityIdentifier("recovery.code")
        } footer: {
            Text("30 characters. Nobody, including ldgr, can reset your password or this code for you.")
                .foregroundStyle(Color("LedgerMuted"))
        }
        Section {
            Toggle("I've written it down", isOn: $wroteItDown)
                .tint(Color("AccentFill"))
                .accessibilityIdentifier("recovery.wroteItDown")
        }
        #if os(iOS)
        Section {
            continueButton
                .buttonStyle(ProminentFormButtonStyle())
                .prominentFormRow()
        }
        #endif
    }

    @ViewBuilder
    private var reenterStep: some View {
        Section {
            Text("Type the recovery code from your paper. Spaces and dashes don't matter.")
                .listRowBackground(Color.clear)
        }
        Section {
            // Secure entry: no autocorrection, suggestions or keyboard learning.
            SecureField("Recovery code", text: $entry)
                .font(.system(.body, design: .monospaced))
                .autocorrectionDisabled()
                #if os(iOS)
                .textInputAutocapitalization(.never)
                .keyboardType(.asciiCapable)
                #endif
                .privacySensitive()
                .accessibilityIdentifier("recovery.entry")
            Text("\(entry.filter { $0.isLetter || $0.isNumber }.count) of 30 characters")
                .font(.caption)
                .foregroundStyle(Color("LedgerMuted"))
            if let error {
                EmberMessage(error)
                    .accessibilityIdentifier("recovery.error")
            }
        }
        Section {
            #if os(iOS)
            confirmButton
                .buttonStyle(ProminentFormButtonStyle())
                .prominentFormRow()
            #endif
            Button("Show the Code Again") {
                entry = ""
                error = nil
                step = .show
            }
            .foregroundStyle(Color("LedgerInk"))
            .frame(maxWidth: .infinity)
            .listRowBackground(Color.clear)
            .disabled(isConfirming)
        }
    }

    /// The code read out group by group, character by character.
    private var spokenCode: String {
        groups.map { $0.map(String.init).joined(separator: " ") }.joined(separator: ", ")
    }

    private func confirm() async {
        isConfirming = true
        defer { isConfirming = false }
        error = await onConfirm(entry)
        if error == nil { entry = "" }
    }
}

/// The message for a typed recovery code that was refused (C1–C4, C8).
func recoveryCodeMessage(_ error: LdgrClientError) -> String {
    AppState.message(for: error) ?? error.localizedDescription
}
