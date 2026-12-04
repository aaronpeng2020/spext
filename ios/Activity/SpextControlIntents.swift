// Derived from hex (https://github.com/anomalyco/hex, MIT, Copyright (c) 2026 Christopher Langton),
// ios/HEXActivity/HexControlIntents.swift @ d482f61. See ios/LICENSE-hex.
// SPEXT: renamed.
import AppIntents
import Foundation

/// Shared between the app and the widgets so Control Center, Lock Screen, and Action Button
/// controls can start or finish dictation in SPEXT.
@available(iOS 18.0, *)
nonisolated struct ToggleSpextControlIntent: AppIntent {
    static let title: LocalizedStringResource = "intent.dictate.title"
    static let description = IntentDescription("intent.dictate.description")
    @available(iOS 26.0, *)
    static let supportedModes: IntentModes = .foreground
    static let isDiscoverable = false

    init() {}

    func perform() async throws -> some IntentResult {
        await SpextSystemCommandBus.shared.dispatch(.toggleDictation)
        return .result()
    }
}
