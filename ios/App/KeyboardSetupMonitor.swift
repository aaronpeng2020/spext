// Derived from hex (https://github.com/anomalyco/hex, MIT, Copyright (c) 2026 Christopher Langton),
// ios/HEXMobile/KeyboardSetup.swift @ d482f61. See ios/LICENSE-hex.
// SPEXT: the monitor only (hex's setup sheet, snapshot scenes and paste setting are left out).

import AVFAudio
import Observation
import UIKit

/// Live keyboard setup state, read from the system and the App Group.
@MainActor
@Observable
final class KeyboardSetupMonitor {
    static let keyboardBundleID = "ai.spext.ios.keyboard"

    private let bridge: KeyboardBridge
    @ObservationIgnored private var tokens: [NSObjectProtocol] = []

    /// nil when iOS doesn't say which keyboards are enabled.
    private(set) var keyboardAdded: Bool?
    private(set) var fullAccess = KeyboardFullAccess.unconfirmed
    private(set) var microphone = AVAudioApplication.shared.recordPermission
    /// When the app last came to the foreground (`KeyboardFullAccess.resolve`).
    private(set) var activeSince: TimeInterval

    var fullAccessOn: Bool { fullAccess == .on }
    var keyboardReady: Bool { keyboardAdded == true && fullAccessOn }
    var microphoneAllowed: Bool { microphone == .granted }

    init(bridge: KeyboardBridge = KeyboardBridge(), activeSince: TimeInterval = Date().timeIntervalSince1970) {
        self.bridge = bridge
        self.activeSince = activeSince
        refresh()
        // The keyboard says when it reports, so setup changes as soon as it opens.
        KeyboardBridge.forwardFullAccessReports()
        observe(KeyboardBridge.fullAccessReported) { [weak self] in self?.refresh() }
        observe(UIApplication.willEnterForegroundNotification) { [weak self] in self?.cameToForeground() }
    }

    /// Back from Settings, or anywhere else Full Access might have changed.
    func cameToForeground(at now: TimeInterval = Date().timeIntervalSince1970) {
        activeSince = now
        refresh()
    }

    func refresh() {
        let latest = bridge.fullAccess(activeSince: activeSince)
        if fullAccess != latest { fullAccess = latest }
        if let keyboards = UserDefaults.standard.stringArray(forKey: "AppleKeyboards") {
            keyboardAdded = keyboards.contains(Self.keyboardBundleID) || fullAccessOn
        } else {
            keyboardAdded = fullAccessOn ? true : nil
        }
        microphone = AVAudioApplication.shared.recordPermission
        bridge.appMicrophoneAllowed = microphone == .granted
    }

    func requestMicrophone(then done: (@MainActor () -> Void)? = nil) {
        AVAudioApplication.requestRecordPermission { [weak self] _ in
            Task { @MainActor [weak self] in
                self?.refresh()
                done?()
            }
        }
    }

    /// The setup steps left: keyboard, Full Access, microphone.
    var stepsLeft: Int {
        (keyboardAdded == true ? 0 : 1) + (fullAccessOn ? 0 : 1) + (microphoneAllowed ? 0 : 1)
    }

    /// SPEXT's page in the Settings app (Keyboards, Full Access, Microphone).
    static func openSettings() {
        guard let url = URL(string: UIApplication.openSettingsURLString) else { return }
        UIApplication.shared.open(url)
    }

    private func observe(_ name: Notification.Name, _ handler: @escaping @MainActor () -> Void) {
        tokens.append(NotificationCenter.default.addObserver(forName: name, object: nil, queue: .main) { _ in
            MainActor.assumeIsolated { handler() }
        })
    }
}
