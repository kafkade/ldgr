import XCTest
import LdgrSwift
@testable import ldgr

final class AppTests: XCTestCase {
    /// N-07: the unsigned test host must not inspect the developer's Documents.
    @MainActor
    func testHostUsesTemporaryVaultDirectory() {
        let state = AppState()
        XCTAssertTrue(state.vaultPath.hasPrefix(FileManager.default.temporaryDirectory.path))
        XCTAssertTrue(URL(fileURLWithPath: state.vaultPath).lastPathComponent
            .hasPrefix("ldgr-test-host-"))
        XCTAssertFalse(FileManager.default.fileExists(atPath: state.vaultPath))
    }

    /// N-07: exercise the app's linked FFI and app state on both destinations.
    @MainActor
    func testVaultLifecycleAndRelaunch() async throws {
        let directory = FileManager.default.temporaryDirectory
            .appendingPathComponent(UUID().uuidString)
        defer { try? FileManager.default.removeItem(at: directory) }

        let state = AppState(vaultDirectory: directory)
        XCTAssertEqual(state.status, .noVault)
        let client = try LdgrClient(path: state.vaultPath)
        defer { client.close() }
        state.pendingRecoveryKey = try await client.createVault(
            password: "app-test-password", name: "App Test"
        )
        state.transitionToUnlocked()
        XCTAssertEqual(state.status, .unlocked)

        await client.closeAndWait()
        state.errorMessage = "Previous error"
        state.transitionToLocked()
        XCTAssertEqual(state.status, .locked)
        XCTAssertNil(state.pendingRecoveryKey)
        XCTAssertNil(state.errorMessage)

        let relaunched = AppState(vaultDirectory: directory)
        XCTAssertEqual(relaunched.status, .locked)
        let reopened = try LdgrClient(path: relaunched.vaultPath)
        defer { reopened.close() }
        try await reopened.open(password: "app-test-password")
        relaunched.transitionToUnlocked()
        let name = try await reopened.vaultName()
        XCTAssertEqual(name, "App Test")
        XCTAssertEqual(relaunched.status, .unlocked)
    }

    /// N-02/N-07: unlike package tests, this uses the actual app link step.
    @MainActor
    func testAppWorkingStoreEncryptedAtRest() async throws {
        let directory = FileManager.default.temporaryDirectory
            .appendingPathComponent(UUID().uuidString)
        defer { try? FileManager.default.removeItem(at: directory) }

        let client = try LdgrClient(path: directory.path)
        defer { client.close() }
        _ = try await client.createVault(password: "app-test-password", name: "App Test")
        _ = try await client.addAccount(
            name: "Assets:AppCiphertextMarker", type: .asset, commodity: "USD"
        )
        let provider = try await client.storageCipherProvider()
        XCTAssertEqual(provider, "commoncrypto")
        await client.closeAndWait()

        let bytes = try Data(contentsOf: directory.appendingPathComponent("vault.db"))
        XCTAssertGreaterThan(bytes.count, 16)
        XCTAssertNotEqual(bytes.prefix(16), Data("SQLite format 3\0".utf8))
        XCTAssertNil(bytes.range(of: Data("Assets:AppCiphertextMarker".utf8)))
    }
}
