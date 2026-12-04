import Foundation
import SpextCore

/// An input mode, the same JSON as the desktop's `Mode` (`src-tauri/src/spext/modes.rs`), so
/// sync carries modes as they are. iOS has no shortcuts: the keyboard switches between modes,
/// and `activation` stays as the desktop left it (nil for modes made here).
///
/// Fields iOS doesn't know are kept: `extras` holds unknown keys of the stored JSON, and
/// `syncExtras` unknown keys of a synced document, which go back out with this mode's document
/// (work package 4: a newer desktop's fields survive an edit on the iPhone).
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
    /// A translation mode's target language: a code (`en`, `zh-Hans`…) or a name the user typed.
    var targetLanguage: String?
    /// Milliseconds; sync keeps the newest.
    var updatedAt: Int64
    var extras: [String: JSONValue] = [:]
    var syncExtras: [String: JSONValue] = [:]

    enum CodingKeys: String, CodingKey, CaseIterable {
        case id, name, enabled, activation, model
        case postProcess = "post_process"
        case promptId = "prompt_id"
        case targetLanguage = "target_language"
        case updatedAt = "updated_at"
        case syncExtras = "spext_sync_extras"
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
        model = try? c.decodeIfPresent(String.self, forKey: .model)
        postProcess = try c.decodeIfPresent(Bool.self, forKey: .postProcess) ?? false
        promptId = try? c.decodeIfPresent(String.self, forKey: .promptId)
        targetLanguage = try? c.decodeIfPresent(String.self, forKey: .targetLanguage)
        updatedAt = (try? c.decodeIfPresent(Int64.self, forKey: .updatedAt)) ?? 0
        syncExtras = (try? c.decodeIfPresent([String: JSONValue].self, forKey: .syncExtras)) ?? [:]
        let known = Set(CodingKeys.allCases.map(\.rawValue))
        let all = try decoder.container(keyedBy: AnyCodingKey.self)
        for key in all.allKeys where !known.contains(key.stringValue) {
            extras[key.stringValue] = try all.decode(JSONValue.self, forKey: key)
        }
    }

    func encode(to encoder: Encoder) throws {
        var c = encoder.container(keyedBy: CodingKeys.self)
        try c.encode(id, forKey: .id)
        try c.encode(name, forKey: .name)
        try c.encode(enabled, forKey: .enabled)
        try c.encode(activation, forKey: .activation)
        try c.encode(model, forKey: .model)
        try c.encode(postProcess, forKey: .postProcess)
        try c.encode(promptId, forKey: .promptId)
        try c.encode(targetLanguage, forKey: .targetLanguage)
        try c.encode(updatedAt, forKey: .updatedAt)
        if !syncExtras.isEmpty { try c.encode(syncExtras, forKey: .syncExtras) }
        var all = encoder.container(keyedBy: AnyCodingKey.self)
        for (key, value) in extras { try all.encode(value, forKey: AnyCodingKey(key)) }
    }

    /// The desktop's two default modes, by its binding ids.
    static let dictateID = "transcribe"
    static let correctID = "transcribe_with_post_process"
    /// The desktop's new-install translation mode (`translate::default_mode`).
    static let translateEnglishID = "mode_translate_en"

    var isHistoryMode: HistoryModeValue { HistoryModeValue(id: id, name: name) }

    /// A translation mode: dictation goes through the LLM and comes out in `targetLanguage`.
    var isTranslation: Bool {
        !(targetLanguage?.trimmingCharacters(in: .whitespaces).isEmpty ?? true)
    }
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
    var syncExtras: [String: JSONValue] = [:]

    enum CodingKeys: String, CodingKey {
        case id, name, prompt
        case syncExtras = "spext_sync_extras"
    }

    init(id: String, name: String, prompt: String, syncExtras: [String: JSONValue] = [:]) {
        self.id = id
        self.name = name
        self.prompt = prompt
        self.syncExtras = syncExtras
    }

    init(from decoder: Decoder) throws {
        let c = try decoder.container(keyedBy: CodingKeys.self)
        id = try c.decode(String.self, forKey: .id)
        name = try c.decode(String.self, forKey: .name)
        prompt = try c.decode(String.self, forKey: .prompt)
        syncExtras = (try? c.decodeIfPresent([String: JSONValue].self, forKey: .syncExtras)) ?? [:]
    }

    func encode(to encoder: Encoder) throws {
        var c = encoder.container(keyedBy: CodingKeys.self)
        try c.encode(id, forKey: .id)
        try c.encode(name, forKey: .name)
        try c.encode(prompt, forKey: .prompt)
        if !syncExtras.isEmpty { try c.encode(syncExtras, forKey: .syncExtras) }
    }

    /// The desktop's new-install prompt id (`defaults.rs`).
    static let correctID = "spext_correct_zh"
}

