import SpextCore
import SwiftUI

/// Settings › Recognition › Models: SPEXT's speech models, downloaded into the App Group
/// so the keyboard can map them too.
struct ModelsView: View {
    @Environment(ModelDownloader.self) private var models
    @State private var wifiOnly = SpextSettings().wifiOnly
    @State private var mirror = SpextSettings().modelMirror ?? ""
    @State private var mirrorInvalid = false
    @State private var confirmDelete: LocalModel?

    var body: some View {
        List {
            ForEach(LocalModel.all) { model in
                Section {
                    ModelRow(model: model, state: models.state(of: model), confirmDelete: $confirmDelete)
                } footer: {
                    Text(model.kind == .senseVoice ? "models.senseVoice.footer" : "models.qwen3.footer")
                }
            }
            Section {
                LabeledContent("models.used", value: ByteCountFormatter.string(fromByteCount: models.bytesUsed, countStyle: .file))
                if let free = ModelDownloader.systemFreeSpace() {
                    LabeledContent("models.free", value: ByteCountFormatter.string(fromByteCount: free, countStyle: .file))
                }
                Toggle("models.wifiOnly", isOn: $wifiOnly)
            }
            Section {
                TextField("models.mirror.placeholder", text: $mirror)
                    .textInputAutocapitalization(.never)
                    .autocorrectionDisabled()
                    .keyboardType(.URL)
                    .onSubmit(saveMirror)
                Button("models.mirror.hf") {
                    mirror = ModelMirror.hfMirror
                    saveMirror()
                }
            } header: {
                Text("models.mirror")
            } footer: {
                Text(mirrorInvalid ? "models.mirror.invalid" : "models.mirror.footer")
                    .foregroundStyle(mirrorInvalid ? .red : .secondary)
            }
        }
        .navigationTitle("settings.models")
        .onChange(of: wifiOnly) { _, value in SpextSettings().wifiOnly = value }
        .onDisappear(perform: saveMirror)
        .confirmationDialog("models.delete.confirm", isPresented: Binding(
            get: { confirmDelete != nil }, set: { if !$0 { confirmDelete = nil } }
        ), titleVisibility: .visible) {
            Button("common.delete", role: .destructive) {
                if let model = confirmDelete { models.delete(model) }
                confirmDelete = nil
            }
        }
    }

    private func saveMirror() {
        guard let normalized = ModelMirror.normalize(mirror) else {
            mirrorInvalid = true
            return
        }
        mirrorInvalid = false
        SpextSettings().modelMirror = normalized
        mirror = normalized ?? ""
    }
}

private struct ModelRow: View {
    @Environment(ModelDownloader.self) private var models
    let model: LocalModel
    let state: ModelDownloadState
    @Binding var confirmDelete: LocalModel?

    var body: some View {
        VStack(alignment: .leading, spacing: 8) {
            HStack {
                VStack(alignment: .leading) {
                    Text(model.kind == .senseVoice ? "engine.senseVoice" : "engine.qwen3").font(.headline)
                    Text(ByteCountFormatter.string(fromByteCount: model.size, countStyle: .file))
                        .font(.caption).foregroundStyle(.secondary)
                }
                Spacer()
                actions
            }
            switch state {
            case .downloading, .paused:
                ProgressView(value: state.fraction ?? 0)
                Text(progressText).font(.caption).foregroundStyle(.secondary).monospacedDigit()
            case .verifying:
                ProgressView().progressViewStyle(.linear)
                Text("models.verifying").font(.caption).foregroundStyle(.secondary)
            case .failed(let failure):
                Text(LocalizedStringKey.dynamic("models.failed.\(failure.rawValue)")).font(.caption).foregroundStyle(.red)
            case .installed, .notDownloaded:
                EmptyView()
            }
        }
        .accessibilityIdentifier("models.\(model.id)")
    }

    @ViewBuilder private var actions: some View {
        switch state {
        case .notDownloaded, .failed:
            Button("models.download") { models.start(model) }.buttonStyle(.borderedProminent)
        case .downloading:
            Button("models.pause") { models.pause(model) }.buttonStyle(.bordered)
        case .paused:
            Button("models.resume") { models.resume(model) }.buttonStyle(.borderedProminent)
        case .verifying:
            EmptyView()
        case .installed:
            HStack {
                Image(systemName: "checkmark.circle.fill").foregroundStyle(.green)
                Button(role: .destructive) { confirmDelete = model } label: { Image(systemName: "trash") }
                    .buttonStyle(.borderless)
            }
        }
    }

    private var progressText: String {
        guard case .downloading(let received, let total) = state, total > 0 else {
            if case .paused(let received, let total) = state {
                return String(format: String(localized: "models.paused %@ %@", bundle: .spext),
                              ByteCountFormatter.string(fromByteCount: received, countStyle: .file),
                              ByteCountFormatter.string(fromByteCount: total, countStyle: .file))
            }
            return String(localized: "models.waiting", bundle: .spext)
        }
        return "\(ByteCountFormatter.string(fromByteCount: received, countStyle: .file)) / \(ByteCountFormatter.string(fromByteCount: total, countStyle: .file))"
    }
}

