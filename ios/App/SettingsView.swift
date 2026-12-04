import SwiftUI

/// Settings: an entry for each part of SPEXT.
struct SettingsView: View {
    @Environment(DictationController.self) private var dictation

    var body: some View {
        List {
            Section("settings.section.dictation") {
                NavigationLink { RecognitionSettings() } label: {
                    Label("settings.recognition", systemImage: "waveform")
                }
                .accessibilityIdentifier("settings.recognition")
                NavigationLink { CorrectionSettingsView() } label: {
                    Label("settings.correction", systemImage: "text.badge.checkmark")
                }
                .accessibilityIdentifier("settings.correction")
                NavigationLink { LexiconView() } label: {
                    Label("settings.lexicon", systemImage: "character.book.closed")
                }
                .accessibilityIdentifier("settings.lexicon")
                NavigationLink { ModesView() } label: {
                    Label("settings.translation", systemImage: "globe")
                }
                .accessibilityIdentifier("settings.translation")
                NavigationLink { AutocompleteSettingsView() } label: {
                    Label("settings.autocomplete", systemImage: "text.append")
                }
                .accessibilityIdentifier("settings.autocomplete")
                NavigationLink { SyncView() } label: {
                    Label("settings.sync", systemImage: "arrow.triangle.2.circlepath")
                }
                .accessibilityIdentifier("settings.sync")
            }

            Section("settings.section.keyboard") {
                NavigationLink { SetupChecklist() } label: {
                    Label("setup.title", systemImage: "keyboard")
                }
                NavigationLink { KeyboardPreviewPage() } label: {
                    Label("settings.keyboardPreview", systemImage: "keyboard.badge.eye")
                }
                .accessibilityIdentifier("settings.keyboardPreview")
                NavigationLink { MicrophoneSettings() } label: {
                    Label("settings.microphone", systemImage: "mic")
                }
                WarmSessionRow()
            }

            Section("settings.section.about") {
                LabeledContent("settings.version", value: Bundle.main.object(forInfoDictionaryKey: "CFBundleShortVersionString") as? String ?? "")
                NavigationLink { LicensesView() } label: {
                    Label("settings.licenses", systemImage: "doc.text")
                }
                Link(destination: URL(string: "https://github.com/aaronpeng2020/spext")!) {
                    Label("settings.source", systemImage: "chevron.left.forwardslash.chevron.right")
                }
            }
        }
        .navigationTitle("tab.settings")
    }
}

private struct RecognitionSettings: View {
    @Environment(DictationController.self) private var dictation
    @Environment(ModelDownloader.self) private var models
    @State private var choice = SpextSettings().recognizer
    @State private var language = SpextSettings().language
    @State private var highAccuracy = SpextSettings().highAccuracy

    var body: some View {
        List {
            Section {
                Picker("settings.recognition.engine", selection: $choice) {
                    Text("engine.local").tag(RecognizerChoice.local)
                    Text("engine.appleSpeech").tag(RecognizerChoice.appleSpeech)
                    Text("engine.online").tag(RecognizerChoice.online)
                    #if DEBUG || targetEnvironment(simulator)
                    Text("engine.placeholder").tag(RecognizerChoice.placeholder)
                    #endif
                }
                .pickerStyle(.inline)
                .accessibilityIdentifier("settings.recognition.engine")
            } footer: {
                Text("settings.recognition.footer")
            }
            if choice == .local {
                Section {
                    NavigationLink { ModelsView() } label: {
                        LabeledContent("settings.models", value: modelSummary)
                    }
                    .accessibilityIdentifier("settings.models")
                    Toggle("settings.recognition.highAccuracy", isOn: $highAccuracy)
                } footer: {
                    Text("settings.recognition.highAccuracy.footer")
                }
            }
            Section {
                NavigationLink { OnlineRecognitionSettings() } label: {
                    LabeledContent("settings.online", value: String(localized: SpextSettings().onlineASR.isEnabled ? "common.on" : "common.off", bundle: .spext))
                }
            } footer: {
                Text("settings.online.footer")
            }
            Section("settings.recognition.language") {
                Picker("settings.recognition.language", selection: $language) {
                    Text("language.zh-CN").tag("zh-CN")
                    Text("language.en-US").tag("en-US")
                }
                .pickerStyle(.inline)
                .labelsHidden()
            }
        }
        .navigationTitle("settings.recognition")
        .onChange(of: choice) { _, value in
            SpextSettings().recognizer = value
            dictation.prepareModel()
        }
        .onChange(of: language) { _, value in
            SpextSettings().language = value
            dictation.prepareModel()
        }
        .onChange(of: highAccuracy) { _, value in
            SpextSettings().highAccuracy = value
            dictation.prepareModel()
        }
    }

