import Foundation

/// SPEXT's own settings, in the App Group so the keyboard reads what the app chose. The
/// warm session and microphone settings stay in `KeyboardBridge`, as hex had them. Secrets
/// (API keys) are not here: they live in the keychain (`SecretStore`).
nonisolated struct SpextSettings {
    private enum Key {
        static let recognizer = "settings.recognizer"
        static let language = "settings.language"
        static let onboardingCompleted = "onboarding.completed"
        static let highAccuracy = "settings.recognition.highAccuracy"
        static let removeFillers = "settings.correction.removeFillers"
        static let useLexicon = "settings.correction.useLexicon"
        static let llmBaseURL = "settings.llm.baseURL"
        static let llmModel = "settings.llm.model"
        static let llmTimeoutMs = "settings.llm.timeoutMs"
        static let onlineASR = "settings.onlineASR"
        static let modelMirror = "settings.models.mirror"
        static let wifiOnly = "settings.models.wifiOnly"
        static let modelPromptDismissed = "settings.models.promptDismissed"
    }

    /// The languages Settings › Recognition offers.
    static let languages = ["zh-CN", "en-US"]

    /// Correction's time budget (PLAN 5.3), as the desktop's `correction.rs`.
    static let defaultLLMTimeoutMs = 1500
    static let llmTimeoutRange = 500...30_000

    let defaults: UserDefaults?

    init(defaults: UserDefaults? = UserDefaults(suiteName: SpextIdentifiers.appGroup)) {
        self.defaults = defaults
    }

    var recognizer: RecognizerChoice {
        get {
            defaults?.string(forKey: Key.recognizer).flatMap(RecognizerChoice.init(rawValue:)) ?? .platformDefault
        }
        nonmutating set { defaults?.set(newValue.rawValue, forKey: Key.recognizer) }
    }

    /// BCP 47. Chinese unless chosen.
    var language: String {
        get {
            guard let stored = defaults?.string(forKey: Key.language), Self.languages.contains(stored) else {
                return Self.languages[0]
            }
            return stored
        }
        nonmutating set { defaults?.set(newValue, forKey: Key.language) }
    }

    var onboardingCompleted: Bool {
        get { defaults?.bool(forKey: Key.onboardingCompleted) ?? false }
        nonmutating set { defaults?.set(newValue, forKey: Key.onboardingCompleted) }
    }

    /// Qwen3-ASR 0.6B in the app (the keyboard hands its dictations to the app).
    var highAccuracy: Bool {
        get { defaults?.bool(forKey: Key.highAccuracy) ?? false }
        nonmutating set { defaults?.set(newValue, forKey: Key.highAccuracy) }
    }

    /// The rule layer drops Chinese fillers (嗯、呃…); on, as the desktop's new installs.
    var removeFillers: Bool {
        get { defaults?.object(forKey: Key.removeFillers) as? Bool ?? true }
        nonmutating set { defaults?.set(newValue, forKey: Key.removeFillers) }
    }

    /// The personal lexicon's direct replacements and homophone hints.
    var useLexicon: Bool {
        get { defaults?.object(forKey: Key.useLexicon) as? Bool ?? true }
        nonmutating set { defaults?.set(newValue, forKey: Key.useLexicon) }
    }

    /// The OpenAI-compatible endpoint for correction, e.g. `https://api.openai.com/v1`.
    var llmBaseURL: String {
        get { defaults?.string(forKey: Key.llmBaseURL) ?? "" }
        nonmutating set { defaults?.set(newValue.trimmingCharacters(in: .whitespacesAndNewlines), forKey: Key.llmBaseURL) }
    }

    var llmModel: String {
        get { defaults?.string(forKey: Key.llmModel) ?? "" }
        nonmutating set { defaults?.set(newValue.trimmingCharacters(in: .whitespacesAndNewlines), forKey: Key.llmModel) }
    }

    var llmTimeoutMs: Int {
        get {
            let stored = defaults?.integer(forKey: Key.llmTimeoutMs) ?? 0
            guard stored > 0 else { return Self.defaultLLMTimeoutMs }
            return min(max(stored, Self.llmTimeoutRange.lowerBound), Self.llmTimeoutRange.upperBound)
        }
        nonmutating set {
            defaults?.set(min(max(newValue, Self.llmTimeoutRange.lowerBound), Self.llmTimeoutRange.upperBound), forKey: Key.llmTimeoutMs)
        }
    }

    var onlineASR: OnlineASRSettings {
        get {
            guard let data = defaults?.data(forKey: Key.onlineASR),
                  let decoded = try? JSONDecoder().decode(OnlineASRSettings.self, from: data) else { return OnlineASRSettings() }
            return decoded
        }
        nonmutating set { defaults?.set(try? JSONEncoder().encode(newValue), forKey: Key.onlineASR) }
    }

    /// The model download mirror (`https://hf-mirror.com`…), nil for Hugging Face.
    var modelMirror: String? {
        get { defaults?.string(forKey: Key.modelMirror) }
        nonmutating set {
            if let value = newValue, let normalized = ModelMirror.normalize(value) ?? nil {
                defaults?.set(normalized, forKey: Key.modelMirror)
            } else {
                defaults?.removeObject(forKey: Key.modelMirror)
            }
        }
    }

    /// Download models over Wi-Fi only (they are 250 MB and 850 MB). On by default.
    var wifiOnly: Bool {
        get { defaults?.object(forKey: Key.wifiOnly) as? Bool ?? true }
        nonmutating set { defaults?.set(newValue, forKey: Key.wifiOnly) }
    }

    /// Home's "Download the speech model" banner was closed.
    var modelPromptDismissed: Bool {
        get { defaults?.bool(forKey: Key.modelPromptDismissed) ?? false }
        nonmutating set { defaults?.set(newValue, forKey: Key.modelPromptDismissed) }
    }
}

/// Online recognition (Settings › Recognition › Online), the desktop's `AsrProvider` minus
/// the parts iOS doesn't have (several providers, per-mode routes). The API key is in the keychain.
nonisolated struct OnlineASRSettings: Codable, Equatable, Sendable {
    var baseURL = ""
    var model = ""
    /// Empty: the recognition language.
    var language = ""
    var prompt = ""
    /// `flac` or `wav`.
    var audioFormat = "flac"
    var timeoutSecs = 10
    /// When the user agreed that recordings go to this service; nil: online recognition is off.
    var consentedAt: Date?

    var isConfigured: Bool {
        !baseURL.trimmingCharacters(in: .whitespaces).isEmpty && !model.trimmingCharacters(in: .whitespaces).isEmpty
    }

    var isEnabled: Bool { consentedAt != nil && isConfigured }

    /// A short name for history (`asr.provider`): the service's host.
    var providerName: String {
        URL(string: baseURL.trimmingCharacters(in: .whitespaces))?.host ?? "online"
    }
}
