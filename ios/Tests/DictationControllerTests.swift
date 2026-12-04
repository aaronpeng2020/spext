// Derived from hex (https://github.com/anomalyco/hex, MIT, Copyright (c) 2026 Christopher Langton),
// ios/HEXMobileTests/DictationControllerTests.swift @ d482f61. See ios/LICENSE-hex.
// SPEXT: HEX → SPEXT; the transcriber fakes are now recognizers (Support/FakeRecognizers.swift); tests of what SPEXT left out are removed (docs/m6.md lists them).
// In comments, "Hex" is hex's app and "TestFlight build N" one of hex's builds.

import AVFAudio
import Speech
import UIKit
import XCTest

@MainActor
private final class FakeAudioCapture: ActiveAudioCapture {
    let url: URL
    var isRecording = true
    var currentTime: TimeInterval
    var power: Float = 0.6

    init(url: URL, initialDuration: TimeInterval = 1.2) {
        self.url = url
        self.currentTime = initialDuration
        FileManager.default.createFile(atPath: url.path, contents: Data("wav".utf8))
    }

    func normalizedPowerLevel() -> Float {
        power
    }

    func stop() {
        isRecording = false
    }
}

@MainActor
private final class FakeAudioManager: AudioManaging {
    var isKeepaliveRunning = false
    var permissionGranted = true
    var keepaliveShouldThrow = false
    var keepaliveError: Error = CocoaError(.coderInvalidValue)
    var nextCaptureDuration: TimeInterval = 1.4
    var nextCaptureIsRecording = true
    /// A microphone that doesn't start, as in the simulator: the recorder fails in `record`.
    var captureShouldThrow = false
    var deactivateCount = 0
    var createdCaptures: [FakeAudioCapture] = []
    var keepaliveStarts = 0
    /// The Settings › Microphone choice each capture was asked to record from.
    var captureMicrophones: [MicrophoneChoice] = []
    /// An engine that stops again by itself as soon as it starts.
    var keepaliveStopsRightAway = false

    var onSystemEvent: ((AudioSystemEvent) -> Void)?
    var onUnexpectedCaptureEnd: ((URL, Bool) -> Void)?

    func requestPermission() async -> Bool {
        permissionGranted
    }

    func startKeepalive() throws {
        keepaliveStarts += 1
        if keepaliveShouldThrow {
            isKeepaliveRunning = false
            throw keepaliveError
        }
        isKeepaliveRunning = !keepaliveStopsRightAway
    }

    func stopKeepalive() {
        isKeepaliveRunning = false
    }

    func deactivateSession() {
        isKeepaliveRunning = false
        deactivateCount += 1
    }

    func beginCapture(
        at url: URL,
        maxDuration: TimeInterval,
        microphone: MicrophoneChoice
    ) throws -> any ActiveAudioCapture {
        captureMicrophones.append(microphone)
        isKeepaliveRunning = false
        if captureShouldThrow {
            throw CocoaError(.fileWriteUnknown)
        }
        let capture = FakeAudioCapture(url: url, initialDuration: nextCaptureDuration)
        capture.isRecording = nextCaptureIsRecording
        createdCaptures.append(capture)
        return capture
    }
}

@MainActor
final class DictationControllerTests: XCTestCase {
    private var suiteName = ""
    private var defaults: UserDefaults!

    override func setUp() async throws {
        suiteName = "spext.tests.\(UUID().uuidString)"
        defaults = UserDefaults(suiteName: suiteName)!
    }

    override func tearDown() async throws {
        defaults.removePersistentDomain(forName: suiteName)
    }

    func testStaleTranscriptionAfterSessionEndCannotClobberNewerCaptureOrDeleteItsFile() async throws {
        let now = 1_000.0
        let audio = FakeAudioManager()
        let transcriber = ControlledRecognizer()
        let bridge = KeyboardBridge(defaults: defaults)

        let controller = DictationController(
            audio: audio,
            keyboardBridge: bridge,
            pipeline: { .testing(transcriber) },
            now: { now },
            autoPrepareOnInit: false
        )
        controller.prepareModel()
        try await settle()
        XCTAssertEqual(controller.phase, .ready)

        // Start Job A and suspend its transcription in-flight.
        await transcriber.armSuspension()
        controller.toggleWarmSession()
        try await settle()
        XCTAssertTrue(controller.keyboardSessionEnabled)

        bridge.send(.start, jobID: "job-a", sentAt: now)
        controller.processPendingKeyboardCommandForTesting()
        try await settle()
        XCTAssertEqual(controller.phase, .recording)
        let firstCaptureURL = try XCTUnwrap(audio.createdCaptures.first?.url)
        XCTAssertTrue(FileManager.default.fileExists(atPath: firstCaptureURL.path))

        controller.finishRecording()
        XCTAssertEqual(controller.phase, .transcribing)
        try await settle()

        // Expire / end the warm session while Job A is still transcribing, then start a new capture Job B!
        controller.endWarmSession()
        XCTAssertFalse(controller.keyboardSessionEnabled)

        controller.startRecording(keyboardJobID: "job-b")
        try await settle()
        XCTAssertEqual(controller.phase, .recording)
        let secondCaptureURL = try XCTUnwrap(audio.createdCaptures.last?.url)
        XCTAssertNotEqual(firstCaptureURL, secondCaptureURL)
        XCTAssertTrue(FileManager.default.fileExists(atPath: secondCaptureURL.path))

        // Complete stale Job A: it must clean up ONLY firstCaptureURL and leave Job B recording untouched!
        await transcriber.resumeSuspended(with: "stale transcript")
        try await settle()

        XCTAssertFalse(FileManager.default.fileExists(atPath: firstCaptureURL.path))
        XCTAssertTrue(FileManager.default.fileExists(atPath: secondCaptureURL.path))
        XCTAssertEqual(controller.phase, .recording)
        XCTAssertEqual(controller.transcript, "")

        controller.cancelCurrentJob()
        XCTAssertFalse(FileManager.default.fileExists(atPath: secondCaptureURL.path))
    }

