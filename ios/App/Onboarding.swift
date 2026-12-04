import SwiftUI

/// First run: what SPEXT is, adding the keyboard with Full Access, the microphone, the speech
/// model (can be skipped; Apple's recognition stands in until it's downloaded), and a try. Hex's order (the desktop's pages); buttons say Continue, never Allow, before iOS's
/// own prompt (App Review 5.1.1(iv)).
struct OnboardingView: View {
    @Environment(AppModel.self) private var app
    @Environment(KeyboardSetupMonitor.self) private var setup
    @Environment(ModelDownloader.self) private var models
    /// Screenshots: `--onboarding-page 1` opens the keyboard page.
    @State private var page = ProcessInfo.processInfo.arguments.firstIndex(of: "--onboarding-page")
        .flatMap { index in ProcessInfo.processInfo.arguments.dropFirst(index + 1).first.flatMap(Int.init) } ?? 0

    var body: some View {
        VStack(spacing: 0) {
            ProgressView(value: Double(page + 1), total: 5)
                .padding(.horizontal, 24)
                .padding(.top, 12)
            Group {
                switch page {
                case 0: welcome
                case 1: keyboard
                case 2: microphone
                case 3: speechModel
                default: tryIt
                }
            }
            .frame(maxWidth: .infinity, maxHeight: .infinity, alignment: .top)
            .padding(24)
        }
        .animation(.default, value: page)
    }

    // MARK: Pages

    private var welcome: some View {
        VStack(alignment: .leading, spacing: 18) {
            Spacer()
            AppMark(size: 72)
            Text("onboarding.welcome.title").font(.largeTitle.bold())
            Text("onboarding.welcome.body").font(.body).foregroundStyle(.secondary)
            Spacer()
            primaryButton("onboarding.welcome.start", id: "onboarding.start") { page = 1 }
        }
    }

    private var keyboard: some View {
        VStack(alignment: .leading, spacing: 16) {
            Text("onboarding.keyboard.title").font(.title.bold())
            Text("onboarding.keyboard.steps").font(.body)
            VStack(alignment: .leading, spacing: 10) {
                StatusRow(title: "setup.keyboard", done: setup.keyboardAdded == true,
                          status: setup.keyboardAdded == true ? "setup.status.added" : "setup.status.notAdded")
                StatusRow(title: "setup.fullAccess", done: setup.fullAccessOn, status: fullAccessStatus)
            }
            .padding()
            .background(.quaternary.opacity(0.5), in: RoundedRectangle(cornerRadius: 12))
            Text("onboarding.keyboard.why").font(.footnote).foregroundStyle(.secondary)
            Spacer()
            Button("setup.openSettings") { KeyboardSetupMonitor.openSettings() }
                .buttonStyle(.bordered)
                .frame(maxWidth: .infinity)
            primaryButton("common.continue", id: "onboarding.continue.keyboard") { page = 2 }
        }
    }

    private var fullAccessStatus: LocalizedStringKey {
        switch setup.fullAccess {
        case .on: "setup.status.on"
        case .off: "setup.status.off"
        case .unconfirmed: "setup.status.unconfirmed"
        }
    }

    private var microphone: some View {
        VStack(alignment: .leading, spacing: 16) {
            Text("onboarding.mic.title").font(.title.bold())
            Text("onboarding.mic.body").font(.body)
            StatusRow(title: "setup.microphone", done: setup.microphoneAllowed, status: microphoneStatus)
                .padding()
                .background(.quaternary.opacity(0.5), in: RoundedRectangle(cornerRadius: 12))
            Spacer()
            primaryButton("common.continue", id: "onboarding.continue.mic") {
                if setup.microphone == .undetermined {
                    setup.requestMicrophone { page = 3 }
                } else {
                    page = 3
                }
            }
        }
    }

    private var speechModel: some View {
        let model = LocalModel.senseVoiceSmall
        let state = models.state(of: model)
        return VStack(alignment: .leading, spacing: 16) {
            Text("onboarding.model.title").font(.title.bold())
            Text("onboarding.model.body").font(.body)
            VStack(alignment: .leading, spacing: 8) {
                StatusRow(title: "engine.senseVoice", done: state == .installed, status: modelStatus(state))
                if let fraction = state.fraction {
                    ProgressView(value: fraction)
                }
            }
            .padding()
            .background(.quaternary.opacity(0.5), in: RoundedRectangle(cornerRadius: 12))
            Text("onboarding.model.later").font(.footnote).foregroundStyle(.secondary)
            Spacer()
            if state == .installed || state.isActive {
                primaryButton("common.continue", id: "onboarding.continue.model") { page = 4 }
            } else {
                Button("onboarding.model.skip") { page = 4 }
                    .buttonStyle(.bordered)
                    .frame(maxWidth: .infinity)
                    .accessibilityIdentifier("onboarding.skip.model")
                primaryButton(LocalizedStringKey(String(format: String(localized: "onboarding.model.download %@", bundle: .spext),
                                                        ByteCountFormatter.string(fromByteCount: model.size, countStyle: .file))),
                              id: "onboarding.download.model") {
                    models.start(model)
                }
            }
        }
    }

