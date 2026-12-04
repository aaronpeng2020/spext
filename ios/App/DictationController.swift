// Derived from hex (https://github.com/anomalyco/hex, MIT, Copyright (c) 2026 Christopher Langton),
// ios/HEXMobile/DictationController.swift @ d482f61. See ios/LICENSE-hex.
// SPEXT: the warm session, cold-start handoff, keyboard commands, snapshot heartbeat, audio
// interruptions and system intents are hex's; speech-model downloads, languages, styles,
// cleanup, translation, formatting, typing logs and snapshot fixtures are removed, and
// transcription goes through `DictationPipeline` (recognize → correct → history). Work package 3:
// the keyboard's result carries the original and the history entry (Undo correction), and work
// package 4's translation note.
// "TestFlight build N" in comments is one of hex's builds.
import AVFAudio
import Foundation
import Observation
import SwiftUI
import UIKit

@MainActor
@Observable
final class DictationController {
    static let shared: DictationController = {
        let autoPrepare = ProcessInfo.processInfo.environment["XCTestConfigurationFilePath"] == nil
        #if DEBUG && targetEnvironment(simulator)
        if SimulatedAudioManager.isRequested {
            return DictationController(audio: SimulatedAudioManager(), autoPrepareOnInit: autoPrepare)
        }
        #endif
        return DictationController(autoPrepareOnInit: autoPrepare)
    }()

    private static let minCaptureDuration: TimeInterval = 0.30
    private static let maxCaptureDuration: TimeInterval = 60.0
    private static let resultDeliveryTTL: TimeInterval = 30.0

    enum Phase: Equatable {
        case modelRequired
        case preparingModel
        case ready
        case requestingPermission
        case recording
        case transcribing
        case failed(String)

        var isBusy: Bool {
            switch self {
            case .preparingModel, .requestingPermission, .transcribing:
                true
            default:
                false
            }
        }

        /// Recording and transcribing keep the screen on, so the iPhone doesn't dim and lock
        /// while you talk or wait for the text.
        var keepsScreenAwake: Bool {
            self == .recording || self == .transcribing
        }
    }

    struct PendingKeyboardHandoff {
        let jobID: String?
        let requestedAt: TimeInterval
    }

    /// The recognize → correct → history steps, read for each dictation so Settings' choices apply.
    let pipeline: () -> DictationPipeline
    let audio: any AudioManaging
    let keyboardBridge: KeyboardBridge
    private let fileManager: FileManager
    let now: () -> TimeInterval
    private let liveActivity = LiveActivityCoordinator()

    private var jobGeneration: UInt64 = 0
    var modelPrepGeneration: UInt64 = 0
    private var meterTask: Task<Void, Never>?
    private var transcriptionTask: Task<Void, Never>?
    private var keyboardSessionTask: Task<Void, Never>?

    private var lastKeyboardCommandID: String?
    private var lastHandledLaunchJobID: String?
    private(set) var modelState: ModelState = .required
    private(set) var capture: Capture = .idle
    private(set) var warmSession: Session = .cold
    private var keyboardResult: KeyboardResult?
    private var keyboardMessage: TimedMessage?
    var pendingHandoff: PendingKeyboardHandoff?
    @ObservationIgnored private var keepaliveBackoff = KeepaliveBackoff()

    /// Derived from `capture` and `modelState`, so `.recording` without an
    /// `ActiveCaptureSession` is unrepresentable.
    var phase: Phase {
        switch capture {
        case .opening:
            return .requestingPermission
        case .recording:
            return .recording
        case .transcribing:
            return .transcribing
        case .failed(let message, _):
            return .failed(message.text)
        case .idle:
            switch modelState {
            case .required:
                return .modelRequired
            case .preparing:
                return .preparingModel
            case .ready:
                return .ready
            case .failed(let message):
                return .failed(message.text)
            }
        }
    }

    var isModelReady = false
    var transcript = ""
    @ObservationIgnored var audioLevel: Float = 0
    @ObservationIgnored var loudnessDB: Float = -120
    @ObservationIgnored private var rawRecordingDuration: TimeInterval = 0
    private(set) var recordingWholeSeconds: Int = 0
    var recordingDuration: TimeInterval {
        get { rawRecordingDuration }
        set {
            rawRecordingDuration = newValue
            let whole = max(0, Int(newValue))
            if recordingWholeSeconds != whole {
                recordingWholeSeconds = whole
            }
        }
    }
    var copied = false
    var keyboardSessionEnabled: Bool { warmSession.isWarm }
    @ObservationIgnored private var rawKeyboardSessionRemaining: TimeInterval = 0
    private(set) var keyboardSessionDisplayRemaining = "0:00"
    var keyboardSessionRemaining: TimeInterval { rawKeyboardSessionRemaining }
    @ObservationIgnored private var lastPublishedSnapshotSignature: String?
    @ObservationIgnored private var lastPublishedSnapshotAt: TimeInterval = -100
    var warmDuration: WarmSessionDuration
    private(set) var microphone: MicrophoneChoice
    private(set) var handoffNotice: String?
    /// What the last dictation's recognizer was called, for Home.
    private(set) var engineName = ""

