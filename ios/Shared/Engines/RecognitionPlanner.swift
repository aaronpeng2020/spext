import Foundation

/// How much memory the keyboard needs left (`os_proc_available_memory`) for each part of a
/// dictation in its own process. iOS ends a keyboard past its limit (60–177 MB by model, phase 0).
/// **Simulator-measured, to be calibrated on an iPhone** (docs/m6.md, work package 3).
nonisolated enum KeyboardMemoryBudget {
    /// SenseVoice Small transcribing 12 s VAD segments: work package 1 measured the peak at
    /// +56 MB over the process before loading (6.9 → 62.6 MB for 30 s of audio), plus 8 MB margin.
    static let recognitionMB: Double = 64
    /// jieba's dictionary and the lexicon's index: +16.7 MB the first time (work package 1),
    /// resident for the process's life, plus margin. Loaded only while recognition would still
    /// fit next to it.
    static let lexiconMB: Double = 24

    /// Whether SenseVoice may run in the keyboard now. No limit known (the simulator): yes.
    static func fitsRecognition(availableMB: Double?) -> Bool {
        guard let availableMB else { return true }
        return availableMB >= recognitionMB
    }

    /// Whether the lexicon may load now: already loaded, or room for it and a later recognition.
    static func fitsLexicon(availableMB: Double?, dictionaryLoaded: Bool) -> Bool {
        if dictionaryLoaded { return true }
        guard let availableMB else { return true }
        return availableMB >= recognitionMB + lexiconMB
    }
}

/// What recognizes one dictation (phase 0's table in `docs/phase0/ios-feasibility.md`,
/// as decided in docs/m6.md, work package 3).
nonisolated enum RecognitionEngine: Equatable, Sendable {
    case local(LocalModel.Kind)
    case appleSpeech
    case online
    case placeholder
}

nonisolated struct RecognitionPlan: Equatable, Sendable {
    var primary: RecognitionEngine
    /// Tried when `primary` fails (not when nothing was said).
    var fallback: RecognitionEngine?
}

nonisolated struct RecognitionContext: Equatable, Sendable {
    enum Process: Sendable { case app, keyboard }

    var process: Process
    var choice: RecognizerChoice
    var highAccuracy: Bool
    var installed: Set<LocalModel.Kind>
    /// `ProcessMemory.availableMB()`; nil where iOS sets no limit (the app, the simulator).
    var availableMB: Double?
    /// Online recognition is set up and agreed to.
    var onlineReady: Bool
    /// The network may be used (a keyboard needs Full Access).
    var networkAllowed: Bool
    /// Apple's speech recognition runs here (not in the simulator).
    var appleSpeechAvailable: Bool
}

nonisolated enum RecognitionPlanner {
    static func plan(_ c: RecognitionContext) -> RecognitionPlan {
        let apple: RecognitionEngine = c.appleSpeechAvailable ? .appleSpeech : .placeholder
        let online = c.onlineReady && c.networkAllowed
        switch c.choice {
        case .placeholder:
            return RecognitionPlan(primary: .placeholder, fallback: nil)
        case .appleSpeech:
            return RecognitionPlan(primary: apple, fallback: nil)
        case .online where online:
            return RecognitionPlan(primary: .online, fallback: localEngine(c) ?? apple)
        case .online, .local:
            if let local = localEngine(c) {
                return RecognitionPlan(primary: local, fallback: localFallback(c, after: local) ?? apple)
            }
            // No model (or no room for it in the keyboard): online if it can, else Apple's.
            if online, c.choice == .local, !c.installed.contains(.senseVoice) {
                return RecognitionPlan(primary: .online, fallback: apple)
            }
            return RecognitionPlan(primary: apple, fallback: nil)
        }
    }

    /// The keyboard hands the dictation to the app (warm session or opening it) instead of
    /// recording itself: High accuracy wants Qwen3-ASR, which only fits the app.
    static func keyboardHandsToApp(_ c: RecognitionContext) -> Bool {
        c.choice == .local && c.highAccuracy && c.installed.contains(.qwen3)
    }

    /// Whether the keyboard has the memory to record and then transcribe with SenseVoice:
    /// the capture's headroom (hex's) plus recognition's. Not needed for Apple's or online.
    static func keyboardHasMemory(_ c: RecognitionContext, captureHeadroomMB: Double) -> Bool {
        guard let available = c.availableMB else { return true }
        guard case .local = plan(RecognitionContext(
            process: .keyboard, choice: c.choice, highAccuracy: c.highAccuracy, installed: c.installed,
            availableMB: nil, onlineReady: c.onlineReady, networkAllowed: c.networkAllowed,
            appleSpeechAvailable: c.appleSpeechAvailable
        )).primary else { return true }
        return available >= captureHeadroomMB + KeyboardMemoryBudget.recognitionMB
    }

    private static func localEngine(_ c: RecognitionContext) -> RecognitionEngine? {
        switch c.process {
        case .app:
            if c.highAccuracy, c.installed.contains(.qwen3) { return .local(.qwen3) }
            if c.installed.contains(.senseVoice) { return .local(.senseVoice) }
            return nil
        case .keyboard:
            guard c.installed.contains(.senseVoice),
                  KeyboardMemoryBudget.fitsRecognition(availableMB: c.availableMB) else { return nil }
            return .local(.senseVoice)
        }
    }

    private static func localFallback(_ c: RecognitionContext, after engine: RecognitionEngine) -> RecognitionEngine? {
        if engine == .local(.qwen3), c.installed.contains(.senseVoice) { return .local(.senseVoice) }
        return nil
    }
}
