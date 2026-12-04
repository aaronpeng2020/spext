import SpextCore
import SwiftUI

/// History: dictations from the app, the keyboard and (with sync on) other devices, from
/// spext-core's `history.db`. Search, filters (time, mode, edited only), and each entry's page
/// with its versions, editing (the lexicon learns from it), putting the output back, and delete.
struct HistoryView: View {
    @Environment(\.scenePhase) private var scenePhase
    @State private var entries: [HistoryEntry] = []
    @State private var query = HistoryQuery()
    @State private var modes: [HistoryMode] = []
    @State private var confirmsClear = false
    @State private var exhausted = false
    @State private var remote: Set<String> = []
    /// An entry opened by id (`--history-entry` in the simulator's end-to-end run).
    @State private var opened: String?
    private static let pageSize = 50
    private var store: HistoryStore? { SpextStores.shared.history }

    var body: some View {
        Group {
            if entries.isEmpty && query.text.isEmpty && !query.isFiltered {
                ContentUnavailableView(
                    "history.empty.title",
                    systemImage: "clock",
                    description: Text("history.empty.body")
                )
            } else {
                List {
                    if query.isFiltered {
                        Section {
                            Button("history.filter.clear") { query = HistoryQuery(text: query.text) }
                                .font(.footnote)
                        }
                    }
                    if entries.isEmpty {
                        Text("history.search.none").foregroundStyle(.secondary)
                    }
                    ForEach(entries) { entry in
                        NavigationLink {
                            HistoryDetailView(id: entry.id)
                        } label: {
                            HistoryRow(entry: entry, remote: remote.contains(entry.id))
                        }
                        .swipeActions {
                            Button(role: .destructive) { delete(entry) } label: {
                                Label("common.delete", systemImage: "trash")
                            }
                        }
                        .onAppear {
                            if entry.id == entries.last?.id, !exhausted { load(more: true) }
                        }
                    }
                }
                .accessibilityIdentifier("history.list")
            }
        }
        .navigationTitle("tab.history")
        .searchable(text: $query.text, prompt: Text("history.search"))
        .toolbar {
            ToolbarItem(placement: .primaryAction) { filterMenu }
            ToolbarItem(placement: .secondaryAction) {
                Button("history.clear", role: .destructive) { confirmsClear = true }
                    .disabled(entries.isEmpty)
            }
        }
        .confirmationDialog("history.clear.confirm", isPresented: $confirmsClear, titleVisibility: .visible) {
            Button("history.clear", role: .destructive) {
                let store = SpextStores.shared.historyStoring
                Task {
                    _ = try? await Spext.background { try store?.clear() }
                    NotificationCenter.default.post(name: SyncService.localChange, object: nil)
                    load()
                }
            }
        }
        .navigationDestination(item: $opened) { HistoryDetailView(id: $0) }
        .onAppear {
            load()
            #if DEBUG && targetEnvironment(simulator)
            if opened == nil, let id = SimulatorDemo.historyEntry { opened = id }
            #endif
        }
        .onChange(of: query) { _, _ in load() }
        .onChange(of: scenePhase) { _, phase in
            if phase == .active { load() }
        }
        .onReceive(NotificationCenter.default.publisher(for: SyncService.didMerge)) { _ in load() }
        .onReceive(NotificationCenter.default.publisher(for: HistoryView.changed)) { _ in load() }
        .refreshable { load() }
    }

    /// Posted after an entry changed on its page.
    static let changed = Notification.Name("ai.spext.ios.history.changed")

    private var filterMenu: some View {
        Menu {
            Picker("history.filter.period", selection: $query.period) {
                ForEach(HistoryQuery.Period.allCases, id: \.self) { p in
                    Text(LocalizedStringKey.dynamic("history.filter.period.\(p.rawValue)")).tag(p)
                }
            }
            if !modes.isEmpty {
                Picker("history.filter.mode", selection: $query.modeID) {
                    Text("history.filter.mode.all").tag(String?.none)
                    ForEach(modes, id: \.id) { m in Text(m.name).tag(Optional(m.id)) }
                }
            }
            Toggle("history.filter.edited", isOn: $query.editedOnly)
        } label: {
            Image(systemName: query.isFiltered ? "line.3.horizontal.decrease.circle.fill" : "line.3.horizontal.decrease.circle")
        }
        .accessibilityIdentifier("history.filter")
    }