    init(
        audio: (any AudioManaging)? = nil,
        keyboardBridge: KeyboardBridge? = nil,
        pipeline: (() -> DictationPipeline)? = nil,
        fileManager: FileManager = .default,
        now: @escaping () -> TimeInterval = { Date().timeIntervalSince1970 },
        autoPrepareOnInit: Bool = true
    ) {
        let resolvedBridge = keyboardBridge ?? KeyboardBridge()
        self.audio = audio ?? SystemAudioManager()
        self.keyboardBridge = resolvedBridge
        self.pipeline = pipeline ?? { DictationPipeline.current() }
        self.fileManager = fileManager
        self.now = now
        resolvedBridge.reviewWarmDurationForKeyboardDictation()
        self.warmDuration = resolvedBridge.warmDuration
        self.microphone = resolvedBridge.microphone
        resolvedBridge.publish(.offline)

        wireAudioCallbacks()
        wireSystemIntentBus()
        if autoPrepareOnInit {
            // At launch no dictation is running, so any Live Activity is left over.
            liveActivity.endImmediately()
            prepareModel()
        }
    }

    /// Gets the recognizer ready (permission, model), as hex's model preparation did.
    func prepareModel() {
        modelPrepGeneration &+= 1
        let generation = modelPrepGeneration
        transition(model: .preparing)
        let recognizer = pipeline().recognizer
        Task {
            do {
                try await recognizer.prepare()
                guard self.modelPrepGeneration == generation else { return }
                self.isModelReady = true
                self.engineName = recognizer.engineName
                self.keyboardBridge.setModelInstalled(true)
                self.transition(model: .ready)
                self.fulfillPendingHandoffOrPrepare()
            } catch {
                guard self.modelPrepGeneration == generation else { return }
                self.isModelReady = false
                self.failModel(UserFacingError.message(for: error, context: .model))
            }
            self.publishKeyboardSnapshot()
        }
    }

    var isRecording: Bool {
        phase == .recording
    }

    var primaryTitle: String {
        switch phase {
        case .modelRequired, .failed:
            String(localized: "home.action.prepare", bundle: .spext)
        case .preparingModel:
            String(localized: "home.action.preparing", bundle: .spext)
        case .ready:
            String(localized: "home.action.start", bundle: .spext)
        case .requestingPermission:
            String(localized: "home.action.checkingMic", bundle: .spext)
        case .recording:
            String(localized: "home.action.finish", bundle: .spext)
        case .transcribing:
            String(localized: "home.action.transcribing", bundle: .spext)
        }
    }

    // MARK: - State Transitions

    func transition(model newState: ModelState) {
        let oldPhase = phase
        modelState = newState
        if case .failed = capture {
            capture = .idle
        }
        didTransitionPhase(from: oldPhase)
    }

    func failModel(_ message: String) {
        transition(model: .failed(TimedMessage(text: message, at: now())))
    }

    func transition(capture newCapture: Capture) {
        let oldPhase = phase
        capture = newCapture
        didTransitionPhase(from: oldPhase)
    }

    func setWarmSession(_ newSession: Session, remaining explicitRemaining: TimeInterval? = nil) {
        warmSession = newSession
        let remaining: TimeInterval
        switch newSession {
        case .cold:
            remaining = 0
        case .warm(let expiresAt, _):
            remaining = explicitRemaining ?? max(0, expiresAt - now())
        }
        updateWarmSessionRemaining(remaining)
    }

    private func updateWarmSessionRemaining(_ remaining: TimeInterval) {
        rawKeyboardSessionRemaining = remaining
        let whole = max(0, Int(remaining.rounded(.up)))
        let formatted = String(format: "%d:%02d", whole / 60, whole % 60)
        if keyboardSessionDisplayRemaining != formatted {
            keyboardSessionDisplayRemaining = formatted
        }
    }

    private func setKeyboardMessage(_ text: String?) {
        keyboardMessage = text.map { TimedMessage(text: $0, at: now()) }
    }

    private func didTransitionPhase(from oldValue: Phase) {
        let newValue = phase
        guard newValue.keepsScreenAwake != oldValue.keepsScreenAwake else { return }
        // Only applies while the app is in front; nothing else in the app sets it, so ending a
        // dictation hands the screen back to Auto-Lock.
        keepScreenAwake(newValue.keepsScreenAwake)
    }

    /// Auto-Lock off while recording or transcribing; tests watch it here.
    var keepScreenAwake: (Bool) -> Void = { UIApplication.shared.isIdleTimerDisabled = $0 }

    // MARK: - Settings

    func setWarmDuration(_ duration: WarmSessionDuration) {
        warmDuration = duration
        keyboardBridge.warmDuration = duration

        if warmSession.isWarm {
            if let seconds = duration.seconds {
                setWarmSession(warmSession.refreshing(expiresAt: now() + seconds), remaining: seconds)
                publishKeyboardSnapshot()
            } else if phase == .ready {
                endWarmSession()
            }
        }
    }

