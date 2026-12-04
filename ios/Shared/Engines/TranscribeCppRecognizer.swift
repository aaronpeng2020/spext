import Foundation
import SpextASR
import SpextCore

/// SPEXT's own speech models through transcribe.cpp (`SpextASR`): SenseVoice Small in the
/// keyboard and the app, Qwen3-ASR 0.6B in the app. CPU only, weights mapped from the App
/// Group's `Models/` (clean pages, not counted against the keyboard's limit).
///
/// Long recordings go through `transcribeLong` (VAD segments of at most 12 s), which keeps
/// SenseVoice's peak near 60 MB where one 30 s pass takes 138 MB (docs/m6.md, work package 1).
///
/// `keepsModelLoaded` false (the keyboard): the model and its session live for one
/// transcription and are freed before correction starts, so recognition and the lexicon's
/// index never sit in memory together. The app keeps them for the next dictation.
nonisolated final class TranscribeCppRecognizer: SpeechRecognizing, @unchecked Sendable {
    let model: LocalModel
    let modelURL: URL
    let language: String
    let keepsModelLoaded: Bool
    let threads: Int
    /// Called with the footprint after each stage (the keyboard's probe log).
    var onStage: (@Sendable (String) -> Void)?

    static let maxSegmentSeconds: Double = 12

    private let lock = NSLock()
    private var loaded: (model: ASRModel, session: ASRSession)?
    private static let vadLock = NSLock()
    nonisolated(unsafe) private static var vad: VoiceActivityDetector?

    init(model: LocalModel, modelURL: URL, language: String, keepsModelLoaded: Bool, threads: Int = 4) {
        self.model = model
        self.modelURL = modelURL
        self.language = language
        self.keepsModelLoaded = keepsModelLoaded
        self.threads = threads
    }

    var engineName: String {
        switch model.kind {
        case .senseVoice: String(localized: "engine.senseVoice", bundle: .spext)
        case .qwen3: String(localized: "engine.qwen3", bundle: .spext)
        }
    }

    enum Failure: Error, NoSpeechError, LocalizedError {
        case modelMissing
        case noVAD
        var meansNoSpeech: Bool { false }
        var errorDescription: String? {
            switch self {
            case .modelMissing: String(localized: "engine.error.modelMissing", bundle: .spext)
            case .noVAD: String(localized: "engine.error.modelMissing", bundle: .spext)
            }
        }
    }

    func prepare() async throws {
        guard keepsModelLoaded else { return }
        try await Spext.background { try self.session() }
    }

    func transcribe(_ audioURL: URL, hints: [String]) async throws -> RecognitionResult {
        let started = Date()
        let samples = try await Spext.background { try AudioLoader.load16kMono(audioURL) }
        onStage?("audio loaded: \(String(format: "%.1f", Double(samples.count) / AudioLoader.sampleRate)) s")
        if samples.isEmpty || audioIsSilent(samples: samples) {
            throw DictationPipeline.NothingHeard()
        }
        try Task.checkCancellation()
        let text = try await Spext.background(qos: .userInitiated) { () -> String in
            let session = try self.session()
            self.onStage?("model loaded")
            defer {
                if !self.keepsModelLoaded { self.unload() }
            }
            let vad = try Self.voiceActivityDetector()
            let result = try session.transcribeLong(
                samples,
                language: self.model.languageHint(for: self.language),
                vad: vad,
                maxSegmentSeconds: Self.maxSegmentSeconds
            )
            self.onStage?("transcribed in \(Int(result.wallMs)) ms, \(result.segments.count) segment(s)")
            return result.text
        }
        if !keepsModelLoaded { onStage?("model released") }
        let latency = UInt64(Date().timeIntervalSince(started) * 1000)
        let trimmed = text.trimmingCharacters(in: .whitespacesAndNewlines)
        if trimmed.isEmpty { throw DictationPipeline.NothingHeard() }
        return RecognitionResult(
            text: trimmed,
            language: language,
            engine: engineName,
            record: .local(model: model.historyName, latencyMs: latency)
        )
    }

    /// The loaded session, loading the model the first time.
    @discardableResult
    private func session() throws -> ASRSession {
        lock.lock()
        defer { lock.unlock() }
        if let loaded { return loaded.session }
        guard FileManager.default.fileExists(atPath: modelURL.path) else { throw Failure.modelMissing }
        let asr = try ASRModel(path: modelURL.path)
        // Qwen3-ASR: a 1024-token context holds well over a 12 s segment and keeps the KV cache small.
        let session = try asr.makeSession(threads: threads, contextTokens: model.kind == .qwen3 ? 1024 : 0)
        loaded = (asr, session)
        return session
    }

    /// Frees the session (KV cache, compute buffers) and the model (its mapping).
    func unload() {
        lock.lock()
        loaded = nil
        lock.unlock()
    }

    var isLoaded: Bool {
        lock.lock()
        defer { lock.unlock() }
        return loaded != nil
    }

    /// Silero VAD is small (1.2 MB) and shared by every recognizer in the process.
    private static func voiceActivityDetector() throws -> VoiceActivityDetector {
        vadLock.lock()
        defer { vadLock.unlock() }
        if let vad { return vad }
        guard let url = VADModel.url else { throw Failure.noVAD }
        let made = try VoiceActivityDetector(path: url.path)
        vad = made
        return made
    }
}