    private func load(more: Bool = false) {
        let store = store
        let filter = query.filter()
        let offset = more ? entries.count : 0
        let device = SyncService.shared.status?.device ?? ""
        Task {
            let page = (try? await Spext.background { () -> ([HistoryEntry], [HistoryMode], [String]) in
                guard let store else { return ([], [], []) }
                let rows = try store.listFiltered(offset: UInt32(offset), limit: UInt32(Self.pageSize), filter: filter)
                let modes = more ? [] : try store.modesInHistory()
                let remote = try store.remoteEntries(fileNames: rows.map(\.fileName), device: device)
                return (rows.map(HistoryEntry.init), modes, remote)
            }) ?? ([], [], [])
            if more {
                entries += page.0.filter { e in !entries.contains { $0.id == e.id } }
                remote.formUnion(page.2)
            } else {
                entries = page.0
                modes = page.1
                remote = Set(page.2)
            }
            exhausted = page.0.count < Self.pageSize
        }
    }

    private func delete(_ entry: HistoryEntry) {
        let history = store
        let lexicon = SpextStores.shared.lexicon
        Task {
            _ = try? await Spext.background {
                guard let history else { return }
                try HistoryEditor(history: history, lexicon: lexicon).delete(entry: entry.id)
            }
            NotificationCenter.default.post(name: SyncService.localChange, object: nil)
            load()
        }
    }
}

private struct HistoryRow: View {
    let entry: HistoryEntry
    let remote: Bool

    var body: some View {
        VStack(alignment: .leading, spacing: 6) {
            Text(entry.text).lineLimit(4)
                .accessibilityIdentifier("history.text")
            if entry.original != entry.text {
                HStack(alignment: .top, spacing: 4) {
                    Text(entry.isTranslated ? "history.source" : "history.original")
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
                if !entry.engineLabel.isEmpty {
                    Text(verbatim: "·")
                    Text(entry.engineLabel)
                }
                if entry.edited != nil {
                    Text(verbatim: "·")
                    Text("history.edited")
                }
                if remote {
                    Image(systemName: "arrow.triangle.2.circlepath")
                        .accessibilityLabel(Text("sync.history.remote"))
                }
            }
            .font(.caption)
            .foregroundStyle(.secondary)
        }
        .padding(.vertical, 2)
    }
}

/// One entry: its versions, editing, putting the output back, delete.
struct HistoryDetailView: View {
    let id: String
    @Environment(\.dismiss) private var dismiss
    @State private var entry: HistoryEntry?
    @State private var draft = ""
    @State private var learned: HistoryEditor.Learned?
    @State private var error: String?
    @State private var confirmsDelete = false
    @State private var copied = false
    @FocusState private var editing: Bool

    private var editor: HistoryEditor? {
        SpextStores.shared.history.map { HistoryEditor(history: $0, lexicon: SpextStores.shared.lexicon) }
    }

