import SpextCore
import SwiftUI
import UniformTypeIdentifiers

/// Settings › Personal lexicon: words and corrections (wrong → right), the same `spext.db`
/// and export format as the desktop. Words picked up from history appear here too.
struct LexiconView: View {
    enum Page: Hashable { case terms, pairs }

    @State private var page: Page = .terms
    @State private var terms: [LexiconTerm] = []
    @State private var pairs: [LexiconPair] = []
    @State private var editing: Editing?
    @State private var message: String?
    @State private var exporting: LexiconDocument?
    @State private var importing = false

    struct Editing: Identifiable {
        var id = UUID()
        var termID: String?
        var pairID: String?
        var term = ""
        var wrong = ""
        var right = ""
        var isPair: Bool
    }

    private var lexicon: Lexicon? { SpextStores.shared.lexicon }

    var body: some View {
        List {
            Section {
                Picker("lexicon.page", selection: $page) {
                    Text("lexicon.terms").tag(Page.terms)
                    Text("lexicon.pairs").tag(Page.pairs)
                }
                .pickerStyle(.segmented)
                .listRowBackground(Color.clear)
            }
            if let message {
                Section { Text(message).font(.footnote).foregroundStyle(.secondary) }
            }
            switch page {
            case .terms: termsSection
            case .pairs: pairsSection
            }
        }
        .navigationTitle("settings.lexicon")
        .toolbar {
            ToolbarItem(placement: .primaryAction) {
                Button {
                    editing = Editing(isPair: page == .pairs)
                } label: { Image(systemName: "plus") }
                    .accessibilityIdentifier("lexicon.add")
            }
            ToolbarItem(placement: .secondaryAction) {
                Button("lexicon.ingest", action: ingest)
            }
            ToolbarItem(placement: .secondaryAction) {
                Button("lexicon.import") { importing = true }
            }
            ToolbarItem(placement: .secondaryAction) {
                Button("lexicon.export", action: export)
            }
        }
        .sheet(item: $editing) { item in
            NavigationStack { LexiconEditor(item: item, save: save) }
        }
        .fileExporter(isPresented: Binding(get: { exporting != nil }, set: { if !$0 { exporting = nil } }),
                      document: exporting, contentType: .json, defaultFilename: "spext-lexicon") { _ in }
        .fileImporter(isPresented: $importing, allowedContentTypes: [.json, .plainText]) { result in
            if case .success(let url) = result { importFile(url) }
        }
        .onAppear(perform: reload)
    }

    @ViewBuilder private var termsSection: some View {
        Section {
            if terms.isEmpty { Text("lexicon.terms.empty").foregroundStyle(.secondary) }
            ForEach(terms, id: \.id) { term in
                VStack(alignment: .leading, spacing: 2) {
                    Text(term.term)
                    Text(verbatim: "\(term.pinyin) · \(String(format: String(localized: "lexicon.uses %lld", bundle: .spext), Int64(term.uses)))")
                        .font(.caption).foregroundStyle(.secondary)
                }
                .contentShape(Rectangle())
                .onTapGesture { editing = Editing(termID: term.id, term: term.term, isPair: false) }
                .swipeActions {
                    Button(role: .destructive) { run { try $0.deleteTerm(id: term.id) } } label: {
                        Label("common.delete", systemImage: "trash")
                    }
                }
            }
        } footer: {
            Text("lexicon.terms.footer")
        }
    }

    @ViewBuilder private var pairsSection: some View {
        Section {
            if pairs.isEmpty { Text("lexicon.pairs.empty").foregroundStyle(.secondary) }
            ForEach(pairs, id: \.id) { pair in
                VStack(alignment: .leading, spacing: 2) {
                    Text(verbatim: "\(pair.wrong) → \(pair.right)")
                        .strikethrough(pair.disabled)
                    Text(LocalizedStringKey("lexicon.status.\(pair.status)"))
                        .font(.caption).foregroundStyle(.secondary)
                }
                .contentShape(Rectangle())
                .onTapGesture { editing = Editing(pairID: pair.id, wrong: pair.wrong, right: pair.right, isPair: true) }
                .swipeActions {
                    Button(role: .destructive) { run { try $0.deletePair(id: pair.id) } } label: {
                        Label("common.delete", systemImage: "trash")
                    }
                    Button(pair.disabled ? "lexicon.enable" : "lexicon.disable") {
                        run { try $0.setPairDisabled(id: pair.id, disabled: !pair.disabled) }
                    }
                }
            }
        } footer: {
            Text("lexicon.pairs.footer")
        }
    }

