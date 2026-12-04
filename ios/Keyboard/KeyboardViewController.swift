// The keyboard's delivery and routing follow hex's HEXKeyboard/KeyboardViewController.swift
// (https://github.com/anomalyco/hex, MIT, Copyright (c) 2026 Christopher Langton, @ d482f61;
// see ios/LICENSE-hex): Full Access reports, the bridge poll, inserting the app's result, a
// held dictation or an offered one, the warm-session commands and the cold-start URL. The
// view is SPEXT's own (`KeyboardView`).

import AVFAudio
import SwiftUI
import UIKit

final class KeyboardViewController: UIInputViewController {
    private let model = KeyboardViewModel()
    private let bridge = KeyboardBridge()
    private let localDictation = KeyboardLocalDictation()
    private var host: UIHostingController<KeyboardView>?
    private var heightConstraint: NSLayoutConstraint?
    private var pollTimer: Timer?
    private var isShown = false
    private var lastFullAccessReport: KeyboardFullAccessReport?
    /// A start sent to the app's warm session, until its snapshot shows that job.
    private var pendingWarmJob: (id: String, sentAt: TimeInterval)?
    /// The touch-down that may have armed in-keyboard dictation.
    private var microphonePressedAt: TimeInterval?
    /// What the candidate bar's paste inserts.
    private var offered: (id: String, text: String, held: Bool)?

    private static let processLaunchedAt = Date().timeIntervalSince1970
    /// How long a warm start may wait for the app before the keyboard gives up on it.
    private static let warmStartPatience: TimeInterval = 4

    // MARK: - Lifecycle

    override func viewDidLoad() {
        super.viewDidLoad()
        reportFullAccess(force: true)
        wireModel()
        let hosting = UIHostingController(rootView: KeyboardView(model: model))
        hosting.view.backgroundColor = .clear
        hosting.sizingOptions = []
        addChild(hosting)
        view.addSubview(hosting.view)
        hosting.view.translatesAutoresizingMaskIntoConstraints = false
        NSLayoutConstraint.activate([
            hosting.view.leadingAnchor.constraint(equalTo: view.leadingAnchor),
            hosting.view.trailingAnchor.constraint(equalTo: view.trailingAnchor),
            hosting.view.topAnchor.constraint(equalTo: view.topAnchor),
            hosting.view.bottomAnchor.constraint(equalTo: view.bottomAnchor),
        ])
        hosting.didMove(toParent: self)
        host = hosting
        let height = view.heightAnchor.constraint(equalToConstant: KeyboardView.totalHeight)
        height.priority = .defaultHigh
        height.isActive = true
        heightConstraint = height
        localDictation.currentDocument = { [weak self] in self?.textDocumentProxy.documentIdentifier }
        localDictation.onPhaseChange = { [weak self] in self?.syncFromBridge() }
    }

    override func viewWillAppear(_ animated: Bool) {
        super.viewWillAppear(animated)
        isShown = true
        reportFullAccess(force: true)
        updateTraits()
        syncFromBridge()
        pollTimer?.invalidate()
        pollTimer = Timer.scheduledTimer(withTimeInterval: 1.0 / 15, repeats: true) { [weak self] _ in
            MainActor.assumeIsolated { self?.syncFromBridge() }
        }
    }

    override func viewDidAppear(_ animated: Bool) {
        super.viewDidAppear(animated)
        bridge.recordKeyboardShown(at: Date().timeIntervalSince1970)
        // After the first frame: load the capture page so the microphone key only waits for
        // the microphone (hex's `prepareLocalDictationIfNeeded`).
        if dictationAccess(now: Date().timeIntervalSince1970), inKeyboardReason() == nil {
            localDictation.prepare(in: view)
        }
    }

    override func viewWillDisappear(_ animated: Bool) {
        super.viewWillDisappear(animated)
        isShown = false
        localDictation.keyboardWillHide()
        bridge.recordKeyboardHidden(at: Date().timeIntervalSince1970)
        pollTimer?.invalidate()
        pollTimer = nil
    }

    override func didReceiveMemoryWarning() {
        super.didReceiveMemoryWarning()
        localDictation.handleMemoryWarning()
    }

    override func textDidChange(_ textInput: UITextInput?) {
        super.textDidChange(textInput)
        updateTraits()
        model.refreshAutoShift()
    }

    // MARK: - Model wiring

    private func wireModel() {
        model.onInsert = { [weak self] text in self?.textDocumentProxy.insertText(text) }
        model.onDeleteBackward = { [weak self] in self?.textDocumentProxy.deleteBackward() }
        model.onGlobe = { [weak self] in self?.advanceToNextInputMode() }
        model.contextBefore = { [weak self] in self?.textDocumentProxy.documentContextBeforeInput }
        model.onMicrophoneTouchDown = { [weak self] in self?.microphoneTouchDown() }
        model.onMicrophone = { [weak self] in self?.microphoneTapped() }
        model.onFinishDictation = { [weak self] in self?.finishDictation() }
        model.onCancelDictation = { [weak self] in self?.cancelDictation() }
        model.onOpenApp = { [weak self] in self?.openApp(.setup) }
        model.onPasteOffered = { [weak self] in self?.pasteOffered() }
    }

