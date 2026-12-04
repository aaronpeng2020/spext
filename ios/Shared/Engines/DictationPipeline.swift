import Foundation
import SpextCore

/// What one dictation became.
nonisolated struct DictationOutcome: Equatable, Sendable {
    /// The text to insert.
    var text: String
    /// The rule layer's text, before the LLM: what Undo correction puts back.
    var original: String
    var heard: String
    var engine: String
    var language: String
    /// The history entry's key, nil when history isn't available.
    var entryID: String?
    /// A translation mode's outcome.
    var translation: TranslationRecordValue?

    /// The LLM changed the text: the keyboard offers Undo correction.
    var canUndoCorrection: Bool { original != text && !original.isEmpty }

    /// What the keyboard says of it: `translated` (Undo reads "Put the original back") or
    /// `translation_failed` (the original went in).
    var note: String? {
        guard let translation else { return nil }
        switch translation.status {
        case VoiceTranslator.translated: return "translated"
        case VoiceTranslator.fallback: return "translation_failed"
        default: return nil
        }
    }
}

/// One recording to text, the same in the app and the keyboard: recognize → correct → keep
/// in history. Empty speech throws a `NoSpeechError` (`EmptyCapture.endsQuietly`).
nonisolated struct DictationPipeline: Sendable {
    /// Posted after a dictation went into history (the app syncs soon after).
    static let didAppend = Notification.Name("ai.spext.ios.history.appended")

    let recognizer: any SpeechRecognizing
    let corrector: any TextCorrecting
    let history: (any HistoryStoring)?
    var mode: SpextMode?

    struct NothingHeard: Error, NoSpeechError {
        var meansNoSpeech: Bool { true }
    }

    init(recognizer: any SpeechRecognizing, corrector: any TextCorrecting, history: (any HistoryStoring)?, mode: SpextMode? = nil) {
        self.recognizer = recognizer
        self.corrector = corrector
        self.history = history
        self.mode = mode
    }

    func run(
        _ audioURL: URL,
        seconds: Double,
        source: DictationSource,
        hints: [String] = []
    ) async throws -> DictationOutcome {
        let heard = try await recognizer.transcribe(audioURL, hints: hints)
        try Task.checkCancellation()
        let corrected = await corrector.correct(heard.text, language: heard.language)
        guard !corrected.text.isEmpty else { throw NothingHeard() }
        let llmUsed = corrected.llmTextUsed
        // History is best effort: a failed write never loses the dictation itself.
        let entryID = try? history?.append(DictationRecord(
            ruleText: corrected.ruleText,
            corrected: llmUsed ? corrected.text : nil,
            prompt: corrected.prompt,
            correctionRequested: corrected.record != nil,
            language: heard.language,
            mode: mode.map(\.isHistoryMode),
            // As the desktop (`translate::correction_record`): a translation isn't a correction.
            correction: corrected.translation?.status == VoiceTranslator.translated ? nil : corrected.record,
            recognition: heard.record,
            translation: corrected.translation
        ))
        if entryID != nil { NotificationCenter.default.post(name: Self.didAppend, object: nil) }
        return DictationOutcome(
            text: corrected.text,
            original: corrected.ruleText,
            heard: heard.text,
            engine: heard.engine,
            language: heard.language,
            entryID: entryID,
            translation: corrected.translation
        )
    }
}

/// Where a dictation was started.
nonisolated enum DictationSource: String, Sendable {
    /// In the app (Home, the Action Button, Control Center).
    case app
    /// The keyboard: in the keyboard's own process, or through the app's warm session.
    case keyboard
}

