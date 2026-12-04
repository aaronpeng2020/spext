import Foundation
import SpextCore

#if DEBUG && targetEnvironment(simulator)
/// `--demo-keyboard-dictation`, simulator only (with `--simulated-microphone` where the simulator
/// has no audio input): nothing can tap the simulator in a script, so
/// this sends what the keyboard's microphone key sends to a warm session (start, then stop
/// three seconds later) through the App Group. The app records from the simulator's
/// microphone, the recognizer transcribes (the placeholder in the simulator), and the SPEXT
/// keyboard, open in onboarding's Try it field, inserts the result. Used for docs/assets.
@MainActor
enum SimulatorDemo {
    static func runIfAsked(_ dictation: DictationController) {
        guard ProcessInfo.processInfo.arguments.contains("--demo-keyboard-dictation") else { return }
        Task { @MainActor in
            try? await Task.sleep(for: .seconds(3))
            if !dictation.keyboardSessionEnabled { dictation.toggleWarmSession() }
            try? await Task.sleep(for: .seconds(2))
            let job = "demo-\(UUID().uuidString)"
            dictation.keyboardBridge.send(.start, jobID: job)
            try? await Task.sleep(for: .seconds(3))
            dictation.keyboardBridge.send(.stop, jobID: job)
        }
    }

    /// `--install-models-from <folder>`: puts the GGUF models found there (`ModelStore`'s file
    /// names) into the App Group's `Models/`, as a download would. The simulator reads the Mac's
    /// files; on APFS the copy is a clone and takes no space.
    static func installModelsIfAsked(into store: ModelStore) {
        let arguments = ProcessInfo.processInfo.arguments
        guard let index = arguments.firstIndex(of: "--install-models-from"), index + 1 < arguments.count else { return }
        let folder = URL(fileURLWithPath: arguments[index + 1])
        try? FileManager.default.createDirectory(at: store.directory, withIntermediateDirectories: true)
        for model in LocalModel.all where !store.isInstalled(model) {
            let source = folder.appendingPathComponent(model.fileName)
            guard FileManager.default.fileExists(atPath: source.path) else { continue }
            try? FileManager.default.copyItem(at: source, to: store.url(of: model))
        }
    }

    /// `--llm-base-url <url>`, `--llm-model <name>`, `--llm-api-key <key>`: points correction at
    /// a test endpoint (a fake LLM on 127.0.0.1 for the end-to-end run).
    static func configureLLMIfAsked() {
        let arguments = ProcessInfo.processInfo.arguments
        func value(_ flag: String) -> String? {
            arguments.firstIndex(of: flag).flatMap { $0 + 1 < arguments.count ? arguments[$0 + 1] : nil }
        }
        if let url = value("--llm-base-url") { SpextSettings().llmBaseURL = url }
        if let model = value("--llm-model") { SpextSettings().llmModel = model }
        // Through the keychain, as Settings › Correction stores it (the fake LLM logs the header).
        if let key = value("--llm-api-key") { try? KeychainSecretStore().write(key, for: KeychainSecretStore.llmAccount) }
        // `--import-lexicon <file>`: the desktop's import format, into the App Group's lexicon.
        if let path = value("--import-lexicon"), let content = try? String(contentsOfFile: path, encoding: .utf8) {
            _ = try? SpextStores.shared.lexicon?.import(content: content)
        }
        // `--mode <id>`: the mode dictation uses (work package 4's translation run).
        if let mode = value("--mode") { ModeStore().setActive(mode) }
    }

    /// `--sync-auto-confirm`: with a `spext://sync/join` link opened (`simctl openurl`), the Sync
    /// page previews it, shows the preview for a few seconds (a screenshot), then joins: what
    /// tapping Preview and Join does, for the end-to-end run (nothing can tap in a script).
    static func autoJoinIfAsked(_ sync: SyncService, link: String?) {
        guard ProcessInfo.processInfo.arguments.contains("--sync-auto-confirm"), let link, case .input = sync.join else { return }
        Task { @MainActor in
            try? await Task.sleep(for: .seconds(1))
            await sync.previewJoin(text: link, server: nil)
            try? await Task.sleep(for: .seconds(5))
            _ = await sync.confirmJoin(deviceName: "iPhone (simulator)")
        }
    }

