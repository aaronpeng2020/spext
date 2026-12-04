import SpextCore
import SwiftUI

/// Settings › Modes & translation: the modes the keyboard switches between (dictate, correct,
/// translate into a language), the same modes the desktop syncs; text translation's two
/// directions; the translation budget.
struct ModesView: View {
    @State private var modes = ModeStore().modes
    @State private var active = ModeStore().active.id
    @State private var editing: SpextMode?
    @State private var foreign = SpextSettings().textForeignTarget
    @State private var chinese = SpextSettings().textChineseTarget
    @State private var baseMs = SpextSettings().translationBaseMs
    private let llmConfigured = SpextSettings().llmConfigured

    var body: some View {
        List {
            if !llmConfigured {
                Section {
                    Label("modes.translation.needsLLM", systemImage: "exclamationmark.triangle")
                        .foregroundStyle(.orange).font(.footnote)
                }
            }
            Section {
                ForEach(modes) { mode in
                    Button {
                        editing = mode
                    } label: {
                        HStack {
                            VStack(alignment: .leading, spacing: 2) {
                                Text(mode.name).foregroundStyle(mode.enabled ? Color.primary : Color.secondary)
                                Text(ModesView.kind(mode)).font(.caption).foregroundStyle(.secondary)
                            }
                            Spacer()
                            if mode.id == active { Image(systemName: "checkmark").foregroundStyle(SpextColors.accent) }
                        }
                    }
                    .accessibilityIdentifier("modes.row.\(mode.id)")
                    .swipeActions {
                        if modes.count > 1 {
                            Button(role: .destructive) {
                                ModeStore().delete(id: mode.id)
                                reload()
                            } label: { Label("common.delete", systemImage: "trash") }
                        }
                        Button("modes.use") {
                            ModeStore().setActive(mode.id)
                            reload()
                        }
                        .tint(SpextColors.accent)
                    }
                }
                Button {
                    editing = SpextMode(id: ModeStore.newID(), name: "", postProcess: true, targetLanguage: "en", updatedAt: 0)
                } label: { Label("modes.addTranslation", systemImage: "plus") }
                    .accessibilityIdentifier("modes.add")
            } header: {
                Text("modes.title")
            } footer: {
                Text("modes.footer")
            }
            Section {
                TargetPicker(title: "modes.text.foreign", value: $foreign, chinese: false)
                TargetPicker(title: "modes.text.chinese", value: $chinese, chinese: true)
            } header: {
                Text("modes.text.title")
            } footer: {
                Text("modes.text.footer")
            }
            Section {
                Stepper(value: $baseMs, in: 0...30_000, step: 1000) {
                    LabeledContent("modes.budget", value: baseMs == 0
                        ? String(localized: "modes.budget.default", bundle: .spext)
                        : "\(baseMs / 1000) s")
                }
            } footer: {
                Text("modes.budget.footer")
            }
        }
        .navigationTitle("settings.translation")
        .sheet(item: $editing) { mode in
            NavigationStack {
                ModeEditor(mode: mode) { saved in
                    ModeStore().save(saved)
                    reload()
                }
            }
        }
        .onAppear(perform: reload)
        .onReceive(NotificationCenter.default.publisher(for: SyncService.didMerge)) { _ in reload() }
        .onChange(of: foreign) { _, v in SpextSettings().textForeignTarget = v }
        .onChange(of: chinese) { _, v in SpextSettings().textChineseTarget = v }
        .onChange(of: baseMs) { _, v in SpextSettings().translationBaseMs = v }
    }

    private func reload() {
        modes = ModeStore().modes
        active = ModeStore().active.id
    }

    static func kind(_ mode: SpextMode) -> String {
        if let target = mode.targetLanguage, !target.isEmpty {
            let name = TargetPicker.name(target)
            return String(format: String(localized: "modes.kind.translate %@", bundle: .spext), name)
        }
        return String(localized: mode.postProcess ? "modes.kind.correct" : "modes.kind.dictate", bundle: .spext)
    }
}

/// A target language: the languages spext-core knows, or one typed in.
struct TargetPicker: View {
    let title: LocalizedStringKey
    @Binding var value: String
    /// Offer the Chinese targets (text translation's "into Chinese") or the others.
    var chinese: Bool?

    var body: some View {
        Picker(title, selection: $value) {
            ForEach(Self.languages(chinese: chinese), id: \.code) { l in
                Text(Self.name(l.code)).tag(l.code)
            }
            if !Self.languages(chinese: chinese).contains(where: { $0.code == value }) {
                Text(verbatim: value).tag(value)
            }
        }
    }

    /// A target as the user reads it: a known code in the phone's language, else as typed.
    static func name(_ value: String) -> String {
        if let code = (try? parseTranslationTarget(value: value))?.code {
            return Locale.current.localizedString(forIdentifier: code) ?? code
        }
        return value
    }

    static func languages(chinese: Bool?) -> [TranslationLanguage] {
        let all = translationLanguages()
        guard let chinese else { return all }
        return all.filter { $0.code.hasPrefix("zh") == chinese }
    }
}

private struct ModeEditor: View {
    enum Kind: Hashable { case dictate, correct, translate }

    @State var mode: SpextMode
    let save: (SpextMode) -> Void
    @Environment(\.dismiss) private var dismiss
    @State private var kind: Kind
    @State private var target: String
    @State private var custom = ""

    init(mode: SpextMode, save: @escaping (SpextMode) -> Void) {
        _mode = State(initialValue: mode)
        self.save = save
        let t = mode.targetLanguage ?? ""
        _kind = State(initialValue: !t.isEmpty ? .translate : mode.postProcess ? .correct : .dictate)
        _target = State(initialValue: t.isEmpty ? "en" : t)
    }

    var body: some View {
        Form {
            TextField("modes.name", text: $mode.name)
                .accessibilityIdentifier("modes.name")
            Picker("modes.kind", selection: $kind) {
                Text("modes.kind.dictate").tag(Kind.dictate)
                Text("modes.kind.correct").tag(Kind.correct)
                Text("modes.kind.translateShort").tag(Kind.translate)
            }
            if kind == .translate {
                TargetPicker(title: "modes.target", value: $target)
                TextField("modes.target.custom", text: $custom)
                Text("modes.target.footer").font(.footnote).foregroundStyle(.secondary)
            }
            Toggle("modes.enabled", isOn: $mode.enabled)
        }
        .navigationTitle(mode.name.isEmpty ? Text("modes.new") : Text(mode.name))
        .toolbar {
            ToolbarItem(placement: .cancellationAction) { Button("common.cancel") { dismiss() } }
            ToolbarItem(placement: .confirmationAction) {
                Button("common.save") {
                    var m = mode
                    switch kind {
                    case .dictate:
                        m.postProcess = false
                        m.targetLanguage = nil
                    case .correct:
                        m.postProcess = true
                        m.targetLanguage = nil
                    case .translate:
                        m.postProcess = true
                        let typed = custom.trimmingCharacters(in: .whitespacesAndNewlines)
                        m.targetLanguage = ModeDocs.normalizeTarget(typed.isEmpty ? target : typed) ?? target
                    }
                    if m.name.trimmingCharacters(in: .whitespaces).isEmpty {
                        m.name = m.targetLanguage.map { ModesView.kind(SpextMode(id: "", name: "", postProcess: true, targetLanguage: $0, updatedAt: 0)) }
                            ?? String(localized: "modes.new", bundle: .spext)
                    }
                    m.name = String(m.name.prefix(40))
                    save(m)
                    dismiss()
                }
                .accessibilityIdentifier("modes.save")
            }
        }
    }
}
