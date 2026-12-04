// Derived from hex (https://github.com/anomalyco/hex, MIT, Copyright (c) 2026 Christopher Langton),
// ios/HEXMobile/HexIntents.swift @ d482f61. See ios/LICENSE-hex.
// SPEXT: renamed; strings are SPEXT's.
import AppIntents
import Foundation

/// Action Button, Back Tap, Siri, and Shortcuts entry point.
/// Conforms to `AudioRecordingIntent` + `LiveActivityIntent` so iOS permits
/// starting or stopping background microphone dictation with a Live Activity.
nonisolated struct DictateWithSpextIntent: AudioRecordingIntent, LiveActivityIntent {
    static let title: LocalizedStringResource = "intent.dictate.title"
    static let description = IntentDescription("intent.dictate.actionButton.description")

    init() {}

    func perform() async throws -> some IntentResult & ReturnsValue<String> {
        let output = await SpextSystemCommandBus.shared.dispatch(.toggleDictation) ?? ""
        return .result(value: output)
    }
}

nonisolated struct WarmSpextKeyboardIntent: AppIntent {
    static let title: LocalizedStringResource = "intent.warm.title"
    static let description = IntentDescription("intent.warm.description")
    @available(iOS 26.0, *)
    static let supportedModes: IntentModes = .foreground

    init() {}

    func perform() async throws -> some IntentResult {
        await SpextSystemCommandBus.shared.dispatch(.warmSession)
        return .result()
    }
}

nonisolated struct SpextShortcutsProvider: AppShortcutsProvider {
    static var appShortcuts: [AppShortcut] {
        AppShortcut(
            intent: DictateWithSpextIntent(),
            phrases: [
                "Dictate with \(.applicationName)",
                "Start \(.applicationName) dictation",
            ],
            shortTitle: "intent.short.dictate",
            systemImageName: "mic.fill"
        )
        AppShortcut(
            intent: WarmSpextKeyboardIntent(),
            phrases: [
                "Warm \(.applicationName) keyboard",
                "Start \(.applicationName) session",
            ],
            shortTitle: "intent.short.warm",
            systemImageName: "keyboard"
        )
    }
}
