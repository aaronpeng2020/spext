// Derived from hex (https://github.com/anomalyco/hex, MIT, Copyright (c) 2026 Christopher Langton),
// ios/HEXShared/UserFacingError.swift @ d482f61. See ios/LICENSE-hex.
// SPEXT: `SpextDescribedError` is `SpextDescribedError`; strings localized.
import AVFAudio
import Foundation

/// An error SPEXT wrote for people: its description is shown as it is. Every other error's
/// description (Apple's, Foundation's, a package's) is for logs, however readable it looks:
/// Speech's "transcription.ru asset not found after attempted download." reads as a sentence.
protocol SpextDescribedError: LocalizedError {}

extension Locale {
    /// The language SPEXT's own words are in: the app's when the iPhone's language is one SPEXT
    /// is translated into, else English. The keyboard shares the app's String Catalog, so it
    /// follows the same language (its own labels are mostly English still).
    static var spextInterface: Locale {
        Locale(identifier: Bundle.main.preferredLocalizations.first ?? "en")
    }
}

/// Short messages for the errors SPEXT shows people, in the app and the keyboard. Never a
/// raw OSStatus, error domain, asset name, or Swift type name: those belong in logs.
nonisolated enum UserFacingError {
    enum Context {
        case microphone
        case transcription
        case model

        var fallback: String {
            switch self {
            case .microphone: String(localized: "error.microphone", bundle: .spext)
            case .transcription: String(localized: "error.transcription", bundle: .spext)
            case .model: String(localized: "error.model", bundle: .spext)
            }
        }
    }

    static var offline: String {
        String(localized: "error.offline", bundle: .spext)
    }

    /// Audio session errors get their own message, SPEXT's own errors (`SpextDescribedError`)
    /// their description, a lost connection while getting the model ready says so, and
    /// anything else gets the context's fallback. An allowlist, not a filter: #2035 kept any
    /// description without an error code in it, which let Apple Speech's asset errors through
    /// to the keyboard. Microphone errors never show a description.
    static func message(for error: Error, context: Context) -> String {
        if let code = audioSessionCode(of: error) {
            return message(for: code) ?? context.fallback
        }
        guard context != .microphone else { return context.fallback }
        if error is SpextDescribedError,
           let text = (error as? LocalizedError)?.errorDescription?.trimmingCharacters(in: .whitespacesAndNewlines),
           !text.isEmpty {
            return text
        }
        if context == .model, isConnectionError(error) {
            return offline
        }
        return context.fallback
    }

    /// A URL loading error, itself or underneath another.
    static func isConnectionError(_ error: Error) -> Bool {
        var current: NSError? = error as NSError
        for _ in 0..<4 {
            guard let ns = current else { return false }
            if ns.domain == NSURLErrorDomain { return true }
            current = ns.userInfo[NSUnderlyingErrorKey] as? NSError
        }
        return false
    }

    /// The `AVAudioSession` error an error carries (they arrive as `NSOSStatusErrorDomain`).
    static func audioSessionCode(of error: Error) -> AVAudioSession.ErrorCode? {
        let ns = error as NSError
        guard ns.domain == NSOSStatusErrorDomain else { return nil }
        return AVAudioSession.ErrorCode(rawValue: ns.code)
    }

    static func message(for code: AVAudioSession.ErrorCode) -> String? {
        switch code {
        case .cannotInterruptOthers:
            String(localized: "error.audio.otherApp", bundle: .spext)
        case .insufficientPriority:
            String(localized: "error.audio.otherMic", bundle: .spext)
        case .siriIsRecording:
            String(localized: "error.audio.siri", bundle: .spext)
        case .isBusy:
            String(localized: "error.audio.busy", bundle: .spext)
        case .cannotStartRecording, .cannotStartPlaying:
            String(localized: "error.audio.openApp", bundle: .spext)
        case .mediaServicesFailed:
            String(localized: "error.audio.reset", bundle: .spext)
        case .resourceNotAvailable:
            String(localized: "error.audio.noMic", bundle: .spext)
        default:
            nil
        }
    }
}
