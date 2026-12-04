import Foundation

/// Every identifier the app, the keyboard and the widgets share. Bundle IDs live in
/// `project.yml`; the App Group must match the three `.entitlements` files.
nonisolated enum SpextIdentifiers {
    static let appGroup = "group.ai.spext.ios"
    static let urlScheme = "spext"
    /// Posted by the keyboard each time it reports Full Access.
    static let fullAccessDarwinNotification = "ai.spext.ios.keyboard.fullAccess"
    static let controlWidgetKind = "ai.spext.ios.control.dictate"
    static let logSubsystem = "ai.spext.ios"
    /// The keyboard's capture page needs a secure origin for `getUserMedia`; nothing is loaded from it.
    static let capturePageBaseURL = URL(string: "https://keyboard.spext.local/")!
    /// The capture page's `webkit.messageHandlers.<name>`.
    static let captureMessageHandler = "spext"
}