    func testDictationRecordsFromTheMicrophoneChosenInSettings() async throws {
        let audio = FakeAudioManager()
        let transcriber = ControlledRecognizer()
        let bridge = KeyboardBridge(defaults: defaults)
        let controller = DictationController(
            audio: audio,
            keyboardBridge: bridge,
            pipeline: { .testing(transcriber) },
            now: { 1_500 },
            autoPrepareOnInit: false
        )
        controller.prepareModel()
        try await settle()
        XCTAssertEqual(controller.microphone, .automatic)

        controller.startRecording(keyboardJobID: "job-a")
        try await settle()
        XCTAssertEqual(controller.phase, .recording)
        controller.cancelCurrentJob()

        controller.setMicrophone(.bluetooth)
        XCTAssertEqual(bridge.microphone, .bluetooth, "the keyboard's capture page follows it too")
        controller.startRecording(keyboardJobID: "job-b")
        try await settle()
        XCTAssertEqual(controller.phase, .recording)
        controller.cancelCurrentJob()

        XCTAssertEqual(audio.captureMicrophones, [.automatic, .bluetooth])
    }

    func testAcceptedJobDeliversTranscriptEvenWhenWarmSessionCloses() async throws {
        let now = 2_000.0
        let audio = FakeAudioManager()
        let transcriber = ControlledRecognizer()
        await transcriber.armSuspension()
        let bridge = KeyboardBridge(defaults: defaults)

        let controller = DictationController(
            audio: audio,
            keyboardBridge: bridge,
            pipeline: { .testing(transcriber) },
            now: { now },
            autoPrepareOnInit: false
        )
        controller.prepareModel()
        try await settle()

        controller.setWarmDuration(.off)
        controller.handleKeyboardLaunch(
            .startRecording(jobID: "one-shot-job", requestedAt: now)
        )
        try await settle()
        XCTAssertEqual(controller.phase, .recording)

        // Finishing capture in one-shot mode immediately releases the mic while transcription completes.
        controller.finishRecording()
        XCTAssertEqual(controller.phase, .transcribing)
        XCTAssertFalse(controller.keyboardSessionEnabled)
        XCTAssertGreaterThan(audio.deactivateCount, 0)
        try await settle()

        await transcriber.resumeSuspended(with: "Um, ship it tonight.")
        try await settle()

        XCTAssertEqual(controller.phase, .ready)
        XCTAssertEqual(controller.transcript, "Um, ship it tonight.")
        let snap = bridge.snapshot()
        XCTAssertTrue(snap.hasDeliverableResult(at: now + 1))
        XCTAssertEqual(snap.transcript, "Um, ship it tonight.")
    }

    /// TestFlight build 56's sequence from Hex's side: the keyboard couldn't dictate by itself
    /// and handed the dictation to Hex, you swiped back and tapped Done in the keyboard. Done
    /// reaches Hex in One shot as in a warm session (One shot never read it, so the recording
    /// ran to its limit), Hex heartbeats the job until its text is in, so the keyboard never
    /// takes it for over, and the text stays on offer after its time to go in by itself.
    func testAKeyboardHandoffFinishedFromTheKeyboardDeliversItsTextInEitherMode() async throws {
        for duration in [WarmSessionDuration.off, .fifteenMinutes] {
            var now = 7_000.0
            let audio = FakeAudioManager()
            let transcriber = ControlledRecognizer()
            let bridge = KeyboardBridge(defaults: defaults)
            let controller = DictationController(
                audio: audio,
                keyboardBridge: bridge,
                pipeline: { .testing(transcriber) },
                now: { now },
                autoPrepareOnInit: false
            )
            controller.prepareModel()
            try await settle()
            controller.setWarmDuration(duration)
            await transcriber.armSuspension()

            let job = "handoff-\(duration.rawValue)"
            controller.handleKeyboardLaunch(.startRecording(jobID: job, requestedAt: now))
            try await settle()
            XCTAssertEqual(controller.phase, .recording, "\(duration)")
            XCTAssertEqual(bridge.snapshot().jobID, job)

            // Back in the app: only the keyboard's command tells Hex to stop.
            now += 2
            bridge.send(.stop, jobID: job, sentAt: now)
            try await settle()
            XCTAssertEqual(controller.phase, .transcribing, "\(duration): Done reached Hex")

            now += 4
            try await settle()
            let waiting = bridge.snapshot()
            XCTAssertEqual(waiting.state, .transcribing)
            XCTAssertFalse(waiting.isOrphanedJob(at: now), "\(duration): the transcription heartbeats")

            await transcriber.resumeSuspended(with: "Um, ship it tonight.")
            try await settle()
            XCTAssertEqual(controller.phase, .ready)
            let done = bridge.snapshot()
            XCTAssertTrue(done.hasDeliverableResult(at: now), "\(duration)")
            XCTAssertEqual(done.transcript, controller.transcript)

            now += 40
            controller.processPendingKeyboardCommandForTesting()
            XCTAssertFalse(bridge.snapshot().hasDeliverableResult(at: now))
            XCTAssertTrue(bridge.snapshot().hasOfferableResult(at: now), "\(duration): offered as Paste dictation")
            now += KeyboardSnapshot.resultOfferWindow
            controller.processPendingKeyboardCommandForTesting()
            XCTAssertNil(bridge.snapshot().transcript, "\(duration): not kept past the offer")
            controller.endWarmSession()
        }
    }

