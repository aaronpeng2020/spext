import Foundation
import SwiftUI

private final class SpextBundleToken {}

extension Bundle {
    /// The bundle that holds SPEXT's strings: the app or the extension this code runs in, and
    /// the unit-test bundle in tests (which compile this code rather than run the app).
    nonisolated static let spext = Bundle(for: SpextBundleToken.self)
}

extension LocalizedStringKey {
    /// A key put together at run time (`"history.version.\(kind)"`): an interpolated literal
    /// passed to `LocalizedStringKey` itself becomes a format key (`history.version.%@`) and is
    /// never found.
    static func dynamic(_ key: String) -> LocalizedStringKey { LocalizedStringKey(key) }
}
