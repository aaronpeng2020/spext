import BackgroundTasks
import SpextCore
import SwiftUI

@main
struct SpextApp: App {
    @UIApplicationDelegateAdaptor(SpextAppDelegate.self) private var delegate
    @Environment(\.scenePhase) private var scenePhase
    @State private var model = AppModel()

    var body: some Scene {
        WindowGroup {
            RootView()
                .environment(model)
                .environment(model.dictation)
                .environment(model.setup)
                .environment(model.models)
                .onOpenURL { model.handle($0) }
        }
        .onChange(of: scenePhase) { _, phase in
            model.sceneChanged(phase)
        }
    }
}

/// iOS relaunches SPEXT in the background to finish model downloads, and wakes it now and
/// then to sync (`BGAppRefreshTask`).
final class SpextAppDelegate: NSObject, UIApplicationDelegate {
    func application(_ application: UIApplication,
                     didFinishLaunchingWithOptions launchOptions: [UIApplication.LaunchOptionsKey: Any]? = nil) -> Bool {
        SyncBackground.register()
        return true
    }

    func application(_ application: UIApplication, handleEventsForBackgroundURLSession identifier: String,
                     completionHandler: @escaping () -> Void) {
        guard identifier == BackgroundDownloadTransport.identifier else {
            completionHandler()
            return
        }
        BackgroundDownloadTransport.backgroundCompletion = completionHandler
        _ = BackgroundDownloadTransport.shared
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
    let models: ModelDownloader
    let settings = SpextSettings()
    var tab: Tab = .home
    var showsOnboarding: Bool
    /// The keyboard's "Open SPEXT" lands on setup.
    var showsSetup = false
    /// Screenshots: `--open settings|history|preview`.
    let openScreen: String?
    /// A `spext://sync/join` link: it fills in Settings › Sync › Join (never joins by itself).
    var syncLink: String?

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
        let modelStore = ModelStore.shared() ?? ModelStore(
            directory: FileManager.default.urls(for: .applicationSupportDirectory, in: .userDomainMask)[0]
                .appendingPathComponent("Models", isDirectory: true)
        )
        models = ModelDownloader(store: modelStore, transport: BackgroundDownloadTransport.shared)
        #if DEBUG && targetEnvironment(simulator)
        SimulatorDemo.installModelsIfAsked(into: modelStore)
        SimulatorDemo.configureLLMIfAsked()
        #endif
        let dictation = dictation
        models.onModelsChanged = {
            LocalRecognizers.shared.unloadAll()
            dictation.prepareModel()
        }
        // Work package 2's history.json, once; then words from history into the lexicon.
        Task.detached(priority: .utility) {
            SpextStores.shared.migrateLegacyHistory()
            AppModel.ingestHistory()
        }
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
        case "settings", "preview", "models", "correction", "lexicon", "sync", "translation", "autocomplete": tab = .settings
        case "history": tab = .history
        default: break
        }
        #if DEBUG && targetEnvironment(simulator)
        // `--sync-link <file>`: as if the link in that file had been opened (the system's
        // "Open in SPEXT?" prompt after `simctl openurl` can't be tapped in a script).
        if let path = arguments.firstIndex(of: "--sync-link").flatMap({ $0 + 1 < arguments.count ? arguments[$0 + 1] : nil }),
           let link = try? String(contentsOfFile: path, encoding: .utf8),
           let url = URL(string: link.trimmingCharacters(in: .whitespacesAndNewlines)) {
            handle(url)
        }
        #endif
    }

    /// The app going to the background lets go of the shared databases (iOS ends a suspended
    /// process holding a lock in the App Group); coming back picks up the keyboard's dictations.
    func sceneChanged(_ phase: ScenePhase) {
        switch phase {
        case .background:
            SyncService.shared.suspend()
            SpextStores.shared.closeAll()
            SyncBackground.schedule()
        case .active:
            Task.detached(priority: .utility) {
                AppModel.drainLearning()
                AppModel.ingestHistory()
            }
            SyncService.shared.resume()
        default:
            break
        }
    }

    /// Words that keep coming up in history go into the lexicon (the desktop does it after each
    /// dictation; a watermark makes it cheap to repeat). Loads jieba's dictionary: the app only.
    nonisolated static func ingestHistory() {
        guard SpextSettings().useLexicon, let lexicon = SpextStores.shared.lexicon,
              let history = SpextStores.shared.history else { return }
        _ = try? lexicon.ingestHistory(history: history)
    }

    /// The keyboard's Undo corrections, learned from here (the keyboard leaves jieba to the app).
    nonisolated static func drainLearning() {
        guard SpextSettings().useLexicon, let history = SpextStores.shared.history else { return }
        LearningQueue().process(with: HistoryEditor(history: history, lexicon: SpextStores.shared.lexicon))
    }

    func completeOnboarding() {
        settings.onboardingCompleted = true
        showsOnboarding = false
    }

    func handle(_ url: URL) {
        if SyncLogic.pastedKind(url.absoluteString) == .link {
            syncLink = url.absoluteString
            showsOnboarding = false
            tab = .settings
            return
        }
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
    static let pages = ["preview", "models", "correction", "lexicon", "sync", "translation", "autocomplete"]
    @Environment(AppModel.self) private var app
    @State private var path: [String] = []

    var body: some View {
        NavigationStack(path: $path) {
            SettingsView()
                .navigationDestination(for: String.self) { page in
                    switch page {
                    case "preview": KeyboardPreviewPage()
                    case "models": ModelsView()
                    case "correction": CorrectionSettingsView()
                    case "lexicon": LexiconView()
                    case "sync": SyncView(incoming: app.syncLink)
                    case "translation": ModesView()
                    case "autocomplete": AutocompleteSettingsView()
                    default: EmptyView()
                    }
                }
        }
        .onAppear {
            if let screen = app.openScreen, Self.pages.contains(screen), path.isEmpty {
                path = [screen]
            }
            if app.syncLink != nil { path = ["sync"] }
        }
        .onChange(of: app.syncLink) { _, link in
            if link != nil { path = ["sync"] }
        }
    }
}