/// Settings › Recognition › Online: an OpenAI-compatible `/audio/transcriptions` service.
/// Off until set up and agreed to; the key goes to the keychain.
struct OnlineRecognitionSettings: View {
    @State private var settings = SpextSettings().onlineASR
    @State private var apiKey = KeychainSecretStore().read(KeychainSecretStore.onlineASRAccount) ?? ""
    @State private var enabled = SpextSettings().onlineASR.consentedAt != nil

    var body: some View {
        Form {
            Section {
                Toggle("online.enabled", isOn: $enabled)
                    .disabled(!settings.isConfigured)
            } footer: {
                Text("online.consent")
            }
            Section("online.service") {
                TextField("online.baseURL", text: $settings.baseURL)
                    .textInputAutocapitalization(.never).autocorrectionDisabled().keyboardType(.URL)
                TextField("online.model", text: $settings.model)
                    .textInputAutocapitalization(.never).autocorrectionDisabled()
                SecureField("online.apiKey", text: $apiKey)
                TextField("online.language", text: $settings.language)
                    .textInputAutocapitalization(.never).autocorrectionDisabled()
                TextField("online.prompt", text: $settings.prompt)
                Picker("online.format", selection: $settings.audioFormat) {
                    Text(verbatim: "FLAC").tag("flac")
                    Text(verbatim: "WAV").tag("wav")
                }
                Stepper(value: $settings.timeoutSecs, in: Int(onlineAsrLimits().minTimeoutSecs)...Int(onlineAsrLimits().maxTimeoutSecs)) {
                    LabeledContent("online.timeout", value: "\(settings.timeoutSecs) s")
                }
            }
        }
        .navigationTitle("settings.online")
        .onDisappear(perform: save)
        .onChange(of: enabled) { _, _ in save() }
    }

    private func save() {
        var value = settings
        if enabled, value.isConfigured {
            value.consentedAt = value.consentedAt ?? Date()
        } else {
            value.consentedAt = nil
        }
        SpextSettings().onlineASR = value
        try? KeychainSecretStore().write(apiKey, for: KeychainSecretStore.onlineASRAccount)
    }
}

/// Settings › Correction: the rule layer, the lexicon, and the LLM endpoint correction uses
/// (OpenAI-compatible; no LLM runs on the iPhone). The API key goes to the keychain.
struct CorrectionSettingsView: View {
    @State private var removeFillers = SpextSettings().removeFillers
    @State private var useLexicon = SpextSettings().useLexicon
    @State private var baseURL = SpextSettings().llmBaseURL
    @State private var model = SpextSettings().llmModel
    @State private var apiKey = KeychainSecretStore().read(KeychainSecretStore.llmAccount) ?? ""
    @State private var timeoutMs = SpextSettings().llmTimeoutMs
    @State private var prompt = ModeStore().prompts.first?.prompt ?? ""
    @State private var activeMode = ModeStore().active.id

    var body: some View {
        Form {
            Section {
                Picker("correction.mode", selection: $activeMode) {
                    ForEach(ModeStore().modes) { mode in
                        Text(mode.name).tag(mode.id)
                    }
                }
            } footer: {
                Text("correction.mode.footer")
            }
            Section {
                Toggle("correction.removeFillers", isOn: $removeFillers)
                Toggle("correction.useLexicon", isOn: $useLexicon)
            } footer: {
                Text("correction.rules.footer")
            }
            Section {
                TextField("correction.baseURL", text: $baseURL)
                    .textInputAutocapitalization(.never).autocorrectionDisabled().keyboardType(.URL)
                    .accessibilityIdentifier("correction.baseURL")
                TextField("correction.model", text: $model)
                    .textInputAutocapitalization(.never).autocorrectionDisabled()
                    .accessibilityIdentifier("correction.model")
                SecureField("correction.apiKey", text: $apiKey)
                Stepper(value: $timeoutMs, in: SpextSettings.llmTimeoutRange, step: 250) {
                    LabeledContent("correction.timeout", value: "\(timeoutMs) ms")
                }
            } header: {
                Text("correction.llm")
            } footer: {
                Text("correction.llm.footer")
            }
            Section {
                TextEditor(text: $prompt)
                    .frame(minHeight: 160)
                    .font(.footnote)
                Button("correction.prompt.reset") { prompt = defaultCorrectionRules() }
            } header: {
                Text("correction.prompt")
            }
        }
        .navigationTitle("settings.correction")
        .onDisappear(perform: save)
        .onChange(of: activeMode) { _, value in ModeStore().setActive(value) }
    }

    private func save() {
        let settings = SpextSettings()
        settings.removeFillers = removeFillers
        settings.useLexicon = useLexicon
        settings.llmBaseURL = baseURL
        settings.llmModel = model
        settings.llmTimeoutMs = timeoutMs
        try? KeychainSecretStore().write(apiKey, for: KeychainSecretStore.llmAccount)
        let store = ModeStore()
        var prompts = store.prompts
        if let index = prompts.firstIndex(where: { $0.id == SpextPrompt.correctID }) ?? prompts.indices.first {
            let text = prompt.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty ? defaultCorrectionRules() : prompt
            // Only a real change is saved (and synced).
            guard prompts[index].prompt != text else { return }
            prompts[index].prompt = text
        }
        store.setPrompts(prompts)
    }
}
