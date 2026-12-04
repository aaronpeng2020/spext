import SwiftUI

@main
struct SpextApp: App {
    @State private var model = AppModel()

    var body: some Scene {
        WindowGroup {
            RootView()
                .environment(model)
                .environment(model.dictation)
                .environment(model.setup)
                .onOpenURL { model.handle($0) }
        }
    }
}

/// App-wide state: which screen shows, and the controllers the screens share.
@MainActor
@Observable
final class AppModel {
    enum Tab: Hashable {
        case home
        case history
        case settings
    }

    let dictation: DictationController
    let setup: KeyboardSetupMonitor
    let settings = SpextSettings()
    var tab: Tab = .home
    var showsOnboarding: Bool
    /// The keyboard's "Open SPEXT" lands on setup.
    var showsSetup = false
    /// Screenshots: `--open settings|history|preview`.
    let openScreen: String?

    init() {
        let arguments = ProcessInfo.processInfo.arguments
        if arguments.contains("--reset-onboarding") {
            SpextSettings().onboardingCompleted = false
        }
        // UI tests: straight to the tabs.
        if arguments.contains("--skip-onboarding") {
            SpextSettings().onboardingCompleted = true
        }
        if arguments.contains("--placeholder-recognizer") {
            SpextSettings().recognizer = .placeholder
        }
        dictation = DictationController.shared
        setup = KeyboardSetupMonitor()
        // An existing user (keyboard ready, microphone allowed) skips onboarding, as in hex.
        if !settings.onboardingCompleted, setup.keyboardReady, setup.microphoneAllowed,
           !arguments.contains("--reset-onboarding") {
            settings.onboardingCompleted = true
        }
        showsOnboarding = !settings.onboardingCompleted
        #if DEBUG && targetEnvironment(simulator)
        SimulatorDemo.runIfAsked(dictation)
        #endif
        openScreen = arguments.firstIndex(of: "--open").flatMap { $0 + 1 < arguments.count ? arguments[$0 + 1] : nil }
        switch openScreen {
        case "settings", "preview": tab = .settings
        case "history": tab = .history
        default: break
        }
    }

    func completeOnboarding() {
        settings.onboardingCompleted = true
        showsOnboarding = false
    }

    func handle(_ url: URL) {
        guard let request = KeyboardLaunchRequest(url: url) else { return }
        switch request {
        case .setup:
            tab = .home
            showsSetup = !showsOnboarding
        case .home:
            tab = .home
        case .startSession, .startRecording:
            tab = .home
        }
        dictation.handleKeyboardLaunch(request)
    }
}

struct RootView: View {
    @Environment(AppModel.self) private var model

    var body: some View {
        @Bindable var model = model
        TabView(selection: $model.tab) {
            NavigationStack { HomeView() }
                .tabItem { Label("tab.home", systemImage: "mic") }
                .tag(AppModel.Tab.home)
            NavigationStack { HistoryView() }
                .tabItem { Label("tab.history", systemImage: "clock") }
                .tag(AppModel.Tab.history)
            SettingsStack()
                .tabItem { Label("tab.settings", systemImage: "gearshape") }
                .tag(AppModel.Tab.settings)
        }
        .tint(SpextColors.accent)
        .fullScreenCover(isPresented: $model.showsOnboarding) {
            OnboardingView()
        }
        .sheet(isPresented: $model.showsSetup) {
            NavigationStack { SetupChecklist(showsDone: true) }
        }
    }
}

enum SpextColors {
    static let accent = Color(red: 0.13, green: 0.45, blue: 0.95)
    static let recording = Color(red: 0.93, green: 0.26, blue: 0.24)
}

/// Settings in its own stack, so `--open preview` can push a page.
private struct SettingsStack: View {
    @Environment(AppModel.self) private var app
    @State private var path: [String] = []

    var body: some View {
        NavigationStack(path: $path) {
            SettingsView()
                .navigationDestination(for: String.self) { page in
                    switch page {
                    case "preview": KeyboardPreviewPage()
                    default: EmptyView()
                    }
                }
        }
        .onAppear {
            if let screen = app.openScreen, screen == "preview", path.isEmpty { path = [screen] }
        }
    }
}