    /// Used by the settings segmented control: picking a duration warms immediately; picking Off ends it.
    func selectWarmDuration(_ duration: WarmSessionDuration) {
        setWarmDuration(duration)
        if duration == .off {
            if keyboardSessionEnabled {
                endWarmSession()
            } else {
                endStaleLiveActivities()
            }
        } else if !keyboardSessionEnabled {
            requestWarmSession()
        }
    }

    /// The next dictation records from the new choice's input; the warm keepalive stays on
    /// the iPhone's microphone whatever the choice.
    func setMicrophone(_ choice: MicrophoneChoice) {
        guard microphone != choice else { return }
        microphone = choice
        keyboardBridge.microphone = choice
    }

    // MARK: - Standalone & System Actions

    /// Home's button sets the model up (Set up) rather than dictating: no model yet, or a
    /// failure that left none ready. A microphone or transcription failure with the model
    /// still ready dictates again, as home's Ready says it can.
    var primaryActionPreparesModel: Bool {
        switch phase {
        case .modelRequired: true
        case .failed: !isModelReady
        default: false
        }
    }

    func performPrimaryAction() {
        if primaryActionPreparesModel {
            prepareModel()
            return
        }
        switch phase {
        case .ready, .failed:
            startRecording(copyToPasteboard: false)
        case .recording:
            finishRecording()
        case .modelRequired, .preparingModel, .requestingPermission, .transcribing:
            break
        }
    }

    func cancelCurrentJob() {
        jobGeneration &+= 1
        transcriptionTask?.cancel()
        transcriptionTask = nil
        liveActivity.endImmediately()

        let hadKeyboardJob = capture.keyboardJobID != nil
        if case .recording(let session) = capture {
            stopMetering()
            session.capture.stop()
            try? fileManager.removeItem(at: session.capture.url)
        }

        if hadKeyboardJob {
            setKeyboardMessage(nil)
        }
        audioLevel = 0
        loudnessDB = -120
        recordingDuration = 0
        switch capture {
        case .opening, .recording, .transcribing:
            transition(capture: .idle)
        case .idle, .failed:
            break
        }
        restoreAudioAfterCapture()
        publishKeyboardSnapshot()
    }

    func clearTranscript() {
        transcript = ""
        copied = false
    }

    func copyTranscript() {
        guard !transcript.isEmpty else { return }
        UIPasteboard.general.string = transcript
        copied = true
    }

    func toggleWarmSession() {
        if keyboardSessionEnabled {
            endWarmSession()
        } else {
            if warmDuration == .off {
                setWarmDuration(.fifteenMinutes)
            }
            requestWarmSession()
        }
    }

    func endWarmSession(message: String? = nil) {
        keyboardSessionTask?.cancel()
        keyboardSessionTask = nil
        pendingHandoff = nil

        // Cancel an unaccepted in-progress recording, but preserve any already-accepted transcription!
        if case .recording(let session) = capture {
            jobGeneration &+= 1
            transition(capture: .idle)
            stopMetering()
            session.capture.stop()
            try? fileManager.removeItem(at: session.capture.url)
            audioLevel = 0
            loudnessDB = -120
            recordingDuration = 0
            liveActivity.endImmediately()
        }

        setWarmSession(.cold)
        setKeyboardMessage(message)

        if !capture.isRecording {
            audio.deactivateSession()
        }
        endStaleLiveActivities()

        publishKeyboardSnapshot()
        // An accepted transcription the keyboard waits on keeps its heartbeat.
        if keyboardJobInFlight {
            startKeyboardSessionLoop()
        }
    }

    /// Ends Live Activities no dictation owns, such as one a suspended or killed process left.
    func endStaleLiveActivities() {
        guard !capture.isBusy else { return }
        liveActivity.endImmediately()
    }

    // MARK: - Keyboard Launch

    func handleKeyboardLaunch(_ request: KeyboardLaunchRequest) {
        if request.opensPage {
            return
        }
        // Whatever made the keyboard open the app, it isn't dictating by itself: the warm default is back.
        keyboardBridge.noteKeyboardOpenedApp()
        warmDuration = keyboardBridge.warmDuration
        handoffNotice = nil

        let currentTime = now()
        if request.isHandoffExpired(at: currentTime) {
            handoffNotice = String(localized: "home.handoff.timedOut", bundle: .spext)
            pendingHandoff = PendingKeyboardHandoff(jobID: nil, requestedAt: currentTime)
            fulfillPendingHandoffOrPrepare()
            return
        }

        switch request {
        case .setup, .home:
            break

        case .startSession:
            pendingHandoff = PendingKeyboardHandoff(jobID: nil, requestedAt: currentTime)
            fulfillPendingHandoffOrPrepare()

        case .startRecording(let jobID, _):
            guard !jobID.isEmpty, jobID != lastHandledLaunchJobID else { return }
            lastHandledLaunchJobID = jobID
            pendingHandoff = PendingKeyboardHandoff(jobID: jobID, requestedAt: currentTime)
            fulfillPendingHandoffOrPrepare()
        }
    }

