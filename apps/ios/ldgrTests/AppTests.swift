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

    /// R-05: posting dates are civil dates and never shift with the time zone.
    func testCivilDatesRoundTripInEveryTimeZone() throws {
        for zone in ["Pacific/Kiritimati", "Pacific/Pago_Pago", "America/Sao_Paulo", "UTC"] {
            let timeZone = try XCTUnwrap(TimeZone(identifier: zone))
            for civil in ["2024-02-29", "2018-11-04", "1999-12-31"] {
                let date = try XCTUnwrap(CivilDate.date(from: civil, timeZone: timeZone), zone)
                XCTAssertEqual(CivilDate.string(from: date, timeZone: timeZone), civil, zone)
            }
            XCTAssertNil(CivilDate.date(from: "2023-02-29", timeZone: timeZone))
            XCTAssertNil(CivilDate.date(from: "2024-13-01", timeZone: timeZone))
        }
        // Samoa skipped 30 December 2011: an edit that doesn't touch the date
        // still saves it, instead of the picker's fallback (today).
        let apia = try XCTUnwrap(TimeZone(identifier: "Pacific/Apia"))
        XCTAssertNil(CivilDate.date(from: "2011-12-30", timeZone: apia))
        XCTAssertEqual(
            CivilDate.toSave(original: "2011-12-30", picked: Date(), edited: false, timeZone: apia),
            "2011-12-30"
        )
        let picked = try XCTUnwrap(CivilDate.date(from: "2024-02-29", timeZone: apia))
        XCTAssertEqual(
            CivilDate.toSave(original: "2011-12-30", picked: picked, edited: true, timeZone: apia),
            "2024-02-29"
        )
        XCTAssertEqual(CivilDate.toSave(original: nil, picked: picked, edited: false, timeZone: apia), "2024-02-29")
    }
}
