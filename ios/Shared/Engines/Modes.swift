import Foundation
import SpextCore

/// An input mode, the same JSON as the desktop's `Mode` (`src-tauri/src/spext/modes.rs`), so
/// work package 4 syncs modes as they are. iOS has no shortcuts: the keyboard switches between
/// modes, and `activation` stays nil.
nonisolated struct SpextMode: Codable, Equatable, Identifiable, Sendable {
    var id: String
    var name: String
    var enabled: Bool = true
    var activation: String?
    /// The recognition route (`local`, `online:<id>`); nil follows Settings.
    var model: String?
    /// Whether the LLM corrects this mode's dictations.
    var postProcess: Bool
    /// Which prompt (`spext_prompts`); nil uses the selected one.
    var promptId: String?
    /// A translation mode's target language (work package 4).
    var targetLanguage: String?
    /// Milliseconds; sync keeps the newest.
    var updatedAt: Int64

    enum CodingKeys: String, CodingKey {
        case id, name, enabled, activation, model
        case postProcess = "post_process"
        case promptId = "prompt_id"
        case targetLanguage = "target_language"
        case updatedAt = "updated_at"
    }

    init(id: String, name: String, enabled: Bool = true, activation: String? = nil, model: String? = nil,
         postProcess: Bool, promptId: String? = nil, targetLanguage: String? = nil, updatedAt: Int64) {
        self.id = id
        self.name = name
        self.enabled = enabled
        self.activation = activation
        self.model = model
        self.postProcess = postProcess
        self.promptId = promptId
        self.targetLanguage = targetLanguage
        self.updatedAt = updatedAt
    }

    init(from decoder: Decoder) throws {
        let c = try decoder.container(keyedBy: CodingKeys.self)
        id = try c.decode(String.self, forKey: .id)
        name = try c.decode(String.self, forKey: .name)
        enabled = try c.decodeIfPresent(Bool.self, forKey: .enabled) ?? true
        activation = try? c.decodeIfPresent(String.self, forKey: .activation)
        model = try c.decodeIfPresent(String.self, forKey: .model)
        postProcess = try c.decodeIfPresent(Bool.self, forKey: .postProcess) ?? false
        promptId = try c.decodeIfPresent(String.self, forKey: .promptId)
        targetLanguage = try c.decodeIfPresent(String.self, forKey: .targetLanguage)
        updatedAt = try c.decodeIfPresent(Int64.self, forKey: .updatedAt) ?? 0
    }

    /// The desktop's two default modes, by its binding ids.
    static let dictateID = "transcribe"
    static let correctID = "transcribe_with_post_process"

    var isHistoryMode: HistoryModeValue { HistoryModeValue(id: id, name: name) }
}

/// A mode as history stores it (`spext_entry_modes`).
nonisolated struct HistoryModeValue: Equatable, Sendable {
    var id: String
    var name: String
}

/// A correction prompt, the desktop's `LLMPrompt` (`id`, `name`, `prompt`).
nonisolated struct SpextPrompt: Codable, Equatable, Identifiable, Sendable {
    var id: String
    var name: String
    var prompt: String

    /// The desktop's new-install prompt id (`defaults.rs`).
    static let correctID = "spext_correct_zh"
}

/// Modes and prompts in the App Group (`spext_modes`, `spext_prompts`, versioned as the
/// desktop's `ModesStore`), and which mode this iPhone uses now (not synced).
nonisolated struct ModeStore {
    private enum Key {
        static let modes = "spext_modes"
        static let prompts = "spext_prompts"
        static let selectedPrompt = "spext_selected_prompt"
        static let active = "settings.activeMode"
    }

    private struct Stored<T: Codable>: Codable {
        var version: Int
        var items: T

        enum CodingKeys: String, CodingKey { case version, items = "modes" }
    }

    private struct StoredPrompts: Codable {
        var version: Int
        var prompts: [SpextPrompt]
    }

    let defaults: UserDefaults?
    let language: String

    init(defaults: UserDefaults? = UserDefaults(suiteName: SpextIdentifiers.appGroup),
         language: String = Locale.preferredLanguages.first ?? "en") {
        self.defaults = defaults
        self.language = language
    }

    static func defaultModes(language: String, now: Int64) -> [SpextMode] {
        let zh = language.lowercased().hasPrefix("zh")
        return [
            SpextMode(id: SpextMode.dictateID, name: zh ? "听写" : "Dictate", postProcess: false, updatedAt: now),
            SpextMode(id: SpextMode.correctID, name: zh ? "听写并校正" : "Dictate & Correct", postProcess: true, updatedAt: now),
        ]
    }

    var modes: [SpextMode] {
        if let data = defaults?.data(forKey: Key.modes),
           let stored = try? JSONDecoder().decode(Stored<[SpextMode]>.self, from: data), !stored.items.isEmpty {
            return stored.items
        }
        return Self.defaultModes(language: language, now: Int64(Date().timeIntervalSince1970 * 1000))
    }

    func setModes(_ modes: [SpextMode]) {
        defaults?.set(try? JSONEncoder().encode(Stored(version: 1, items: modes)), forKey: Key.modes)
    }

    /// The mode the keyboard and the app dictate with: "Dictate & Correct" on a new install,
    /// as the desktop's default.
    var active: SpextMode {
        let all = modes.filter(\.enabled)
        let id = defaults?.string(forKey: Key.active) ?? SpextMode.correctID
        return all.first { $0.id == id } ?? all.first { $0.id == SpextMode.correctID } ?? all.first ?? modes[0]
    }

    func setActive(_ id: String) {
        defaults?.set(id, forKey: Key.active)
    }

    /// The keyboard's mode button: the next enabled mode.
    @discardableResult
    func toggle() -> SpextMode {
        let all = modes.filter(\.enabled)
        guard let index = all.firstIndex(where: { $0.id == active.id }), all.count > 1 else { return active }
        let next = all[(index + 1) % all.count]
        setActive(next.id)
        return next
    }

    var prompts: [SpextPrompt] {
        if let data = defaults?.data(forKey: Key.prompts),
           let stored = try? JSONDecoder().decode(StoredPrompts.self, from: data), !stored.prompts.isEmpty {
            return stored.prompts
        }
        // The desktop's new-install prompt: same id, name and text (`defaults.rs`).
        return [SpextPrompt(id: SpextPrompt.correctID, name: "中英混说校正（SPEXT）", prompt: defaultCorrectionRules())]
    }

    func setPrompts(_ prompts: [SpextPrompt]) {
        defaults?.set(try? JSONEncoder().encode(StoredPrompts(version: 1, prompts: prompts)), forKey: Key.prompts)
    }

    /// The prompt a mode uses: its own, else the selected one.
    func prompt(for mode: SpextMode) -> SpextPrompt? {
        let all = prompts
        let selected = defaults?.string(forKey: Key.selectedPrompt) ?? SpextPrompt.correctID
        return all.first { $0.id == (mode.promptId ?? selected) } ?? all.first
    }
}
