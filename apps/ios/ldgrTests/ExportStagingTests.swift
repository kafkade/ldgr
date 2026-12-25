import XCTest
import LdgrSwift
@testable import ldgr

/// The export's staging folder (spec 002 FR-009, FR-010; data-model
/// "Staging folder (iPhone)"). The Mac writes to the chosen file and stages
/// nothing; there `purge()` only removes what an older build left.
final class ExportStagingTests: XCTestCase {
    override func tearDown() {
        ExportStaging.purge()
    }

    #if os(macOS)
    func testPurgeRemovesALeftoverFolder() throws {
        try FileManager.default.createDirectory(at: ExportStaging.folder, withIntermediateDirectories: true)
        try Data("a".utf8).write(to: ExportStaging.folder.appendingPathComponent("a.csv"))
        XCTAssertEqual(ExportStaging.stagedCount(), 1)
        ExportStaging.purge()
        XCTAssertFalse(FileManager.default.fileExists(atPath: ExportStaging.folder.path))
    }
    #else

    func testStagedFileIsProtectedAndExcludedFromBackup() throws {
        let url = try ExportStaging.stage(Data("journal".utf8), named: "Demo 2026-12-22.journal")
        XCTAssertEqual(try Data(contentsOf: url), Data("journal".utf8))
        XCTAssertEqual(try url.resourceValues(forKeys: [.isExcludedFromBackupKey]).isExcludedFromBackup, true)
        XCTAssertEqual(
            try ExportStaging.folder.resourceValues(forKeys: [.isExcludedFromBackupKey]).isExcludedFromBackup, true
        )
        // The simulator doesn't record protection classes; checked on a device.
        #if os(iOS) && !targetEnvironment(simulator)
        let protection = try FileManager.default.attributesOfItem(atPath: url.path)[.protectionKey]
        XCTAssertEqual(protection as? FileProtectionType, .complete)
        #endif
        // Under Library/Caches/ExportStaging, never in Documents (no Files
        // listing, Quick Look or thumbnails).
        let caches = try XCTUnwrap(FileManager.default.urls(for: .cachesDirectory, in: .userDomainMask).first)
        let documents = try XCTUnwrap(FileManager.default.urls(for: .documentDirectory, in: .userDomainMask).first)
        let path = url.resolvingSymlinksInPath().path
        XCTAssertTrue(path.hasPrefix(caches.resolvingSymlinksInPath().path + "/ExportStaging/"), path)
        XCTAssertFalse(path.hasPrefix(documents.resolvingSymlinksInPath().path), path)
        XCTAssertEqual(ExportStaging.stagedCount(), 1)
    }

    func testPurge() throws {
        _ = try ExportStaging.stage(Data("a".utf8), named: "a.csv")
        // Staging again keeps only the newest file.
        _ = try ExportStaging.stage(Data("b".utf8), named: "b.csv")
        XCTAssertEqual(ExportStaging.stagedCount(), 1)
        ExportStaging.purge()
        XCTAssertEqual(ExportStaging.stagedCount(), 0)
        XCTAssertFalse(FileManager.default.fileExists(atPath: ExportStaging.folder.path))
    }
    #endif
}

/// The export flow's options and wording (spec 002 FR-003, FR-017, FR-018).
@MainActor
final class ExportModelTests: XCTestCase {
    private let today = CivilDay(year: 2026, month: 12, day: 22)

    func testSuggestedFileName() {
        let model = ExportModel(session: 1, vaultName: "Home/Budget: 2026", today: today)
        XCTAssertEqual(model.suggestedFileName, "Home-Budget- 2026 2026-12-22.journal")
        model.format = .csv
        XCTAssertEqual(model.suggestedFileName, "Home-Budget- 2026 2026-12-22.csv")
        XCTAssertEqual(ExportModel(session: 1, vaultName: "", today: today).suggestedFileName, "ldgr 2026-12-22.journal")
    }

    func testRequestFollowsTheOptions() throws {
        let model = ExportModel(session: 1, vaultName: "Demo", today: today)
        // Everything: no selection, even with dates and accounts set.
        model.hasBegin = true
        model.toggle("acc-1")
        XCTAssertFalse(model.exportRequest.isSelection)
        XCTAssertEqual(model.exportRequest.exportDate, "2026-12-22")

        model.choosing = true
        model.setIncludesSubaccounts("acc-1", true)
        model.toggle("acc-2")
        let request = model.exportRequest
        XCTAssertEqual(request.beginDate, "2026-01-01")
        XCTAssertNil(request.endDate)
        XCTAssertEqual(request.accounts, [
            ExportAccount(accountId: "acc-1", includeSubaccounts: true),
            ExportAccount(accountId: "acc-2", includeSubaccounts: false),
        ])

        model.toggleAll(["acc-1", "acc-2"])
        XCTAssertTrue(model.exportRequest.accounts.isEmpty)
        model.toggleAll(["acc-1", "acc-2"])
        XCTAssertEqual(model.exportRequest.accounts.count, 2)
    }

    func testRangeError() throws {
        let model = ExportModel(session: 1, vaultName: "Demo", today: today)
        model.choosing = true
        model.hasBegin = true
        model.hasEnd = true
        XCTAssertNil(model.rangeError)
        model.begin = try XCTUnwrap(CivilDate.date(from: "2026-12-31"))
        model.end = try XCTUnwrap(CivilDate.date(from: "2026-01-01"))
        XCTAssertEqual(model.rangeError, "The start date is after the end date.")
        XCTAssertFalse(model.canPrepare)
    }

    func testProblemReasonsInWords() {
        XCTAssertEqual(ExportProblem.descriptionReason("ACME; REF"), "The description contains a semicolon (;).")
        XCTAssertEqual(ExportProblem.descriptionReason("a\nb"), "The description contains a line break.")
        XCTAssertEqual(ExportProblem.descriptionReason(" x"), "The description starts or ends with a space.")
        XCTAssertEqual(ExportProblem.descriptionReason(""), "The description is empty.")
        XCTAssertTrue(ExportProblem.descriptionReason("*x").contains("starts with *"))
    }
}
