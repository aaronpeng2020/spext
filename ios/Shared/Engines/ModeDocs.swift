import Foundation
import SpextCore

/// Modes and prompts in sync (the engine's `SyncDocStore`, collections `mode` and `prompt`),
/// the same documents as the desktop's `src-tauri/src/spext/sync/docs.rs`:
///
/// - A mode syncs its name, whether it corrects, its prompt and its translation target. What
///   belongs to a device stays: enabled, the desktop's shortcut style (`activation`) and
///   recognition route (`model`), and any field iOS doesn't know.
/// - A prompt syncs its name and text.
/// - Unknown fields in a synced document are kept (`syncExtras`) and go back out with it.
nonisolated enum ModeDocs {
    static let mode = "mode"
    static let prompt = "prompt"
    /// The desktop's limits (`modes.rs` MAX_NAME_CHARS, `docs.rs` MAX_PROMPT_CHARS).
    static let maxNameChars = 40
    static let maxPromptChars = 20_000
    /// The fields a mode's document carries (`docs.rs` `mode_doc`).
    static let modeFields: Set<String> = ["name", "post_process", "prompt_id", "target_language"]
    static let promptFields: Set<String> = ["name", "prompt"]

    /// An id from another device: letters, digits, `_` and `-`, 1–80 (the desktop's `valid_id`).
    static func validID(_ id: String) -> Bool {
        (1...80).contains(id.utf8.count) && id.allSatisfy { ($0.isASCII && ($0.isLetter || $0.isNumber)) || $0 == "_" || $0 == "-" }
    }

    static func modeDoc(_ m: SpextMode) -> [String: JSONValue] {
        var doc = m.syncExtras.filter { !modeFields.contains($0.key) }
        doc["name"] = .string(m.name)
        doc["post_process"] = .bool(m.postProcess)
        doc["prompt_id"] = m.promptId.map(JSONValue.string) ?? .null
        doc["target_language"] = m.targetLanguage.map(JSONValue.string) ?? .null
        return doc
    }

    static func promptDoc(_ p: SpextPrompt) -> [String: JSONValue] {
        var doc = p.syncExtras.filter { !promptFields.contains($0.key) }
        doc["name"] = .string(p.name)
        doc["prompt"] = .string(p.prompt)
        return doc
    }

    private static func text(_ doc: [String: JSONValue], _ key: String, max: Int) -> String? {
        guard let s = doc[key]?.stringValue?.trimmingCharacters(in: .whitespacesAndNewlines), !s.isEmpty else { return nil }
        return String(s.prefix(max))
    }

    /// A target language as the desktop stores it (`normalize_target`): a known language's
    /// code, else the name as typed; nil when empty or unusable.
    static func normalizeTarget(_ value: String?) -> String? {
        guard let v = value?.trimmingCharacters(in: .whitespacesAndNewlines), !v.isEmpty, v.count <= 40,
              !v.contains(where: { $0 == "<" || $0 == ">" || $0.isNewline }),
              !v.unicodeScalars.contains(where: { CharacterSet.controlCharacters.contains($0) }),
              let target = parseTranslationTarget(value: v) else { return nil }
        return target.code ?? v
    }

    /// Merges another device's mode into `modes` (the desktop's `put_mode`). Returns whether
    /// anything changed.
    @discardableResult
    static func putMode(_ modes: inout [SpextMode], id: String, doc: [String: JSONValue], now: Int64) -> Bool {
        guard validID(id) else { return false }
        let name = text(doc, "name", max: maxNameChars) ?? id
        let postProcess = doc["post_process"]?.boolValue ?? false
        let promptID = text(doc, "prompt_id", max: 200).flatMap { validID($0) ? $0 : nil }
        let target = normalizeTarget(text(doc, "target_language", max: 200))
        let extras = doc.filter { !modeFields.contains($0.key) }
        if let index = modes.firstIndex(where: { $0.id == id }) {
            var m = modes[index]
            let changed = m.name != name || m.postProcess != postProcess || m.promptId != promptID
                || m.targetLanguage != target || m.syncExtras != extras
            if changed {
                m.name = name
                m.postProcess = postProcess
                m.promptId = promptID
                m.targetLanguage = target
                m.syncExtras = extras
                m.updatedAt = now
                modes[index] = m
            }
            return changed
        }
        var m = SpextMode(id: id, name: name, postProcess: postProcess, promptId: promptID, targetLanguage: target, updatedAt: now)
        m.syncExtras = extras
        modes.append(m)
        return true
    }

    /// Another device deleted a mode. The last one stays. Returns whether one was removed.
    @discardableResult
    static func removeMode(_ modes: inout [SpextMode], id: String) -> Bool {
        guard modes.count > 1, let index = modes.firstIndex(where: { $0.id == id }) else { return false }
        modes.remove(at: index)
        return true
    }

    @discardableResult
    static func putPrompt(_ prompts: inout [SpextPrompt], id: String, doc: [String: JSONValue]) -> Bool {
        guard validID(id) else { return false }
        let name = String((doc["name"]?.stringValue ?? "").trimmingCharacters(in: .whitespacesAndNewlines).prefix(200))
        let text = String((doc["prompt"]?.stringValue ?? "").prefix(maxPromptChars))
        let extras = doc.filter { !promptFields.contains($0.key) }
        if let index = prompts.firstIndex(where: { $0.id == id }) {
            let p = prompts[index]
            let changed = p.name != name || p.prompt != text || p.syncExtras != extras
            prompts[index] = SpextPrompt(id: id, name: name, prompt: text, syncExtras: extras)
            return changed
        }
        prompts.append(SpextPrompt(id: id, name: name, prompt: text, syncExtras: extras))
        return true
    }

    @discardableResult
    static func removePrompt(_ prompts: inout [SpextPrompt], id: String) -> Bool {
        let before = prompts.count
        prompts.removeAll { $0.id == id }
        return prompts.count != before
    }
}

