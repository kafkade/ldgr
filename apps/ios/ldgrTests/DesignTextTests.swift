import XCTest
import LdgrSwift
@testable import ldgr

/// Spec 005: amounts, dates and password strength as shown.
final class DesignTextTests: XCTestCase {
    private let us = Locale(identifier: "en_US")

    /// The True Minus Rule: shown negatives use U+2212; the exact text stays.
    func testShownAmountsUseTheTrueMinus() {
        let usd = DisplayPrecisions([])
        XCTAssertEqual(CommodityAmount(amount: "-1284.33", commodity: "USD").shown(usd), "\u{2212}1284.33 USD")
        XCTAssertEqual(CommodityAmount(amount: "-1284.33", commodity: "USD").display(usd), "\u{2212}1284.33 USD")
        XCTAssertEqual(CommodityAmount(amount: "-1284.33", commodity: "USD").display, "-1284.33 USD")
        XCTAssertEqual(CommodityAmount(amount: "3412.00", commodity: "USD").shown(usd), "3412.00 USD")
        XCTAssertEqual(CommodityAmount(amount: "-42", commodity: "").shown(usd), "\u{2212}42")
        XCTAssertEqual(CommodityAmount(amount: "-5.25", commodity: "EUR").shownNumber(usd), "\u{2212}5.25")
    }

    /// An amount that rounds to zero at the commodity's precision shows no sign.
    func testRoundedToZeroShowsNoSign() {
        let commodity = Commodity(symbol: "USD", isDefined: true, name: nil, decimalPlaces: 2, version: 1)
        let precisions = DisplayPrecisions([commodity])
        let tiny = CommodityAmount(amount: "-0.004", commodity: "USD")
        XCTAssertFalse(tiny.shown(precisions).hasPrefix("\u{2212}"))
        XCTAssertFalse(tiny.shown(precisions).hasPrefix("-"))
    }

    /// Dates read as dates: "Dec 10" in lists, "Dec 1, 2026" with the year,
    /// in the Gregorian calendar whatever the locale's calendar or zone.
    func testCivilDatesReadAsDates() {
        let islamic = Locale(identifier: "en_US@calendar=islamic-umalqura")
        let kiritimati = TimeZone(identifier: "Pacific/Kiritimati")!
        XCTAssertEqual(CivilDateText.string("2026-12-10", style: .day, locale: us), "Dec 10")
        XCTAssertEqual(CivilDateText.string("2026-12-01", style: .full, locale: us), "Dec 1, 2026")
        XCTAssertEqual(CivilDateText.string("2026-12-01", style: .full, locale: islamic), "Dec 1, 2026")
        XCTAssertEqual(CivilDateText.string("2026-12-01", style: .day, locale: us, timeZone: kiritimati), "Dec 1")
        XCTAssertEqual(CivilDateText.string("not a date", style: .full, locale: us), "not a date")
    }

    /// FR-006: strength is stated in words, from Rust's check.
    func testStrengthIsStatedInWords() {
        XCTAssertEqual(StrengthMeter.word(for: LdgrPassphrase.check("short", vaultName: "")), "Too short")
        XCTAssertEqual(StrengthMeter.word(for: LdgrPassphrase.check("password1234", vaultName: "")), "Too easy to guess")
        XCTAssertEqual(StrengthMeter.word(for: LdgrPassphrase.check("violet tugboat marmalade pinwheel", vaultName: "")), "Strong")
    }

    func testErrorsReadWithoutTheirTechnicalWrapping() {
        XCTAssertEqual(readableError("Conflict: an account named Assets:Bank already exists"),
                       "An account named Assets:Bank already exists")
        XCTAssertEqual(
            readableError(#"InvalidInput(message: "invalid input: invalid account name: empty segment (check for a leading, trailing or doubled \':\')")"#),
            "Invalid account name: empty segment (check for a leading, trailing or doubled ':')")
    }
}
