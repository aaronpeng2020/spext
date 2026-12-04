import Foundation

/// SPEXT's own settings, in the App Group so the keyboard reads what the app chose. The
/// warm session and microphone settings stay in `KeyboardBridge`, as hex had them.
nonisolated struct SpextSettings {
    private enum Key {
        static let recognizer = "settings.recognizer"
        static let language = "settings.language"
        static let onboardingCompleted = "onboarding.completed"
    }

    /// The languages Settings › Recognition offers.
    static let languages = ["zh-CN", "en-US"]

    private let defaults: UserDefaults?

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
}