    private func modelStatus(_ state: ModelDownloadState) -> LocalizedStringKey {
        switch state {
        case .installed: "onboarding.model.installed"
        case .downloading, .verifying: "onboarding.model.downloading"
        case .paused: "onboarding.model.paused"
        case .failed: "onboarding.model.failed"
        case .notDownloaded: "onboarding.model.notDownloaded"
        }
    }

    private var microphoneStatus: LocalizedStringKey {
        switch setup.microphone {
        case .granted: "setup.status.allowed"
        case .denied: "setup.status.denied"
        default: "setup.status.notAsked"
        }
    }

    private var tryIt: some View {
        TryItPage { app.completeOnboarding() }
    }

    private func primaryButton(_ title: LocalizedStringKey, id: String, action: @escaping () -> Void) -> some View {
        Button(action: action) {
            Text(title).font(.headline).frame(maxWidth: .infinity).padding(.vertical, 6)
        }
        .buttonStyle(.borderedProminent)
        .accessibilityIdentifier(id)
    }
}

private struct TryItPage: View {
    let done: () -> Void
    @State private var text = ""
    @FocusState private var focused: Bool

    var body: some View {
        VStack(alignment: .leading, spacing: 16) {
            Text("onboarding.try.title").font(.title.bold())
            Text("onboarding.try.body").font(.body).foregroundStyle(.secondary)
            TextField("onboarding.try.placeholder", text: $text, axis: .vertical)
                .lineLimit(3...6)
                .padding(12)
                .background(.quaternary.opacity(0.5), in: RoundedRectangle(cornerRadius: 12))
                .focused($focused)
                .accessibilityIdentifier("onboarding.try.field")
                .onAppear { focused = true }
            Spacer()
            Button(action: done) {
                Text("onboarding.try.finish").font(.headline).frame(maxWidth: .infinity).padding(.vertical, 6)
            }
            .buttonStyle(.borderedProminent)
            .accessibilityIdentifier("onboarding.finish")
        }
    }
}

struct StatusRow: View {
    let title: LocalizedStringKey
    let done: Bool
    let status: LocalizedStringKey

    var body: some View {
        HStack {
            Image(systemName: done ? "checkmark.circle.fill" : "circle")
                .foregroundStyle(done ? Color.green : Color.secondary)
            Text(title)
            Spacer()
            Text(status).foregroundStyle(.secondary).font(.subheadline)
        }
    }
}

/// A placeholder mark: the letter S on SPEXT blue, until there's a real logo.
struct AppMark: View {
    var size: CGFloat = 56

    var body: some View {
        Text(verbatim: "S")
            .font(.system(size: size * 0.6, weight: .bold, design: .rounded))
            .foregroundStyle(.white)
            .frame(width: size, height: size)
            .background(SpextColors.accent, in: RoundedRectangle(cornerRadius: size * 0.22, style: .continuous))
            .accessibilityHidden(true)
    }
}

/// The setup steps with their live status: Home's "Finish setup" and the keyboard's Open SPEXT.
struct SetupChecklist: View {
    @Environment(KeyboardSetupMonitor.self) private var setup
    @Environment(ModelDownloader.self) private var models
    @Environment(\.dismiss) private var dismiss
    var showsDone = false

    var body: some View {
        List {
            Section {
                StatusRow(title: "setup.keyboard", done: setup.keyboardAdded == true,
                          status: setup.keyboardAdded == true ? "setup.status.added" : "setup.status.notAdded")
                StatusRow(title: "setup.fullAccess", done: setup.fullAccessOn, status: fullAccessStatus)
                StatusRow(title: "setup.microphone", done: setup.microphoneAllowed,
                          status: setup.microphoneAllowed ? "setup.status.allowed" : "setup.status.notAllowed")
            } footer: {
                Text("onboarding.keyboard.why")
            }
            Section {
                Button("setup.openSettings") { KeyboardSetupMonitor.openSettings() }
                if setup.microphone == .undetermined {
                    Button("setup.mic.continue") { setup.requestMicrophone() }
                }
            } footer: {
                Text("onboarding.keyboard.steps")
            }
        }
        .navigationTitle("setup.title")
        .toolbar {
            if showsDone {
                ToolbarItem(placement: .confirmationAction) {
                    Button("common.done") { dismiss() }
                }
            }
        }
        .onAppear { setup.refresh() }
    }

    private var fullAccessStatus: LocalizedStringKey {
        switch setup.fullAccess {
        case .on: "setup.status.on"
        case .off: "setup.status.off"
        case .unconfirmed: "setup.status.unconfirmed"
        }
    }
}
