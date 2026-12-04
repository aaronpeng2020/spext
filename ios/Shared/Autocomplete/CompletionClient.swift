import Foundation
import SpextCore

/// One continuation request to an OpenAI-compatible `POST {base}/completions` (plain text
/// completion: continuing text wants a base model, not a chat template).
nonisolated struct CompletionClient: Sendable {
    let http: any HTTPClient

    /// Tokens per continuation, as the desktop (`N_PREDICT`).
    static let maxTokens = 24

    struct Choice: Equatable, Sendable {
        var text: String
        /// Tokens with their log probabilities, when the endpoint gave them.
        var pieces: [TokenPiece]?
        /// Stopped by itself (`stop`), not at `max_tokens`.
        var complete: Bool
    }

    enum Failure: Error, Equatable {
        case notConfigured
        /// No `/completions` here (404, 405, 501), or an answer that isn't a completion.
        case unsupported
        case http(Int)
        case transport(String)
    }

    static func completionsURL(_ base: String) -> URL? {
        var s = base.trimmingCharacters(in: .whitespacesAndNewlines)
        while s.hasSuffix("/") { s.removeLast() }
        if s.hasSuffix("/chat/completions") { s.removeLast("/chat/completions".count) }
        if !s.hasSuffix("/completions") { s += "/completions" }
        guard let url = URL(string: s), url.scheme == "https" || url.scheme == "http", url.host != nil else { return nil }
        return url
    }

    /// `samples` > 1 asks for that many continuations (`n`) at temperature 0.7; otherwise one
    /// at temperature 0 with `logprobs`.
    func request(_ endpoint: LLMEndpoint, prompt: String, samples: Int, timeout: TimeInterval = 8) -> URLRequest? {
        guard endpoint.isConfigured, let url = Self.completionsURL(endpoint.baseURL) else { return nil }
        var r = URLRequest(url: url, timeoutInterval: timeout)
        r.httpMethod = "POST"
        r.setValue("application/json", forHTTPHeaderField: "Content-Type")
        if let key = endpoint.apiKey?.trimmingCharacters(in: .whitespacesAndNewlines), !key.isEmpty {
            r.setValue("Bearer \(key)", forHTTPHeaderField: "Authorization")
        }
        var body: [String: Any] = [
            "model": endpoint.model.trimmingCharacters(in: .whitespaces),
            "prompt": prompt,
            "max_tokens": Self.maxTokens,
            "stop": ["\n"],
            "stream": false,
        ]
        if samples > 1 {
            body["n"] = samples
            body["temperature"] = 0.7
        } else {
            body["temperature"] = 0
            body["logprobs"] = 1
        }
        r.httpBody = try? JSONSerialization.data(withJSONObject: body)
        return r
    }

    func complete(_ endpoint: LLMEndpoint, prompt: String, samples: Int) async throws -> [Choice] {
        guard let request = request(endpoint, prompt: prompt, samples: samples) else { throw Failure.notConfigured }
        let status: Int
        let data: Data
        do {
            (status, data) = try await http.send(request)
        } catch is CancellationError {
            throw CancellationError()
        } catch let error as URLError where error.code == .cancelled {
            throw CancellationError()
        } catch {
            throw Failure.transport(HTTPFailure.reason(error))
        }
        if [404, 405, 501].contains(status) { throw Failure.unsupported }
        guard (200..<300).contains(status) else { throw Failure.http(status) }
        guard let choices = Self.parse(data) else { throw Failure.unsupported }
        return choices
    }

    /// `choices[].text`, `finish_reason`, and `logprobs.tokens` / `token_logprobs` when present.
    static func parse(_ data: Data) -> [Choice]? {
        guard let json = try? JSONSerialization.jsonObject(with: data) as? [String: Any],
              let choices = json["choices"] as? [[String: Any]], !choices.isEmpty else { return nil }
        var out: [Choice] = []
        for c in choices {
            guard let text = c["text"] as? String else { return nil }
            var pieces: [TokenPiece]?
            if let lp = c["logprobs"] as? [String: Any], let tokens = lp["tokens"] as? [String],
               let probs = lp["token_logprobs"] as? [Any], tokens.count == probs.count, !tokens.isEmpty {
                pieces = zip(tokens, probs).map { TokenPiece(text: $0, logprob: ($1 as? NSNumber).map { Float(truncating: $0) }) }
            }
            out.append(Choice(text: text, pieces: pieces, complete: (c["finish_reason"] as? String) == "stop"))
        }
        return out
    }

    /// Settings' check: what this endpoint can give (one tiny request each way).
    func probe(_ endpoint: LLMEndpoint) async -> AutocompleteCapability {
        let prompt = "The quick brown fox jumps over the"
        if let one = try? await complete(endpoint, prompt: prompt, samples: 1), one.first?.pieces != nil {
            return .logprobs
        }
        if let two = try? await complete(endpoint, prompt: prompt, samples: 2), two.count >= 2 {
            return .sampling
        }
        return .unsupported
    }
}