    private func fulfillPendingHandoffOrPrepare() {
        guard let handoff = pendingHandoff else { return }

        if now() - handoff.requestedAt > KeyboardLaunchRequest.handoffWindow {
            handoffNotice = String(localized: "home.handoff.timedOut", bundle: .spext)
            pendingHandoff = PendingKeyboardHandoff(jobID: nil, requestedAt: now())
        }

        switch phase {
        case .modelRequired, .failed:
            prepareModel()
        case .ready:
            activateWarmSessionAndRunHandoff()
        case .preparingModel, .requestingPermission, .recording, .transcribing:
            break
        }
    }

    private func requestWarmSession() {
        pendingHandoff = PendingKeyboardHandoff(jobID: nil, requestedAt: now())
        fulfillPendingHandoffOrPrepare()
    }

    func activateWarmSessionAndRunHandoff() {
        guard phase == .ready else { return }
        let handoff = pendingHandoff
        pendingHandoff = nil

        // If a one-shot recording was requested (`warmDuration == .off` and a jobID is present),
        // go straight into recording and release the mic as soon as capture finishes.
        if warmDuration == .off, let jobID = handoff?.jobID {
            let expired = handoff.map { now() - $0.requestedAt > KeyboardLaunchRequest.handoffWindow } ?? false
            if !expired {
                startRecording(keyboardJobID: jobID, copyToPasteboard: false)
                // The keyboard finishes what it handed off: without the loop its Done and
                // Cancel went unread and the recording ran to its 60 s limit.
                startKeyboardSessionLoop()
            } else {
                handoffNotice = String(localized: "home.handoff.timedOut", bundle: .spext)
            }
            return
        }

        if warmSession.isWarm, audio.isKeepaliveRunning {
            refreshWarmExpiry()
            if let jobID = handoff?.jobID {
                let expired = handoff.map { now() - $0.requestedAt > KeyboardLaunchRequest.handoffWindow } ?? false
                if !expired {
                    startRecording(keyboardJobID: jobID, copyToPasteboard: false)
                    return
                } else {
                    handoffNotice = String(localized: "home.handoff.timedOut", bundle: .spext)
                }
            }
            return
        }

        jobGeneration &+= 1
        let requestGen = jobGeneration
        transition(capture: .opening(generation: requestGen, keyboardJobID: nil))
        setKeyboardMessage(nil)

        Task {
            let granted = await audio.requestPermission()
            guard self.jobGeneration == requestGen else { return }
            guard granted else {
                transition(capture: .failed(
                    message: TimedMessage(
                        text: String(localized: "home.mic.denied", bundle: .spext),
                        at: now()
                    ),
                    retryableWithModelReady: false
                ))
                publishKeyboardSnapshot()
                return
            }

            // If we also have a fresh recording job, begin capture directly so we don't bounce keepalive -> recorder!
            if let jobID = handoff?.jobID,
               let requestedAt = handoff?.requestedAt,
               self.now() - requestedAt <= KeyboardLaunchRequest.handoffWindow {
                self.enableWarmSessionBookkeeping()
                self.transition(capture: .idle)
                self.startKeyboardSessionLoop()
                self.startRecording(keyboardJobID: jobID, copyToPasteboard: false)
                return
            }

            if let jobID = handoff?.jobID, !jobID.isEmpty {
                self.handoffNotice = String(localized: "home.handoff.timedOut", bundle: .spext)
            }

            do {
                try audio.startKeepalive()
                enableWarmSessionBookkeeping(preservingInterruptionSuspension: false)
                transition(capture: .idle)
                startKeyboardSessionLoop()
                publishKeyboardSnapshot()
            } catch {
                audio.deactivateSession()
                transition(capture: .failed(
                    message: TimedMessage(
                        text: UserFacingError.message(for: error, context: .microphone),
                        at: now()
                    ),
                    retryableWithModelReady: false
                ))
                publishKeyboardSnapshot()
            }
        }
    }

    private func enableWarmSessionBookkeeping(preservingInterruptionSuspension: Bool = true) {
        let seconds = warmDuration.seconds ?? (15 * 60)
        let suspended = preservingInterruptionSuspension && warmSession.isSuspendedOnInterruption
        setWarmSession(.warm(expiresAt: now() + seconds, suspendedOnInterruption: suspended), remaining: seconds)
    }

    private func refreshWarmExpiry() {
        guard warmSession.isWarm, let seconds = warmDuration.seconds else { return }
        setWarmSession(warmSession.refreshing(expiresAt: now() + seconds), remaining: seconds)
    }

    // MARK: - Capture & Generation-Scoped Transcription

