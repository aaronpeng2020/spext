import Foundation

/// How a dictation was recognized, for history: the desktop's `AsrRecord`
/// (`src-tauri/src/spext/asr.rs`), stored in `spext_entry_asr` and synced as is.
nonisolated struct RecognitionRecord: Equatable, Sendable {
    /// Who gave the text: `local` or `online` (`online` also when it failed with nothing to fall back to).
    var engine: String
    /// The online service tried, if any.
    var provider: String?
    /// The model: a local model's catalog name, the online service's model, or `apple-speech`.
    var model: String?
    /// Why online recognition failed (`timeout`, `auth`…), when it fell back.
    var error: String?
    var latencyMs: UInt64?

    static func local(model: String?, latencyMs: UInt64? = nil) -> RecognitionRecord {
        RecognitionRecord(engine: "local", provider: nil, model: model, error: nil, latencyMs: latencyMs)
    }
}

/// What a recognizer heard in one recording.
nonisolated struct RecognitionResult: Equatable, Sendable {
    var text: String
    /// BCP 47, e.g. `zh-CN`.
    var language: String
    /// For the screen, e.g. "SenseVoice Small".
    var engine: String
    var record: RecognitionRecord

    init(text: String, language: String, engine: String, record: RecognitionRecord? = nil) {
        self.text = text
        self.language = language
        self.engine = engine
        self.record = record ?? .local(model: nil)
    }
}

/// Speech to text for one finished recording (a 16-bit mono WAV the app's recorder or the
/// keyboard's capture page wrote). The app and the keyboard both call it through
/// `DictationPipeline`; which one runs is `RecognitionPlanner`'s choice.
///
/// Implementations: `TranscribeCppRecognizer` (SenseVoice Small, Qwen3-ASR 0.6B),
/// `AppleSpeechRecognizer` (from hex), `OnlineRecognizer` (OpenAI-compatible), with
/// `FallbackRecognizer` chaining them, and `PlaceholderRecognizer`.
protocol SpeechRecognizing: Sendable {
    var engineName: String { get }
    /// Gets the engine ready: asks for permission, loads a model. The app calls it before
    /// its first dictation; the keyboard can't show prompts, so it only transcribes.
    func prepare() async throws
    /// `hints`: words to favour (the personal lexicon's). Throws a `NoSpeechError` whose
    /// `meansNoSpeech` is true when nothing was said.
    func transcribe(_ audioURL: URL, hints: [String]) async throws -> RecognitionResult
}

extension SpeechRecognizing {
    func prepare() async throws {}
}

/// Which recognizer dictation uses, chosen in Settings › Recognition.
nonisolated enum RecognizerChoice: String, CaseIterable, Sendable {
    /// SPEXT's own models (SenseVoice Small; Qwen3-ASR 0.6B in the app with High accuracy),
    /// falling back to online recognition or Apple's while they aren't downloaded.
    case local
    /// Apple's on-device speech recognition (`SpeechAnalyzer` on iOS 26+, else `SFSpeechRecognizer`).
    case appleSpeech
    /// The OpenAI-compatible service set in Settings › Recognition › Online; falls back to this iPhone.
    case online
    /// No recognition: says how long the recording was. For the simulator without models,
    /// and for testing the capture path.
    case placeholder

    static var platformDefault: RecognizerChoice { .local }
}

/// Recognizes nothing: returns a line saying how long the recording was, so recording,
/// handing over and inserting text can be tried where no speech model runs (the simulator).
nonisolated struct PlaceholderRecognizer: SpeechRecognizing {
    let language: String

    var engineName: String { String(localized: "engine.placeholder", bundle: .spext) }

    enum Failure: Error, NoSpeechError {
        case unreadable
        var meansNoSpeech: Bool { false }
    }

    func transcribe(_ audioURL: URL, hints: [String]) async throws -> RecognitionResult {
        let seconds = try AudioFileInfo.seconds(of: audioURL)
        let text = String(format: String(localized: "engine.placeholder.result %@", bundle: .spext), String(format: "%.1f", seconds))
        return RecognitionResult(text: text, language: language, engine: engineName, record: .local(model: "placeholder"))
    }
}

/// Tries `primary`; when it fails (not when nothing was said), transcribes the same recording
/// with `fallback` and notes why in the record, as the desktop's `run_online` does.
nonisolated struct FallbackRecognizer: SpeechRecognizing {
    let primary: any SpeechRecognizing
    let fallback: any SpeechRecognizing

    var engineName: String { primary.engineName }

    func prepare() async throws {
        do {
            try await primary.prepare()
        } catch {
            try await fallback.prepare()
        }
    }

    func transcribe(_ audioURL: URL, hints: [String]) async throws -> RecognitionResult {
        do {
            return try await primary.transcribe(audioURL, hints: hints)
        } catch {
            if EmptyCapture.endsQuietly(error) || error is CancellationError { throw error }
            var result = try await fallback.transcribe(audioURL, hints: hints)
            if let failure = error as? OnlineRecognizer.Failure {
                result.record.provider = failure.provider
                result.record.error = failure.reason
                result.record.latencyMs = failure.latencyMs
            }
            return result
        }
    }
}