    /// A keyboard's Cancel in One shot ends the handed-off recording, as in a warm session.
    func testAOneShotHandoffCancelledFromTheKeyboardStops() async throws {
        let now = 7_500.0
        let audio = FakeAudioManager()
        let transcriber = ControlledRecognizer()
        let bridge = KeyboardBridge(defaults: defaults)
        let controller = DictationController(
            audio: audio,
            keyboardBridge: bridge,
            pipeline: { .testing(transcriber) },
            now: { now },
            autoPrepareOnInit: false
        )
        controller.prepareModel()
        try await settle()
        controller.setWarmDuration(.off)
        controller.handleKeyboardLaunch(.startRecording(jobID: "one-shot", requestedAt: now))
        try await settle()
        XCTAssertEqual(controller.phase, .recording)

        bridge.send(.cancel, jobID: "one-shot", sentAt: now)
        try await settle()
        XCTAssertEqual(controller.phase, .ready)
        XCTAssertNil(bridge.snapshot().jobID)
        XCTAssertNotEqual(bridge.snapshot().state, .recording)
        let transcribed = await transcriber.transcribedURLs
        XCTAssertTrue(transcribed.isEmpty, "nothing transcribed")
    }

    func testTenSecondHandoffWindow() async throws {
        var now = 5_000.0
        let audio = FakeAudioManager()
        let transcriber = ControlledRecognizer()
        let bridge = KeyboardBridge(defaults: defaults)

        let controller = DictationController(
            audio: audio,
            keyboardBridge: bridge,
            pipeline: { .testing(transcriber) },
            now: { now },
            autoPrepareOnInit: false
        )
        controller.prepareModel()
        try await settle()

        // 1. Expired (>10s) handoff warms session without surprise-recording.
        controller.handleKeyboardLaunch(
            .startRecording(jobID: "expired-job", requestedAt: now - 11.5)
        )
        try await settle()
        XCTAssertTrue(controller.keyboardSessionEnabled)
        XCTAssertEqual(controller.phase, .ready)
        XCTAssertNotNil(controller.handoffNotice)

        // 2. A fresh handoff starts recording; the user swipes back to their app themselves.
        now += 1
        controller.handleKeyboardLaunch(
            .startRecording(jobID: "fresh-job", requestedAt: now - 0.4)
        )
        try await settle()
        XCTAssertEqual(controller.phase, .recording)
        controller.cancelCurrentJob()
    }

    /// A tester's iPhone locked mid-dictation: recording and transcribing keep the screen on,
    /// and every way out of them hands it back to Auto-Lock.
    func testRecordingAndTranscribingKeepTheScreenOn() async throws {
        let audio = FakeAudioManager()
        let transcriber = ControlledRecognizer()
        let controller = DictationController(
            audio: audio,
            keyboardBridge: KeyboardBridge(defaults: defaults),
            pipeline: { .testing(transcriber) },
            now: { 6_000 },
            autoPrepareOnInit: false
        )
        controller.prepareModel()
        try await settle()
        var awake = false
        controller.keepScreenAwake = { awake = $0 }

        await transcriber.armSuspension()
        controller.startRecording(keyboardJobID: "awake")
        try await settle()
        XCTAssertEqual(controller.phase, .recording)
        XCTAssertTrue(awake, "recording")
        controller.finishRecording()
        XCTAssertEqual(controller.phase, .transcribing)
        XCTAssertTrue(awake, "transcribing")
        await transcriber.resumeSuspended(with: "done")
        try await settle()
        XCTAssertEqual(controller.phase, .ready)
        XCTAssertFalse(awake, "done")

        controller.startRecording(keyboardJobID: "cancelled")
        try await settle()
        XCTAssertTrue(awake)
        controller.cancelCurrentJob()
        XCTAssertFalse(awake, "cancelled")

        await transcriber.failNext(with: CocoaError(.fileReadCorruptFile))
        controller.startRecording(keyboardJobID: "failed")
        try await settle()
        controller.finishRecording()
        try await settle()
        XCTAssertFalse(awake, "failed")
    }

    func testAudioInterruptionsAndRouteChangesNeverLeaveStuckListeningState() async throws {
        let now = 8_000.0
        let audio = FakeAudioManager()
        let transcriber = ControlledRecognizer()
        await transcriber.setCannedOutput("saved before call")
        let bridge = KeyboardBridge(defaults: defaults)

        let controller = DictationController(
            audio: audio,
            keyboardBridge: bridge,
            pipeline: { .testing(transcriber) },
            now: { now },
            autoPrepareOnInit: false
        )
        controller.prepareModel()
        try await settle()
        controller.toggleWarmSession()
        try await settle()

        // Long capture (>= 0.3s) interrupted by phone call saves and transcribes spoken words!
        audio.nextCaptureDuration = 2.1
        controller.startRecording(keyboardJobID: "call-job")
        try await settle()
        XCTAssertEqual(controller.phase, .recording)

        controller.handleAudioSystemEvent(.interruptionBegan)
        try await settle()
        XCTAssertEqual(controller.phase, .ready)
        XCTAssertEqual(controller.transcript, "saved before call")
        XCTAssertNotEqual(bridge.snapshot().state, .recording)

        // Short capture (< 0.3s) interrupted cancels cleanly out of recording.
        audio.nextCaptureDuration = 0.1
        controller.startRecording(keyboardJobID: "short-call-job")
        try await settle()
        controller.handleAudioSystemEvent(.interruptionBegan)
        XCTAssertEqual(controller.phase, .ready)
        XCTAssertNotEqual(bridge.snapshot().state, .recording)
    }