    var body: some View {
        List {
            if let entry {
                Section("history.versions") {
                    ForEach(HistoryVersions(entry).versions, id: \.kind) { v in
                        VStack(alignment: .leading, spacing: 4) {
                            Text(LocalizedStringKey.dynamic("history.version.\(v.kind)"))
                                .font(.caption).foregroundStyle(.secondary)
                            Text(v.text).textSelection(.enabled)
                        }
                        .accessibilityIdentifier("history.version.\(v.kind)")
                    }
                }
                Section {
                    TextEditor(text: $draft)
                        .frame(minHeight: 100)
                        .focused($editing)
                        .accessibilityIdentifier("history.editor")
                    Button("history.save", action: save)
                        .disabled(draft.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty || draft == entry.text)
                        .accessibilityIdentifier("history.save")
                    if entry.edited != nil {
                        Button("history.restore", action: restore)
                    }
                } header: {
                    Text("history.edit")
                } footer: {
                    Text(entry.isTranslated ? "history.edit.footer.translated" : "history.edit.footer")
                }
                if let learned {
                    Section("history.learned") { LearnedSummary(learned: learned) }
                }
                if let error {
                    Section { Text(error).foregroundStyle(.red).font(.footnote) }
                }
                Section("history.details") {
                    LabeledContent("history.details.time") { Text(entry.createdAt, format: .dateTime) }
                    if let mode = entry.modeName { LabeledContent("history.details.mode", value: mode) }
                    if !entry.engineLabel.isEmpty { LabeledContent("history.details.engine", value: entry.engineLabel) }
                    // A translation's correction happened in the same call (the translation row says it).
                    if let status = entry.correctionStatus, !entry.isTranslated {
                        LabeledContent("history.details.correction", value: Self.statusLabel(status, reason: entry.correctionReason))
                    }
                    if let target = entry.translationTarget {
                        LabeledContent("history.details.translation") {
                            Text(verbatim: "\(TargetPicker.name(target)) · ")
                                + Text(LocalizedStringKey.dynamic("history.translation.\(entry.translationStatus ?? "fallback")"))
                        }
                    }
                }
                Section {
                    Button(copied ? "home.copied" : "history.copy") {
                        UIPasteboard.general.string = entry.text
                        copied = true
                    }
                    Button("common.delete", role: .destructive) { confirmsDelete = true }
                }
            }
        }
        .navigationTitle("history.entry")
        .navigationBarTitleDisplayMode(.inline)
        .confirmationDialog("history.delete.confirm", isPresented: $confirmsDelete, titleVisibility: .visible) {
            Button("common.delete", role: .destructive, action: delete)
        }
        .onAppear(perform: load)
    }

    private func load() {
        let history = SpextStores.shared.history
        let id = id
        Task {
            let e = try? await Spext.background { try history?.get(fileName: id).map(HistoryEntry.init) }
            entry = e ?? nil
            draft = entry?.text ?? ""
        }
    }

    private func save() {
        guard let editor else { return }
        let text = draft
        let id = id
        editing = false
        Task {
            do {
                learned = try await Spext.background { try editor.save(entry: id, text: text) }
                error = nil
                changed()
            } catch {
                self.error = "\(error)"
            }
        }
    }

    private func restore() {
        guard let editor else { return }
        let id = id
        Task {
            do {
                learned = try await Spext.background { try editor.restore(entry: id) }
                changed()
            } catch {
                self.error = "\(error)"
            }
        }
    }

    private func delete() {
        guard let editor else { return }
        let id = id
        Task {
            _ = try? await Spext.background { try editor.delete(entry: id) }
            NotificationCenter.default.post(name: SyncService.localChange, object: nil)
            NotificationCenter.default.post(name: HistoryView.changed, object: nil)
            dismiss()
        }
    }

    private func changed() {
        load()
        NotificationCenter.default.post(name: SyncService.localChange, object: nil)
        NotificationCenter.default.post(name: HistoryView.changed, object: nil)
    }

    static func statusLabel(_ status: String, reason: String?) -> String {
        switch status {
        case "corrected": String(localized: "history.correction.corrected", bundle: .spext)
        case "unchanged": String(localized: "history.correction.unchanged", bundle: .spext)
        default:
            reason == "not_configured"
                ? String(localized: "history.correction.notConfigured", bundle: .spext)
                : reason.map { String(format: String(localized: "history.correction.fallback %@", bundle: .spext), $0) }
                    ?? String(localized: "history.correction.fallbackPlain", bundle: .spext)
        }
    }
}

/// What an edit taught the lexicon, in words.
struct LearnedSummary: View {
    let learned: HistoryEditor.Learned

    var body: some View {
        VStack(alignment: .leading, spacing: 4) {
            Text(LocalizedStringKey(HistoryEditor.outcomeKey(learned.outcome)))
            ForEach(Array(learned.learned.enumerated()), id: \.offset) { _, p in
                Text(verbatim: "＋ \(p.wrong) → \(p.right)").foregroundStyle(.green)
            }
            ForEach(Array(learned.rejected.enumerated()), id: \.offset) { _, p in
                Text(verbatim: "－ \(p.wrong) → \(p.right)").foregroundStyle(.orange)
            }
        }
        .font(.footnote)
        .accessibilityIdentifier("history.learned")
    }
}
