import Foundation

/// What one dictation became.
nonisolated struct DictationOutcome: Equatable, Sendable {
    /// The text to insert.
    var text: String
    var heard: String
    var engine: String
    var language: String
}

/// One recording to text, the same in the app and the keyboard: recognize → correct → keep
/// in history. Empty speech throws a `NoSpeechError` (`EmptyCapture.endsQuietly`).
nonisolated struct DictationPipeline: Sendable {
    let recognizer: any SpeechRecognizing
    let corrector: any TextCorrecting
    let history: (any HistoryStoring)?

    struct NothingHeard: Error, NoSpeechError {
        var meansNoSpeech: Bool { true }
    }

    func run(
        _ audioURL: URL,
        seconds: Double,
        source: HistoryEntry.Source,
        hints: [String] = []
    ) async throws -> DictationOutcome {
        let heard = try await recognizer.transcribe(audioURL, hints: hints)
        try Task.checkCancellation()
        let corrected = await corrector.correct(heard.text, language: heard.language)
        guard !corrected.text.isEmpty else { throw NothingHeard() }
        // History is best effort: a failed write never loses the dictation itself.
        try? history?.append(HistoryEntry(
            text: corrected.text,
            heard: heard.text,
            engine: heard.engine,
            language: heard.language,
            source: source,
            seconds: seconds
        ))
        return DictationOutcome(text: corrected.text, heard: heard.text, engine: heard.engine, language: heard.language)
    }

    /// The pipeline Settings chooses now (recognizer and language), with the App Group's history.
    static func current(settings: SpextSettings = SpextSettings()) -> DictationPipeline {
        DictationPipeline(
            recognizer: SpeechRecognizers.make(settings.recognizer, language: settings.language),
            corrector: PassthroughCorrector(),
            history: JSONHistoryStore.shared()
        )
    }
}