    func testOutputOnlyRouteLossDoesNotAbortBuiltInMicDictation() async throws {
        // Pure helper check: AirPods A2DP output disconnect leaves built-in mic active.
        XCTAssertFalse(SystemAudioManager.didLoseAudioInput(
            previousInputs: [iPhoneMic],
            currentInputs: [iPhoneMic]
        ))
        // Empty previous inputs means no active input was lost.
        XCTAssertFalse(SystemAudioManager.didLoseAudioInput(
            previousInputs: [],
            currentInputs: [iPhoneMic]
        ))
        // Genuine input loss (AirPods HFP or wired headset mic unplugged) returns true.
        XCTAssertTrue(SystemAudioManager.didLoseAudioInput(
            previousInputs: [airPods],
            currentInputs: [iPhoneMic]
        ))
        XCTAssertTrue(SystemAudioManager.didLoseAudioInput(
            previousInputs: [wiredHeadset],
            currentInputs: [iPhoneMic]
        ))
        // Defensive fallback when iOS omits previousRoute.
        XCTAssertTrue(SystemAudioManager.didLoseAudioInput(
            previousInputs: nil,
            currentInputs: [iPhoneMic]
        ))

        let now = 25_000.0
        let audio = FakeAudioManager()
        let transcriber = ControlledRecognizer()
        await transcriber.setCannedOutput("Keep recording.")
        let bridge = KeyboardBridge(defaults: defaults)

        let controller = DictationController(
            audio: audio,
            keyboardBridge: bridge,
            pipeline: { .testing(transcriber) },
            now: { now },
            autoPrepareOnInit: false
        )
        controller.prepareModel()
        try await settle()

        // Active dictation on built-in mic: output-only AirPods disconnect keeps recording alive!
        audio.nextCaptureDuration = 0.15
        controller.startRecording(keyboardJobID: "airpods-out")
        try await settle()
        XCTAssertEqual(controller.phase, .recording)

        controller.handleAudioSystemEvent(.routeOldDeviceUnavailable(lostInput: false))
        XCTAssertEqual(controller.phase, .recording, "output-only route loss must not abort built-in mic recording")

        // When the actual input microphone disconnects, short recording cancels cleanly.
        controller.handleAudioSystemEvent(.routeOldDeviceUnavailable(lostInput: true))
        XCTAssertEqual(controller.phase, .ready)
        XCTAssertTrue(controller.transcript.isEmpty)

        // When an active input disconnects after >= 300ms, spoken audio is saved and transcribed.
        audio.nextCaptureDuration = 1.5
        controller.startRecording(keyboardJobID: "headset-out")
        try await settle()
        XCTAssertEqual(controller.phase, .recording)
        controller.handleAudioSystemEvent(.routeOldDeviceUnavailable(lostInput: true))
        try await settle()
        XCTAssertEqual(controller.phase, .ready)
        XCTAssertEqual(controller.transcript, "Keep recording.")
    }

    func testSelectWarmDurationWarmsAndEndsWithoutSeparateButton() async throws {
        let now = 12_000.0
        let audio = FakeAudioManager()
        let transcriber = ControlledRecognizer()
        let bridge = KeyboardBridge(defaults: defaults)

        let controller = DictationController(
            audio: audio,
            keyboardBridge: bridge,
            pipeline: { .testing(transcriber) },
            now: { now },
            autoPrepareOnInit: false
        )
        controller.prepareModel()
        try await settle()

        controller.setWarmDuration(.off)
        XCTAssertFalse(controller.keyboardSessionEnabled)

        controller.selectWarmDuration(.fifteenMinutes)
        try await settle()
        XCTAssertTrue(controller.keyboardSessionEnabled)
        XCTAssertTrue(audio.isKeepaliveRunning)
        XCTAssertEqual(controller.warmDuration, .fifteenMinutes)

        controller.selectWarmDuration(.off)
        XCTAssertFalse(controller.keyboardSessionEnabled)
        XCTAssertFalse(audio.isKeepaliveRunning)
    }

    func testMeterRecoversAfterCaptureStartsTemporarilyNotRecording() async throws {
        try await checkMeterRecovery(initiallyRecording: false)
    }

    func testMeterRecoversAfterRecordingTemporarilyStops() async throws {
        try await checkMeterRecovery(initiallyRecording: true)
    }

    private func checkMeterRecovery(initiallyRecording: Bool) async throws {
        var now = 20_000.0
        let audio = FakeAudioManager()
        audio.nextCaptureIsRecording = initiallyRecording
        let transcriber = ControlledRecognizer()
        let bridge = KeyboardBridge(defaults: defaults)
        let controller = DictationController(
            audio: audio,
            keyboardBridge: bridge,
            pipeline: { .testing(transcriber) },
            now: { now },
            autoPrepareOnInit: false
        )
        controller.prepareModel()
        try await settle()
        controller.startRecording(keyboardJobID: "meter-recovery")
        try await settle()
        let capture = try XCTUnwrap(audio.createdCaptures.last)
        defer { controller.cancelCurrentJob() }

        // No completion/interruption callback: the same capture becomes available again.
        capture.isRecording = false
        try await settle()
        capture.power = 0.9
        capture.currentTime = 2.4
        capture.isRecording = true
        now += 1
        try await settle()

        let db = capture.averagePowerDB()
        XCTAssertEqual(controller.phase, .recording)
        XCTAssertEqual(controller.loudnessDB, db, accuracy: 0.001)
        XCTAssertEqual(controller.audioLevel, (db + 48) / 48, accuracy: 0.001)
        XCTAssertEqual(controller.recordingDuration, 2.4)
        XCTAssertEqual(bridge.snapshot().state, .recording)
        XCTAssertEqual(bridge.snapshot().effectiveLoudnessDB, db, accuracy: 0.001)
        XCTAssertEqual(bridge.snapshot().heartbeat, now)

        // A level-only change must still get through the keyboard publication throttle.
        capture.power = 0.2
        now += 1
        try await settle()
        XCTAssertEqual(controller.loudnessDB, capture.averagePowerDB(), accuracy: 0.001)
        XCTAssertEqual(bridge.snapshot().effectiveLoudnessDB, capture.averagePowerDB(), accuracy: 0.001)

        controller.finishRecording()
        try await settle()
        XCTAssertEqual(controller.transcript, "ship the build")
        XCTAssertEqual(controller.audioLevel, 0)
        XCTAssertEqual(bridge.snapshot().audioLevel, 0)
    }

