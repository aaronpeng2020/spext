import Foundation
import SpextCore

/// A translation mode's dictation, the desktop's `translate::run_voice` (docs/m4.md):
///
/// - Already in the target language: Chinese goes the correction way; other languages are
///   tidied with the translation prompt (into the same language), else corrected.
///   `same_language`.
/// - Otherwise one LLM call corrects and translates (protected terms and homophone hints in
///   the prompt, a budget that grows with the text) and the translation check reads the
///   answer: it goes in (`translated`). An answer that can't be used gets one correction
///   request and the corrected original goes in; a timeout, an error or no LLM puts the rule
///   layer's text in. Both `fallback`, with why.
nonisolated struct VoiceTranslator: Sendable {
    static let translated = "translated"
    static let sameLanguage = "same_language"
    static let fallback = "fallback"

    let corrector: SpextCorrector

    func run(rule: String, heard: String, target: String, hints: [Hint], lexiconTerms: [String]) async -> CorrectionResult {
        let options = corrector.options
        let detected = detectLanguage(text: rule)
        let ready = options.endpoint.isConfigured && options.networkAllowed
        func record(_ status: String, _ reason: String?, _ latency: UInt64?) -> TranslationRecordValue {
            TranslationRecordValue(target: target, sourceLang: detected, status: status, reason: reason, latencyMs: latency, corrected: false)
        }
        let terms = protectedTerms(source: rule, lexiconTerms: lexiconTerms)
        let parsed = parseTranslationTarget(value: target)

        if (try? alreadyInTarget(text: rule, targetValue: target)) == true {
            if parsed?.isChinese == false, ready, let request = try? voiceTranslateRequest(targetValue: target, transcript: rule, terms: terms, hints: hints) {
                let (reply, latency) = await ask(request, budgetMs: options.budgetMs)
                if let outcome = try? finishTranslation(source: rule, targetValue: target, terms: terms, systemPrompt: request.system, reply: reply),
                   let text = outcome.text {
                    var t = record(Self.sameLanguage, nil, latency)
                    t.corrected = true
                    return CorrectionResult(
                        text: text, changed: text != heard, ruleText: rule,
                        record: CorrectionRecordValue(status: text == rule ? "unchanged" : "corrected", reason: nil, latencyMs: latency),
                        prompt: request.system, translation: t
                    )
                }
            }
            var result = await corrector.correctWithLLM(rule: rule, heard: heard, hints: hints, budgetMs: options.budgetMs)
            result.translation = record(Self.sameLanguage, nil, nil)
            result.translation?.corrected = result.record.map { $0.status != "fallback" } ?? false
            return result
        }

        guard ready, let request = try? voiceTranslateRequest(targetValue: target, transcript: rule, terms: terms, hints: hints) else {
            return Self.raw(rule: rule, heard: heard, record(Self.fallback, "not_configured", nil))
        }
        let budget = Int(translateBudgetMs(source: rule, baseMs: UInt64(max(0, options.translationBaseMs))))
        let (reply, latency) = await ask(request, budgetMs: budget)
        let outcome = try? finishTranslation(source: rule, targetValue: target, terms: terms, systemPrompt: request.system, reply: reply)
        if let text = outcome?.text {
            return CorrectionResult(
                text: text, changed: text != heard, ruleText: rule,
                record: CorrectionRecordValue(status: Self.translated, reason: nil, latencyMs: latency),
                prompt: request.system, translation: record(Self.translated, nil, latency)
            )
        }
        var rec = record(Self.fallback, outcome?.failure ?? "failed", latency)
        guard outcome?.llmAnswered == true else {
            return Self.raw(rule: rule, heard: heard, rec)
        }
        // The model answered, only not usably: ask for a correction and put the corrected original in.
        var result = await corrector.correctWithLLM(rule: rule, heard: heard, hints: hints, budgetMs: options.budgetMs)
        rec.corrected = result.record.map { $0.status != "fallback" } ?? false
        if result.record == nil || !rec.corrected {
            result.record = CorrectionRecordValue(status: Self.fallback, reason: rec.reason, latencyMs: rec.latencyMs)
        }
        result.translation = rec
        return result
    }

    private func ask(_ request: ChatRequest, budgetMs: Int) async -> (LlmReply, UInt64) {
        let started = Date()
        let reply = await corrector.llm.complete(corrector.options.endpoint, request: request, budgetMs: budgetMs)
        return (reply, UInt64(Date().timeIntervalSince(started) * 1000))
    }

    /// The translation failed and no correction follows: the rule layer's text goes in.
    private static func raw(rule: String, heard: String, _ rec: TranslationRecordValue) -> CorrectionResult {
        CorrectionResult(
            text: rule, changed: rule != heard, ruleText: rule,
            record: CorrectionRecordValue(status: fallback, reason: rec.reason, latencyMs: rec.latencyMs),
            prompt: nil, translation: rec
        )
    }
}
