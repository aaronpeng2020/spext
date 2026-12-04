import Foundation
import SpextCore

/// One finished dictation, as History shows it (a row of spext-core's `history.db`).
nonisolated struct HistoryEntry: Equatable, Identifiable, Sendable {
    /// The entry's key in `history.db` (`file_name`, `spext-ios-<ms>-<hex>.wav`).
    var id: String
    var createdAt: Date
    /// The text the user got: edited > corrected > the rule layer's.
    var text: String
    /// The rule layer's text, before the LLM: "the original".
    var original: String
    /// The LLM's output, when it was used.
    var corrected: String?
    var edited: String?
    var language: String?
    var modeName: String?
    var correctionStatus: String?
    var correctionReason: String?
    /// `local` / `online`.
    var asrEngine: String?
    var asrModel: String?
    var asrError: String?
    var modeID: String?
    var saved: Bool = false
    /// `history` / `fix_last` / `paste_original`
    var editSource: String?
    /// A translation mode's target and status (`translated` / `same_language` / `fallback`).
    var translationTarget: String?
    var translationStatus: String?
    var translationReason: String?
    /// Written by another device (sync).
    var remote = false

    init(_ e: SpextCore.HistoryEntry) {
        id = e.fileName
        createdAt = Date(timeIntervalSince1970: TimeInterval(e.timestamp))
        text = e.finalText
        original = e.transcriptionText
        corrected = e.postProcessedText
        edited = e.editedText
        language = e.language
        modeName = e.mode?.name
        correctionStatus = e.correction?.status
        correctionReason = e.correction?.reason
        asrEngine = e.asr?.engine
        asrModel = e.asr?.model
        asrError = e.asr?.error
        modeID = e.mode?.id
        saved = e.saved
        editSource = e.editSource
        translationTarget = e.translation?.target
        translationStatus = e.translation?.status
        translationReason = e.translation?.reason
    }

    /// The LLM's text is a translation (the original is in another language).
    var isTranslated: Bool { translationStatus == VoiceTranslator.translated }

    /// What the dictation produced before any edit: the translation or correction, else the original.
    var output: String { corrected.flatMap { $0.isEmpty ? nil : $0 } ?? original }

    /// For the list: what recognized it, short.
    var engineLabel: String {
        guard let model = asrModel else { return asrEngine ?? "" }
        if model.contains("SenseVoice") { return "SenseVoice" }
        if model.contains("Qwen3-ASR") { return "Qwen3-ASR" }
        if model == "apple-speech" { return String(localized: "engine.appleSpeech", bundle: .spext) }
        if model == "placeholder" { return String(localized: "engine.placeholder", bundle: .spext) }
        return asrEngine == "online" ? "\(String(localized: "engine.online", bundle: .spext)) · \(model)" : model
    }
}

/// What a dictation adds to history: everything the desktop stores for one, so work
/// package 4's editing, learning and sync have the whole record.
nonisolated struct DictationRecord: Equatable, Sendable {
    var createdAt = Date()
    var ruleText: String
    /// The LLM's output when it was used (not on a fallback).
    var corrected: String?
    var prompt: String?
    var correctionRequested: Bool
    var language: String?
    var mode: HistoryModeValue?
    var correction: CorrectionRecordValue?
    var recognition: RecognitionRecord?
    var translation: TranslationRecordValue? = nil
}

/// Where finished dictations are kept, for History, learning and sync.
protocol HistoryStoring: Sendable {
    /// Returns the entry's key.
    @discardableResult func append(_ record: DictationRecord) throws -> String
    /// Newest first.
    func recent(limit: Int) throws -> [HistoryEntry]
    func delete(id: String) throws
    func clear() throws
}

/// spext-core's `HistoryStore` (`history.db` in the App Group, the desktop's tables): the
/// app and the keyboard both write it (WAL, short transactions); each closes its connection
/// when it goes to the background (`SpextStores.closeAll`).
nonisolated struct SQLiteHistoryStore: HistoryStoring {
    let store: HistoryStore

    func append(_ record: DictationRecord) throws -> String {
        let entry = NewHistoryEntry(
            timestamp: Int64(record.createdAt.timeIntervalSince1970),
            title: "",
            transcriptionText: record.ruleText,
            postProcessedText: record.corrected,
            postProcessPrompt: record.prompt,
            postProcessRequested: record.correctionRequested,
            sourceName: nil,
            language: record.language,
            languageSource: nil,
            mode: record.mode.map { HistoryMode(id: $0.id, name: $0.name) },
            correction: record.correction.map { HistoryCorrection(status: $0.status, reason: $0.reason, latencyMs: $0.latencyMs) },
            asr: record.recognition.map {
                HistoryAsr(engine: $0.engine, provider: $0.provider, model: $0.model, error: $0.error, latencyMs: $0.latencyMs)
            },
            translation: record.translation.map {
                HistoryTranslation(target: $0.target, sourceLang: $0.sourceLang, status: $0.status, reason: $0.reason,
                                   latencyMs: $0.latencyMs, corrected: $0.corrected)
            }
        )
        return try store.add(entry: entry).fileName
    }

    func recent(limit: Int) throws -> [HistoryEntry] {
        try store.list(offset: 0, limit: UInt32(max(0, limit)), query: nil).map(HistoryEntry.init)
    }

    func delete(id: String) throws {
        _ = try store.delete(fileName: id)
    }

    func clear() throws {
        while true {
            let page = try store.list(offset: 0, limit: 200, query: nil)
            if page.isEmpty { return }
            for entry in page { _ = try store.delete(fileName: entry.fileName) }
        }
    }

    /// Records the user putting the original back (Undo correction), as the desktop's
    /// "Paste original" does (`paste_original`). Learning from it is work package 4's.
    func recordUndo(id: String, original: String) throws {
        _ = try store.setEdited(fileName: id, text: original, source: "paste_original")
    }
}

