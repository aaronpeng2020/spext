import SpextCore
import SwiftUI

/// History: the newest dictations from the app and the keyboard, from spext-core's
/// `history.db`. Each shows the text that went in and, when the LLM changed it, the original.
/// Editing and learning come in work package 4.
struct HistoryView: View {
    @Environment(\.scenePhase) private var scenePhase
    @State private var entries: [HistoryEntry] = []
    @State private var confirmsClear = false
    @State private var copiedID: String?
    private var store: SQLiteHistoryStore? { SpextStores.shared.historyStoring }

    var body: some View {
        Group {
            if entries.isEmpty {
                ContentUnavailableView(
                    "history.empty.title",
                    systemImage: "clock",
                    description: Text("history.empty.body")
                )
            } else {
                List {
                    ForEach(entries) { entry in
                        HistoryRow(entry: entry, copied: copiedID == entry.id)
                            .contentShape(Rectangle())
                            .onTapGesture { copy(entry) }
                            .swipeActions {
                                Button(role: .destructive) { delete(entry) } label: {
                                    Label("common.delete", systemImage: "trash")
                                }
                            }
                    }
                }
            }
        }
        .navigationTitle("tab.history")
        .toolbar {
            if !entries.isEmpty {
                Button("history.clear", role: .destructive) { confirmsClear = true }
            }
        }
        .confirmationDialog("history.clear.confirm", isPresented: $confirmsClear, titleVisibility: .visible) {
            Button("history.clear", role: .destructive) {
                let store = store
                Task {
                    _ = try? await Spext.background { try store?.clear() }
                    reload()
                }
            }
        }
        .onAppear(perform: reload)
        .onChange(of: scenePhase) { _, phase in
            if phase == .active { reload() }
        }
        .refreshable { reload() }
    }

    private func reload() {
        let store = store
        Task {
            let loaded = (try? await Spext.background { try store?.recent(limit: 200) ?? [] }) ?? []
            entries = loaded
        }
    }

    private func copy(_ entry: HistoryEntry) {
        UIPasteboard.general.string = entry.text
        copiedID = entry.id
    }

    private func delete(_ entry: HistoryEntry) {
        let store = store
        Task {
            _ = try? await Spext.background { try store?.delete(id: entry.id) }
            reload()
        }
    }
}

private struct HistoryRow: View {
    let entry: HistoryEntry
    let copied: Bool

    var body: some View {
        VStack(alignment: .leading, spacing: 6) {
            Text(entry.text).lineLimit(4)
                .accessibilityIdentifier("history.text")
            if entry.original != entry.text {
                HStack(alignment: .top, spacing: 4) {
                    Text("history.original")
                    Text(entry.original).lineLimit(3)
                }
                .font(.footnote)
                .foregroundStyle(.secondary)
                .accessibilityIdentifier("history.original")
            }
            HStack(spacing: 6) {
                Text(entry.createdAt, format: .dateTime.month().day().hour().minute())
                if let mode = entry.modeName {
                    Text(verbatim: "·")
                    Text(mode)
                }
                Text(verbatim: "·")
                Text(entry.engineLabel)
                if let status = entry.correctionStatus {
                    Text(verbatim: "·")
                    Text(Self.statusLabel(status, reason: entry.correctionReason))
                }
                if copied {
                    Spacer()
                    Text("home.copied").foregroundStyle(.green)
                }
            }
            .font(.caption)
            .foregroundStyle(.secondary)
        }
        .padding(.vertical, 2)
    }

    static func statusLabel(_ status: String, reason: String?) -> String {
        switch status {
        case "corrected": String(localized: "history.correction.corrected", bundle: .spext)
        case "unchanged": String(localized: "history.correction.unchanged", bundle: .spext)
        default:
            reason == "not_configured"
                ? String(localized: "history.correction.notConfigured", bundle: .spext)
                : String(format: String(localized: "history.correction.fallback %@", bundle: .spext), reason ?? "")
        }
    }
}
