import SwiftUI

/// History: the newest dictations from the app and the keyboard. Work packages 3 and 4
/// move this to spext-core's history (with editing, learning and sync).
struct HistoryView: View {
    @Environment(\.scenePhase) private var scenePhase
    @State private var entries: [HistoryEntry] = []
    @State private var confirmsClear = false
    @State private var copiedID: UUID?
    private let store: (any HistoryStoring)? = JSONHistoryStore.shared()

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
                try? store?.clear()
                reload()
            }
        }
        .onAppear(perform: reload)
        .onChange(of: scenePhase) { _, phase in
            if phase == .active { reload() }
        }
        .refreshable { reload() }
    }

    private func reload() {
        entries = (try? store?.recent(limit: 200)) ?? []
    }

    private func copy(_ entry: HistoryEntry) {
        UIPasteboard.general.string = entry.text
        copiedID = entry.id
    }

    private func delete(_ entry: HistoryEntry) {
        try? store?.delete(id: entry.id)
        reload()
    }
}

private struct HistoryRow: View {
    let entry: HistoryEntry
    let copied: Bool

    var body: some View {
        VStack(alignment: .leading, spacing: 6) {
            Text(entry.text).lineLimit(4)
            HStack(spacing: 6) {
                Text(entry.createdAt, format: .dateTime.month().day().hour().minute())
                Text(verbatim: "·")
                Text(entry.source == .keyboard ? "history.source.keyboard" : "history.source.app")
                Text(verbatim: "·")
                Text(entry.engine)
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
}
