import SwiftUI
import LdgrSwift
#if os(iOS)
import KafkadeProtection
#endif
#if os(macOS)
import AppKit
#endif

/// Stable scene identifiers used for multi-window support.
enum LdgrScene {
    static let main = "main"
}

/// App entry point: one vault client for every window, auto-lock on leaving
/// the foreground and after inactivity, and the app-switcher privacy cover.
@main
struct LdgrApp: App {
    @State private var appState = AppState()
    /// Created once per process and shared by every window (N-11): a lock
    /// from any window closes the one store.
    @State private var client: LdgrClient?
    @Environment(\.scenePhase) private var scenePhase

    /// Overlay that hides content in the app switcher.
    @State private var showPrivacyOverlay = false
    @State private var activity: ActivityMonitor?
    #if os(iOS)
    @State private var cover = PrivacyCover()
    #endif

    var body: some Scene {
        WindowGroup(id: LdgrScene.main) {
            ZStack {
                ContentView(appState: appState, client: $client)

                if showPrivacyOverlay {
                    PrivacyOverlayView()
                        .transition(.opacity)
                }
                #if DEBUG
                if UITestHooks.exposesExportDebug {
                    ExportDebugMarker()
                }
                #endif
                #if DEBUG
                if UITestHooks.exposesVaultTimings {
                    VaultTimingMarker()
                }
                #endif
            }
            .animation(.easeInOut(duration: 0.15), value: showPrivacyOverlay)
            #if DEBUG
            .preferredColorScheme(UITestHooks.colorScheme)
            .onAppear { UITestHooks.applyWindowSize() }
            #endif
            .task {
                await startOnce()
            }
            .task {
                // Foreground inactivity lock (R-02).
                while !Task.isCancelled {
                    try? await Task.sleep(for: .seconds(10))
                    if appState.shouldLockForInactivity() { lockVault() }
                }
            }
            #if os(iOS)
            .onChange(of: scenePhase) { _, newPhase in
                handleScenePhase(newPhase)
            }
            #else
            .onReceive(NotificationCenter.default.publisher(for: NSApplication.didResignActiveNotification)) { _ in
                if appState.didLeaveForeground() { lockVault() }
            }
            .onReceive(NotificationCenter.default.publisher(for: NSApplication.didBecomeActiveNotification)) { _ in
                if appState.shouldLockOnReturn() { lockVault() }
            }
            #endif
        }
        #if os(macOS)
        // No window state is saved to disk for restoration: a window's title
        // can be an account's name (N-03). On iPhone, SwiftUI saves only scene
        // storage and user activities, which the app doesn't use.
        .restorationBehavior(.disabled)
        .defaultSize(width: 1040, height: 680)
        .windowResizability(.contentMinSize)
        .commands {
            LdgrCommands()
        }
        #endif
    }

    /// First window only: create the client, clean up legacy artifacts, read
    /// the vault directory, and start watching for activity.
    @MainActor
    private func startOnce() async {
        guard client == nil else { return }
        LegacyCleanup.run()
        ImportStaging.purge()
        ExportStaging.purge()
        #if DEBUG
        UITestHooks.plantPickerCopiesIfRequested()
        #endif
        do {
            let newClient = try LdgrClient(path: appState.vaultPath)
            #if DEBUG
            try await UITestHooks.seedFixtureIfRequested(client: newClient)
            #endif
            client = newClient
            await appState.refreshStoreState(client: newClient)
        } catch {
            appState.setError("Failed to initialize vault: \(error.localizedDescription)")
        }
        if activity == nil {
            let monitor = ActivityMonitor { [appState] in appState.noteActivity() }
            monitor.start()
            activity = monitor
        }
    }

    #if os(iOS)
    /// kafkade-core's `shouldCover(_:)` decides when to cover (every phase but
    /// `.active`); ldgr keeps its own cover window, above every sheet, rather
    /// than `coverWhenInactive`, which each sheet would need.
    private func handleScenePhase(_ newPhase: ScenePhase) {
        if shouldCover(newPhase) {
            // App switcher / Control Center: hide content, sheets included.
            showPrivacyOverlay = true
            cover.show()
            if newPhase == .background, appState.didLeaveForeground() { lockVault() }
        } else {
            // Lock first, then uncover: content is never shown after the
            // limit has passed.
            if appState.shouldLockOnReturn() { lockVault() }
            showPrivacyOverlay = false
            cover.hide()
        }
    }
    #endif

    private func lockVault() {
        appState.lock(client: client)
    }
}

// MARK: - Privacy Overlay

/// Shown in the app switcher to prevent sensitive data from being visible.
struct PrivacyOverlayView: View {
    var body: some View {
        ZStack {
            Color.platformBackground
                .ignoresSafeArea()
            VStack(spacing: 12) {
                Image(systemName: "lock.shield.fill")
                    .font(.system(size: 48))
                    .foregroundStyle(.secondary)
                    .accessibilityHidden(true)
                Text("ldgr")
                    .font(.title2.weight(.semibold))
                    .foregroundStyle(.secondary)
            }
        }
    }
}