/// The engine's `SyncDocStore` over `ModeStore` (the App Group's `spext_modes` / `spext_prompts`).
/// Called on the sync thread; `UserDefaults` is thread-safe, and a lock keeps one
/// read-modify-write at a time.
nonisolated final class ModeSyncDocs: SyncDocStore, @unchecked Sendable {
    let store: ModeStore
    private let lock = NSLock()
    /// Called after another device's change was written (the app reloads its pages).
    var onChange: (@Sendable () -> Void)?

    init(store: ModeStore) {
        self.store = store
    }

    func collections() -> [String] { [ModeDocs.mode, ModeDocs.prompt] }

    func list(collection: String) throws -> [SyncDoc] {
        switch collection {
        case ModeDocs.mode:
            return store.modes.map { SyncDoc(key: $0.id, json: JSONValue.encode(ModeDocs.modeDoc($0))) }
        case ModeDocs.prompt:
            return store.prompts.map { SyncDoc(key: $0.id, json: JSONValue.encode(ModeDocs.promptDoc($0))) }
        default:
            return []
        }
    }

    func put(collection: String, key: String, json: String) throws {
        guard let doc = JSONValue.object(from: json) else {
            throw DocStoreError.Failed(message: "not a JSON object")
        }
        let changed: Bool = lock.withLock {
            switch collection {
            case ModeDocs.mode:
                var modes = store.modes
                guard ModeDocs.putMode(&modes, id: key, doc: doc, now: Int64(Date().timeIntervalSince1970 * 1000)) else { return false }
                store.setModes(modes)
                return true
            case ModeDocs.prompt:
                var prompts = store.prompts
                guard ModeDocs.putPrompt(&prompts, id: key, doc: doc) else { return false }
                store.setPrompts(prompts)
                return true
            default:
                return false
            }
        }
        if changed { onChange?() }
    }

    func remove(collection: String, key: String) throws {
        let changed: Bool = lock.withLock {
            switch collection {
            case ModeDocs.mode:
                var modes = store.modes
                guard ModeDocs.removeMode(&modes, id: key) else { return false }
                store.setModes(modes)
                return true
            case ModeDocs.prompt:
                var prompts = store.prompts
                guard ModeDocs.removePrompt(&prompts, id: key) else { return false }
                store.setPrompts(prompts)
                if store.selectedPromptID == key, let first = prompts.first { store.selectedPromptID = first.id }
                return true
            default:
                return false
            }
        }
        if changed { onChange?() }
    }
}
