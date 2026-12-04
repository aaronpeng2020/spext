// Recognizers for DictationController's tests. They stand in for hex's ControlledTranscriber,
// SilentTranscriber and UnpreparableTranscriber (HEXMobileTests/DictationControllerTests.swift
// @ d482f61, MIT, Copyright (c) 2026 Christopher Langton; see ios/LICENSE-hex), now behind
// SPEXT's `SpeechRecognizing`.

import Foundation

/// Returns canned text, or holds a transcription until the test resumes it.
actor ControlledRecognizer: SpeechRecognizing {
    nonisolated let engineName = "Controlled Speech"
    private var gate: CheckedContinuation<String, Error>?
    private var pendingResume: String?
    private var cannedOutput = "ship the build"
    private(set) var transcribedURLs: [URL] = []
    private(set) var hintArguments: [[String]] = []
    private(set) var prepareCount = 0
    private var suspendNext = false
    private var nextError: Error?

    func failNext(with error: Error) { nextError = error }

    func armSuspension() {
        suspendNext = true
        pendingResume = nil
    }

    func setCannedOutput(_ text: String) { cannedOutput = text }

    func resumeSuspended(with text: String) {
        if let continuation = gate {
            gate = nil
            continuation.resume(returning: text)
        } else {
            pendingResume = text
        }
    }

    func prepare() async throws { prepareCount += 1 }

    func transcribe(_ audioURL: URL, hints: [String]) async throws -> RecognitionResult {
        transcribedURLs.append(audioURL)
        hintArguments.append(hints)
        if let error = nextError {
            nextError = nil
            throw error
        }
        let text: String
        if suspendNext {
            suspendNext = false
            if let early = pendingResume {
                pendingResume = nil
                text = early
            } else {
                text = try await withCheckedThrowingContinuation { gate = $0 }
            }
        } else {
            text = cannedOutput
        }
        return RecognitionResult(text: text, language: "en-US", engine: engineName)
    }
}

/// A preparation that never answers, as Speech or its asset store not answering.
actor SilentRecognizer: SpeechRecognizing {
    nonisolated let engineName = "Silent Speech"
    private(set) var preparationCancelled = false

    func prepare() async throws {
        do {
            try await Task.sleep(for: .seconds(3_600))
        } catch {
            preparationCancelled = true
            throw error
        }
    }

    func transcribe(_ audioURL: URL, hints: [String]) async throws -> RecognitionResult {
        RecognitionResult(text: "", language: "en-US", engine: engineName)
    }
}

/// A recognizer that can't be got ready, such as a language Apple Speech can't install.
struct UnpreparableRecognizer: SpeechRecognizing {
    let engineName = "Unpreparable Speech"
    let error: Error

    func prepare() async throws { throw error }

    func transcribe(_ audioURL: URL, hints: [String]) async throws -> RecognitionResult { throw error }
}

extension DictationPipeline {
    /// A pipeline around `recognizer` with no correction and no history, for tests.
    static func testing(_ recognizer: any SpeechRecognizing, history: (any HistoryStoring)? = nil) -> DictationPipeline {
        DictationPipeline(recognizer: recognizer, corrector: PassthroughCorrector(), history: history)
    }
}