    private var modelSummary: String {
        let installed = LocalModel.all.filter { models.state(of: $0) == .installed }
        if installed.isEmpty { return String(localized: "settings.models.none", bundle: .spext) }
        return installed.map { $0.kind == .senseVoice ? "SenseVoice" : "Qwen3-ASR" }.joined(separator: ", ")
    }
}

private struct MicrophoneSettings: View {
    @Environment(DictationController.self) private var dictation

    var body: some View {
        List {
            Picker("settings.microphone", selection: Binding(
                get: { dictation.microphone },
                set: { dictation.setMicrophone($0) }
            )) {
                ForEach(MicrophoneChoice.allCases, id: \.self) { choice in
                    VStack(alignment: .leading) {
                        Text(choice.label)
                        Text(choice.detail).font(.caption).foregroundStyle(.secondary)
                    }
                    .tag(choice)
                }
            }
            .pickerStyle(.inline)
            .labelsHidden()
        }
        .navigationTitle("settings.microphone")
    }
}

struct ComingSoon: View {
    let title: LocalizedStringKey
    let detail: LocalizedStringKey

    var body: some View {
        ContentUnavailableView {
            Label("common.comingSoon", systemImage: "hammer")
        } description: {
            Text(detail)
        }
        .navigationTitle(title)
    }
}

/// SPEXT's keyboard inside the app, typing into a field here: to see it before adding it,
/// and for UI tests, which can't add a keyboard in Settings.
struct KeyboardPreviewPage: View {
    @State private var text = ""
    @State private var model = KeyboardViewModel()

    var body: some View {
        VStack(spacing: 0) {
            ScrollView {
                Text(text.isEmpty ? String(localized: "preview.placeholder", bundle: .spext) : text)
                    .foregroundStyle(text.isEmpty ? .secondary : .primary)
                    .frame(maxWidth: .infinity, alignment: .leading)
                    .padding()
                    .accessibilityIdentifier("preview.text")
            }
            KeyboardView(model: model)
                .frame(height: KeyboardView.totalHeight)
        }
        .navigationTitle("settings.keyboardPreview")
        .navigationBarTitleDisplayMode(.inline)
        .toolbar(.hidden, for: .tabBar)
        .onAppear {
            model.needsGlobeKey = false
            model.onInsert = { text += $0 }
            model.onDeleteBackward = { if !text.isEmpty { text.removeLast() } }
            model.contextBefore = { text }
            model.onMicrophone = {
                model.notice = KeyboardNotice(text: String(localized: "preview.micNotice", bundle: .spext), opensApp: false)
            }
            model.refreshAutoShift()
        }
    }
}

struct LicensesView: View {
    var body: some View {
        ScrollView {
            VStack(alignment: .leading, spacing: 16) {
                Text("licenses.intro")
                Text(verbatim: Self.hexNotice)
                    .font(.system(.caption, design: .monospaced))
            }
            .padding()
        }
        .navigationTitle("settings.licenses")
    }

    /// ios/LICENSE-hex.
    static let hexNotice = """
    hex — https://github.com/anomalyco/hex (ios/, commit d482f61)

    MIT License

    Copyright (c) 2026 Christopher Langton

    Permission is hereby granted, free of charge, to any person obtaining a copy \
    of this software and associated documentation files (the "Software"), to deal \
    in the Software without restriction, including without limitation the rights \
    to use, copy, modify, merge, publish, distribute, sublicense, and/or sell \
    copies of the Software, and to permit persons to whom the Software is \
    furnished to do so, subject to the following conditions:

    The above copyright notice and this permission notice shall be included in all \
    copies or substantial portions of the Software.

    THE SOFTWARE IS PROVIDED "AS IS", WITHOUT WARRANTY OF ANY KIND, EXPRESS OR \
    IMPLIED, INCLUDING BUT NOT LIMITED TO THE WARRANTIES OF MERCHANTABILITY, \
    FITNESS FOR A PARTICULAR PURPOSE AND NONINFRINGEMENT. IN NO EVENT SHALL THE \
    AUTHORS OR COPYRIGHT HOLDERS BE LIABLE FOR ANY CLAIM, DAMAGES OR OTHER \
    LIABILITY, WHETHER IN AN ACTION OF CONTRACT, TORT OR OTHERWISE, ARISING FROM, \
    OUT OF OR IN CONNECTION WITH THE SOFTWARE OR THE USE OR OTHER DEALINGS IN THE \
    SOFTWARE.
    """
}
