import Foundation
import SpextCore

/// What a keyboard can see and do in the field it types into (`UITextDocumentProxy`), so text
/// translation's flow runs against a fake in tests.
@MainActor
protocol TextDocumentHost: AnyObject {
    /// The selection's text; nil or empty when nothing is selected (some apps never say).
    var selectedText: String? { get }
    /// Some of the text before the cursor: how much is the host app's choice (often the
    /// current paragraph or a few sentences), and it doesn't say whether that's the start.
    var textBeforeCursor: String? { get }
    /// Changes when the keyboard moves to another field.
    var documentID: UUID? { get }
    func deleteBackward()
    func insert(_ text: String)
    /// Puts text on the clipboard (Full Access).
    func copy(_ text: String)
}

/// Text translation from the keyboard (PLAN 5.7 for iOS: the selected text, else what's
/// before the cursor), the same rules as the desktop's `selection::run` within what a
/// keyboard can see:
///
/// 1. A selection: translate it, and `insert` replaces it.
/// 2. No selection: the text before the cursor after its last line break (all of it when
///    there's none). The host may hand over only the end of a longer paragraph; then only
///    that end is translated. What gets deleted is exactly what was read and translated, one
///    character per backspace: nothing the keyboard couldn't see is touched.
/// 3. Before replacing, read again: the same field, the same selection (or none), the text
///    before the cursor still ending in the source. Anything else: the field is left alone and
///    the translation goes on the clipboard.
/// 4. After replacing, check the text before the cursor ends in the translation.
@MainActor
struct TextTranslationFlow {
    enum Source: Equatable {
        case selection(String)
        case beforeCursor(String)
    }

    enum Outcome: Equatable {
        case replaced(source: String, translation: String, target: String, verified: Bool?)
        /// Left the field alone; the translation is on the clipboard.
        case copied(translation: String, reason: String)
        /// Nothing to translate (`empty`), or too long (`too_long`).
        case skipped(reason: String)
        /// The translation failed (a `finishTranslation` failure code, `not_configured`, …).
        case failed(reason: String)
    }

    let maxChars: Int
    let chunkChars: Int

    init(maxChars: Int = Int(translationLimits().maxChars), chunkChars: Int = Int(translationLimits().chunkChars)) {
        self.maxChars = maxChars
        self.chunkChars = chunkChars
    }

    /// What would be translated now.
    static func source(of host: TextDocumentHost) -> Source? {
        if let selected = host.selectedText, !selected.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty {
            return .selection(selected)
        }
        guard let before = host.textBeforeCursor, !before.isEmpty else { return nil }
        let start = before.lastIndex(where: \.isNewline).map { before.index(after: $0) } ?? before.startIndex
        let paragraph = String(before[start...])
        return paragraph.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty ? nil : .beforeCursor(paragraph)
    }

    /// `direction`: the target for the source text. `translate`: one piece, its translation or a failure code.
    func run(
        host: TextDocumentHost,
        direction: (String) -> String,
        translate: (String, String) async -> Result<String, TranslateFailure>
    ) async -> Outcome {
        let document = host.documentID
        guard let source = Self.source(of: host) else { return .skipped(reason: "empty") }
        let text: String = switch source { case .selection(let s), .beforeCursor(let s): s }
        if text.count > maxChars { return .skipped(reason: "too_long") }
        let target = direction(text)

        // Translate the trimmed body piece by piece; the surrounding whitespace stays as it was.
        let body = text.trimmingCharacters(in: .whitespacesAndNewlines)
        let lead = String(text.prefix { $0.isWhitespace })
        let tail = String(text.reversed().prefix { $0.isWhitespace }.reversed())
        let pieces = splitForTranslation(text: body, maxChars: UInt64(chunkChars))
        var parts: [String] = []
        for piece in pieces {
            if piece.text.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty {
                parts.append("")
                continue
            }
            switch await translate(piece.text, target) {
            case .success(let t): parts.append(t)
            case .failure(let f): return .failed(reason: f.code)
            }
        }
        guard let joined = try? joinTranslations(pieces: pieces, translations: parts, targetValue: target) else {
            return .failed(reason: "empty_target")
        }
        let translation = lead + joined + tail

        // Read again before touching anything.
        let selectedNow = host.selectedText ?? ""
        let stillThere: Bool = switch source {
        case .selection(let s): selectedNow == s
        case .beforeCursor(let s): selectedNow.isEmpty && (host.textBeforeCursor ?? "").hasSuffix(s)
        }
        guard host.documentID == document, stillThere else {
            host.copy(translation)
            return .copied(translation: translation, reason: host.documentID == document ? "selection_changed" : "field_changed")
        }
        if case .beforeCursor(let s) = source {
            for _ in 0..<s.count { host.deleteBackward() }
        }
        host.insert(translation)
        let verified = host.textBeforeCursor.map { $0.hasSuffix(translation) || translation.hasSuffix($0) }
        return .replaced(source: text, translation: translation, target: target, verified: verified)
    }
}

/// Why a piece's translation failed: `finishTranslation`'s code, or `not_configured`.
nonisolated struct TranslateFailure: Error, Equatable, Sendable {
    var code: String
}

/// One piece of text translation through the LLM: `textTranslateRequest` → the endpoint →
/// `finishTranslation` (the translation check), within `translateBudgetMs`.
nonisolated struct TextTranslator: Sendable {
    let endpoint: LLMEndpoint
    let llm: LLMClient
    let baseMs: Int
    /// The lexicon's Latin terms in the text, kept as written.
    let lexiconTerms: @Sendable (String) -> [String]

    func translate(_ text: String, target: String) async -> Result<String, TranslateFailure> {
        guard endpoint.isConfigured else { return .failure(TranslateFailure(code: "not_configured")) }
        let terms = protectedTerms(source: text, lexiconTerms: lexiconTerms(text))
        guard let request = try? textTranslateRequest(targetValue: target, text: text, terms: terms) else {
            return .failure(TranslateFailure(code: "empty_target"))
        }
        let budget = Int(translateBudgetMs(source: text, baseMs: UInt64(max(0, baseMs))))
        let reply = await llm.complete(endpoint, request: request, budgetMs: budget)
        guard let outcome = try? finishTranslation(source: text, targetValue: target, terms: terms, systemPrompt: request.system, reply: reply) else {
            return .failure(TranslateFailure(code: "empty_target"))
        }
        if let translated = outcome.text { return .success(translated) }
        return .failure(TranslateFailure(code: outcome.failure ?? "failed"))
    }
}
