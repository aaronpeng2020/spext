// Derived from hex (https://github.com/anomalyco/hex, MIT, Copyright (c) 2026 Christopher Langton),
// ios/HEXWidgets/SpextDictationControl.swift @ d482f61. See ios/LICENSE-hex.
// SPEXT: renamed.
import AppIntents
import SwiftUI
import WidgetKit

@available(iOS 18.0, *)
struct SpextDictationControl: ControlWidget {
    static let kind = SpextIdentifiers.controlWidgetKind

    var body: some ControlWidgetConfiguration {
        StaticControlConfiguration(kind: Self.kind) {
            ControlWidgetButton(action: ToggleSpextControlIntent()) {
                Label("control.dictate", systemImage: "mic.fill")
                Text(verbatim: "SPEXT")
            }
        }
        .displayName("intent.dictate.title")
        .description("intent.dictate.description")
    }
}
