// Derived from hex (https://github.com/anomalyco/hex, MIT, Copyright (c) 2026 Christopher Langton),
// ios/HEXMobileTests/KeyboardBridgeTests.swift @ d482f61. See ios/LICENSE-hex.
// SPEXT: HEX → SPEXT; tests of what SPEXT left out are removed (docs/m6.md lists them).
// In comments, "Hex" is hex's app and "TestFlight build N" one of hex's builds.

import XCTest

@MainActor
final class KeyboardBridgeTests: XCTestCase {
    func testSnapshotAvailabilityRequiresFreshHeartbeatAndActiveSession() {
        let now = 1_000.0
        let available = snapshot(state: .ready, heartbeat: now - 2.9, expiresAt: now + 1)
        let stale = snapshot(state: .ready, heartbeat: now - 3.0, expiresAt: now + 1)
        let expired = snapshot(state: .ready, heartbeat: now, expiresAt: now)
        let transcribingAfterSessionEnd = snapshot(state: .transcribing, heartbeat: now - 0.5, expiresAt: 0)

        XCTAssertTrue(available.isAvailable(at: now))
        XCTAssertFalse(stale.isAvailable(at: now))
        XCTAssertFalse(expired.isAvailable(at: now))
        XCTAssertTrue(transcribingAfterSessionEnd.isAvailable(at: now))
    }

    func testDeliverableResultSurvivesWarmSessionShutdownUntilTTL() {
        let now = 5_000.0
        let closedWithResult = KeyboardSnapshot(
            state: .offline,
            heartbeat: 0,
            expiresAt: 0,
            resultID: "res-1",
            resultExpiresAt: now + 25,
            transcript: "Ship it."
        )
        XCTAssertFalse(closedWithResult.isAvailable(at: now))
        XCTAssertTrue(closedWithResult.hasDeliverableResult(at: now))
        XCTAssertFalse(closedWithResult.hasDeliverableResult(at: now + 26))
    }

    /// A notification takes the audio session for a second or two: the page says its capture is
    /// interrupted, that wait isn't counted as quiet, and once the page says it's back the same
    /// dictation carries on, its quiet counted from then. Interrupted longer than
    /// `captureInterruption` (a call, an alarm), it finishes with what was said.
    func testAnInterruptedCaptureWaitsForItsPageAndTheSameDictationCarriesOn() {
        func page(_ context: String, muted: Bool = false, ended: Bool = false) -> KeyboardCapturePageState {
            KeyboardCapturePageState(cause: "test", context: context, muted: muted, ended: ended, at: 0)
        }
        XCTAssertFalse(page("running").isInterrupted)
        XCTAssertTrue(page("interrupted").isInterrupted)
        XCTAssertTrue(page("suspended").isInterrupted)
        XCTAssertTrue(page("running", muted: true).isInterrupted, "a muted track sends only silence")
        XCTAssertTrue(page("running", ended: true).isInterrupted)

        // Audio until 103, a notification from 103.2 to 108 with no audio at all, then audio
        // again: polled 30 times a second, the watchdog never ends it.
        var watch = KeyboardCaptureWatch(startedAt: 100)
        var stalledAt: [TimeInterval] = []
        for tick in 0...(30 * 20) {
            let now = 100 + Double(tick) / 30
            if now < 103 || now >= 108.5 { watch.heardAudio(at: now) }
            if abs(now - 103.2) < 0.5 / 30 { XCTAssertEqual(watch.page(page("interrupted", muted: true), at: now), .interrupted) }
            if abs(now - 108) < 0.5 / 30 {
                guard case .resumed(let after) = watch.page(page("running"), at: now) else { return XCTFail("not resumed") }
                XCTAssertEqual(after, 4.8, accuracy: 0.01)
            }
            if watch.isStalled(now: now) { stalledAt.append(now) }
        }
        XCTAssertEqual(stalledAt, [], "5 s without audio, but interrupted for all of it")
        XCTAssertEqual(watch.interruptedSince, nil)

        // Back at 108, the page sends nothing more: quiet counts from 108, not from 103.
        var quiet = KeyboardCaptureWatch(startedAt: 100)
        quiet.heardAudio(at: 103)
        _ = quiet.page(page("suspended"), at: 103.5)
        _ = quiet.page(page("running"), at: 108)
        XCTAssertFalse(quiet.isStalled(now: 113.9))
        XCTAssertTrue(quiet.isStalled(now: 114.1), "6 s after it came back")

        // Muted, the page still sends silence: the interruption's limit ends it all the same.
        var call = KeyboardCaptureWatch(startedAt: 100)
        XCTAssertEqual(call.page(page("running", muted: true), at: 101), .interrupted)
        XCTAssertNil(call.page(page("interrupted", muted: true), at: 102), "still the same interruption")
        call.heardAudio(at: 115)
        XCTAssertFalse(call.isStalled(now: 101 + KeyboardJobWatchdog.captureInterruption - 0.1))
        XCTAssertTrue(call.isStalled(now: 101 + KeyboardJobWatchdog.captureInterruption + 0.1), "finishes with what was said")
        XCTAssertTrue(KeyboardJobWatchdog.captureInterruption > KeyboardJobWatchdog.captureSilence)
    }

