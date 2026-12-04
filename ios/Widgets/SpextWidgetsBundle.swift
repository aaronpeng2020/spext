// Derived from hex (https://github.com/anomalyco/hex, MIT, Copyright (c) 2026 Christopher Langton),
// ios/HEXWidgets/SpextWidgetsBundle.swift @ d482f61. See ios/LICENSE-hex.
// SPEXT: renamed.
import SwiftUI
import WidgetKit

@main
struct SpextWidgetsBundle: WidgetBundle {
    var body: some Widget {
        SpextDictationLiveActivity()
        if #available(iOS 18.0, *) {
            SpextDictationControl()
        }
    }
}
