import Foundation

/// How a finished dictation goes into the field: a space before it when it follows a word in
/// a Latin script, nothing between Chinese characters or after a space or line break.
/// (hex's `TranscriptFormatter.insertionText` does much more for English; SPEXT's correction
/// layer will own formatting.)
nonisolated enum DictationInsertion {
    static func text(for transcript: String, before: String?) -> String {
        guard let last = before?.last, let first = transcript.first else { return transcript }
        if last.isWhitespace || last.isNewline { return transcript }
        if isLatinWordCharacter(last) && (isLatinWordCharacter(first) || first.isNumber) {
            return " " + transcript
        }
        if ".,!?;:".contains(last) && isLatinWordCharacter(first) {
            return " " + transcript
        }
        return transcript
    }

    private static func isLatinWordCharacter(_ character: Character) -> Bool {
        guard let scalar = character.unicodeScalars.first else { return false }
        return scalar.isASCII ? (character.isLetter || character.isNumber) : (0x00C0...0x024F).contains(scalar.value)
    }
}