    /// Hex's text that came after its time to go in by itself (Done in Hex, then back late)
    /// is offered as Paste dictation for ten minutes rather than lost.
    func testAResultPastItsTimeToGoInIsOfferedForTenMinutes() {
        let snap = KeyboardSnapshot(
            state: .offline,
            heartbeat: 0,
            expiresAt: 0,
            resultID: "result",
            resultExpiresAt: 5_030,
            transcript: "Ship it."
        )
        XCTAssertTrue(snap.hasDeliverableResult(at: 5_029))
        XCTAssertFalse(snap.hasDeliverableResult(at: 5_031))
        XCTAssertTrue(snap.hasOfferableResult(at: 5_031))
        XCTAssertFalse(snap.hasOfferableResult(at: 5_030 + KeyboardSnapshot.resultOfferWindow))
        XCTAssertFalse(KeyboardSnapshot.offline.hasOfferableResult(at: 5_031))
    }

    func testKeyboardMessagesRoundTripThroughJSON() throws {
        let command = KeyboardCommand(
            id: "command",
            kind: .stop,
            jobID: "job",
            sentAt: 42.5
        )
        let snap = snapshot(state: .recording, heartbeat: 10, expiresAt: 20)
        let encoder = JSONEncoder()
        let decoder = JSONDecoder()

        XCTAssertEqual(
            try decoder.decode(KeyboardCommand.self, from: encoder.encode(command)),
            command
        )
        XCTAssertEqual(
            try decoder.decode(KeyboardSnapshot.self, from: encoder.encode(snap)),
            snap
        )
    }

    func testKeyboardRecordingLaunchRoundTripsMetadataAndEnforcesTenSecondWindow() {
        let t0 = 2_000.0
        let request = KeyboardLaunchRequest.startRecording(
            jobID: "job with spaces",
            requestedAt: t0
        )

        let decoded = KeyboardLaunchRequest(url: request.url)
        XCTAssertEqual(decoded, request)
        XCTAssertFalse(request.isHandoffExpired(at: t0 + 9.9))
        XCTAssertTrue(request.isHandoffExpired(at: t0 + 10.1))
    }

    func testKeyboardSessionLaunchDoesNotRequestRecording() {
        let request = KeyboardLaunchRequest.startSession(requestedAt: 100)
        XCTAssertEqual(KeyboardLaunchRequest(url: request.url), request)
        // A keyboard from before the return-app setting went away may still send `return=`.
        XCTAssertEqual(
            KeyboardLaunchRequest(url: URL(string: "spext://keyboard/start?ts=100&return=messages")!),
            request
        )
    }

    /// The Hex key menu's Open Hex: Hex at Home, no session started.
    func testHomeLaunchOpensHexAtHomeWithoutAHandoff() {
        let request = KeyboardLaunchRequest.home
        XCTAssertEqual(request.url.absoluteString, "spext://keyboard/home")
        XCTAssertEqual(KeyboardLaunchRequest(url: request.url), request)
        XCTAssertTrue(request.opensPage)
        XCTAssertNil(request.requestedAt)
        XCTAssertFalse(request.isHandoffExpired(at: 1_000_000))
    }

