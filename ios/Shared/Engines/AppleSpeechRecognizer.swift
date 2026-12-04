// Derived from hex (https://github.com/anomalyco/hex, MIT, Copyright (c) 2026 Christopher Langton):
// ios/HEXShared/AppleSpeechModule.swift, ios/HEXKeyboard/KeyboardSpeech.swift and
// ios/HEXMobile/OnDeviceSpeechTranscriber.swift @ d482f61. See ios/LICENSE-hex.
// SPEXT: one recognizer for the app and the keyboard, in the language Settings › Recognition
// picks; hex's automatic language picking, two-language merge, asset reservations and
// model-install bookkeeping are left out. Work package 3: `isAvailableHere`, the history record.

import AVFAudio
import Foundation
import Speech

/// Apple's on-device speech recognition: `SpeechAnalyzer` (`SpeechTranscriber`, else
/// `DictationTranscriber` for languages it lacks) on iOS 26+, `SFSpeechRecognizer` on device
/// before. Nothing leaves the iPhone. SPEXT uses it while its own models aren't downloaded,
/// and in a keyboard short of memory (it runs in a system process).
nonisolated struct AppleSpeechRecognizer: SpeechRecognizing {
    let language: String

    var engineName: String { String(localized: "engine.appleSpeech", bundle: .spext) }

    /// Apple's speech recognition has no models in the simulator.
    static var isAvailableHere: Bool {
        #if targetEnvironment(simulator)
        false
        #else
        true
        #endif
    }

    enum Failure: SpextDescribedError, NoSpeechError, Equatable {
        case languageUnsupported
        case notAllowed
        case unavailable
        case empty

        var errorDescription: String? {
            switch self {
            case .languageUnsupported: String(localized: "error.speech.language", bundle: .spext)
            case .notAllowed: String(localized: "error.speech.notAllowed", bundle: .spext)
            case .unavailable: String(localized: "error.speech.unavailable", bundle: .spext)
            case .empty: String(localized: "error.speech.empty", bundle: .spext)
            }
        }

        var meansNoSpeech: Bool { self == .empty }
    }

    func prepare() async throws {
        if #available(iOS 26.0, *) {
            let module = try await Self.module(for: language)
            try await Self.installAssets(for: module)
        } else {
            var status = SFSpeechRecognizer.authorizationStatus()
            if status == .notDetermined {
                status = await withCheckedContinuation { continuation in
                    SFSpeechRecognizer.requestAuthorization { continuation.resume(returning: $0) }
                }
            }
            guard status == .authorized else { throw Failure.notAllowed }
        }
    }

    func transcribe(_ audioURL: URL, hints: [String]) async throws -> RecognitionResult {
        let text: String
        if #available(iOS 26.0, *) {
            text = try await Self.analyze(audioURL, language: language, hints: hints)
        } else {
            text = try await Self.recognizeOnDevice(audioURL, language: language, hints: hints)
        }
        guard !text.isEmpty else { throw Failure.empty }
        return RecognitionResult(text: text, language: language, engine: engineName, record: .local(model: "apple-speech"))
    }

    // MARK: - iOS 26+: SpeechAnalyzer

    @available(iOS 26.0, *)
    private static func module(for identifier: String) async throws -> AppleSpeechModule {
        let locale = Locale(identifier: identifier)
        if let supported = await SpeechTranscriber.supportedLocale(equivalentTo: locale) {
            return .speech(SpeechTranscriber(locale: supported, preset: .transcription))
        }
        if let supported = await DictationTranscriber.supportedLocale(equivalentTo: locale) {
            // Punctuated, without the short-form hint: dictations run up to a minute.
            return .dictation(DictationTranscriber(locale: supported, preset: .longDictation))
        }
        throw Failure.languageUnsupported
    }

    @available(iOS 26.0, *)
    private static func installAssets(for module: AppleSpeechModule) async throws {
        switch await AssetInventory.status(forModules: [module.module]) {
        case .installed:
            return
        case .unsupported:
            throw Failure.languageUnsupported
        default:
            if let request = try await AssetInventory.assetInstallationRequest(supporting: [module.module]) {
                try await request.downloadAndInstall()
            }
        }
    }

    @available(iOS 26.0, *)
    private static func analyze(_ url: URL, language: String, hints: [String]) async throws -> String {
        let speech = try await module(for: language)
        // The keyboard can't wait for a download it can't show: the app installs the model
        // (`prepare`), and the keyboard installs only what's missing, as hex's does.
        try await installAssets(for: speech)
        let analyzer = SpeechAnalyzer(
            modules: [speech.module],
            options: SpeechAnalyzer.Options(priority: .userInitiated, modelRetention: .whileInUse)
        )
        let file = try AVAudioFile(forReading: url)
        if !hints.isEmpty {
            let context = AnalysisContext()
            context.contextualStrings[.general] = hints
            try? await analyzer.setContext(context)
        }
        try await analyzer.start(inputAudioFile: file, finishAfterFile: true)
        return try await speech.finalText()
    }

    // MARK: - Before iOS 26: SFSpeechRecognizer on device

    private static func recognizeOnDevice(_ url: URL, language: String, hints: [String]) async throws -> String {
        guard SFSpeechRecognizer.authorizationStatus() == .authorized else { throw Failure.notAllowed }
        guard let recognizer = SFSpeechRecognizer(locale: Locale(identifier: language)),
              recognizer.supportsOnDeviceRecognition else { throw Failure.languageUnsupported }
        guard recognizer.isAvailable else { throw Failure.unavailable }
        recognizer.queue = OperationQueue()
        let request = SFSpeechURLRecognitionRequest(url: url)
        request.requiresOnDeviceRecognition = true
        request.shouldReportPartialResults = false
        request.addsPunctuation = true
        request.taskHint = .dictation
        request.contextualStrings = hints

        let once = RecognitionResume()
        let text: String = try await withTaskCancellationHandler {
            try await withCheckedThrowingContinuation { continuation in
                once.start(continuation) {
                    recognizer.recognitionTask(with: request) { result, error in
                        if let result, result.isFinal {
                            once.finish(.success(result.bestTranscription.formattedString))
                        } else if let error {
                            once.finish(isNoSpeech(error) ? .success("") : .failure(error))
                        }
                    }
                }
            }
        } onCancel: {
            once.cancel()
        }
        return text.trimmingCharacters(in: .whitespacesAndNewlines)
    }

    /// "No speech detected" (`kAFAssistantErrorDomain` 1110), from a recording with no words.
    static func isNoSpeech(_ error: Error) -> Bool {
        let error = error as NSError
        return error.domain == "kAFAssistantErrorDomain" && error.code == 1110
    }
}