/// Modes and prompts in the App Group (`spext_modes`, `spext_prompts`, versioned as the
/// desktop's `ModesStore`), and which mode this iPhone uses now (not synced).
nonisolated struct ModeStore: @unchecked Sendable {
    private enum Key {
        static let modes = "spext_modes"
        static let prompts = "spext_prompts"
        static let selectedPrompt = "spext_selected_prompt"
        static let active = "settings.activeMode"
    }

    /// The desktop's `{"version": 1, "modes": [...]}`; other top-level keys are kept.
    private struct StoredModes: Codable {
        var version: Int
        var modes: [SpextMode]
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
            // As the desktop's new installs (M4): speak Chinese, get English.
            SpextMode(id: SpextMode.translateEnglishID, name: zh ? "说中文出英文" : "Speak Chinese, Type English",
                      postProcess: true, targetLanguage: "en", updatedAt: now),
        ]
    }

    /// Whether modes were ever saved here (or synced in): until then the defaults stand in.
    var hasStoredModes: Bool { defaults?.data(forKey: Key.modes) != nil }

    var modes: [SpextMode] {
        if let data = defaults?.data(forKey: Key.modes),
           let stored = try? JSONDecoder().decode(StoredModes.self, from: data), !stored.modes.isEmpty {
            return stored.modes
        }
        return Self.defaultModes(language: language, now: 0)
    }

    func setModes(_ modes: [SpextMode]) {
        defaults?.set(try? JSONEncoder().encode(StoredModes(version: 1, modes: modes)), forKey: Key.modes)
        ModeStore.changed()
    }

    /// Adds or replaces one mode (by id), stamping it as changed now.
    func save(_ mode: SpextMode, now: Int64 = Int64(Date().timeIntervalSince1970 * 1000)) {
        var all = modes
        var changed = mode
        changed.updatedAt = now
        if let index = all.firstIndex(where: { $0.id == mode.id }) { all[index] = changed } else { all.append(changed) }
        setModes(all)
    }

    /// Deletes a mode; the last one stays (the app needs one), as on the desktop.
    @discardableResult
    func delete(id: String) -> Bool {
        var all = modes
        guard all.count > 1, let index = all.firstIndex(where: { $0.id == id }) else { return false }
        all.remove(at: index)
        setModes(all)
        return true
    }

    /// A new mode's id, the desktop's style (`mode_<hex>`).
    static func newID() -> String {
        "mode_" + UUID().uuidString.replacingOccurrences(of: "-", with: "").prefix(12).lowercased()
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

    /// The keyboard's mode button: the next enabled mode that can run here (`usable`).
    @discardableResult
    func toggle(usable: (SpextMode) -> Bool = { _ in true }) -> SpextMode {
        let all = modes.filter(\.enabled)
        guard let index = all.firstIndex(where: { $0.id == active.id }), all.count > 1 else { return active }
        for step in 1..<all.count {
            let next = all[(index + step) % all.count]
            if usable(next) {
                setActive(next.id)
                return next
            }
        }
        return active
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
        ModeStore.changed()
    }

    var selectedPromptID: String {
        get { defaults?.string(forKey: Key.selectedPrompt) ?? SpextPrompt.correctID }
        nonmutating set { defaults?.set(newValue, forKey: Key.selectedPrompt) }
    }

    /// The prompt a mode uses: its own, else the selected one.
    func prompt(for mode: SpextMode) -> SpextPrompt? {
        let all = prompts
        return all.first { $0.id == (mode.promptId ?? selectedPromptID) } ?? all.first
    }

    /// Posted when modes or prompts change here (the app nudges sync; pages reload).
    static let didChange = Notification.Name("ai.spext.ios.modesChanged")

    private static func changed() {
        NotificationCenter.default.post(name: didChange, object: nil)
    }
}
