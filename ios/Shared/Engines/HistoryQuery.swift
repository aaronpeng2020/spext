import Foundation
import SpextCore

/// History's search and filters as the page holds them, and the store's filter for them.
nonisolated struct HistoryQuery: Equatable, Sendable {
    enum Period: String, CaseIterable, Sendable { case all, today, week, month }

    var text = ""
    var period: Period = .all
    /// A mode id from `modesInHistory`, nil for all.
    var modeID: String?
    var editedOnly = false

    var isFiltered: Bool { period != .all || modeID != nil || editedOnly }

    /// The store's filter; `now` and `calendar` decide where today starts.
    func filter(now: Date = Date(), calendar: Calendar = .current) -> HistoryFilter {
        let since: Int64? = switch period {
        case .all: nil
        case .today: Int64(calendar.startOfDay(for: now).timeIntervalSince1970)
        case .week: Int64(now.addingTimeInterval(-7 * 86_400).timeIntervalSince1970)
        case .month: Int64(now.addingTimeInterval(-30 * 86_400).timeIntervalSince1970)
        }
        let q = text.trimmingCharacters(in: .whitespacesAndNewlines)
        return HistoryFilter(query: q.isEmpty ? nil : q, since: since, until: nil, modeId: modeID, editedOnly: editedOnly, translatedOnly: false)
    }
}

/// One entry's versions, in the order History shows them.
nonisolated struct HistoryVersions: Equatable, Sendable {
    struct Version: Equatable, Sendable {
        /// `original` (the rule layer's), `corrected`, `translated`, `edited`
        var kind: String
        var text: String
    }

    var versions: [Version]

    init(_ e: HistoryEntry) {
        var out = [Version(kind: "original", text: e.original)]
        if let llm = e.corrected, !llm.isEmpty, llm != e.original {
            out.append(Version(kind: e.isTranslated ? "translated" : "corrected", text: llm))
        }
        if let edited = e.edited, !edited.isEmpty {
            out.append(Version(kind: "edited", text: edited))
        }
        versions = out
    }
}