    func startRecording(
        keyboardJobID: String? = nil,
        copyToPasteboard: Bool = false
    ) {
        guard !capture.isRecording else { return }
        if let keyboardJobID, keyboardJobID == capture.keyboardJobID {
            return
        }
        if keyboardJobID != nil {
            setKeyboardMessage(nil)
        }

        // Bumping generation invalidates any stale winding-down transcription task so it can never
        // overwrite our new capture's phase, job state, or temporary WAV file.
        jobGeneration &+= 1
        let captureGeneration = jobGeneration
        transcriptionTask?.cancel()
        transcriptionTask = nil
        // A failed re-preparation left the previously loaded model ready; starting a dictation
        // with it dismisses that stale failure so finishing returns to `.ready`.
        if isModelReady, case .failed = modelState {
            modelState = .ready
        }
        transition(capture: .opening(generation: captureGeneration, keyboardJobID: keyboardJobID))
        copied = false

        Task {
            let granted = await audio.requestPermission()
            guard self.jobGeneration == captureGeneration else { return }
            guard granted else {
                let message = String(localized: "home.mic.denied", bundle: .spext)
                setKeyboardMessage(keyboardJobID != nil ? message : nil)
                transition(capture: .failed(
                    message: TimedMessage(text: message, at: now()),
                    retryableWithModelReady: false
                ))
                publishKeyboardSnapshot()
                return
            }

            let captureURL = fileManager.temporaryDirectory
                .appendingPathComponent("spext-dictation-\(captureGeneration)-\(UUID().uuidString)")
                .appendingPathExtension("wav")

            do {
                let activeAudio = try audio.beginCapture(
                    at: captureURL,
                    maxDuration: Self.maxCaptureDuration,
                    microphone: microphone
                )
                guard self.jobGeneration == captureGeneration else {
                    activeAudio.stop()
                    try? fileManager.removeItem(at: captureURL)
                    return
                }

                let startedAt = now()
                let session = ActiveCaptureSession(
                    generation: captureGeneration,
                    capture: activeAudio,
                    startedAt: startedAt,
                    keyboardJobID: keyboardJobID,
                    copyToPasteboard: copyToPasteboard
                )
                if warmSession.isSuspendedOnInterruption {
                    setWarmSession(warmSession.clearingInterruption())
                }
                refreshWarmExpiry()
                audioLevel = 0
                loudnessDB = -120
                recordingDuration = 0
                transition(capture: .recording(session))
                // Only the Action Button, Control Center, and Siri (the dictations that copy)
                // get a Live Activity: the keyboard and the app show their own recording UI.
                if copyToPasteboard {
                    liveActivity.startRecording(startedAt: Date(timeIntervalSince1970: startedAt))
                }
                startMetering(for: captureGeneration)
                publishKeyboardSnapshot()
            } catch {
                try? fileManager.removeItem(at: captureURL)
                let message = UserFacingError.message(for: error, context: .microphone)
                setKeyboardMessage(keyboardJobID != nil ? message : nil)
                transition(capture: .failed(
                    message: TimedMessage(text: message, at: now()),
                    retryableWithModelReady: isModelReady
                ))
                restoreAudioAfterCapture()
                publishKeyboardSnapshot()
            }
        }
    }

    func finishRecording() {
        guard case .recording(let session) = capture else { return }

        stopMetering()
        let finalDuration = max(recordingDuration, session.capture.currentTime)
        session.capture.stop()
        audioLevel = 0
        loudnessDB = -120

        let captureURL = session.capture.url
        let captureGeneration = session.generation
        let keyboardJobID = session.keyboardJobID

        guard finalDuration >= Self.minCaptureDuration else {
            try? fileManager.removeItem(at: captureURL)
            recordingDuration = 0
            setKeyboardMessage(nil)
            transition(capture: .idle)
            liveActivity.endImmediately()
            restoreAudioAfterCapture()
            publishKeyboardSnapshot()
                return
        }

        transition(capture: .transcribing(generation: captureGeneration, keyboardJobID: keyboardJobID))
        liveActivity.markTranscribing(startedAt: Date(timeIntervalSince1970: session.startedAt))
        restoreAudioAfterCapture()
        publishKeyboardSnapshot()

        let pipeline = pipeline()
        // A keyboard's dictation finishes with the app in the background, and in One shot nothing
        // keeps the app running once the microphone closes: iOS would suspend it mid-transcription
        // and the text would never reach the keyboard.
        let backgroundTime = keyboardJobID != nil ? BackgroundTime("Keyboard dictation") : nil

        transcriptionTask?.cancel()
        transcriptionTask = Task { [weak self] in
            defer {
                try? FileManager.default.removeItem(at: captureURL)
                backgroundTime?.end()
            }
            do {
                let outcome = try await pipeline.run(
                    captureURL,
                    seconds: finalDuration,
                    source: keyboardJobID != nil ? .keyboard : .app
                )
                guard let self, self.jobGeneration == captureGeneration, !Task.isCancelled else {
                    return
                }
                let formatted = outcome.text
                self.engineName = outcome.engine
                self.recordingDuration = 0
                self.transcript = formatted
                if keyboardJobID == nil && !formatted.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty {
                    self.keyboardBridge.recordSuccessfulDictation()
                }
                if session.copyToPasteboard && !formatted.isEmpty {
                    UIPasteboard.general.string = formatted
                    self.copied = true
                    self.liveActivity.finishCopied()
                } else {
                    self.liveActivity.endImmediately()
                }

                if keyboardJobID != nil {
                    self.keyboardResult = KeyboardResult(
                        id: UUID().uuidString,
                        transcript: formatted,
                        expiresAt: self.now() + Self.resultDeliveryTTL,
                        original: outcome.canUndoCorrection ? outcome.original : nil,
                        entryID: outcome.entryID,
                        note: outcome.note
                    )
                    self.setKeyboardMessage(nil)
                }
                self.refreshWarmExpiry()
                self.transition(capture: .idle)
                self.publishKeyboardSnapshot()
            } catch {
                guard !Task.isCancelled, let self, self.jobGeneration == captureGeneration else {
                    return
                }
                self.recordingDuration = 0
                self.liveActivity.endImmediately()
                // Nothing was said: end quietly, as a capture too short to hold a word does.
                if EmptyCapture.endsQuietly(error) {
                    self.setKeyboardMessage(nil)
                    self.refreshWarmExpiry()
                    self.transition(capture: .idle)
                    self.publishKeyboardSnapshot()
                    return
                }
                let message = UserFacingError.message(for: error, context: .transcription)
                self.setKeyboardMessage(keyboardJobID != nil ? message : nil)
                self.transition(capture: .failed(
                    message: TimedMessage(text: message, at: self.now()),
                    retryableWithModelReady: self.isModelReady
                ))
                self.publishKeyboardSnapshot()
            }
        }
    }

