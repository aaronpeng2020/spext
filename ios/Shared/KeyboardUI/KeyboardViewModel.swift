import Foundation
import Observation

/// What the keyboard shows of a dictation.
nonisolated enum KeyboardDictationStage: Equatable, Sendable {
    case idle
    /// Waiting for the microphone (WebKit's capture page, or the app's recorder).
    case starting
    case recording(startedAt: TimeInterval)
    case transcribing
    case failed(String)

    var isBusy: Bool {
        switch self {
        case .starting, .recording, .transcribing: true
        case .idle, .failed: false
        }
    }
}

/// A line in the candidate bar that says why the microphone can't dictate here, with a
/// button that opens the app when that helps.
nonisolated struct KeyboardNotice: Equatable, Sendable {
    var text: String
    var opensApp: Bool
}

/// A mode in the mode button's menu; one that can't run here says why.
nonisolated struct KeyboardModeItem: Equatable, Identifiable, Sendable {
    var id: String
    var name: String
    var translates: Bool
    /// nil when it can run; else what's missing (`keyboard.mode.needsLLM` / `.needsFullAccess`).
    var unavailable: String?
}

/// State shared by the keyboard extension and the app's keyboard preview.
@MainActor
@Observable
final class KeyboardViewModel {
    var layout = KeyboardLayoutState()
    var stage: KeyboardDictationStage = .idle
    /// dBFS, -62…0, for the waveform while recording.
    var loudnessDB: Float = -62
    var notice: KeyboardNotice?
    /// A finished dictation offered for pasting (it came after the keyboard hid, or for another field).
    var offeredDictation: String?
    var needsGlobeKey = true
    var returnKeyTitle = String(localized: "keyboard.return", bundle: .spext)
    var autoCapitalize = true
    /// The candidate bar's slot for word suggestions and continuations (work package 4).
    var suggestions: [String] = []
    /// The mode dictation uses now ("Dictate" / "Dictate & Correct"), shown on the mode button.
    var modeName = ""
    /// Whether the mode corrects with the LLM (the button's icon).
    var modeCorrects = false
    /// The last dictation was changed by the LLM and can still be put back (Undo correction).
    var undoAvailable = false
    /// The mode translates (the button's icon).
    var modeTranslates = false
    /// The modes the button's menu offers (long press).
    var modes: [KeyboardModeItem] = []
    /// The text just inserted is a translation: Undo reads "Put the original back".
    var undoRestoresOriginal = false
    /// Translate the selection or the text before the cursor (shown when translation can run here).
    var translateAvailable = false
    var translating = false
    /// A grey continuation of the text (candidate bar): tap takes it all, long press one word.
    var continuation: String?
    /// A short message in the candidate bar (translation's outcome), cleared after a few seconds.
    var status: String?

    // Actions, set by the host.
    var onInsert: (String) -> Void = { _ in }
    var onDeleteBackward: () -> Void = {}
    var onGlobe: () -> Void = {}
    var onMicrophone: () -> Void = {}
    var onMicrophoneTouchDown: () -> Void = {}
    var onCancelDictation: () -> Void = {}
    var onFinishDictation: () -> Void = {}
    var onOpenApp: () -> Void = {}
    var onPasteOffered: () -> Void = {}
    var onToggleMode: () -> Void = {}
    var onUndoCorrection: () -> Void = {}
    var onSelectMode: (String) -> Void = { _ in }
    var onTranslate: () -> Void = {}
    var onAcceptContinuation: () -> Void = {}
    var onAcceptContinuationWord: () -> Void = {}
    /// The text before the cursor, for auto-capitalization.
    var contextBefore: () -> String? = { nil }

    func tap(_ key: KeyboardKey, at time: TimeInterval = Date().timeIntervalSince1970) {
        switch key {
        case .globe:
            onGlobe()
            return
        case .microphone:
            onMicrophone()
            return
        default:
            break
        }
        let effect = layout.tap(key, at: time)
        if effect.deleteBackward { onDeleteBackward() }
        if let text = effect.insert { onInsert(text) }
        if key != .shift {
            refreshAutoShift()
        }
    }

    func refreshAutoShift() {
        layout.updateAutoShift(before: contextBefore(), enabled: autoCapitalize)
    }
}