    // MARK: - Settings › Dictation › Model: Multilingual

    /// 6 GB and 4 GB iPhones report about this much.
    private static let sixGB: UInt64 = 5_900_000_000
    private static let fourGB: UInt64 = 3_700_000_000

    func testWarmSessionAudioErrorReachesAppAndKeyboardAsASentence() async throws {
        let audio = FakeAudioManager()
        audio.keepaliveShouldThrow = true
        audio.keepaliveError = NSError(domain: NSOSStatusErrorDomain, code: 560_557_684)
        let transcriber = ControlledRecognizer()
        let bridge = KeyboardBridge(defaults: defaults)
        let controller = DictationController(
            audio: audio,
            keyboardBridge: bridge,
            pipeline: { .testing(transcriber) },
            now: { 30_000 },
            autoPrepareOnInit: false
        )
        controller.prepareModel()
        try await settle()

        controller.selectWarmDuration(.fifteenMinutes)
        try await settle()

        XCTAssertEqual(controller.phase, .failed(String(localized: "error.audio.otherApp", bundle: .spext)))
        XCTAssertEqual(bridge.snapshot().message, String(localized: "error.audio.otherApp", bundle: .spext))
    }

    /// Home after a microphone that didn't start, with the model still ready: the button is
    /// Dictate (as home's Ready says), not Set up, and a tap records instead of loading the
    /// model again.
    func testHomeDictatesAgainAfterAMicrophoneFailureWithTheModelReady() async throws {
        let audio = FakeAudioManager()
        let transcriber = ControlledRecognizer()
        let controller = DictationController(
            audio: audio,
            keyboardBridge: KeyboardBridge(defaults: defaults),
            pipeline: { .testing(transcriber) },
            now: { 53_000 },
            autoPrepareOnInit: false
        )
        XCTAssertTrue(controller.primaryActionPreparesModel, "no model yet: Set up")
        controller.prepareModel()
        try await settle()
        XCTAssertFalse(controller.primaryActionPreparesModel)

        audio.captureShouldThrow = true
        controller.performPrimaryAction()
        try await settle()
        XCTAssertEqual(controller.phase, .failed(String(localized: "error.microphone", bundle: .spext)))
        XCTAssertTrue(controller.isModelReady)
        XCTAssertFalse(controller.primaryActionPreparesModel, "Dictate, not Set up")

        audio.captureShouldThrow = false
        controller.performPrimaryAction()
        try await settle()
        XCTAssertEqual(controller.phase, .recording)
        controller.cancelCurrentJob()

        // A failed model with none ready still sets up.
        controller.isModelReady = false
        controller.failModel("The speech model isn't ready. Try again.")
        XCTAssertTrue(controller.primaryActionPreparesModel)
    }

    /// A warm session's microphone failed for a keyboard's dictation (another app held it):
    /// Hex stays marked failed, and ignored every start the keyboard sent until it was opened,
    /// while its snapshot kept saying so to every keyboard. The failure carries when it
    /// happened, so the keyboard stops showing it, and the next Hex key is Hex's Try again.
    func testAWarmSessionsMicrophoneFailureIsRetriedFromTheKeyboard() async throws {
        var now = 52_000.0
        let audio = FakeAudioManager()
        let transcriber = ControlledRecognizer()
        let bridge = KeyboardBridge(defaults: defaults)
        let controller = DictationController(
            audio: audio,
            keyboardBridge: bridge,
            pipeline: { .testing(transcriber) },
            now: { now },
            autoPrepareOnInit: false
        )
        controller.prepareModel()
        try await settle()
        controller.selectWarmDuration(.fifteenMinutes)
        try await settle()
        XCTAssertTrue(audio.isKeepaliveRunning)

        audio.captureShouldThrow = true
        bridge.send(.start, jobID: "busy-mic", sentAt: now)
        try await settle()
        let message = String(localized: "error.microphone", bundle: .spext)
        XCTAssertEqual(controller.phase, .failed(message))
        let failed = bridge.snapshot()
        XCTAssertEqual(failed.state, .failed)
        XCTAssertEqual(failed.message, message)
        XCTAssertEqual(failed.messageAt, now)
        XCTAssertFalse(failed.hasStaleMessage(at: now + 2))
        XCTAssertTrue(failed.hasStaleMessage(at: now + KeyboardSnapshot.messageShownFor + 1))
        XCTAssertTrue(audio.isKeepaliveRunning, "the warm session goes on")

        // The keyboard's next Hex key, with the microphone free again: Hex records.
        audio.captureShouldThrow = false
        now += 12
        bridge.send(.start, jobID: "try-again", sentAt: now)
        try await settle()
        XCTAssertEqual(controller.phase, .recording)
        XCTAssertEqual(bridge.snapshot().jobID, "try-again")
        XCTAssertNil(bridge.snapshot().message)
        XCTAssertNil(bridge.snapshot().messageAt)
        controller.endWarmSession()
    }

    /// A recorder's end can arrive after Hex already tore its capture down (Cancel, or the
    /// next dictation started): it changes nothing, and the dictation running now goes on.
    func testAnEndFromATornDownCaptureChangesNothing() async throws {
        let now = 51_000.0
        let audio = FakeAudioManager()
        let transcriber = ControlledRecognizer()
        let bridge = KeyboardBridge(defaults: defaults)
        let controller = DictationController(
            audio: audio,
            keyboardBridge: bridge,
            pipeline: { .testing(transcriber) },
            now: { now },
            autoPrepareOnInit: false
        )
        controller.prepareModel()
        try await settle()
        controller.selectWarmDuration(.fifteenMinutes)
        try await settle()

        controller.startRecording(keyboardJobID: "torn-down")
        try await settle()
        let tornDown = try XCTUnwrap(audio.createdCaptures.last)
        controller.cancelCurrentJob()
        audio.onUnexpectedCaptureEnd?(tornDown.url, false)
        try await settle()
        XCTAssertEqual(controller.phase, .ready)
        XCTAssertNil(bridge.snapshot().message)

        controller.startRecording(keyboardJobID: "current")
        try await settle()
        audio.onUnexpectedCaptureEnd?(tornDown.url, false)
        audio.onUnexpectedCaptureEnd?(tornDown.url, true)
        try await settle()
        XCTAssertEqual(controller.phase, .recording, "the current dictation keeps recording")
        XCTAssertEqual(bridge.snapshot().jobID, "current")
        controller.cancelCurrentJob()
    }