    /// `--history-entry <id>` with `--open history`: History opens that entry's page.
    static var historyEntry: String? {
        let arguments = ProcessInfo.processInfo.arguments
        return arguments.firstIndex(of: "--history-entry").flatMap { $0 + 1 < arguments.count ? arguments[$0 + 1] : nil }
    }

    /// `--simulated-audio <wav>`: what the simulated microphone "hears".
    static var simulatedAudio: URL? {
        let arguments = ProcessInfo.processInfo.arguments
        guard let index = arguments.firstIndex(of: "--simulated-audio"), index + 1 < arguments.count else { return nil }
        return URL(fileURLWithPath: arguments[index + 1])
    }
}
#endif

#if DEBUG && targetEnvironment(simulator)
/// `--simulated-microphone`, simulator only: a microphone for Macs where the simulator has no
/// audio input (CoreAudio reports a 0 Hz input). It records nothing; stopping writes a silent
/// 16 kHz WAV as long as the recording was (or, with `--simulated-audio <wav>`, that fixed
/// recording), so recognition, history and delivery to the keyboard all run for real. The
/// meter rises and falls so the waveform moves.
@MainActor
final class SimulatedAudioManager: AudioManaging {
    private(set) var isKeepaliveRunning = false
    var onSystemEvent: ((AudioSystemEvent) -> Void)?
    var onUnexpectedCaptureEnd: ((URL, Bool) -> Void)?

    static var isRequested: Bool { ProcessInfo.processInfo.arguments.contains("--simulated-microphone") }

    func requestPermission() async -> Bool { true }
    func startKeepalive() throws { isKeepaliveRunning = true }
    func stopKeepalive() { isKeepaliveRunning = false }
    func deactivateSession() { isKeepaliveRunning = false }

    func beginCapture(at url: URL, maxDuration: TimeInterval, microphone: MicrophoneChoice) throws -> any ActiveAudioCapture {
        isKeepaliveRunning = false
        return SimulatedCapture(url: url)
    }
}

@MainActor
private final class SimulatedCapture: ActiveAudioCapture {
    let url: URL
    private let startedAt = Date()
    private var stoppedAfter: TimeInterval?

    init(url: URL) { self.url = url }

    var isRecording: Bool { stoppedAfter == nil }
    var currentTime: TimeInterval { stoppedAfter ?? Date().timeIntervalSince(startedAt) }

    func normalizedPowerLevel() -> Float {
        Float(0.45 + 0.35 * sin(Date().timeIntervalSince(startedAt) * 7))
    }

    func stop() {
        guard stoppedAfter == nil else { return }
        let seconds = Date().timeIntervalSince(startedAt)
        stoppedAfter = seconds
        if let fixture = SimulatorDemo.simulatedAudio {
            try? FileManager.default.removeItem(at: url)
            try? FileManager.default.copyItem(at: fixture, to: url)
            return
        }
        try? Self.silentWAV(seconds: seconds).write(to: url)
    }

    static func silentWAV(seconds: Double) -> Data {
        let rate = 16_000
        let samples = Int(Double(rate) * seconds)
        var data = Data()
        func append<T: FixedWidthInteger>(_ value: T) { withUnsafeBytes(of: value.littleEndian) { data.append(contentsOf: $0) } }
        data.append(contentsOf: Array("RIFF".utf8)); append(UInt32(36 + samples * 2))
        data.append(contentsOf: Array("WAVE".utf8)); data.append(contentsOf: Array("fmt ".utf8))
        append(UInt32(16)); append(UInt16(1)); append(UInt16(1)); append(UInt32(rate)); append(UInt32(rate * 2))
        append(UInt16(2)); append(UInt16(16))
        data.append(contentsOf: Array("data".utf8)); append(UInt32(samples * 2))
        data.append(Data(count: samples * 2))
        return data
    }
}
#endif
