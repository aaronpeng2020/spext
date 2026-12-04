import Foundation

/// One finished dictation, as History shows it.
nonisolated struct HistoryEntry: Codable, Equatable, Identifiable, Sendable {
    enum Source: String, Codable, Sendable {
        /// Dictated in the app (Home, the Action Button, Control Center).
        case app
        /// The keyboard: in the keyboard's own process, or through the app's warm session.
        case keyboard
    }

    var id: UUID
    var createdAt: Date
    /// The text that went in.
    var text: String
    /// What the recognizer heard, before correction.
    var heard: String
    var engine: String
    var language: String
    var source: Source
    var seconds: Double

    init(
        id: UUID = UUID(),
        createdAt: Date = Date(),
        text: String,
        heard: String,
        engine: String,
        language: String,
        source: Source,
        seconds: Double
    ) {
        self.id = id
        self.createdAt = createdAt
        self.text = text
        self.heard = heard
        self.engine = engine
        self.language = language
        self.source = source
        self.seconds = seconds
    }
}

/// Where finished dictations are kept, for History, and later for learning and sync.
/// Work packages 3 and 4 put spext-core's SQLite history (with sync) behind this protocol;
/// until then `JSONHistoryStore` keeps a small JSON file in the App Group.
protocol HistoryStoring: Sendable {
    func append(_ entry: HistoryEntry) throws
    /// Newest first.
    func recent(limit: Int) throws -> [HistoryEntry]
    func delete(id: UUID) throws
    func clear() throws
}

/// The newest `capacity` dictations in one JSON file, written by the app and the keyboard
/// alike. Writes go through `NSFileCoordinator` so the two processes don't interleave, and
/// stay short: iOS ends a suspended process that holds a file lock in a shared container.
nonisolated final class JSONHistoryStore: HistoryStoring, @unchecked Sendable {
    let url: URL
    let capacity: Int
    private let lock = NSLock()

    init(url: URL, capacity: Int = 500) {
        self.url = url
        self.capacity = capacity
    }

    /// The App Group's `history.json`, or nil where the App Group isn't available (a
    /// keyboard without Full Access).
    static func shared(capacity: Int = 500) -> JSONHistoryStore? {
        guard let folder = FileManager.default.containerURL(
            forSecurityApplicationGroupIdentifier: SpextIdentifiers.appGroup
        ) else { return nil }
        return JSONHistoryStore(url: folder.appendingPathComponent("history.json"), capacity: capacity)
    }

    func append(_ entry: HistoryEntry) throws {
        try update { entries in
            entries.insert(entry, at: 0)
            if entries.count > capacity {
                entries.removeLast(entries.count - capacity)
            }
        }
    }

    func recent(limit: Int) throws -> [HistoryEntry] {
        var result: [HistoryEntry] = []
        var coordinationError: NSError?
        var readError: Error?
        NSFileCoordinator().coordinate(readingItemAt: url, options: [], error: &coordinationError) { readURL in
            do {
                result = Array(try Self.load(readURL).prefix(limit))
            } catch {
                readError = error
            }
        }
        if let error = coordinationError ?? readError { throw error }
        return result
    }

    func delete(id: UUID) throws {
        try update { entries in entries.removeAll { $0.id == id } }
    }

    func clear() throws {
        try update { entries in entries.removeAll() }
    }

    private func update(_ change: (inout [HistoryEntry]) -> Void) throws {
        try lock.withLock {
            var coordinationError: NSError?
            var writeError: Error?
            NSFileCoordinator().coordinate(writingItemAt: url, options: [], error: &coordinationError) { writeURL in
                do {
                    var entries = try Self.load(writeURL)
                    change(&entries)
                    let encoder = JSONEncoder()
                    encoder.dateEncodingStrategy = .iso8601
                    try encoder.encode(entries).write(to: writeURL, options: .atomic)
                } catch {
                    writeError = error
                }
            }
            if let error = coordinationError ?? writeError { throw error }
        }
    }

    private static func load(_ url: URL) throws -> [HistoryEntry] {
        guard FileManager.default.fileExists(atPath: url.path) else { return [] }
        let data = try Data(contentsOf: url)
        guard !data.isEmpty else { return [] }
        let decoder = JSONDecoder()
        decoder.dateDecodingStrategy = .iso8601
        return try decoder.decode([HistoryEntry].self, from: data)
    }
}
