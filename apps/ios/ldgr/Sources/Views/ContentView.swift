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
                case .unlocked:
                    #if os(macOS)
                    MacRootView(appState: appState, client: client)
                    #else
                    MainTabView(appState: appState, client: client)
                    #endif
                case .unusable(let state):
                    StoreProblemView(appState: appState, client: client, state: state)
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