    private func updateTraits() {
        model.needsGlobeKey = needsInputModeSwitchKey
        model.autoCapitalize = textDocumentProxy.autocapitalizationType != UITextAutocapitalizationType.none
        model.returnKeyTitle = Self.returnTitle(textDocumentProxy.returnKeyType ?? .default)
    }

    private static func returnTitle(_ type: UIReturnKeyType) -> String {
        switch type {
        case .go, .google, .route, .yahoo: String(localized: "keyboard.return.go", bundle: .spext)
        case .search: String(localized: "keyboard.return.search", bundle: .spext)
        case .send: String(localized: "keyboard.return.send", bundle: .spext)
        case .done: String(localized: "keyboard.return.done", bundle: .spext)
        case .next, .continue: String(localized: "keyboard.return.next", bundle: .spext)
        case .join: String(localized: "keyboard.return.join", bundle: .spext)
        default: String(localized: "keyboard.return", bundle: .spext)
        }
    }

    // MARK: - Full Access

    /// Full Access, which dictation needs (the App Group, the microphone). In the simulator a
    /// live app session stands in for it, as in hex.
    private func dictationAccess(now: TimeInterval) -> Bool {
        #if targetEnvironment(simulator)
        return hasFullAccess || bridge.snapshot().isAvailable(at: now)
        #else
        return hasFullAccess
        #endif
    }

    /// Tells the app what this keyboard sees of Full Access, which only a keyboard can see.
    private func reportFullAccess(force: Bool) {
        let now = Date().timeIntervalSince1970
        let isOn = hasFullAccess
        if let last = lastFullAccessReport, last.isOn == isOn, now - last.at < (force ? 1 : 5) { return }
        let report = KeyboardFullAccessReport(isOn: isOn, at: now, launchedAt: Self.processLaunchedAt)
        lastFullAccessReport = report
        bridge.recordFullAccess(report)
    }

    // MARK: - Routing the microphone key

    /// Why the keyboard can't dictate in its own process right now, nil when it can.
    private func inKeyboardReason() -> KeyboardSelfDictation.Reason? {
        guard KeyboardLocalDictation.isSupported else { return .openedApp }
        if localDictation.isActive { return nil }
        return KeyboardSelfDictation().handoffReason(
            hasMemoryToStart: localDictation.hasMemoryToStart,
            includeRecentHandoff: false
        )
    }

    private func microphoneTouchDown() {
        let now = Date().timeIntervalSince1970
        microphonePressedAt = now
        guard dictationAccess(now: now), !model.stage.isBusy,
              !bridge.snapshot().isAvailable(at: now), inKeyboardReason() == nil else { return }
        localDictation.arm(in: view, microphone: bridge.microphone, pressedAt: now)
    }

    private func microphoneTapped() {
        let now = Date().timeIntervalSince1970
        let pressedAt = microphonePressedAt
        microphonePressedAt = nil
        guard dictationAccess(now: now) else {
            localDictation.discard(reason: "no Full Access")
            model.notice = KeyboardNotice(text: String(localized: "keyboard.notice.fullAccess", bundle: .spext), opensApp: true)
            scheduleNoticeClear()
            return
        }
        model.notice = nil
        if bridge.snapshot().isAvailable(at: now) {
            localDictation.discard(reason: "warm session")
            startWarmDictation(now: now)
            return
        }
        if let reason = inKeyboardReason() {
            localDictation.discard(reason: "handing to the app")
            if reason == .memory {
                model.notice = KeyboardNotice(text: String(localized: "keyboard.notice.memory", bundle: .spext), opensApp: false)
            }
            KeyboardSelfDictation().recordHandedToApp(reason)
            openApp(.startRecording(jobID: UUID().uuidString, requestedAt: now))
            return
        }
        localDictation.start(in: view, microphone: bridge.microphone, pressedAt: pressedAt)
    }

    private func startWarmDictation(now: TimeInterval) {
        let jobID = UUID().uuidString
        pendingWarmJob = (jobID, now)
        bridge.send(.start, jobID: jobID, sentAt: now)
        syncFromBridge()
    }

    private func finishDictation() {
        if localDictation.isActive {
            localDictation.stop()
        } else if let jobID = bridge.snapshot().jobID ?? pendingWarmJob?.id {
            bridge.send(.stop, jobID: jobID)
        }
        syncFromBridge()
    }

    private func cancelDictation() {
        if localDictation.isActive {
            localDictation.cancel()
        } else if let jobID = bridge.snapshot().jobID ?? pendingWarmJob?.id {
            bridge.send(.cancel, jobID: jobID)
        }
        pendingWarmJob = nil
        model.stage = .idle
        syncFromBridge()
    }

    private func openApp(_ request: KeyboardLaunchRequest) {
        if !ContainingAppOpener.open(request.url, from: self) {
            model.notice = KeyboardNotice(text: String(localized: "keyboard.notice.openFailed", bundle: .spext), opensApp: false)
            scheduleNoticeClear()
        }
    }