    func testKeyboardSetupLaunchRoundTripsWithoutAHandoff() {
        let request = KeyboardLaunchRequest.setup
        XCTAssertEqual(request.url.absoluteString, "spext://keyboard/setup")
        XCTAssertEqual(KeyboardLaunchRequest(url: request.url), request)
        XCTAssertFalse(request.isHandoffExpired(at: 1_000_000))
    }

    @MainActor
    func testFullAccessSeenAtIsStoredInTheAppGroup() {
        let suiteName = "spext.tests.fullAccess.\(UUID().uuidString)"
        let defaults = UserDefaults(suiteName: suiteName)!
        defer { defaults.removePersistentDomain(forName: suiteName) }
        let bridge = KeyboardBridge(defaults: defaults)

        XCTAssertNil(bridge.fullAccessSeenAt)
        bridge.fullAccessSeenAt = 1_234
        XCTAssertEqual(KeyboardBridge(defaults: defaults).fullAccessSeenAt, 1_234)
    }

    @MainActor
    func testFullAccessReportsAreStoredInTheAppGroup() {
        let suiteName = "spext.tests.fullAccessReports.\(UUID().uuidString)"
        let defaults = UserDefaults(suiteName: suiteName)!
        defer { defaults.removePersistentDomain(forName: suiteName) }
        let bridge = KeyboardBridge(defaults: defaults)

        XCTAssertNil(bridge.fullAccessOnReport)
        XCTAssertNil(bridge.fullAccessOffReport)
        bridge.fullAccessSeenAt = 50
        XCTAssertEqual(
            bridge.fullAccessOnReport,
            KeyboardFullAccessReport(isOn: true, at: 50, launchedAt: 0),
            "an earlier keyboard's word counts, as from the oldest process"
        )

        let on = KeyboardFullAccessReport(isOn: true, at: 100, launchedAt: 90)
        let off = KeyboardFullAccessReport(isOn: false, at: 200, launchedAt: 190)
        bridge.recordFullAccess(on)
        bridge.recordFullAccess(off)
        let reread = KeyboardBridge(defaults: defaults)
        XCTAssertEqual(reread.fullAccessOnReport, on)
        XCTAssertEqual(reread.fullAccessOffReport, off)
        XCTAssertEqual(reread.fullAccessSeenAt, 100, "an on still sets the key earlier builds read")
    }

    func testFullAccessTrustsTheNewestReportFromANewerKeyboard() {
        func report(_ isOn: Bool, at: TimeInterval, launched: TimeInterval) -> KeyboardFullAccessReport {
            KeyboardFullAccessReport(isOn: isOn, at: at, launchedAt: launched)
        }
        let resolve = KeyboardFullAccess.resolve
        XCTAssertEqual(resolve(nil, nil, 0), .unconfirmed)
        XCTAssertEqual(resolve(report(true, at: 10, launched: 5), nil, 1_000), .on, "an on stays on")
        XCTAssertEqual(resolve(nil, report(false, at: 120, launched: 110), 100), .off, "seen off since Hex came back")
        XCTAssertEqual(
            resolve(nil, report(false, at: 80, launched: 70), 100), .unconfirmed,
            "seen off before Hex came back from Settings: Full Access may have been turned on since"
        )
        XCTAssertEqual(
            resolve(report(true, at: 150, launched: 140), report(false, at: 120, launched: 110), 100), .on,
            "the grant is newer"
        )
        XCTAssertEqual(
            resolve(report(true, at: 150, launched: 140), report(false, at: 160, launched: 110), 100), .on,
            "a keyboard started before the grant still says off: stale"
        )
        XCTAssertEqual(
            resolve(report(true, at: 150, launched: 140), report(false, at: 160, launched: 140), 100), .off,
            "the same keyboard saw it turned off"
        )
        XCTAssertEqual(
            resolve(report(true, at: 50, launched: 40), report(false, at: 80, launched: 70), 100), .unconfirmed,
            "turned off after the last on, then Hex went to the background: it may be on again"
        )
    }