    private func reload() {
        let lexicon = lexicon
        Task {
            let loaded = try? await Spext.background { () -> ([LexiconTerm], [LexiconPair]) in
                guard let lexicon else { return ([], []) }
                return (try lexicon.listTerms(), try lexicon.listPairs(withStatus: true))
            }
            terms = loaded?.0 ?? []
            pairs = loaded?.1 ?? []
        }
    }

    private func run(_ change: @escaping @Sendable (Lexicon) throws -> Void) {
        let lexicon = lexicon
        Task {
            do {
                try await Spext.background { if let lexicon { try change(lexicon) } }
                message = nil
            } catch {
                message = Self.describe(error)
            }
            reload()
        }
    }

    private func save(_ item: Editing) {
        run { lexicon in
            if item.isPair {
                if let id = item.pairID {
                    try lexicon.updatePair(id: id, wrong: item.wrong, right: item.right, confirmed: true)
                } else {
                    _ = try lexicon.addPair(wrong: item.wrong, right: item.right, confirmed: true)
                }
            } else if let id = item.termID {
                try lexicon.updateTerm(id: id, term: item.term)
            } else {
                _ = try lexicon.addTerm(term: item.term)
            }
        }
    }

    private func ingest() {
        let lexicon = lexicon
        let history = SpextStores.shared.history
        Task {
            do {
                let result = try await Spext.background(qos: .utility) { () -> IngestResult? in
                    guard let lexicon, let history else { return nil }
                    return try lexicon.ingestHistory(history: history)
                }
                if let result {
                    message = String(format: String(localized: "lexicon.ingested %lld %lld", bundle: .spext), Int64(result.scanned), Int64(result.added))
                }
            } catch {
                message = Self.describe(error)
            }
            reload()
        }
    }

    private func export() {
        let lexicon = lexicon
        Task {
            if let json = try? await Spext.background(qos: .userInitiated, { try lexicon?.exportJson() ?? "" }) {
                exporting = LexiconDocument(text: json)
            }
        }
    }

    private func importFile(_ url: URL) {
        let scoped = url.startAccessingSecurityScopedResource()
        defer { if scoped { url.stopAccessingSecurityScopedResource() } }
        guard let content = try? String(contentsOf: url, encoding: .utf8) else { return }
        let lexicon = lexicon
        Task {
            do {
                let result = try await Spext.background { try lexicon?.import(content: content) }
                if let result {
                    message = String(format: String(localized: "lexicon.imported %lld %lld %lld", bundle: .spext),
                                     Int64(result.terms), Int64(result.corrections), Int64(result.skipped))
                }
            } catch {
                message = Self.describe(error)
            }
            reload()
        }
    }

    static func describe(_ error: Error) -> String {
        if case LexiconError.Invalid(let code) = error {
            return String(localized: String.LocalizationValue("lexicon.error.\(code)"), bundle: .spext)
        }
        return error.localizedDescription
    }
}

private struct LexiconEditor: View {
    @Environment(\.dismiss) private var dismiss
    @State var item: LexiconView.Editing
    let save: (LexiconView.Editing) -> Void

    var body: some View {
        Form {
            if item.isPair {
                TextField("lexicon.wrong", text: $item.wrong)
                TextField("lexicon.right", text: $item.right)
            } else {
                TextField("lexicon.term", text: $item.term)
                    .accessibilityIdentifier("lexicon.term")
            }
        }
        .navigationTitle(item.isPair ? "lexicon.pairs" : "lexicon.terms")
        .navigationBarTitleDisplayMode(.inline)
        .toolbar {
            ToolbarItem(placement: .cancellationAction) { Button("common.cancel") { dismiss() } }
            ToolbarItem(placement: .confirmationAction) {
                Button("common.save") {
                    save(item)
                    dismiss()
                }
            }
        }
    }
}

/// The lexicon's JSON for the system's file exporter.
struct LexiconDocument: FileDocument {
    static let readableContentTypes: [UTType] = [.json]
    var text: String

    init(text: String) { self.text = text }

    init(configuration: ReadConfiguration) throws {
        text = String(decoding: configuration.file.regularFileContents ?? Data(), as: UTF8.self)
    }

    func fileWrapper(configuration: WriteConfiguration) throws -> FileWrapper {
        FileWrapper(regularFileWithContents: Data(text.utf8))
    }
}
