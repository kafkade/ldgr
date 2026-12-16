import Foundation

/// A civil date as numbers, computed on the Gregorian calendar so presets
/// never depend on the user's calendar or time zone shifting a day.
struct CivilDay: Equatable, Comparable {
    var year: Int
    var month: Int
    var day: Int

    var string: String { String(format: "%04d-%02d-%02d", year, month, day) }

    static func < (a: CivilDay, b: CivilDay) -> Bool {
        (a.year, a.month, a.day) < (b.year, b.month, b.day)
    }

    /// Today for reports: a UI test's pinned date (Debug builds), else the
    /// current day in the user's time zone.
    static var reportsToday: CivilDay {
        #if DEBUG
        if let pinned = UITestHooks.today { return pinned }
        #endif
        return today()
    }

    /// Today in `timeZone`.
    static func today(_ now: Date = Date(), timeZone: TimeZone = .current) -> CivilDay {
        var calendar = Calendar(identifier: .gregorian)
        calendar.timeZone = timeZone
        let c = calendar.dateComponents([.year, .month, .day], from: now)
        return CivilDay(year: c.year ?? 1970, month: c.month ?? 1, day: c.day ?? 1)
    }

    init(year: Int, month: Int, day: Int) {
        (self.year, self.month, self.day) = (year, month, day)
    }

    /// Parse `YYYY-MM-DD`.
    init?(_ civil: String) {
        let parts = civil.split(separator: "-").compactMap { Int($0) }
        guard parts.count == 3, (1...12).contains(parts[1]),
              (1...Self.daysIn(parts[0], parts[1])).contains(parts[2]) else { return nil }
        self.init(year: parts[0], month: parts[1], day: parts[2])
    }

    static func daysIn(_ year: Int, _ month: Int) -> Int {
        switch month {
        case 2: (year % 4 == 0 && year % 100 != 0) || year % 400 == 0 ? 29 : 28
        case 4, 6, 9, 11: 30
        default: 31
        }
    }

    var firstOfMonth: CivilDay { CivilDay(year: year, month: month, day: 1) }
    var lastOfMonth: CivilDay { CivilDay(year: year, month: month, day: Self.daysIn(year, month)) }

    /// The same day `months` later (or earlier), clamped to the month's end.
    func adding(months: Int) -> CivilDay {
        let index = year * 12 + (month - 1) + months
        let (y, m) = (Int(floor(Double(index) / 12)), ((index % 12) + 12) % 12 + 1)
        return CivilDay(year: y, month: m, day: min(day, Self.daysIn(y, m)))
    }
}

/// Income statement periods (spec D5).
enum IncomePeriod: String, CaseIterable, Identifiable {
    case thisMonth = "This Month"
    case lastMonth = "Last Month"
    case yearToDate = "Year to Date"
    case lastYear = "Last Year"
    case custom = "Custom"
    var id: String { rawValue }

    /// Inclusive range for a preset; `nil` for custom.
    func range(today: CivilDay) -> (begin: CivilDay, end: CivilDay)? {
        switch self {
        case .thisMonth: (today.firstOfMonth, today.lastOfMonth)
        case .lastMonth:
            { let m = today.firstOfMonth.adding(months: -1); return (m, m.lastOfMonth) }()
        case .yearToDate: (CivilDay(year: today.year, month: 1, day: 1), today)
        case .lastYear:
            (CivilDay(year: today.year - 1, month: 1, day: 1), CivilDay(year: today.year - 1, month: 12, day: 31))
        case .custom: nil
        }
    }
}

/// Net worth ranges (spec D5).
enum NetWorthRange: String, CaseIterable, Identifiable {
    case last12Months = "Last 12 Months"
    case yearToDate = "Year to Date"
    case allTime = "All Time"
    case custom = "Custom"
    var id: String { rawValue }

    /// Inclusive range for a preset; `nil` for custom. "All time" starts at
    /// the first transaction's month (today's month when there is none).
    func range(today: CivilDay, firstTransaction: CivilDay?) -> (begin: CivilDay, end: CivilDay)? {
        switch self {
        case .last12Months: (today.firstOfMonth.adding(months: -11), today)
        case .yearToDate: (CivilDay(year: today.year, month: 1, day: 1), today)
        case .allTime: (min(firstTransaction ?? today, today).firstOfMonth, today)
        case .custom: nil
        }
    }
}
