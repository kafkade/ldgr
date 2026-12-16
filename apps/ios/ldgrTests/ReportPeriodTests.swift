import XCTest
@testable import ldgr
@testable import LdgrSwift

/// Spec 001-reports D5: period and range presets are civil dates.
final class ReportPeriodTests: XCTestCase {
    private func day(_ s: String) -> CivilDay { CivilDay(s)! }

    func testIncomePeriods() {
        let today = day("2026-01-15")
        func r(_ p: IncomePeriod) -> String? {
            p.range(today: today).map { "\($0.begin.string)…\($0.end.string)" }
        }
        XCTAssertEqual(r(.thisMonth), "2026-01-01…2026-01-31")
        XCTAssertEqual(r(.lastMonth), "2025-12-01…2025-12-31")
        XCTAssertEqual(r(.yearToDate), "2026-01-01…2026-01-15")
        XCTAssertEqual(r(.lastYear), "2025-01-01…2025-12-31")
        XCTAssertNil(r(.custom))
        let leap = IncomePeriod.lastMonth.range(today: day("2024-03-31"))!
        XCTAssertEqual(leap.end.string, "2024-02-29")
    }

    func testNetWorthRanges() {
        let today = day("2026-12-15")
        let last12 = NetWorthRange.last12Months.range(today: today, firstTransaction: nil)!
        XCTAssertEqual(last12.begin.string, "2026-01-01")
        XCTAssertEqual(last12.end.string, "2026-12-15")
        let all = NetWorthRange.allTime.range(today: today, firstTransaction: day("2019-07-20"))!
        XCTAssertEqual(all.begin.string, "2019-07-01")
        let empty = NetWorthRange.allTime.range(today: today, firstTransaction: nil)!
        XCTAssertEqual(empty.begin.string, "2026-12-01")
    }

    func testCivilDays() {
        XCTAssertNil(CivilDay("2026-02-29"))
        XCTAssertNotNil(CivilDay("2024-02-29"))
        XCTAssertEqual(day("2026-03-31").adding(months: -1).string, "2026-02-28")
        XCTAssertEqual(day("2026-01-31").adding(months: -13).string, "2024-12-31")
        // Today is computed on the Gregorian calendar in the given zone.
        let instant = Date(timeIntervalSince1970: 1_798_761_600) // 2027-01-01T00:00:00Z
        XCTAssertEqual(CivilDay.today(instant, timeZone: TimeZone(identifier: "America/Los_Angeles")!).string, "2026-12-31")
        XCTAssertEqual(CivilDay.today(instant, timeZone: TimeZone(identifier: "Pacific/Kiritimati")!).string, "2027-01-01")
    }

    /// A custom range whose start is after its end is refused (FR-011).
    @MainActor
    func testCustomRangeOrder() {
        let model = ReportsModel()
        model.incomePeriod = .custom
        model.incomeBegin = CivilDate.date(from: "2026-03-31")!
        model.incomeEnd = CivilDate.date(from: "2026-03-01")!
        XCTAssertNil(model.incomeRange(today: day("2026-12-15")))
        model.incomeEnd = CivilDate.date(from: "2026-03-31")!
        XCTAssertEqual(model.incomeRange(today: day("2026-12-15"))?.begin, "2026-03-31")
        model.incomePeriod = .lastMonth
        XCTAssertEqual(model.incomeRange(today: day("2026-12-15"))?.end, "2026-11-30")
    }

    /// FR-005, T057: an incomplete value is described in words (the flag
    /// view's text and VoiceOver label), never as a number. The app can't
    /// store such amounts, so the UI tests can't show one; this checks the
    /// wording the flag view uses.
    func testIncompleteValuesAreDescribedInWords() {
        let incomplete = ReportValue(
            amounts: [], inexact: [], incomplete: ["USD"], isIncompleteUnknown: true,
            converted: nil, isConvertedInexact: false, notConverted: [], isPartial: false
        )
        XCTAssertTrue(incomplete.isFlagged)
        XCTAssertEqual(ReportFormat.problems(incomplete),
                       ["Incomplete: USD", "An amount couldn't be worked out"])
    }
}
