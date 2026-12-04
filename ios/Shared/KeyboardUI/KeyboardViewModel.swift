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
