import Foundation
import SpextCore

/// History edits and what the lexicon learns from them (docs/m2.md, the desktop's
/// `learning::learn`), for the app's History page and the keyboard's Undo correction.
nonisolated struct HistoryEditor: Sendable {
    let history: HistoryStore
    let lexicon: Lexicon?

    /// What an edit taught the lexicon.
    struct Learned: Equatable, Sendable {
        /// `unchanged` / `punctuation_only` / `rewrite` / `edited`, `forgot` (put back), `translated` (not learned).
        var outcome: String
        var learned: [WordPair]
        var rejected: [WordPair]
    }

    /// Saves the user's text for an entry and learns from it: `learnFromEdit` for a change,
    /// `forget` when it's back to the output. Translations are saved but not learned from.
    func save(entry: String, text: String, source: String = "history") throws -> Learned {
        let r = try history.setEdited(fileName: entry, text: text, source: source)
        guard let lexicon else { return Learned(outcome: r.learn || r.forget ? "edited" : "translated", learned: [], rejected: []) }
        if r.learn {
            let report = try lexicon.learnFromEdit(entry: r.fileName, rules: r.rules, output: r.output, user: r.user)
            return Learned(outcome: report.outcome, learned: report.learned, rejected: report.rejected)
        }
        if r.forget {
            try lexicon.forget(entry: r.fileName)
            return Learned(outcome: "forgot", learned: [], rejected: [])
        }
        return Learned(outcome: "translated", learned: [], rejected: [])
    }

    /// Puts the dictation's own output back (drops the user's version) and takes back what it taught.
    func restore(entry: String) throws -> Learned {
        guard let e = try history.get(fileName: entry) else { throw HistoryError.Invalid(code: "not_found") }
        let output = e.postProcessedText.flatMap { $0.isEmpty ? nil : $0 } ?? e.transcriptionText
        return try save(entry: entry, text: output)
    }

    /// The user's delete: it spreads to other devices when sync is on, and what it taught goes.
    func delete(entry: String) throws {
        _ = try history.delete(fileName: entry)
        try lexicon?.forget(entry: entry)
    }

    /// Undo correction (the desktop's Paste original): a rejection of what the LLM changed.
    /// The edit is recorded where it happened (the keyboard); this is the learning half.
    func reject(entry: String) throws -> Learned? {
        guard let lexicon, let e = try history.get(fileName: entry) else { return nil }
        if e.translation?.status == VoiceTranslator.translated { return nil }
        guard let output = e.postProcessedText, !output.isEmpty, output != e.transcriptionText else { return nil }
        let report = try lexicon.rejectCorrection(entry: entry, rules: e.transcriptionText, output: output)
        return Learned(outcome: report.outcome, learned: report.learned, rejected: report.rejected)
    }
}

/// The keyboard's Undo corrections waiting for the app to learn from them: learning loads
/// jieba's dictionary (+16 MB), which the keyboard leaves to the app. A small JSON list of
/// history entries in the App Group; the app drains it at launch, coming forward and in its
/// background refresh.
nonisolated struct LearningQueue: Sendable {
    let url: URL?

    init(directory: URL? = SpextFiles(appGroup: SpextIdentifiers.appGroup)?.directory) {
        url = directory?.appendingPathComponent("learning-queue.json")
    }

    private func read() -> [String] {
        guard let url, let data = try? Data(contentsOf: url) else { return [] }
        return (try? JSONDecoder().decode([String].self, from: data)) ?? []
    }

    private func coordinate(_ body: (URL) -> Void) {
        guard let url else { return }
        var error: NSError?
        NSFileCoordinator().coordinate(writingItemAt: url, options: .forMerging, error: &error) { body($0) }
    }

    /// Adds an entry (at most 200 wait; the oldest drop).
    func enqueue(_ entry: String) {
        coordinate { url in
            var all = read().filter { $0 != entry }
            all.append(entry)
            if let data = try? JSONEncoder().encode(Array(all.suffix(200))) { try? data.write(to: url, options: .atomic) }
        }
    }

    /// Takes everything waiting.
    func drain() -> [String] {
        var taken: [String] = []
        coordinate { url in
            taken = read()
            try? FileManager.default.removeItem(at: url)
        }
        return taken
    }

    /// Learns from what's waiting (the app).
    @discardableResult
    func process(with editor: HistoryEditor) -> Int {
        var n = 0
        for entry in drain() where (try? editor.reject(entry: entry)) != nil {
            n += 1
        }
        return n
    }
}

extension HistoryEditor {
    /// The string key saying what an edit taught.
    static func outcomeKey(_ outcome: String) -> String {
        switch outcome {
        case "learned", "edited", "unchanged", "punctuation_only", "rewrite", "forgot", "translated", "rejected":
            "history.learn.\(outcome)"
        default: "history.learn.other"
        }
    }
}