    private func restoreAudioAfterCapture() {
        guard case .warm(let expiresAt, let suspended) = warmSession,
              let seconds = warmDuration.seconds, seconds > 0,
              expiresAt - now() > 0 else {
            setWarmSession(.cold)
            audio.deactivateSession()
            return
        }
        // Leave an interruption-suspended warm session alone until `.interruptionEnded`
        // arrives: reactivating the audio session during a phone call fails and would
        // destroy the warm session before the resume guard ever runs.
        if suspended {
            audio.stopKeepalive()
            return
        }
        do {
            try audio.startKeepalive()
        } catch {
            setWarmSession(.cold)
            setKeyboardMessage(UserFacingError.message(for: error, context: .microphone))
            audio.deactivateSession()
        }
    }

    private func startMetering(for generation: UInt64) {
        stopMetering()
        meterTask = Task { [weak self] in
            while !Task.isCancelled {
                guard let self,
                      case .recording(let session) = self.capture,
                      session.generation == generation else {
                    break
                }

                // Recorder readiness is a sample, not the capture's lifetime. A transient
                // false must not strand the app meter and keyboard heartbeat until Stop.
                // Completion/interruption callbacks and explicit Stop own capture teardown.
                guard session.capture.isRecording else {
                    try? await Task.sleep(for: .milliseconds(33))
                    continue
                }

                let db = session.capture.averagePowerDB()
                self.loudnessDB = db
                self.audioLevel = max(0, min(1, (db + 48) / 48))
                self.recordingDuration = session.capture.currentTime
                self.publishKeyboardSnapshot(minInterval: 0.10)

                if self.recordingDuration >= Self.maxCaptureDuration - 0.25 {
                    self.finishRecording()
                    return
                }

                try? await Task.sleep(for: .milliseconds(33))
            }
        }
    }

    private func stopMetering() {
        meterTask?.cancel()
        meterTask = nil
    }

    // MARK: - Warm Session Loop & Snapshot Truth

    /// A keyboard's dictation is recording or transcribing: the app reads its commands and
    /// heartbeats its snapshot until the text is in, warm session or not (One shot).
    private var keyboardJobInFlight: Bool {
        capture.keyboardJobID != nil
    }

    /// Reads the keyboard's commands and keeps its snapshot's heartbeat fresh, for a warm
    /// session and for any keyboard dictation in flight. The keyboard takes a job whose
    /// heartbeat stops as over (`KeyboardSnapshot.isOrphanedJob`).
    private func startKeyboardSessionLoop() {
        keyboardSessionTask?.cancel()
        keepaliveBackoff.reset()
        keyboardSessionTask = Task { [weak self] in
            while !Task.isCancelled {
                guard let self, self.warmSession.isWarm || self.keyboardJobInFlight else { return }

                // Never expire an in-flight recording or accepted transcription mid-work.
                if case .warm(let expiresAt, let suspended) = self.warmSession, !self.capture.isBusy {
                    let remaining = expiresAt - self.now()
                    if remaining <= 0 {
                        self.endWarmSession()
                        return
                    }
                    self.updateWarmSessionRemaining(remaining)

                    // Verify the keepalive engine is genuinely alive so we never publish a stuck "Ready".
                    if self.audio.isKeepaliveRunning {
                        self.keepaliveBackoff.noteRunning()
                    } else if self.phase == .ready && !suspended,
                              self.keepaliveBackoff.shouldRestart(at: self.now()) {
                        do {
                            try self.audio.startKeepalive()
                        } catch {
                            self.endWarmSession()
                            return
                        }
                    }
                }

                self.consumeKeyboardCommand()
                if !self.capture.isRecording {
                    self.publishKeyboardSnapshot(minInterval: 0.60)
                }
                try? await Task.sleep(for: .milliseconds(100))
            }
        }
    }