    @MainActor
    func testSetupMonitorFollowsTheKeyboardsReports() {
        let suiteName = "spext.tests.setupMonitor.\(UUID().uuidString)"
        let defaults = UserDefaults(suiteName: suiteName)!
        defer { defaults.removePersistentDomain(forName: suiteName) }
        let bridge = KeyboardBridge(defaults: defaults)
        let monitor = KeyboardSetupMonitor(bridge: bridge, activeSince: 1_000)
        XCTAssertEqual(monitor.fullAccess, .unconfirmed)

        bridge.recordFullAccess(KeyboardFullAccessReport(isOn: false, at: 1_010, launchedAt: 1_005))
        monitor.refresh()
        XCTAssertEqual(monitor.fullAccess, .off, "the keyboard said off while Hex was up")
        monitor.cameToForeground(at: 1_020)
        XCTAssertEqual(monitor.fullAccess, .unconfirmed, "back from Settings: off is no longer known")

        // No refresh call: the keyboard's Darwin notification brings the report in.
        bridge.recordFullAccess(KeyboardFullAccessReport(isOn: true, at: 1_030, launchedAt: 1_025))
        let deadline = Date().addingTimeInterval(3)
        while monitor.fullAccess != .on, Date() < deadline {
            RunLoop.main.run(until: Date().addingTimeInterval(0.02))
        }
        XCTAssertEqual(monitor.fullAccess, .on)
        XCTAssertTrue(monitor.fullAccessOn)
    }

    @MainActor
    func testEmptyKeyboardDictationIsNotedInTheAppGroup() {
        let suiteName = "spext.tests.emptyDictation.\(UUID().uuidString)"
        let defaults = UserDefaults(suiteName: suiteName)!
        defer { defaults.removePersistentDomain(forName: suiteName) }
        let bridge = KeyboardBridge(defaults: defaults)

        XCTAssertNil(bridge.lastEmptyDictationAt)
        bridge.lastEmptyDictationAt = 2_000
        XCTAssertEqual(KeyboardBridge(defaults: defaults).lastEmptyDictationAt, 2_000)
        bridge.lastEmptyDictationAt = nil
        XCTAssertNil(KeyboardBridge(defaults: defaults).lastEmptyDictationAt)
    }

    func testHexKeyboardIsShownFromAppearingUntilItHides() {
        XCTAssertFalse(KeyboardPresence.isShown(shownAt: nil, hiddenAt: nil, heartbeat: nil, now: 1_000), "never shown")
        XCTAssertTrue(KeyboardPresence.isShown(shownAt: 999, hiddenAt: 990, heartbeat: nil, now: 1_000))
        XCTAssertFalse(KeyboardPresence.isShown(shownAt: 990, hiddenAt: 999, heartbeat: nil, now: 1_000), "another keyboard or iOS's dictation took over")
        XCTAssertFalse(KeyboardPresence.isShown(shownAt: 980, hiddenAt: nil, heartbeat: 985, now: 1_000), "no sign of life: the process ended")
        XCTAssertTrue(KeyboardPresence.isShown(shownAt: 900, hiddenAt: 890, heartbeat: 995, now: 1_000), "the Full Access report it repeats while shown")

        let suiteName = "spext.tests.presence.\(UUID().uuidString)"
        let defaults = UserDefaults(suiteName: suiteName)!
        defer { defaults.removePersistentDomain(forName: suiteName) }
        let bridge = KeyboardBridge(defaults: defaults)
        let now = Date().timeIntervalSince1970
        XCTAssertFalse(bridge.isKeyboardShown(now: now))
        bridge.recordKeyboardShown(at: now - 1)
        XCTAssertTrue(KeyboardBridge(defaults: defaults).isKeyboardShown(now: now))
        bridge.recordKeyboardHidden(at: now)
        XCTAssertFalse(KeyboardBridge(defaults: defaults).isKeyboardShown(now: now))
    }

    func testKeyboardRecordingLaunchRequiresAJob() {
        let url = URL(string: "spext://keyboard/record")!
        XCTAssertNil(KeyboardLaunchRequest(url: url))
    }