    /// A keepalive that keeps stopping by itself (another app changing the hardware's format,
    /// say) is restarted at once, then less and less often instead of every 100 ms: each
    /// restart activates the session and reopens the microphone under a screen recording.
    func testAKeepaliveThatKeepsStoppingIsRestartedLessAndLessOften() async throws {
        var now = 52_000.0
        let audio = FakeAudioManager()
        let transcriber = ControlledRecognizer()
        let controller = DictationController(
            audio: audio,
            keyboardBridge: KeyboardBridge(defaults: defaults),
            pipeline: { .testing(transcriber) },
            now: { now },
            autoPrepareOnInit: false
        )
        controller.prepareModel()
        try await settle()
        controller.selectWarmDuration(.fifteenMinutes)
        try await settle()
        XCTAssertTrue(audio.isKeepaliveRunning)
        let started = audio.keepaliveStarts

        audio.keepaliveStopsRightAway = true
        audio.isKeepaliveRunning = false
        try await settle(twice: true)
        XCTAssertEqual(audio.keepaliveStarts, started + 1, "restarted at once")
        now += 0.5
        try await settle(twice: true)
        XCTAssertEqual(audio.keepaliveStarts, started + 1, "stopped again: the next waits 1 s")
        now += 0.7
        try await settle(twice: true)
        XCTAssertEqual(audio.keepaliveStarts, started + 2)
        now += 1.8
        try await settle(twice: true)
        XCTAssertEqual(audio.keepaliveStarts, started + 2, "then 2 s")
        now += 0.4
        try await settle(twice: true)
        XCTAssertEqual(audio.keepaliveStarts, started + 3)
        XCTAssertTrue(controller.keyboardSessionEnabled, "the warm session goes on")

        audio.keepaliveStopsRightAway = false
        now += 4.1
        try await settle(twice: true)
        XCTAssertEqual(audio.keepaliveStarts, started + 4, "then 4 s, and now it runs")
        XCTAssertTrue(audio.isKeepaliveRunning)

        now += 60
        try await settle()
        audio.isKeepaliveRunning = false
        try await settle()
        XCTAssertEqual(audio.keepaliveStarts, started + 5, "one that ran a while restarts at once")
        XCTAssertTrue(audio.isKeepaliveRunning)
        controller.endWarmSession()
    }

    /// A recorder that stopped, or failed to start, outlives the capture that dropped it,
    /// so callbacks its audio queue already fetched still find it; then it goes.
    func testARetiredRecorderOutlivesItsTeardownWhileItsQueueCanCallBack() async throws {
        let retired = RetiredRecorders()
        let url = FileManager.default.temporaryDirectory
            .appendingPathComponent("retired-\(UUID().uuidString)")
            .appendingPathExtension("wav")
        weak var released: AVAudioRecorder?
        try autoreleasepool {
            let recorder = try AVAudioRecorder(
                url: url,
                settings: [
                    AVFormatIDKey: kAudioFormatLinearPCM,
                    AVSampleRateKey: 16_000,
                    AVNumberOfChannelsKey: 1,
                ]
            )
            released = recorder
            recorder.stop()
            retired.hold(recorder, for: .milliseconds(200))
        }
        XCTAssertNotNil(released, "held past its owner")
        XCTAssertEqual(retired.count, 1)

        try await Task.sleep(for: .milliseconds(700))
        XCTAssertNil(released, "and let go after the hold")
        XCTAssertEqual(retired.count, 0)
        try? FileManager.default.removeItem(at: url)
    }

    // MARK: - Which engine dictates (SpeechEngineChoice)

    private static let gigabyte: UInt64 = 1 << 30

    /// `twice` lets the warm session loop (every 100 ms) look at least twice.
    private func settle(twice: Bool = false) async throws {
        for _ in 0..<(twice ? 16 : 8) {
            try await Task.sleep(for: .milliseconds(25))
        }
    }

    private func waitUntil(seconds: Double = 5, _ condition: () -> Bool) async throws {
        let deadline = Date().addingTimeInterval(seconds)
        while !condition() {
            guard Date() < deadline else {
                XCTFail("timed out")
                return
            }
            try await Task.sleep(for: .milliseconds(20))
        }
    }
}





final class StallWatchTests: XCTestCase {

}

/// Real Apple Speech on real clips, through the app's `AppleSpeechTranscriber`. Skipped unless
/// `SPEXT_SPEECH_CLIPS` names a folder of `<language>.wav` files (`nb-NO.wav`, made with
/// `say -v Nora`); it downloads each language's model, so it needs the network. It skips the
/// Speech Recognition prompt, which a test can't answer (simctl can't grant it either).
final class AppleSpeechClipTests: XCTestCase {
}

private final class FakeAudioSession: AudioSessionControlling {
    enum Call: Equatable {
        case category(AVAudioSession.Category, AVAudioSession.Mode, AVAudioSession.CategoryOptions)
        case preferredInput(AVAudioSession.Port?)
        case active(Bool, AVAudioSession.SetActiveOptions)
        case prefersNoInterruptionsFromSystemAlerts(Bool)
    }