/// Work package 2's history: `history.json` in the App Group. Read once to move its entries
/// into `history.db` (`migrate`), then deleted.
nonisolated enum LegacyJSONHistory {
    private struct Entry: Decodable {
        var createdAt: Date
        var text: String
        var heard: String
        var engine: String
        var language: String
    }

    /// Moves `history.json` in `folder` into `store`, once: whichever process renames the file
    /// first migrates it. Returns how many entries moved.
    @discardableResult
    static func migrate(folder: URL, into store: HistoryStore) throws -> Int {
        let source = folder.appendingPathComponent("history.json")
        let claimed = folder.appendingPathComponent("history.json.migrating")
        let fm = FileManager.default
        if !fm.fileExists(atPath: claimed.path) {
            guard fm.fileExists(atPath: source.path) else { return 0 }
            do { try fm.moveItem(at: source, to: claimed) } catch { return 0 }
        }
        let data = try Data(contentsOf: claimed)
        let decoder = JSONDecoder()
        decoder.dateDecodingStrategy = .iso8601
        let entries = (try? decoder.decode([Entry].self, from: data)) ?? []
        let history = SQLiteHistoryStore(store: store)
        // Oldest first, so the newest stays on top for equal timestamps.
        for entry in entries.reversed() where !entry.text.trimmingCharacters(in: .whitespaces).isEmpty {
            try history.append(DictationRecord(
                createdAt: entry.createdAt,
                ruleText: entry.heard.isEmpty ? entry.text : entry.heard,
                corrected: entry.text != entry.heard && !entry.heard.isEmpty ? entry.text : nil,
                prompt: nil,
                correctionRequested: false,
                language: entry.language,
                mode: nil,
                correction: nil,
                recognition: RecognitionRecord(
                    engine: "local", provider: nil,
                    model: entry.engine.contains("Apple") ? "apple-speech" : entry.engine,
                    error: nil, latencyMs: nil
                )
            ))
        }
        try fm.removeItem(at: claimed)
        return entries.count
    }
}

/// The databases this process has open (`history.db`, `spext.db` in the App Group). One of
/// each per process: the objects lock inside and may be used from any thread. Opening is lazy;
/// `closeAll()` frees the connections (the app going to the background, the keyboard hiding:
/// iOS ends a suspended process holding a lock on a file in a shared container) and the next
/// call reopens them.
nonisolated final class SpextStores: @unchecked Sendable {
    let files: SpextFiles?
    private let lock = NSLock()
    private var historyStore: HistoryStore?
    private var lexiconStore: Lexicon?

    init(files: SpextFiles?) {
        self.files = files
    }

    static let shared = SpextStores(files: SpextFiles(appGroup: SpextIdentifiers.appGroup))

    var history: HistoryStore? {
        lock.withLock {
            if let historyStore { return historyStore }
            guard let files else { return nil }
            historyStore = try? HistoryStore.open(path: files.history.path)
            return historyStore
        }
    }

    var lexicon: Lexicon? {
        lock.withLock {
            if let lexiconStore { return lexiconStore }
            guard let files else { return nil }
            lexiconStore = try? Lexicon.open(path: files.lexicon.path)
            return lexiconStore
        }
    }

    var historyStoring: SQLiteHistoryStore? {
        history.map(SQLiteHistoryStore.init(store:))
    }

    /// Frees both connections; the objects stay and reopen on their next call.
    func closeAll() {
        lock.withLock {
            historyStore?.close()
            lexiconStore?.close()
        }
    }

    /// Moves work package 2's `history.json` in (the app calls it at launch).
    func migrateLegacyHistory() {
        guard let files, let history else { return }
        _ = try? LegacyJSONHistory.migrate(folder: files.directory, into: history)
    }
}
