import Foundation

private final class SpextBundleToken {}

extension Bundle {
    /// The bundle that holds SPEXT's strings: the app or the extension this code runs in, and
    /// the unit-test bundle in tests (which compile this code rather than run the app).
    nonisolated static let spext = Bundle(for: SpextBundleToken.self)
}