    var calls: [Call] = []
    var isOtherAudioPlaying = false
    private(set) var category = AVAudioSession.Category.soloAmbient
    private(set) var mode = AVAudioSession.Mode.default
    private(set) var categoryOptions: AVAudioSession.CategoryOptions = []
    /// What iOS offers: Bluetooth hands-free inputs only in a category that allows them.
    var connected: [Microphone] = []
    /// Simulates a headset or Bluetooth car kit that doesn't support iOS 26's
    /// `.bluetoothHighQualityRecording` and falls back to HFP.
    var routeSupportsHighQualityBluetooth = true
    private(set) var prefersNoInterruptionsFromSystemAlerts = false
    private var allowsBluetooth = false

    var microphones: [Microphone] {
        connected.filter { allowsBluetooth || ($0.port != .bluetoothHFP && $0.port != .bluetoothLE) }
    }

    var currentInputs: [Microphone] {
        microphones
    }

    var isBluetoothHighQualityRecordingEnabled: Bool? {
        guard #available(iOS 26.0, *),
              microphones.contains(where: { $0.port == .bluetoothHFP || $0.port == .bluetoothLE }) else {
            return nil
        }
        return mode == .default
            && categoryOptions.contains(.bluetoothHighQualityRecording)
            && routeSupportsHighQualityBluetooth
    }

    func setCategory(
        _ category: AVAudioSession.Category,
        mode: AVAudioSession.Mode,
        options: AVAudioSession.CategoryOptions
    ) throws {
        calls.append(.category(category, mode, options))
        self.category = category
        self.mode = mode
        // iOS adds the active mode's implicit options: `.voiceChat` records
        // Bluetooth hands-free itself, whether or not it was asked for.
        let implicit: AVAudioSession.CategoryOptions = mode == .voiceChat ? [.allowBluetoothHFP] : []
        var effective = options.union(implicit)
        if #available(iOS 26.0, *), !routeSupportsHighQualityBluetooth {
            effective.remove(.bluetoothHighQualityRecording)
        }
        categoryOptions = effective
        allowsBluetooth = categoryOptions.contains(.allowBluetoothHFP)
    }

    func prefer(_ microphone: Microphone?) throws {
        calls.append(.preferredInput(microphone?.port))
    }

    func setActive(_ active: Bool, options: AVAudioSession.SetActiveOptions) throws {
        calls.append(.active(active, options))
    }

    func setPrefersNoInterruptionsFromSystemAlerts(_ inValue: Bool) throws {
        prefersNoInterruptionsFromSystemAlerts = inValue
        calls.append(.prefersNoInterruptionsFromSystemAlerts(inValue))
    }
}

private let iPhoneMic = Microphone(uid: "Built-In Microphone", name: "iPhone Microphone", port: .builtInMic)
private let airPods = Microphone(uid: "A0:B1:C2:D3:E4:F5-tsco", name: "AirPods Pro", port: .bluetoothHFP)
private let bluetoothCar = Microphone(uid: "10:20:30:40:50:60-tsco", name: "My Car", port: .bluetoothHFP)
private let carPlay = Microphone(uid: "CarPlay-mic", name: "CarPlay", port: .carAudio)
private let wiredHeadset = Microphone(uid: "Wired Headset Microphone", name: "Headset Microphone", port: .headsetMic)

@MainActor
final class AudioSessionSetupTests: XCTestCase {
    /// TestFlight build 129 (iOS 27.3): a warm session's dictation began in the background
    /// with the category set again, unchanged, and iOS 27 refused it ("Another app is using
    /// audio"). The category is set only when it changes; a choice that needs another one
    /// (Bluetooth) still sets it.
    func testTheCategoryIsSetOnlyWhenItChanges() throws {
        let session = FakeAudioSession()
        let audio = SystemAudioManager(session: session)
        try audio.configureAudioSession(recordingFrom: nil)
        try audio.configureAudioSession(recordingFrom: .automatic)
        let categoryCalls = session.calls.filter { if case .category = $0 { true } else { false } }
        XCTAssertEqual(categoryCalls.count, 1, "the keepalive's category serves the dictation")
        try audio.configureAudioSession(recordingFrom: .bluetooth)
        XCTAssertEqual(session.calls.filter { if case .category = $0 { true } else { false } }.count, 2)
    }