/// From the text before the cursor to a continuation worth showing (spext-core's window,
/// personal retrieval, prompt, cleaning and confidence), or nil.
nonisolated struct ContinuationMaker: Sendable {
    let client: CompletionClient
    let endpoint: LLMEndpoint
    let capability: AutocompleteCapability
    /// Personal retrieval (recent history and accepted continuations), nil to go without.
    let retriever: Retriever?
    let threshold: Float

    /// Characters of context, as the desktop's CPU window.
    static let windowChars: UInt64 = 200

    struct Made: Equatable, Sendable {
        var text: String
        /// Why it isn't shown (a cleaning reason, `low_confidence`, `disagree`), for diagnostics.
        var hidden: String?
    }

    func make(before: String) async throws -> Made {
        let window = autocompleteWindow(before: before, maxChars: Self.windowChars, step: Self.windowChars / 4)
        let partial = window.partial.trimmingCharacters(in: .whitespaces)
        let personal = retriever?.query(before: window.prompt, partial: partial) ?? PersonalContext(history: [], terms: [])
        let prompt = autocompletePrompt(window: window, personal: personal)
        switch capability {
        case .unsupported:
            return Made(text: "", hidden: "unsupported")
        case .logprobs:
            let choices = try await client.complete(endpoint, prompt: prompt.prompt, samples: 1)
            guard let c = choices.first else { return Made(text: "", hidden: "empty") }
            let cleaned = cleanSuggestion(before: window.before, raw: c.text, partial: window.partial, known: prompt.known, complete: c.complete)
            guard let text = cleaned.text else { return Made(text: "", hidden: cleaned.hideReason) }
            let confidence = c.pieces.flatMap { suggestionConfidence(pieces: $0, rangeStart: cleaned.rangeStart, rangeEnd: cleaned.rangeEnd) }
            guard let confidence, confidence >= threshold else { return Made(text: "", hidden: "low_confidence") }
            return Made(text: text, hidden: nil)
        case .sampling:
            let choices = try await client.complete(endpoint, prompt: prompt.prompt, samples: 2)
            let texts = choices.prefix(2).compactMap {
                cleanSuggestion(before: window.before, raw: $0.text, partial: window.partial, known: prompt.known, complete: $0.complete).text
            }
            guard texts.count == 2 else { return Made(text: "", hidden: "disagree") }
            let agreed = Self.agreement(texts[0], texts[1], terms: personal.terms)
            guard !agreed.trimmingCharacters(in: .whitespaces).isEmpty else { return Made(text: "", hidden: "disagree") }
            return Made(text: agreed, hidden: nil)
        }
    }

    /// The whole words two samples share from the start.
    static func agreement(_ a: String, _ b: String, terms: [String]) -> String {
        var out = ""
        for word in splitSuggestionWords(text: a, terms: terms) {
            let next = out + word
            guard b.hasPrefix(next) else { break }
            // The word must end where `b` also ends a word (not "run" of "running").
            let rest = b.dropFirst(next.count)
            if let first = rest.first, let lastOfWord = word.last, lastOfWord.isLetter || lastOfWord.isNumber,
               first.isLetter || first.isNumber, !Self.isCJK(first) {
                break
            }
            out = next
        }
        return out.trimmingCharacters(in: .whitespaces).isEmpty ? "" : out
    }

    static func isCJK(_ c: Character) -> Bool {
        c.unicodeScalars.contains { (0x3400...0x9FFF).contains($0.value) || (0xF900...0xFAFF).contains($0.value) }
    }
}