    private func scheduleNoticeClear() {
        let shown = model.notice
        DispatchQueue.main.asyncAfter(deadline: .now() + 8) { [weak self] in
            guard let self, self.model.notice == shown else { return }
            self.model.notice = nil
        }
    }

    // MARK: - Syncing with the app and in-keyboard dictation

    private func syncFromBridge() {
        let now = Date().timeIntervalSince1970
        reportFullAccess(force: false)
        guard dictationAccess(now: now) else {
            model.stage = .idle
            model.offeredDictation = nil
            return
        }
        localDictation.healIfStalled(now: now)
        let localSnapshot = localDictation.snapshot(now: now)
        let appSnapshot = bridge.snapshot().droppingOrphanedJob(at: now).droppingStaleMessage(at: now)

        // Only while shown: a keyboard iOS starts afresh as you come back from the app syncs
        // before its field is connected, and text inserted then never reaches the field.
        if isShown {
            if let localSnapshot { insertResult(of: localSnapshot, fromKeyboard: true, now: now) }
            insertResult(of: appSnapshot, fromKeyboard: false, now: now)
            insertHeldDictation(now: now)
        }
        refreshOffer(app: appSnapshot, now: now)

        if let localSnapshot {
            model.stage = Self.stage(of: localSnapshot, now: now)
            model.loudnessDB = localSnapshot.effectiveLoudnessDB
        } else if appSnapshot.jobID != nil, appSnapshot.state != .ready, appSnapshot.state != .offline {
            if appSnapshot.jobID == pendingWarmJob?.id { pendingWarmJob = nil }
            model.stage = Self.stage(of: appSnapshot, now: now)
            model.loudnessDB = appSnapshot.effectiveLoudnessDB
        } else if let pending = pendingWarmJob {
            if now - pending.sentAt > Self.warmStartPatience {
                pendingWarmJob = nil
                model.stage = .failed(String(localized: "keyboard.warm.noAnswer", bundle: .spext))
            } else {
                model.stage = .starting
            }
        } else if appSnapshot.state == .failed, let message = appSnapshot.message {
            model.stage = .failed(message)
        } else if case .failed = model.stage, localSnapshot == nil {
            model.stage = .idle
        } else if model.stage.isBusy {
            model.stage = .idle
        }
    }

    private static func stage(of snapshot: KeyboardSnapshot, now: TimeInterval) -> KeyboardDictationStage {
        switch snapshot.state {
        case .starting: .starting
        case .recording: .recording(startedAt: snapshot.recordingStartedAt ?? now)
        case .transcribing: .transcribing
        case .failed: .failed(snapshot.message ?? UserFacingError.Context.transcription.fallback)
        case .ready, .offline: .idle
        }
    }

    private func insertResult(of snapshot: KeyboardSnapshot, fromKeyboard: Bool, now: TimeInterval) {
        guard snapshot.hasDeliverableResult(at: now),
              let resultID = snapshot.resultID,
              let transcript = snapshot.transcript,
              bridge.lastInsertedResultID != resultID else { return }
        insertDictation(transcript, resultID: resultID)
        if fromKeyboard {
            localDictation.markDelivered(resultID: resultID)
            KeyboardSelfDictation().clearHandedToApp()
        }
    }

    /// A dictation the keyboard finished after it hid goes into its own field while fresh.
    private func insertHeldDictation(now: TimeInterval) {
        guard let held = bridge.heldDictation, bridge.lastInsertedResultID != held.id,
              held.delivery(in: textDocumentProxy.documentIdentifier, at: now) == .insert else { return }
        bridge.heldDictation = nil
        insertDictation(held.text, resultID: held.id)
    }

    /// A held dictation for another field or past its moment, else the app's result that
    /// came too late to go in by itself.
    private func refreshOffer(app: KeyboardSnapshot, now: TimeInterval) {
        var offer: (id: String, text: String, held: Bool)?
        if let held = bridge.heldDictation {
            if bridge.lastInsertedResultID == held.id {
                bridge.heldDictation = nil
            } else {
                switch held.delivery(in: textDocumentProxy.documentIdentifier, at: now) {
                case .offer: offer = (held.id, held.text, true)
                case .expired: bridge.heldDictation = nil
                case .insert: break
                }
            }
        }
        if offer == nil, !app.hasDeliverableResult(at: now), app.hasOfferableResult(at: now),
           let id = app.resultID, let text = app.transcript, bridge.lastInsertedResultID != id {
            offer = (id, text, false)
        }
        offered = offer
        if model.offeredDictation != offer?.text { model.offeredDictation = offer?.text }
    }

    private func pasteOffered() {
        guard let offer = offered else { return }
        if offer.held { bridge.heldDictation = nil }
        insertDictation(offer.text, resultID: offer.id)
        offered = nil
        model.offeredDictation = nil
    }

    private func insertDictation(_ transcript: String, resultID: String) {
        let insertion = DictationInsertion.text(for: transcript, before: textDocumentProxy.documentContextBeforeInput)
        textDocumentProxy.insertText(insertion)
        bridge.lastInsertedResultID = resultID
        if !transcript.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty {
            bridge.recordSuccessfulDictation()
        }
        model.refreshAutoShift()
    }
}
