import XCTest

/// N-03 through the UI: copies the system makes of a picked statement
/// (`Documents/Inbox`, `tmp/*-Inbox`) don't outlive a forced quit. The
/// Debug marker (`LDGR_EXPORT_DEBUG`) reports how many are left; the export
/// staging folder's forced-quit cleanup is in `ExportUITests`.
final class PrivacyUITests: LdgrUITestCase {
    @MainActor
    func testPickerCopiesLeftByAForcedQuitAreRemovedAtLaunch() throws {
        makeApp("privacy")
        app.launchEnvironment["LDGR_EXPORT_DEBUG"] = "1"
        app.launchEnvironment["LDGR_PLANT_INBOX"] = "1"
        app.launch()
        try expectPickerCopies(2)

        app.terminate()
        app.launchEnvironment["LDGR_PLANT_INBOX"] = nil
        app.launch()
        try expectPickerCopies(0)
    }

    @MainActor
    private func expectPickerCopies(_ count: Int, file: StaticString = #filePath, line: UInt = #line) throws {
        let marker = element("export.debug.staging")
        try waitFor(marker, timeout: 60, file: file, line: line)
        try waitFor(marker, toBe: "inbox:\(count)", timeout: 10, file: file, line: line) { m in
            self.shown(m).split(separator: " ").contains { $0 == "inbox:\(count)" }
        }
    }
}
