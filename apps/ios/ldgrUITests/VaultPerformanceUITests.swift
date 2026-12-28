import XCTest

/// Spec 003, User Story 5 (SC-006): password hashing at kafkade-core's default
/// settings, timed in the app on this device. Ten vault creations (both steps:
/// hashing, then writing) and ten password unlocks, each read from the
/// Debug-only `vault.debug.timing` element (the time spent in the core call,
/// and the app's peak memory), plus `XCTMemoryMetric` around one unlock.
/// Opt-in: run with `TEST_RUNNER_LDGR_PERF=1` on a release XCFramework (see
/// apps/ios/README.md). Prints `VAULT create|unlock lanes=1 median=… max=…
/// peak_mb=…` lines, as the Rust `key_header_unlock_baseline` does.
final class VaultPerformanceUITests: LdgrUITestCase {
    private struct Timing {
        let createMs, unlockMs, peakMiB: Double
        let creates, unlocks: Int
    }

    private static let runs = 10

    override func setUpWithError() throws {
        try XCTSkipUnless(ProcessInfo.processInfo.environment["LDGR_PERF"] == "1",
                          "Performance runs are opt-in (LDGR_PERF=1)")
    }

    @MainActor
    func testVaultCreationAndUnlockTimings() throws {
        var creates: [Double] = []
        var unlocks: [Double] = []
        var peak = 0.0

        // Each creation needs an empty folder: a fresh one per launch.
        for _ in 0..<Self.runs {
            makeApp("vaultperf")
            app.launchEnvironment["LDGR_PERF"] = "1"
            app.launch()
            try createVault()
            let timing = try waitForTiming { $0.creates == 1 }
            creates.append(timing.createMs)
            peak = max(peak, timing.peakMiB)
            app.terminate()
        }

        // The last vault: unlock it after each relaunch.
        for run in 0..<Self.runs {
            app.launch()
            try waitFor(element("unlock.password"), timeout: 60)
            if run == 0 {
                measure(metrics: [XCTMemoryMetric(application: app)], options: Self.once) {
                    try? unlock(password: Self.fixturePassword)
                }
            } else {
                try unlock(password: Self.fixturePassword)
            }
            let timing = try waitForTiming { $0.unlocks == 1 }
            unlocks.append(timing.unlockMs)
            peak = max(peak, timing.peakMiB)
            app.terminate()
        }

        let lines = [
            line("create", creates, peak: peak),
            line("unlock", unlocks, peak: peak),
        ]
        let text = lines.joined(separator: "\n")
        print(text)
        let attachment = XCTAttachment(string: text)
        attachment.name = "Vault timings"
        attachment.lifetime = .keepAlways
        add(attachment)
    }

    private static var once: XCTMeasureOptions {
        let options = XCTMeasureOptions()
        options.iterationCount = 1
        return options
    }

    private func line(_ kind: String, _ ms: [Double], peak: Double) -> String {
        let sorted = ms.sorted()
        let median = sorted.isEmpty ? 0 : sorted.count.isMultiple(of: 2)
            ? (sorted[sorted.count / 2 - 1] + sorted[sorted.count / 2]) / 2
            : sorted[sorted.count / 2]
        #if os(iOS)
        let platform = "iphone"
        #else
        let platform = "mac"
        #endif
        // The app hashes at HashingSettings::DEFAULT, one lane.
        return String(format: "VAULT %@ lanes=1 median=%.1fms max=%.1fms peak_mb=%.1f runs=%d platform=%@",
                      kind, median, sorted.last ?? 0, peak, ms.count, platform)
    }

    @MainActor
    private func waitForTiming(
        file: StaticString = #filePath, line: UInt = #line, _ done: (Timing) -> Bool
    ) throws -> Timing {
        let marker = element("vault.debug.timing")
        var last: Timing?
        let finished = poll(timeout: 30) {
            last = marker.exists ? self.parse(self.shown(marker)) : nil
            return last.map(done) ?? false
        }
        guard finished, let last else {
            throw failure("No vault timing; marker shows \"\(shown(marker))\"", file: file, line: line)
        }
        return last
    }

    /// `create:<ms> creates:<n> unlock:<ms> unlocks:<n> peak_mb:<MiB>`.
    private func parse(_ text: String) -> Timing? {
        let fields = Dictionary(uniqueKeysWithValues: text.split(separator: " ").compactMap { part in
            let pair = part.split(separator: ":", maxSplits: 1)
            return pair.count == 2 ? (String(pair[0]), String(pair[1])) : nil
        })
        guard let create = fields["create"].flatMap(Double.init),
              let creates = fields["creates"].flatMap(Int.init),
              let unlock = fields["unlock"].flatMap(Double.init),
              let unlocks = fields["unlocks"].flatMap(Int.init),
              let peak = fields["peak_mb"].flatMap(Double.init) else { return nil }
        return Timing(createMs: create, unlockMs: unlock, peakMiB: peak, creates: creates, unlocks: unlocks)
    }
}
