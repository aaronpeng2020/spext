import Foundation

/// What correction made of a recognizer's text.
nonisolated struct CorrectionResult: Equatable, Sendable {
    var text: String
    /// Whether `text` differs from what was heard.
    var changed: Bool
}

/// Turns what the recognizer heard into the text that goes in: on the desktop this is
/// spext-core's rule layer, personal lexicon and LLM correction. Work package 3 puts
/// spext-core (through `ios/SpextCore`) behind this protocol; until then
/// `PassthroughCorrector` keeps the text as heard.
protocol TextCorrecting: Sendable {
    var name: String { get }
    /// `language`: BCP 47 of the recognized text.
    func correct(_ text: String, language: String) async -> CorrectionResult
}

/// Keeps the text as heard, trimmed.
nonisolated struct PassthroughCorrector: TextCorrecting {
    var name: String { "passthrough" }

    func correct(_ text: String, language: String) async -> CorrectionResult {
        let trimmed = text.trimmingCharacters(in: .whitespacesAndNewlines)
        return CorrectionResult(text: trimmed, changed: trimmed != text)
    }
}