    private func snapshot(
        state: KeyboardDictationState,
        heartbeat: TimeInterval,
        expiresAt: TimeInterval
    ) -> KeyboardSnapshot {
        KeyboardSnapshot(
            state: state,
            heartbeat: heartbeat,
            expiresAt: expiresAt,
            recordingStartedAt: heartbeat - 2,
            audioLevel: 0.5,
            jobID: "job",
            resultID: "result",
            resultExpiresAt: heartbeat + 30,
            transcript: "hello",
            message: nil
        )
    }

    /// An install from before the default followed the keyboard: a stored 15 minutes (tapping
    /// the default to warm the mic stored it) reads as not chosen, once, on iOS 26 where the
    /// keyboard dictates by itself. 5 minutes, 1 hour and Off stay.
    func testAStoredFifteenMinutesIsReviewedOnceWhereTheKeyboardDictatesItself() {
        let suiteName = "spext.tests.warmReview.\(UUID().uuidString)"
        let defaults = UserDefaults(suiteName: suiteName)!
        defer { defaults.removePersistentDomain(forName: suiteName) }
        let bridge = KeyboardBridge(defaults: defaults)
        let now = Date(timeIntervalSince1970: 2_000_000_000)

        bridge.warmDuration = .fifteenMinutes
        bridge.reviewWarmDurationForKeyboardDictation(osMajorVersion: 25, now: now)
        XCTAssertEqual(bridge.warmDuration, .fifteenMinutes, "iOS 25 needs it, and isn't reviewed")
        bridge.reviewWarmDurationForKeyboardDictation(osMajorVersion: 26, now: now)
        XCTAssertNil(defaults.string(forKey: "settings.warmDuration"))
        XCTAssertEqual(bridge.defaultWarmDuration(osMajorVersion: 26, now: now), .off)

        bridge.warmDuration = .fifteenMinutes
        bridge.reviewWarmDurationForKeyboardDictation(osMajorVersion: 26, now: now)
        XCTAssertEqual(bridge.warmDuration, .fifteenMinutes, "once: a 15 minutes picked since stays")

        for kept in [WarmSessionDuration.off, .fiveMinutes, .oneHour] {
            let suite = "spext.tests.warmReview.\(UUID().uuidString)"
            let other = UserDefaults(suiteName: suite)!
            defer { other.removePersistentDomain(forName: suite) }
            let otherBridge = KeyboardBridge(defaults: other)
            otherBridge.warmDuration = kept
            otherBridge.reviewWarmDurationForKeyboardDictation(osMajorVersion: 26, now: now)
            XCTAssertEqual(otherBridge.warmDuration, kept)
        }

        let suite = "spext.tests.warmReview.\(UUID().uuidString)"
        let short = UserDefaults(suiteName: suite)!
        defer { short.removePersistentDomain(forName: suite) }
        let shortBridge = KeyboardBridge(defaults: short)
        shortBridge.warmDuration = .fifteenMinutes
        KeyboardSelfDictation(defaults: short).recordHandedToApp(.memory, at: now)
        shortBridge.reviewWarmDurationForKeyboardDictation(osMajorVersion: 26, now: now)
        XCTAssertEqual(shortBridge.warmDuration, .fifteenMinutes, "the keyboard needs Hex here")
    }



    private func dismissControl(in view: UIView) -> UIButton? {
        for sub in view.subviews {
            if let button = sub as? UIButton, !button.isHidden, button.accessibilityLabel == "Dismiss" { return button }
            if let found = dismissControl(in: sub) { return found }
        }
        return nil
    }

    private func control(in view: UIView, titled title: String) -> UIButton? {
        for sub in view.subviews {
            if let button = sub as? UIButton, !button.isHidden, button.configuration?.title == title { return button }
            if let found = control(in: sub, titled: title) { return found }
        }
        return nil
    }
}

/// The keyboard's quick dictation-language switch.
final class DictationLanguageSwitchTests: XCTestCase {
    private let supported = ["en-US", "en-GB", "es-ES", "es-US", "es-MX", "de-DE", "nb-NO", "he-IL", "fr-FR"]

}