    func processPendingKeyboardCommandForTesting() {
        consumeKeyboardCommand()
        publishKeyboardSnapshot()
    }

    func updateRecordingDurationForTesting(_ duration: TimeInterval) {
        recordingDuration = duration
    }

    private func consumeKeyboardCommand() {
        guard let command = keyboardBridge.latestCommand(),
              command.id != lastKeyboardCommandID else { return }
        lastKeyboardCommandID = command.id

        // Ignore stale commands left in UserDefaults from >10s ago.
        guard now() - command.sentAt <= KeyboardLaunchRequest.handoffWindow else { return }

        switch command.kind {
        case .start:
            // A warm session whose microphone failed for the last dictation stays marked failed:
            // the keyboard's next the app key is its Try again. Without this the app ignored every
            // start until it was opened, while the keyboard kept sending them.
            guard phase == .ready || capture.allowsKeyboardRetry, capture.keyboardJobID == nil else { return }
            startRecording(keyboardJobID: command.jobID, copyToPasteboard: false)
        case .stop:
            guard capture.isRecording, capture.keyboardJobID == command.jobID else { return }
            finishRecording()
        case .cancel:
            guard capture.isBusy, capture.keyboardJobID == command.jobID else { return }
            cancelCurrentJob()
        }
    }

    func publishKeyboardSnapshot(minInterval: TimeInterval = 0) {
        let currentTime = now()

        // Past its time to go in by itself the keyboard can still offer it as Paste dictation.
        if let result = keyboardResult, result.isOfferExpired(at: currentTime) {
            keyboardResult = nil
        }

        let state: KeyboardDictationState
        switch capture {
        case .recording(let session):
            // Hardware truth guard: only claim `.recording` while the recorder sample is live.
            state = session.capture.isRecording ? .recording : (warmSession.isWarm ? .ready : .offline)
        case .transcribing:
            state = .transcribing
        case .failed:
            state = .failed
        case .opening:
            state = .offline
        case .idle:
            switch modelState {
            case .ready:
                state = (warmSession.isWarm && audio.isKeepaliveRunning) ? .ready : .offline
            case .failed:
                state = .failed
            case .required, .preparing:
                state = .offline
            }
        }

        let displayedMessage: TimedMessage?
        if let captureFailure = capture.failureMessage {
            displayedMessage = captureFailure
        } else if case .idle = capture, let modelFailure = modelState.failureMessage {
            displayedMessage = modelFailure
        } else {
            displayedMessage = keyboardMessage
        }

        let jobID = capture.keyboardJobID
        let signature = "\(state.rawValue)|\(jobID ?? "")|\(keyboardResult?.id ?? "")|\(displayedMessage?.text ?? "")"
        if minInterval > 0,
           signature == lastPublishedSnapshotSignature,
           currentTime - lastPublishedSnapshotAt < minInterval {
            return
        }
        lastPublishedSnapshotSignature = signature
        lastPublishedSnapshotAt = currentTime

        let effectiveHeartbeat: TimeInterval
        if state == .recording || state == .transcribing || (warmSession.isWarm && audio.isKeepaliveRunning) {
            effectiveHeartbeat = currentTime
        } else {
            effectiveHeartbeat = 0
        }

        keyboardBridge.publish(
            KeyboardSnapshot(
                state: state,
                heartbeat: effectiveHeartbeat,
                expiresAt: warmSession.expiresAt,
                recordingStartedAt: capture.activeSession?.startedAt,
                audioLevel: state == .recording ? audioLevel : 0,
                loudnessDB: state == .recording ? loudnessDB : nil,
                jobID: jobID,
                resultID: keyboardResult?.id,
                resultExpiresAt: keyboardResult?.expiresAt,
                transcript: keyboardResult?.transcript,
                original: keyboardResult?.original,
                entryID: keyboardResult?.entryID,
                note: keyboardResult?.note,
                message: displayedMessage?.text,
                messageAt: displayedMessage?.at
            )
        )
    }

    // MARK: - Audio Interruptions, Route Changes, & System Intents

    private func wireAudioCallbacks() {
        audio.onUnexpectedCaptureEnd = { [weak self] finishedURL, succeeded in
            guard let self,
                  case .recording(let session) = self.capture,
                  session.capture.url == finishedURL else {
                return
            }
            if succeeded {
                self.finishRecording()
            } else {
                self.cancelCurrentJob()
                self.transition(capture: .failed(
                    message: TimedMessage(text: String(localized: "home.recordingStopped", bundle: .spext), at: self.now()),
                    retryableWithModelReady: self.isModelReady
                ))
                self.publishKeyboardSnapshot()
            }
        }

        audio.onSystemEvent = { [weak self] event in
            self?.handleAudioSystemEvent(event)
        }
    }

