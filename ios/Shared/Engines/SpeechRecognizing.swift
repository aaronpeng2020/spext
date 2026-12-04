import Foundation

/// What a recognizer heard in one recording.
nonisolated struct RecognitionResult: Equatable, Sendable {
    var text: String
    /// BCP 47, e.g. `zh-CN`.
    var language: String
    /// For history and logs, e.g. "Apple Speech".
    var engine: String
}

/// Speech to text for one finished recording (a 16-bit mono WAV the app's recorder or the
/// keyboard's capture page wrote). The app and the keyboard both call it through
/// `DictationPipeline`.
///
/// This work package ships `AppleSpeechRecognizer` (from hex) and `PlaceholderRecognizer`.
/// Work package 3 adds transcribe.cpp (SenseVoice Small in the keyboard, Qwen3-ASR 0.6B in
/// the app) behind this same protocol.
protocol SpeechRecognizing: Sendable {
    var engineName: String { get }
    /// Gets the engine ready: asks for permission, downloads a model. The app calls it before
    /// its first dictation; the keyboard can't show prompts, so it only transcribes.
    func prepare() async throws
    /// `hints`: words to favour (the personal lexicon, later). Throws a `NoSpeechError` whose
    /// `meansNoSpeech` is true when nothing was said.
    func transcribe(_ audioURL: URL, hints: [String]) async throws -> RecognitionResult
}

extension SpeechRecognizing {
    func prepare() async throws {}
}

/// Which recognizer dictation uses, chosen in Settings › Recognition.
nonisolated enum RecognizerChoice: String, CaseIterable, Sendable {
    /// Apple's on-device speech recognition (`SpeechAnalyzer` on iOS 26+, else `SFSpeechRecognizer`).
    case appleSpeech
    /// No recognition: says how long the recording was. For the simulator, which has no
    /// speech models, and for testing the capture path.
    case placeholder

    /// The simulator can't transcribe with Apple Speech (no models there).
    static var platformDefault: RecognizerChoice {
        #if targetEnvironment(simulator)
        .placeholder
        #else
        .appleSpeech
        #endif
    }
}

nonisolated enum SpeechRecognizers {
    static func make(_ choice: RecognizerChoice, language: String) -> any SpeechRecognizing {
        switch choice {
        case .appleSpeech: AppleSpeechRecognizer(language: language)
        case .placeholder: PlaceholderRecognizer(language: language)
        }
    }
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
        return RecognitionResult(text: text, language: language, engine: engineName)
    }
}
