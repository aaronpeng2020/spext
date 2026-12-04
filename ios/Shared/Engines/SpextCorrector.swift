import Foundation
import SpextCore

/// What correction made of a recognizer's text.
nonisolated struct CorrectionResult: Equatable, Sendable {
    /// The text that goes in.
    var text: String
    /// Whether `text` differs from what was heard.
    var changed: Bool
    /// The rule layer's text (and the lexicon's replacements): "the original" in history and
    /// what Undo correction puts back.
    var ruleText: String
    /// The LLM step's outcome (`corrected` / `unchanged` / `fallback` and why), nil when the
    /// mode doesn't correct.
    var record: CorrectionRecordValue?
    /// The system message sent (history's `post_process_prompt`).
    var prompt: String?

    init(text: String, changed: Bool, ruleText: String? = nil, record: CorrectionRecordValue? = nil, prompt: String? = nil) {
        self.text = text
        self.changed = changed
        self.ruleText = ruleText ?? text
        self.record = record
        self.prompt = prompt
    }
}

/// History's `spext_entry_corrections` row.
nonisolated struct CorrectionRecordValue: Equatable, Sendable {
    var status: String
    var reason: String?
    var latencyMs: UInt64?
}

/// Turns what the recognizer heard into the text that goes in.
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

/// The LLM endpoint correction uses: OpenAI-compatible `POST {base}/chat/completions`, as
/// Handy's client sends it (model, a system and a user message).
nonisolated struct LLMEndpoint: Sendable, Equatable {
    var baseURL: String
    var model: String
    var apiKey: String?

    var isConfigured: Bool {
        !baseURL.trimmingCharacters(in: .whitespaces).isEmpty && !model.trimmingCharacters(in: .whitespaces).isEmpty
    }

    var chatURL: URL? {
        var base = baseURL.trimmingCharacters(in: .whitespacesAndNewlines)
        while base.hasSuffix("/") { base.removeLast() }
        if !base.hasSuffix("/chat/completions") { base += "/chat/completions" }
        guard let url = URL(string: base), url.scheme == "https" || url.scheme == "http", url.host != nil else { return nil }
        return url
    }
}

/// Sends one correction request and returns the model's text, or how it failed.
nonisolated struct LLMClient: Sendable {
    let http: any HTTPClient

    func complete(_ endpoint: LLMEndpoint, request: ChatRequest, budgetMs: Int) async -> LlmReply {
        guard endpoint.isConfigured, let url = endpoint.chatURL else { return .notConfigured }
        var urlRequest = URLRequest(url: url, timeoutInterval: Double(budgetMs) / 1000 + 1)
        urlRequest.httpMethod = "POST"
        urlRequest.setValue("application/json", forHTTPHeaderField: "Content-Type")
        if let key = endpoint.apiKey?.trimmingCharacters(in: .whitespacesAndNewlines), !key.isEmpty {
            urlRequest.setValue("Bearer \(key)", forHTTPHeaderField: "Authorization")
        }
        let body: [String: Any] = [
            "model": endpoint.model.trimmingCharacters(in: .whitespaces),
            "messages": [
                ["role": "system", "content": request.system],
                ["role": "user", "content": request.user],
            ],
            "stream": false,
        ]
        urlRequest.httpBody = try? JSONSerialization.data(withJSONObject: body)
        let http = self.http
        let request = urlRequest
        return await withTimeBudget(seconds: Double(budgetMs) / 1000) {
            do {
                let (status, data) = try await http.send(request)
                guard (200..<300).contains(status) else { return LlmReply.failed }
                guard let text = Self.content(of: data) else { return .failed }
                return .output(text: text)
            } catch {
                return HTTPFailure.reason(error) == "timeout" ? .timeout : .failed
            }
        } onTimeout: {
            .timeout
        }
    }

    /// `choices[0].message.content`.
    static func content(of data: Data) -> String? {
        guard let json = try? JSONSerialization.jsonObject(with: data) as? [String: Any],
              let choices = json["choices"] as? [[String: Any]],
              let message = choices.first?["message"] as? [String: Any],
              let content = message["content"] as? String,
              !content.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty else { return nil }
        return content
    }
}

/// spext-core's correction, in the order the desktop runs it (docs/m6.md, work package 1,
/// "dictating one sentence"): the rule layer → the lexicon's direct replacements → when the
/// mode corrects: homophone hints → the correction request → the LLM → the output check →
/// falling back to the rule layer's text when the LLM's answer can't be used.
///
/// Without an LLM set up (or without the network: a keyboard without Full Access) it stops
/// after the lexicon, recorded as `fallback / not_configured` as the desktop does.
nonisolated struct SpextCorrector: TextCorrecting {
    struct Options: Sendable {
        var mode: SpextMode
        /// The system message (the mode's prompt); empty uses the built-in rules.
        var rules: String
        var removeFillers: Bool
        var endpoint: LLMEndpoint
        var budgetMs: Int
        /// False in a keyboard without Full Access: no request leaves the iPhone.
        var networkAllowed: Bool
    }

    let options: Options
    /// The personal lexicon, nil when it isn't open (no App Group) or turned off.
    let lexicon: Lexicon?
    /// Whether the lexicon's index may load now: the keyboard asks its memory first.
    let lexiconAllowed: @Sendable () -> Bool
    let llm: LLMClient

    var name: String { "spext" }

    func correct(_ text: String, language: String) async -> CorrectionResult {
        let heard = text.trimmingCharacters(in: .whitespacesAndNewlines)
        let options = self.options
        let lexicon = lexiconAllowed() ? self.lexicon : nil
        // 1–2: the rule layer, then the lexicon's replacements (both quick; the lexicon may
        // load jieba's dictionary the first time, so off the caller's thread).
        let (rule, hints) = (try? await Spext.background { () -> (String, [Hint]) in
            var rule = applyRules(text: heard, removeFillers: options.removeFillers)
            if let lexicon, let replaced = try? lexicon.applyReplacements(text: rule) {
                rule = replaced.text
            }
            let wantsHints = options.mode.postProcess && options.endpoint.isConfigured && options.networkAllowed
            let hints = wantsHints ? ((try? lexicon?.hints(ruleText: rule)) ?? []) : []
            return (rule, hints)
        }) ?? (heard, [])
        guard options.mode.postProcess else {
            return CorrectionResult(text: rule, changed: rule != heard, ruleText: rule)
        }
        let request = buildCorrectionRequest(rules: options.rules, transcript: rule, hints: hints)
        let reply: LlmReply
        var latency: UInt64?
        if !options.endpoint.isConfigured || !options.networkAllowed || rule.isEmpty {
            reply = .notConfigured
        } else {
            let started = Date()
            reply = await llm.complete(options.endpoint, request: request, budgetMs: options.budgetMs)
            latency = UInt64(Date().timeIntervalSince(started) * 1000)
        }
        let outcome = finishCorrection(ruleText: rule, systemPrompt: request.system, reply: reply)
        let used = outcome.status != "fallback"
        return CorrectionResult(
            text: outcome.text,
            changed: outcome.text != heard,
            ruleText: rule,
            record: CorrectionRecordValue(status: outcome.status, reason: outcome.reason, latencyMs: latency),
            prompt: used ? request.system : nil
        )
    }
}
