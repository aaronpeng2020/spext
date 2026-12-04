import Foundation
import UIKit

/// Candidate-bar continuations (PLAN 5.9 for iOS: English typing and continuing a dictation;
/// the model runs at the user's own OpenAI-compatible `/completions` endpoint). Off by default.
nonisolated struct AutocompleteSettings: Codable, Equatable, Sendable {
    /// When the user agreed that the text before the cursor goes to the service; nil: off.
    var consentedAt: Date?
    /// Empty: correction's LLM address.
    var baseURL = ""
    /// A base (completion) model at that endpoint.
    var model = ""
    /// Use its own API key (`autocomplete.apiKey` in the keychain) rather than correction's.
    var ownKey = false
    /// How long typing must pause before a request (ms).
    var pauseMs = 600
    /// At least this long between two requests (ms).
    var minIntervalMs = 1500
    var perMinute = 12
    var perDay = 300
    /// What the endpoint can give (`Settings › Continuations › Check`).
    var capability: AutocompleteCapability?

    var isEnabled: Bool { consentedAt != nil && !model.trimmingCharacters(in: .whitespaces).isEmpty }

    /// The endpoint, falling back to correction's address and key.
    func endpoint(settings: SpextSettings, secrets: any SecretStore) -> LLMEndpoint {
        let base = baseURL.trimmingCharacters(in: .whitespacesAndNewlines)
        return LLMEndpoint(
            baseURL: base.isEmpty ? settings.llmBaseURL : base,
            model: model,
            apiKey: secrets.read(ownKey ? KeychainSecretStore.autocompleteAccount : KeychainSecretStore.llmAccount)
        )
    }

    static let defaults = AutocompleteSettings()
}

/// How confident a continuation is, as the endpoint allows.
nonisolated enum AutocompleteCapability: String, Codable, Sendable {
    /// Token probabilities (`logprobs`): the desktop's confidence threshold.
    case logprobs
    /// No probabilities but several samples (`n`): show only what two samples agree on.
    case sampling
    /// `/completions` missing, or one sample without probabilities: the feature stays off.
    case unsupported
}

/// What the keyboard knows of the field it types into.
nonisolated struct FieldTraits: Equatable, Sendable {
    var secure = false
    var keyboardType: UIKeyboardType = .default
    var contentType: UITextContentType?
    var fullAccess = true

    init(secure: Bool = false, keyboardType: UIKeyboardType = .default, contentType: UITextContentType? = nil, fullAccess: Bool = true) {
        self.secure = secure
        self.keyboardType = keyboardType
        self.contentType = contentType
        self.fullAccess = fullAccess
    }
}

/// Where continuations may run: never in secure fields, number / phone / email / URL pads, or
/// fields for passwords, one-time codes, usernames, payment, contact and address details; never
/// without Full Access (no network).
nonisolated enum AutocompletePolicy {
    enum Blocked: String, Equatable, Sendable {
        case off, notConfigured, unsupported, noFullAccess, secure, fieldType
        /// The keyboard lacks the room for spext-core's dictionary (continuations load it).
        case memory
    }

    static let blockedKeyboards: Set<UIKeyboardType> = [
        .numberPad, .phonePad, .decimalPad, .asciiCapableNumberPad, .namePhonePad, .emailAddress, .URL, .webSearch, .numbersAndPunctuation,
    ]

    static let blockedContent: Set<UITextContentType> = {
        var types: Set<UITextContentType> = [
            .password, .newPassword, .oneTimeCode, .username, .emailAddress, .telephoneNumber,
            .creditCardNumber, .fullStreetAddress, .streetAddressLine1, .streetAddressLine2,
            .postalCode, .addressCity, .addressState, .addressCityAndState, .URL,
            .name, .givenName, .familyName, .middleName, .namePrefix, .nameSuffix, .nickname,
        ]
        if #available(iOS 17.0, *) {
            types.formUnion([.creditCardSecurityCode, .creditCardExpiration, .creditCardName, .birthdate])
        }
        return types
    }()

    static func blocked(_ settings: AutocompleteSettings, llmConfigured: Bool, field: FieldTraits) -> Blocked? {
        guard settings.isEnabled else { return .off }
        if settings.capability == .unsupported { return .unsupported }
        if settings.baseURL.trimmingCharacters(in: .whitespaces).isEmpty && !llmConfigured { return .notConfigured }
        guard field.fullAccess else { return .noFullAccess }
        if field.secure { return .secure }
        if blockedKeyboards.contains(field.keyboardType) { return .fieldType }
        if let type = field.contentType, blockedContent.contains(type) { return .fieldType }
        return nil
    }

    /// English typing: the text before the cursor ends in a Latin letter or a space, and the
    /// window has at least three Latin words. (Chinese typing happens in the system's pinyin
    /// keyboard, where SPEXT isn't on screen.)
    static func typingTriggers(before: String) -> Bool {
        guard let last = before.last, last == " " || (last.isASCII && last.isLetter) else { return false }
        let tail = before.suffix(200)
        var words = 0
        var inWord = false
        for c in tail {
            let latin = c.isASCII && c.isLetter
            if latin && !inWord { words += 1 }
            inWord = latin
        }
        return words >= 3
    }
}

/// The request limits (`AutocompleteSettings`), so continuations don't burn through the user's
/// quota: a gap between requests, a per-minute and a per-day cap. Times are seconds since 1970;
/// the day count lives in the App Group (`count`, `day`) so the keyboard's processes share it.
nonisolated struct AutocompleteRateLimiter {
    var recent: [TimeInterval] = []
    var dayKey = ""
    var dayCount = 0

    static func dayKey(_ t: TimeInterval) -> String {
        let f = DateFormatter()
        f.calendar = Calendar(identifier: .gregorian)
        f.locale = Locale(identifier: "en_US_POSIX")
        f.dateFormat = "yyyy-MM-dd"
        return f.string(from: Date(timeIntervalSince1970: t))
    }

    enum Refusal: Equatable { case tooSoon, minute, day }

    func check(now: TimeInterval, settings: AutocompleteSettings) -> Refusal? {
        let today = Self.dayKey(now)
        if today == dayKey, dayCount >= settings.perDay { return .day }
        if let last = recent.last, (now - last) * 1000 < Double(settings.minIntervalMs) { return .tooSoon }
        if recent.filter({ now - $0 < 60 }).count >= settings.perMinute { return .minute }
        return nil
    }

    mutating func record(now: TimeInterval) {
        let today = Self.dayKey(now)
        if today != dayKey {
            dayKey = today
            dayCount = 0
        }
        dayCount += 1
        recent = recent.filter { now - $0 < 60 } + [now]
    }

    private static let countKey = "autocomplete.dayCount"
    private static let dayKeyKey = "autocomplete.day"

    static func load(_ defaults: UserDefaults?) -> AutocompleteRateLimiter {
        var l = AutocompleteRateLimiter()
        l.dayKey = defaults?.string(forKey: dayKeyKey) ?? ""
        l.dayCount = defaults?.integer(forKey: countKey) ?? 0
        return l
    }

    func save(_ defaults: UserDefaults?) {
        defaults?.set(dayKey, forKey: Self.dayKeyKey)
        defaults?.set(dayCount, forKey: Self.countKey)
    }

    /// Requests today (Settings shows it).
    static func usedToday(_ defaults: UserDefaults?, now: TimeInterval = Date().timeIntervalSince1970) -> Int {
        let l = load(defaults)
        return l.dayKey == dayKey(now) ? l.dayCount : 0
    }
}
