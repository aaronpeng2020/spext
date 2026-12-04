// Derived from hex (https://github.com/anomalyco/hex, MIT, Copyright (c) 2026 Christopher Langton),
// ios/HEXActivity/HexActivityAttributes.swift @ d482f61. See ios/LICENSE-hex.
// SPEXT: renamed.
import ActivityKit
import AppIntents
import Foundation

nonisolated struct SpextDictationActivityAttributes: ActivityAttributes {
    nonisolated enum Stage: String, Codable, Hashable, Sendable {
        case recording
        case transcribing
        case copied
    }

    nonisolated struct ContentState: Codable, Hashable, Sendable {
        var stage: Stage
        var startedAt: Date
        var subtitle: String
    }

    var sessionID: String
}

nonisolated enum SpextSystemCommand: String, Codable, Sendable {
    case toggleDictation
    case stopDictation
    case cancelDictation
    case warmSession
}

/// Bridges Live Activity and Control Center intents back into the main app's controller.
actor SpextSystemCommandBus {
    static let shared = SpextSystemCommandBus()

    private var handler: (@MainActor @Sendable (SpextSystemCommand) async -> String?)?

    func register(_ handler: @escaping @MainActor @Sendable (SpextSystemCommand) async -> String?) {
        self.handler = handler
    }

    @discardableResult
    func dispatch(_ command: SpextSystemCommand) async -> String? {
        guard let handler else { return nil }
        return await handler(command)
    }
}

nonisolated struct StopSpextDictationIntent: LiveActivityIntent {
    static let title: LocalizedStringResource = "intent.finish.title"
    static let description = IntentDescription("intent.finish.description")
    static let isDiscoverable = false

    init() {}

    func perform() async throws -> some IntentResult {
        await SpextSystemCommandBus.shared.dispatch(.stopDictation)
        return .result()
    }
}

nonisolated struct CancelSpextDictationIntent: LiveActivityIntent {
    static let title: LocalizedStringResource = "intent.cancel.title"
    static let description = IntentDescription("intent.cancel.description")
    static let isDiscoverable = false

    init() {}

    func perform() async throws -> some IntentResult {
        await SpextSystemCommandBus.shared.dispatch(.cancelDictation)
        return .result()
    }
}