/// One dictation's Apple Speech module: `SpeechTranscriber` or `DictationTranscriber`.
@available(iOS 26.0, *)
nonisolated enum AppleSpeechModule {
    case speech(SpeechTranscriber)
    case dictation(DictationTranscriber)

    var module: any SpeechModule {
        switch self {
        case .speech(let transcriber): transcriber
        case .dictation(let transcriber): transcriber
        }
    }

    /// The final results joined (`SpeechSegments.joined`), once the analyzer has finished the file.
    func finalText() async throws -> String {
        var segments: [String] = []
        switch self {
        case .speech(let transcriber):
            for try await result in transcriber.results where result.isFinal {
                segments.append(String(result.text.characters))
            }
        case .dictation(let transcriber):
            for try await result in transcriber.results where result.isFinal {
                segments.append(String(result.text.characters))
            }
        }
        return SpeechSegments.joined(segments)
    }
}

/// How one dictation's final results become its transcript.
nonisolated enum SpeechSegments {
    /// `segments` back to back, as Apple writes them, except between two in Chinese or
    /// Japanese where the first ends without a mark: `SpeechTranscriber` cuts a Chinese
    /// dictation at a pause of about 1.5 s or more and leaves the cut unpunctuated
    /// ("其实我一直在想" + "要不要换一份工作"), which back to back reads as one run-on clause.
    /// A comma goes there ("，", or "、" beside kana), the mark Apple's
    /// `DictationTranscriber` writes for the same pause. Never a full stop: a pause is no
    /// sentence end.
    static func joined(_ segments: [String]) -> String {
        var transcript = ""
        for segment in segments {
            if let last = transcript.last(where: { !$0.isWhitespace }),
               let first = segment.first(where: { !$0.isWhitespace }),
               isWritten(last), isWritten(first) {
                transcript = String(transcript.reversed().drop(while: \.isWhitespace).reversed())
                let kana = (transcript + segment).contains(where: isKana)
                transcript += kana ? "、" : "，"
                transcript += String(segment.drop(while: \.isWhitespace))
            } else {
                transcript += segment
            }
        }
        return transcript.trimmingCharacters(in: .whitespacesAndNewlines)
    }

    /// A Chinese or Japanese character, not punctuation.
    private static func isWritten(_ character: Character) -> Bool {
        guard let scalar = character.unicodeScalars.first?.value else { return false }
        return (0x3041...0x30FF).contains(scalar) && scalar != 0x30FB // kana, not "・"
            || (0x3400...0x4DBF).contains(scalar)
            || (0x4E00...0x9FFF).contains(scalar)
            || (0xF900...0xFAFF).contains(scalar)
            || (0x20000...0x3134F).contains(scalar)
    }

    private static func isKana(_ character: Character) -> Bool {
        guard let scalar = character.unicodeScalars.first?.value else { return false }
        return (0x3041...0x30FA).contains(scalar)
    }
}

/// Resumes one recognition's continuation once: Speech can call back again after the final
/// result, and with an error after a cancel.
private nonisolated final class RecognitionResume: @unchecked Sendable {
    private let lock = NSLock()
    private var continuation: CheckedContinuation<String, Error>?
    private var task: SFSpeechRecognitionTask?
    private var cancelled = false

    func start(_ continuation: CheckedContinuation<String, Error>, task make: () -> SFSpeechRecognitionTask) {
        let cancelled = lock.withLock {
            self.continuation = continuation
            return self.cancelled
        }
        guard !cancelled else { return finish(.failure(CancellationError())) }
        let task = make()
        lock.withLock { self.task = task }
    }

    func finish(_ result: Result<String, Error>) {
        let continuation = lock.withLock {
            defer { self.continuation = nil }
            return self.continuation
        }
        continuation?.resume(with: result)
    }

    func cancel() {
        let task = lock.withLock {
            cancelled = true
            return self.task
        }
        task?.cancel()
        finish(.failure(CancellationError()))
    }
}
