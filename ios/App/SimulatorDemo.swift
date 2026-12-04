import Foundation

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
}
#endif

#if DEBUG && targetEnvironment(simulator)
/// `--simulated-microphone`, simulator only: a microphone for Macs where the simulator has no
/// audio input (CoreAudio reports a 0 Hz input). It records nothing; stopping writes a silent
/// 16 kHz WAV as long as the recording was, so recognition, history and delivery to the
/// keyboard all run for real. The meter rises and falls so the waveform moves.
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