extension DictationPipeline {
    /// The pipeline Settings chooses now, for this process: the recognizer
    /// (`RecognitionPlanner`), spext-core's correction with the active mode, and history.
    /// `networkAllowed`: false in a keyboard without Full Access.
    static func current(
        settings: SpextSettings = SpextSettings(),
        process: RecognitionContext.Process = .app,
        networkAllowed: Bool = true,
        stores: SpextStores = .shared,
        secrets: any SecretStore = KeychainSecretStore(),
        http: any HTTPClient = URLSessionHTTPClient(),
        onStage: (@Sendable (String) -> Void)? = nil
    ) -> DictationPipeline {
        let modes = ModeStore(defaults: settings.defaults)
        let mode = modes.active
        let models = ModelStore.shared()
        let context = RecognitionContext(
            process: process,
            choice: settings.recognizer,
            highAccuracy: settings.highAccuracy,
            installed: models?.installed ?? [],
            availableMB: process == .keyboard ? ProcessMemory.availableMB() : nil,
            onlineReady: settings.onlineASR.isEnabled,
            networkAllowed: networkAllowed,
            appleSpeechAvailable: AppleSpeechRecognizer.isAvailableHere
        )
        let plan = RecognitionPlanner.plan(context)
        func make(_ engine: RecognitionEngine) -> any SpeechRecognizing {
            switch engine {
            case .local(let kind):
                let model = kind == .qwen3 ? LocalModel.qwen3ASR : LocalModel.senseVoiceSmall
                return LocalRecognizers.shared.recognizer(
                    model: model,
                    url: models?.url(of: model) ?? URL(fileURLWithPath: "/nonexistent"),
                    language: settings.language,
                    keepsModelLoaded: process == .app,
                    onStage: onStage
                )
            case .appleSpeech:
                return AppleSpeechRecognizer(language: settings.language)
            case .placeholder:
                return PlaceholderRecognizer(language: settings.language)
            case .online:
                let words = process == .app ? ((try? stores.lexicon?.hotwords(limit: 30, exclude: [])) ?? []) : []
                return OnlineRecognizer(
                    settings: settings.onlineASR,
                    apiKey: secrets.read(KeychainSecretStore.onlineASRAccount),
                    language: settings.language,
                    words: words,
                    http: http
                )
            }
        }
        let primary = make(plan.primary)
        let recognizer: any SpeechRecognizing = plan.fallback.map { FallbackRecognizer(primary: primary, fallback: make($0)) } ?? primary

        let prompt = modes.prompt(for: mode)
        let corrector = SpextCorrector(
            options: SpextCorrector.Options(
                mode: mode,
                rules: prompt?.prompt ?? "",
                removeFillers: settings.removeFillers,
                endpoint: LLMEndpoint(
                    baseURL: settings.llmBaseURL,
                    model: settings.llmModel,
                    apiKey: secrets.read(KeychainSecretStore.llmAccount)
                ),
                budgetMs: settings.llmTimeoutMs,
                networkAllowed: networkAllowed,
                translationBaseMs: settings.translationBaseMs
            ),
            lexicon: settings.useLexicon ? stores.lexicon : nil,
            lexiconAllowed: {
                guard process == .keyboard else { return true }
                return KeyboardMemoryBudget.fitsLexicon(availableMB: ProcessMemory.availableMB(), dictionaryLoaded: dictionaryLoaded())
            },
            llm: LLMClient(http: http)
        )
        return DictationPipeline(recognizer: recognizer, corrector: corrector, history: stores.historyStoring, mode: mode)
    }
}

/// The app keeps its loaded model between dictations (one recognizer per model); the keyboard
/// makes a fresh one each time and frees it after transcribing.
nonisolated final class LocalRecognizers: @unchecked Sendable {
    static let shared = LocalRecognizers()
    private let lock = NSLock()
    private var kept: [String: TranscribeCppRecognizer] = [:]

    func recognizer(model: LocalModel, url: URL, language: String, keepsModelLoaded: Bool,
                    onStage: (@Sendable (String) -> Void)?) -> TranscribeCppRecognizer {
        guard keepsModelLoaded else {
            let made = TranscribeCppRecognizer(model: model, modelURL: url, language: language, keepsModelLoaded: false)
            made.onStage = onStage
            return made
        }
        let key = "\(model.id)|\(url.path)|\(language)"
        return lock.withLock {
            if let existing = kept[key] { return existing }
            // One model in memory at a time: switching High accuracy frees the other.
            kept.removeAll()
            let made = TranscribeCppRecognizer(model: model, modelURL: url, language: language, keepsModelLoaded: true)
            kept[key] = made
            return made
        }
    }

    /// Frees kept models (a model was deleted or replaced, or memory is short).
    func unloadAll() {
        lock.withLock { kept.removeAll() }
    }
}
