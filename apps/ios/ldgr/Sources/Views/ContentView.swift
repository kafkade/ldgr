import SwiftUI
import LdgrSwift

/// Router view — shows the appropriate screen based on vault state.
struct ContentView: View {
    @Bindable var appState: AppState
    @Binding var client: LdgrClient?

    var body: some View {
        Group {
            if let client {
                switch appState.status {
                case .checking:
                    ProgressView("Opening…")
                case .noVault:
                    VaultSetupView(appState: appState, client: client)
                case .locked, .unlocking:
                    UnlockView(appState: appState, client: client)
                case .recovered:
                    NewPasswordView(appState: appState, client: client, mode: .afterRecovery)
                case .unlocked:
                    #if os(macOS)
                    MacRootView(appState: appState, client: client)
                    #else
                    MainTabView(appState: appState, client: client)
                    #endif
                case .unusable(let problem):
                    StoreProblemView(appState: appState, client: client, problem: problem)
                }
            } else {
                ProgressView("Initializing…")
            }
        }
        .alert("Error", isPresented: Binding(
            get: { appState.errorMessage != nil }, set: { if !$0 { appState.errorMessage = nil } }
        )) {
            Button("OK") { appState.errorMessage = nil }
        } message: {
            Text(appState.errorMessage ?? "")
        }
    }
}