    func testRecordingMixesWithOtherAppsAudioWhateverTheMicrophone() throws {
        let choices: [MicrophoneChoice?] = [nil] + MicrophoneChoice.allCases.map { $0 }
        for choice in choices {
            let session = FakeAudioSession()
            let audio = SystemAudioManager(session: session)
            try audio.configureAudioSession(recordingFrom: choice)

            guard case .category(let category, let mode, let options)? = session.calls.first else {
                return XCTFail("the category is set first")
            }
            XCTAssertEqual(category, .playAndRecord)
            XCTAssertEqual(mode, MicrophoneRoute.mode(allowingBluetooth: choice == .bluetooth))
            XCTAssertTrue(options.contains(.mixWithOthers), "never interrupts another app's video or music")
            XCTAssertFalse(options.contains(.duckOthers))
            XCTAssertTrue(options.contains(.allowBluetoothA2DP))
            XCTAssertEqual(
                options.contains(.allowBluetoothHFP), choice == .bluetooth,
                "Bluetooth hands-free microphones only for a dictation with Bluetooth chosen, never the keepalive"
            )
            if #available(iOS 26.0, *) {
                XCTAssertEqual(
                    options.contains(.bluetoothHighQualityRecording), choice == .bluetooth,
                    "iOS 26+ requests full-bandwidth Bluetooth recording alongside HFP fallback only for Bluetooth"
                )
            }
            XCTAssertEqual(session.calls[1], .active(true, []))
        }
    }

    /// Ryan's car: in CarPlay, Automatic (the default) records from the car's microphone, not
    /// the iPhone in its cupholder hearing the speakers. AirPods keep the iPhone's microphone
    /// (music stays at full quality, nothing waits for call audio); Bluetooth takes theirs.
    func testEachChoiceRecordsFromItsMicrophoneForTheRoute() {
        let routes: [(String, [Microphone], [MicrophoneChoice: Microphone])] = [
            ("nothing connected", [iPhoneMic], [.automatic: iPhoneMic, .iPhone: iPhoneMic, .bluetooth: iPhoneMic]),
            ("CarPlay", [iPhoneMic, carPlay], [.automatic: carPlay, .iPhone: iPhoneMic, .bluetooth: carPlay]),
            ("AirPods", [iPhoneMic, airPods], [.automatic: iPhoneMic, .iPhone: iPhoneMic, .bluetooth: airPods]),
            ("a Bluetooth car kit", [iPhoneMic, bluetoothCar], [.automatic: iPhoneMic, .iPhone: iPhoneMic, .bluetooth: bluetoothCar]),
            ("a wired headset", [iPhoneMic, wiredHeadset], [.automatic: wiredHeadset, .iPhone: iPhoneMic, .bluetooth: wiredHeadset]),
        ]
        for (route, inputs, expected) in routes {
            for (choice, input) in expected {
                XCTAssertEqual(MicrophoneRoute.capture(choice, from: inputs), input, "\(choice) with \(route)")
            }
            XCTAssertEqual(MicrophoneRoute.keepalive(from: inputs), iPhoneMic, "the keepalive with \(route)")
        }
    }

    func testTheSessionPrefersTheChosenInputAndTheKeepaliveTheIPhones() throws {
        let cases: [(MicrophoneChoice?, [Microphone], AVAudioSession.Port)] = [
            (.automatic, [iPhoneMic, carPlay], .carAudio),
            (.iPhone, [iPhoneMic, carPlay], .builtInMic),
            (.bluetooth, [iPhoneMic, airPods], .bluetoothHFP),
            (.automatic, [iPhoneMic, airPods], .builtInMic),
            // A warm session between dictations never holds the car or headset in call audio.
            (nil, [iPhoneMic, carPlay], .builtInMic),
            (nil, [iPhoneMic, airPods], .builtInMic),
        ]
        for (choice, connected, port) in cases {
            let session = FakeAudioSession()
            session.connected = connected
            try SystemAudioManager(session: session).configureAudioSession(recordingFrom: choice)
            XCTAssertEqual(session.calls.last, .preferredInput(port), "\(String(describing: choice)) with \(connected.map(\.name))")
        }
    }

    func testTheMicrophoneChoiceDefaultsToAutomaticAndKeepsAnOldBluetoothSwitch() throws {
        let suite = "spext.tests.\(UUID().uuidString)"
        let defaults = try XCTUnwrap(UserDefaults(suiteName: suite))
        defer { defaults.removePersistentDomain(forName: suite) }
        let bridge = KeyboardBridge(defaults: defaults)
        XCTAssertEqual(bridge.microphone, .automatic, "Always use iPhone microphone left on, its default")

        defaults.set(true, forKey: "settings.allowBluetoothMic")
        XCTAssertEqual(bridge.microphone, .bluetooth, "Always use iPhone microphone turned off")

        bridge.microphone = .iPhone
        XCTAssertEqual(KeyboardBridge(defaults: defaults).microphone, .iPhone)
    }

    /// `.playAndRecord` runs the microphone and the output at one rate: a preferred 16 kHz
    /// moved everything the iPhone played and recorded, a screen recording's audio too, to
    /// 16 kHz while Hex held the session (the simulator went from 48 kHz to 16 kHz).
    func testRecordingLeavesTheHardwareAtItsOwnSampleRate() throws {
        let session = FakeAudioSession()
        try SystemAudioManager(session: session).configureAudioSession(recordingFrom: .automatic)
        XCTAssertEqual(session.calls, [
            .category(.playAndRecord, .measurement, [.mixWithOthers, .allowBluetoothA2DP, .defaultToSpeaker]),
            .active(true, []),
            .preferredInput(nil),
        ], "no preferred sample rate")

        let shared = AVAudioSession.sharedInstance()
        let before = shared.sampleRate
        do {
            try SystemAudioManager().configureAudioSession(recordingFrom: .automatic)
        } catch {
            throw XCTSkip("No audio session to activate here: \(error)")
        }
        defer { try? shared.setActive(false, options: .notifyOthersOnDeactivation) }
        XCTAssertEqual(shared.preferredSampleRate, 0)
        XCTAssertEqual(shared.sampleRate, before, "the session records at the rate the hardware already ran")
    }

    func testEndingTheSessionTellsInterruptedAppsTheyMayResume() {
        let session = FakeAudioSession()
        let audio = SystemAudioManager(session: session)
        audio.deactivateSession()
        XCTAssertEqual(session.calls, [.active(false, .notifyOthersOnDeactivation)])
        XCTAssertFalse(audio.isKeepaliveRunning)
    }

    func testTheKeyboardAsksAudioItsCaptureStoppedToResume() throws {
        XCTAssertTrue(InterruptedAudio.shouldAskToResume(playingAtStart: true, playingNow: false))
        XCTAssertFalse(InterruptedAudio.shouldAskToResume(playingAtStart: true, playingNow: true), "audio that mixed kept playing")
        XCTAssertFalse(InterruptedAudio.shouldAskToResume(playingAtStart: false, playingNow: false), "nothing was playing")

        let session = FakeAudioSession()
        try InterruptedAudio.askToResume(session)
        XCTAssertEqual(session.calls, [
            .category(.playback, .default, []),
            .active(true, []),
            .active(false, .notifyOthersOnDeactivation),
        ])
    }
}


private final class DetailLog: @unchecked Sendable {
    private let lock = NSLock()
    private var stored: [String] = []

    func append(_ value: String) { lock.withLock { stored.append(value) } }
    var values: [String] { lock.withLock { stored } }
}
