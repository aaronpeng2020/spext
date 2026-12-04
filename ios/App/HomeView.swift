import SwiftUI

/// Home: whether setup is done, a dictation button (the text is copied), and Keep mic warm.
struct HomeView: View {
    @Environment(DictationController.self) private var dictation
    @Environment(KeyboardSetupMonitor.self) private var setup
    @Environment(AppModel.self) private var app
    @Environment(ModelDownloader.self) private var models
    @State private var promptDismissed = SpextSettings().modelPromptDismissed

    /// SPEXT's own model isn't on this iPhone yet: dictation uses Apple's recognition meanwhile.
    private var showsModelPrompt: Bool {
        SpextSettings().recognizer == .local && !promptDismissed
            && models.state(of: .senseVoiceSmall) != .installed
    }

    var body: some View {
        List {
            if showsModelPrompt {
                Section {
                    VStack(alignment: .leading, spacing: 8) {
                        Label("home.model.title", systemImage: "arrow.down.circle")
                            .font(.headline)
                        Text("home.model.body").font(.footnote).foregroundStyle(.secondary)
                        if let fraction = models.state(of: .senseVoiceSmall).fraction {
                            ProgressView(value: fraction)
                        }
                        HStack {
                            if !models.state(of: .senseVoiceSmall).isActive {
                                Button("home.model.download") { models.start(.senseVoiceSmall) }
                                    .buttonStyle(.borderedProminent)
                                    .accessibilityIdentifier("home.model.download")
                            }
                            Spacer()
                            Button("home.model.later") {
                                SpextSettings().modelPromptDismissed = true
                                promptDismissed = true
                            }
                            .buttonStyle(.borderless)
                        }
                    }
                }
            }

            Section {
                Button {
                    app.showsSetup = true
                } label: {
                    HStack {
                        Image(systemName: setup.stepsLeft == 0 ? "checkmark.seal.fill" : "exclamationmark.circle")
                            .foregroundStyle(setup.stepsLeft == 0 ? Color.green : Color.orange)
                        if setup.stepsLeft == 0 {
                            Text("home.ready")
                        } else {
                            Text(String(format: String(localized: "home.stepsLeft %lld", bundle: .spext), setup.stepsLeft))
                        }
                        Spacer()
                        Image(systemName: "chevron.right").foregroundStyle(.tertiary)
                    }
                }
                .foregroundStyle(.primary)
                .accessibilityIdentifier("home.setup")
            }

            Section {
                VStack(spacing: 16) {
                    DictateButton()
                    if dictation.phase == .recording {
                        Text(String(format: "%d:%02d", dictation.recordingWholeSeconds / 60, dictation.recordingWholeSeconds % 60))
                            .font(.title3.monospacedDigit())
                            .foregroundStyle(.secondary)
                    }
                    if case .failed(let message) = dictation.phase {
                        Text(message).font(.footnote).foregroundStyle(.red).multilineTextAlignment(.center)
                    }
                    if let notice = dictation.handoffNotice {
                        Text(notice).font(.footnote).foregroundStyle(.secondary)
                    }
                }
                .frame(maxWidth: .infinity)
                .padding(.vertical, 12)
            } footer: {
                if !dictation.engineName.isEmpty {
                    Text(String(format: String(localized: "home.engine %@", bundle: .spext), dictation.engineName))
                }
            }

            if !dictation.transcript.isEmpty {
                Section("home.lastDictation") {
                    Text(dictation.transcript)
                        .textSelection(.enabled)
                        .accessibilityIdentifier("home.transcript")
                    Button(dictation.copied ? "home.copied" : "home.copy") { dictation.copyTranscript() }
                }
            }

            Section {
                WarmSessionRow()
            } footer: {
                Text("home.warm.footer")
            }
        }
        .navigationTitle(Text(verbatim: "SPEXT"))
    }
}

private struct DictateButton: View {
    @Environment(DictationController.self) private var dictation

    var body: some View {
        let recording = dictation.phase == .recording
        Button {
            dictation.performPrimaryAction()
        } label: {
            VStack(spacing: 10) {
                Image(systemName: recording ? "stop.fill" : "mic.fill")
                    .font(.system(size: 34, weight: .semibold))
                    .foregroundStyle(.white)
                    .frame(width: 88, height: 88)
                    .background(recording ? SpextColors.recording : SpextColors.accent, in: Circle())
                Text(dictation.primaryTitle).font(.headline)
            }
        }
        .buttonStyle(.plain)
        .disabled(dictation.phase.isBusy)
        .accessibilityIdentifier("home.dictate")
    }
}

/// Keep mic warm: the app holds the microphone in the background so the keyboard dictates
/// through it (hex's warm session).
struct WarmSessionRow: View {
    @Environment(DictationController.self) private var dictation

    var body: some View {
        VStack(alignment: .leading, spacing: 10) {
            HStack {
                Text("home.warm.title")
                Spacer()
                if dictation.keyboardSessionEnabled {
                    Text(dictation.keyboardSessionDisplayRemaining)
                        .monospacedDigit()
                        .foregroundStyle(.secondary)
                }
            }
            Picker("home.warm.title", selection: Binding(
                get: { dictation.warmDuration },
                set: { dictation.selectWarmDuration($0) }
            )) {
                ForEach(WarmSessionDuration.allCases, id: \.self) { duration in
                    Text(duration.shortLabel).tag(duration)
                }
            }
            .pickerStyle(.segmented)
        }
    }
}
