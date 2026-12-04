// The keyboard's delivery and routing follow hex's HEXKeyboard/KeyboardViewController.swift
// (https://github.com/anomalyco/hex, MIT, Copyright (c) 2026 Christopher Langton, @ d482f61;
// see ios/LICENSE-hex): Full Access reports, the bridge poll, inserting the app's result, a
// held dictation or an offered one, the warm-session commands and the cold-start URL. The
// view is SPEXT's own (`KeyboardView`). Work package 3: the mode button, Undo correction,
// which recognizer runs here (`RecognitionPlanner`), closing the shared databases on hide, and a
// simulator-only auto dictation (`simulator-autodictate`). Work package 4: translation modes
// and text translation, continuations (`KeyboardExtras`), and Undo correction queued for the
// app to learn from.

import AVFAudio
import SpextCore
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
    /// The last corrected dictation, while Undo correction can still put its original back.
    private var lastCorrection: LastCorrection?
    private lazy var extras = KeyboardExtras(controller: self, model: model)
    private var lastDocument: UUID?

    struct LastCorrection {
        let inserted: String
        let original: String
        let entryID: String?
        /// The inserted text is a translation (Undo puts the original language back; nothing is learned).
        let translated: Bool
        let document: UUID?
        let at: Date
    }

    /// How long Undo correction stays offered (the desktop's `MAX_AGE`).
    private static let undoWindow: TimeInterval = 120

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
        localDictation.pipeline = { [weak self] in
            DictationPipeline.current(process: .keyboard, networkAllowed: self?.hasFullAccess ?? false) { stage in
                KeyboardProbeLog.shared.write("\(stage) \(KeyboardProbeLog.memory())")
            }
        }
    }

    override func viewWillAppear(_ animated: Bool) {
        super.viewWillAppear(animated)
        isShown = true
        reportFullAccess(force: true)
        updateTraits()
        extras.willAppear()
        lastDocument = textDocumentProxy.documentIdentifier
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
        #if targetEnvironment(simulator)
        autoDictateIfAsked()
        #endif
    }

    #if targetEnvironment(simulator)
    /// Simulator only: `simulator-autodictate` in the App Group (its content: seconds to record)
    /// makes the keyboard press its own microphone key once, for an in-keyboard dictation with
    /// `capture-debug.js` standing in for the microphone (the per-stage memory in docs/m6.md).
    private func autoDictateIfAsked() {
        guard let url = FileManager.default.containerURL(forSecurityApplicationGroupIdentifier: KeyboardBridge.appGroup)?
            .appendingPathComponent("simulator-autodictate"),
            let text = try? String(contentsOf: url, encoding: .utf8) else { return }
        try? FileManager.default.removeItem(at: url)
        let seconds = Double(text.trimmingCharacters(in: .whitespacesAndNewlines)) ?? 5
        KeyboardProbeLog.shared.write("simulator: auto dictation for \(seconds) s, \(KeyboardProbeLog.memory())")
        // Straight to in-keyboard dictation: the simulator can't turn Full Access on, so the
        // key's access check would stop here (and correction stays local, as without it).
        Task { @MainActor [weak self] in
            guard let self else { return }
            let reason = self.inKeyboardReason()
            KeyboardProbeLog.shared.write("simulator: in-keyboard reason \(reason.map { "\($0)" } ?? "none"), full access \(self.hasFullAccess)")
            guard reason == nil else { return }
            // The capture page `prepare` loaded takes the script before the microphone opens.
            self.localDictation.prepare(in: self.view)
            try? await Task.sleep(for: .seconds(2))
            self.localDictation.runSimulatorScript()
            self.localDictation.arm(in: self.view, microphone: self.bridge.microphone, pressedAt: Date().timeIntervalSince1970)
            try? await Task.sleep(for: .seconds(1.5))
            self.localDictation.start(in: self.view, microphone: self.bridge.microphone, pressedAt: nil)
            try? await Task.sleep(for: .seconds(seconds))
            self.finishDictation()
        }
    }
    #endif

    override func viewWillDisappear(_ animated: Bool) {
        super.viewWillDisappear(animated)
        isShown = false
        localDictation.keyboardWillHide()
        bridge.recordKeyboardHidden(at: Date().timeIntervalSince1970)
        pollTimer?.invalidate()
        pollTimer = nil
        clearUndo()
        extras.willDisappear()
        // iOS ends a suspended extension that holds a lock on a file in the App Group.
        SpextStores.shared.closeAll()
    }

    override func didReceiveMemoryWarning() {
        super.didReceiveMemoryWarning()
        localDictation.handleMemoryWarning()
    }

    override func textDidChange(_ textInput: UITextInput?) {
        super.textDidChange(textInput)
        updateTraits()
        model.refreshAutoShift()
        if textDocumentProxy.documentIdentifier != lastDocument {
            lastDocument = textDocumentProxy.documentIdentifier
            extras.reset()
        }
    }

    // MARK: - Model wiring

    private func wireModel() {
        model.onInsert = { [weak self] text in
            self?.clearUndo()
            self?.textDocumentProxy.insertText(text)
            self?.extras.typed()
        }
        model.onDeleteBackward = { [weak self] in
            self?.clearUndo()
            self?.textDocumentProxy.deleteBackward()
            self?.extras.deleted()
        }
        model.onToggleMode = { [weak self] in self?.extras.toggleMode() }
        model.onSelectMode = { [weak self] id in self?.extras.selectMode(id) }
        model.onTranslate = { [weak self] in
            self?.clearUndo()
            self?.extras.translate()
        }
        model.onAcceptContinuation = { [weak self] in
            self?.clearUndo()
            self?.extras.acceptContinuation()
        }
        model.onAcceptContinuationWord = { [weak self] in
            self?.clearUndo()
            self?.extras.acceptContinuationWord()
        }
        model.onUndoCorrection = { [weak self] in self?.undoCorrection() }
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
        // Which recognizer would run here (docs/m6.md, work package 3): High accuracy's
        // Qwen3-ASR only fits the app; SenseVoice needs room next to the capture.
        let context = recognitionContext()
        if RecognitionPlanner.keyboardHandsToApp(context) { return .speechModel }
        let headroom = Double(KeyboardLocalDictation.startHeadroomNeeded) / 1_048_576
        if !RecognitionPlanner.keyboardHasMemory(context, captureHeadroomMB: headroom) { return .memory }
        return KeyboardSelfDictation().handoffReason(
            hasMemoryToStart: localDictation.hasMemoryToStart,
            includeRecentHandoff: false
        )
    }

    private func microphoneTouchDown() {
        let now = Date().timeIntervalSince1970
        microphonePressedAt = now
        extras.reset()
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

    private func recognitionContext() -> RecognitionContext {
        let settings = SpextSettings()
        return RecognitionContext(
            process: .keyboard,
            choice: settings.recognizer,
            highAccuracy: settings.highAccuracy,
            installed: ModelStore.shared()?.installed ?? [],
            availableMB: ProcessMemory.availableMB(),
            onlineReady: settings.onlineASR.isEnabled,
            networkAllowed: hasFullAccess,
            appleSpeechAvailable: AppleSpeechRecognizer.isAvailableHere
        )
    }

    // MARK: - Undo correction

    private func clearUndo() {
        lastCorrection = nil
        if model.undoAvailable { model.undoAvailable = false }
        if model.undoRestoresOriginal { model.undoRestoresOriginal = false }
    }

    /// Puts the original (the rule layer's text) back in place of the corrected text just
    /// inserted, with spext-core's plan (backspaces, then what to insert), and records it in
    /// history as the desktop's Paste original does.
    private func undoCorrection() {
        guard let last = lastCorrection, Date().timeIntervalSince(last.at) < Self.undoWindow,
              last.document == textDocumentProxy.documentIdentifier,
              let plan = undoPlan(pasted: last.inserted, original: last.original, trailingSpace: false) else {
            clearUndo()
            return
        }
        for _ in 0..<plan.backspaces { textDocumentProxy.deleteBackward() }
        if let insert = plan.insert { textDocumentProxy.insertText(insert) }
        clearUndo()
        if let entryID = last.entryID {
            let original = last.original.trimmingCharacters(in: .whitespaces)
            let learn = !last.translated
            Task.detached(priority: .utility) {
                try? SpextStores.shared.historyStoring?.recordUndo(id: entryID, original: original)
                // A rejection of the LLM's change: the app learns from it (jieba stays out of the keyboard).
                if learn { LearningQueue().enqueue(entryID) }
                SpextStores.shared.closeAll()
            }
        }
    }

    private func refreshUndo() {
        guard let last = lastCorrection else { return }
        let valid = Date().timeIntervalSince(last.at) < Self.undoWindow && last.document == textDocumentProxy.documentIdentifier
        if !valid { clearUndo() } else if !model.undoAvailable { model.undoAvailable = true }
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
        refreshUndo()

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
        insertDictation(transcript, resultID: resultID, original: snapshot.original, entryID: snapshot.entryID, note: snapshot.note)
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

    private func insertDictation(_ transcript: String, resultID: String, original: String? = nil, entryID: String? = nil, note: String? = nil) {
        let before = textDocumentProxy.documentContextBeforeInput
        let insertion = DictationInsertion.text(for: transcript, before: before)
        textDocumentProxy.insertText(insertion)
        clearUndo()
        if let original, !original.isEmpty, original != transcript {
            lastCorrection = LastCorrection(
                inserted: insertion,
                original: DictationInsertion.text(for: original, before: before),
                entryID: entryID,
                translated: note == "translated",
                document: textDocumentProxy.documentIdentifier,
                at: Date()
            )
            model.undoAvailable = true
            model.undoRestoresOriginal = note == "translated"
        }
        if note == "translation_failed" {
            extras.showStatus(String(localized: "keyboard.translation.failed", bundle: .spext))
        }
        bridge.lastInsertedResultID = resultID
        if !transcript.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty {
            bridge.recordSuccessfulDictation()
        }
        model.refreshAutoShift()
        if !transcript.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty { extras.dictated() }
    }
}
