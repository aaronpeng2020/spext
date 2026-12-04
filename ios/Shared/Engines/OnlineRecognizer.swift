import Foundation
import SpextCore

/// Online recognition through an OpenAI-compatible `POST {base}/audio/transcriptions`, as the
/// desktop's M1 work package 6: spext-core builds the multipart body (FLAC, else WAV), the
/// timeout (set seconds + a quarter of the audio, at most 300 s) and reads the reply; this
/// sends it with `URLSession`. Off by default. It fails with a reason code (`timeout`,
/// `auth`…) and `FallbackRecognizer` then transcribes on this iPhone.
nonisolated struct OnlineRecognizer: SpeechRecognizing {
    let settings: OnlineASRSettings
    let apiKey: String?
    let language: String
    /// Words to bias toward (the lexicon's hot words), joined into `prompt` (200 characters at most).
    let words: [String]
    let http: any HTTPClient

    var engineName: String { String(localized: "engine.online", bundle: .spext) }

    struct Failure: Error, NoSpeechError, LocalizedError {
        let provider: String
        let reason: String
        let message: String
        let latencyMs: UInt64?
        var meansNoSpeech: Bool { false }
        var errorDescription: String? { message }
    }

    func transcribe(_ audioURL: URL, hints: [String]) async throws -> RecognitionResult {
        let samples = try await Spext.background { try AudioLoader.load16kMono(audioURL) }
        if samples.isEmpty || audioIsSilent(samples: samples) { throw DictationPipeline.NothingHeard() }
        let provider = settings.providerName
        let config = OnlineAsrConfig(
            baseUrl: settings.baseURL,
            model: settings.model,
            language: settings.language.isEmpty ? nil : settings.language,
            appLanguage: language,
            prompt: settings.prompt,
            words: words + hints,
            audioFormat: settings.audioFormat,
            timeoutSecs: UInt32(max(1, settings.timeoutSecs))
        )
        let boundary = "spext-\(UUID().uuidString.lowercased())"
        let built: OnlineAsrRequest
        do {
            built = try await Spext.background { try onlineAsrRequest(config: config, samples: samples, boundary: boundary) }
        } catch let OnlineAsrError.Failed(reason, message) {
            throw Failure(provider: provider, reason: reason, message: message, latencyMs: nil)
        }
        guard let url = URL(string: built.url), url.scheme == "https" || url.scheme == "http" else {
            throw Failure(provider: provider, reason: "not_configured", message: "bad address", latencyMs: nil)
        }
        var request = URLRequest(url: url, timeoutInterval: built.timeoutSecs)
        request.httpMethod = "POST"
        request.setValue(built.contentType, forHTTPHeaderField: "Content-Type")
        if let key = apiKey?.trimmingCharacters(in: .whitespacesAndNewlines), !key.isEmpty {
            request.setValue("Bearer \(key)", forHTTPHeaderField: "Authorization")
        }
        request.httpBody = built.body
        let started = Date()
        let http = self.http
        let sent = request
        let outcome: Result<(status: Int, body: Data), Error> = await withTimeBudget(seconds: built.timeoutSecs) {
            do { return .success(try await http.send(sent)) } catch { return .failure(error) }
        } onTimeout: {
            .failure(URLError(.timedOut))
        }
        let latency = UInt64(Date().timeIntervalSince(started) * 1000)
        switch outcome {
        case .failure(let error):
            throw Failure(provider: provider, reason: HTTPFailure.reason(error), message: error.localizedDescription, latencyMs: latency)
        case .success(let response):
            let body = String(decoding: response.body, as: UTF8.self)
            let text: String
            do {
                text = try onlineAsrParse(status: UInt16(clamping: response.status), body: body)
            } catch let OnlineAsrError.Failed(reason, message) {
                throw Failure(provider: provider, reason: reason, message: message, latencyMs: latency)
            }
            if text.isEmpty { throw DictationPipeline.NothingHeard() }
            return RecognitionResult(
                text: text,
                language: language,
                engine: "\(engineName) · \(provider)",
                record: RecognitionRecord(engine: "online", provider: provider, model: settings.model, error: nil, latencyMs: latency)
            )
        }
    }
}