    private func restartWarmKeepalive() {
        do {
            try audio.startKeepalive()
            publishKeyboardSnapshot()
        } catch {
            endWarmSession()
        }
    }

    func handleAudioSystemEvent(_ event: AudioSystemEvent) {
        switch event {
        case .interruptionBegan:
            setWarmSession(warmSession.suspendingForInterruption())
            if case .recording(let session) = capture {
                // Save spoken audio if >= 300ms; otherwise cancel cleanly so "Listening" never sticks during a call.
                if max(recordingDuration, session.capture.currentTime) >= Self.minCaptureDuration {
                    audio.stopKeepalive()
                    finishRecording()
                } else {
                    cancelCurrentJob()
                    setKeyboardMessage(String(localized: "home.interrupted", bundle: .spext))
                }
            } else if case .opening = capture {
                cancelCurrentJob()
                setKeyboardMessage(String(localized: "home.interrupted", bundle: .spext))
            } else {
                audio.stopKeepalive()
            }
            publishKeyboardSnapshot()

        case .interruptionEnded(let shouldResume):
            guard warmSession.isSuspendedOnInterruption else { return }
            setWarmSession(warmSession.clearingInterruption())
            guard warmSession.isWarm, warmSession.remaining(at: now()) > 0 else {
                endWarmSession()
                return
            }
            switch capture {
            case .opening, .recording:
                publishKeyboardSnapshot()
                return
            case .idle, .transcribing, .failed:
                break
            }
            if shouldResume || UIApplication.shared.applicationState == .active {
                restartWarmKeepalive()
            } else {
                endWarmSession()
            }

        case .routeOldDeviceUnavailable(let lostInput):
            // Only end an active recording when its input device actually went away (not an
            // output-only A2DP disconnect such as AirPods removed while recording on built-in mic).
            if case .recording(let session) = capture {
                guard lostInput else { return }
                if max(recordingDuration, session.capture.currentTime) >= Self.minCaptureDuration {
                    finishRecording()
                } else {
                    cancelCurrentJob()
                }
            } else if warmSession.canRestartKeepalive && phase == .ready {
                restartWarmKeepalive()
            }

        case .routeNewDeviceAvailable:
            // A headset or car that just connected can take the input: the keepalive goes back
            // to the iPhone's microphone, on a fresh engine for the route's format.
            if warmSession.canRestartKeepalive && phase == .ready {
                try? audio.startKeepalive()
                publishKeyboardSnapshot()
            }

        case .mediaServicesReset:
            if case .recording(let session) = capture {
                if max(recordingDuration, session.capture.currentTime) >= Self.minCaptureDuration {
                    finishRecording()
                } else {
                    cancelCurrentJob()
                }
            } else if case .opening = capture {
                cancelCurrentJob()
            } else if warmSession.canRestartKeepalive {
                restartWarmKeepalive()
            }
        }
    }

    private func wireSystemIntentBus() {
        Task { [weak self] in
            await SpextSystemCommandBus.shared.register { [weak self] command in
                guard let self else { return nil }
                return await self.performSystemCommand(command)
            }
        }
    }

    private func performSystemCommand(_ command: SpextSystemCommand) async -> String? {
        switch command {
        case .toggleDictation:
            if phase == .recording {
                finishRecording()
                if let task = transcriptionTask {
                    await task.value
                }
                return transcript
            }
            if phase == .modelRequired || isFailedPhase {
                prepareModel()
            }
            if phase == .preparingModel {
                try? await waitUntilReady(timeoutSeconds: 10)
            }
            guard phase == .ready else { return nil }
            startRecording(copyToPasteboard: true)
            return ""

        case .stopDictation:
            guard phase == .recording else { return transcript }
            finishRecording()
            if let task = transcriptionTask {
                await task.value
            }
            return transcript

        case .cancelDictation:
            cancelCurrentJob()
            return nil

        case .warmSession:
            if !keyboardSessionEnabled {
                if warmDuration == .off {
                    setWarmDuration(.fifteenMinutes)
                }
                requestWarmSession()
            }
            return nil
        }
    }

    private var isFailedPhase: Bool {
        if case .failed = phase { return true }
        return false
    }

    private func waitUntilReady(timeoutSeconds: TimeInterval) async throws {
        let deadline = now() + timeoutSeconds
        while phase == .preparingModel && now() < deadline {
            try await Task.sleep(for: .milliseconds(100))
        }
    }
}

/// Background time from iOS while the app finishes a keyboard's dictation, ended when it's done
/// or when iOS asks for it back.
@MainActor
final class BackgroundTime {
    private var id = UIBackgroundTaskIdentifier.invalid

    init(_ name: String) {
        id = UIApplication.shared.beginBackgroundTask(withName: name) { [weak self] in
            self?.end()
        }
    }

    func end() {
        guard id != .invalid else { return }
        UIApplication.shared.endBackgroundTask(id)
        id = .invalid
    }
}
