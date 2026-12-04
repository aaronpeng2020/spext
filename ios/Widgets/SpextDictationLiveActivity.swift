// Derived from hex (https://github.com/anomalyco/hex, MIT, Copyright (c) 2026 Christopher Langton),
// ios/HEXWidgets/SpextDictationLiveActivity.swift @ d482f61. See ios/LICENSE-hex.
// SPEXT: renamed; hex's Dot Scope badge and theme replaced by a plain waveform glyph and system colors.
import ActivityKit
import AppIntents
import SwiftUI
import WidgetKit

struct SpextDictationLiveActivity: Widget {
    var body: some WidgetConfiguration {
        ActivityConfiguration(for: SpextDictationActivityAttributes.self) { context in
            LockScreenBanner(state: context.state, isStale: context.isStale)
                .activityBackgroundTint(Color(red: 0.07, green: 0.08, blue: 0.10))
                .activitySystemActionForegroundColor(.white)
        } dynamicIsland: { context in
            let isRecording = !context.isStale && context.state.stage == .recording
            let isCooling = !context.isStale && context.state.stage == .transcribing
            return DynamicIsland {
                DynamicIslandExpandedRegion(.bottom) {
                    LockScreenBanner(state: context.state, isStale: context.isStale)
                }
            } compactLeading: {
                StageGlyph(cooling: isCooling)
                    .padding(.leading, 2)
            } compactTrailing: {
                if isRecording {
                    Text(timerInterval: context.state.startedAt...Date.distantFuture, countsDown: false)
                        .font(.system(size: 13, weight: .semibold))
                        .monospacedDigit()
                        .foregroundStyle(.white)
                        .frame(maxWidth: 44, alignment: .trailing)
                        .padding(.trailing, 3)
                } else {
                    Image(systemName: isCooling ? "ellipsis" : "checkmark")
                        .font(.system(size: 12, weight: .semibold))
                        .foregroundStyle(isCooling ? Color.blue : Color.white)
                        .padding(.trailing, 4)
                }
            } minimal: {
                StageGlyph(cooling: isCooling)
            }
            .keylineTint(isRecording ? Color.red : Color.blue)
        }
    }
}

/// A waveform while recording, an ellipsis while transcribing.
private struct StageGlyph: View {
    let cooling: Bool

    var body: some View {
        Image(systemName: cooling ? "ellipsis.circle" : "waveform")
            .font(.system(size: 13, weight: .semibold))
            .foregroundStyle(cooling ? Color.blue : Color.red)
    }
}

private struct LockScreenBanner: View {
    let state: SpextDictationActivityAttributes.ContentState
    let isStale: Bool

    private var activeStage: SpextDictationActivityAttributes.Stage {
        isStale ? .copied : state.stage
    }

    var body: some View {
        HStack(spacing: 12) {
            if activeStage == .copied {
                Image(systemName: "checkmark")
                    .font(.system(size: 13, weight: .bold))
                    .foregroundStyle(.green)
                    .frame(width: 28, height: 28)
                    .background(.white.opacity(0.12), in: Circle())
                Text("activity.copied.short")
                    .font(.system(size: 14, weight: .semibold))
                    .foregroundStyle(.white)
            } else {
                StageGlyph(cooling: activeStage == .transcribing)
                Text(state.subtitle)
                    .font(.system(size: 13, weight: .semibold))
                    .foregroundStyle(.white.opacity(0.7))
                if activeStage == .recording {
                    Text(timerInterval: state.startedAt...Date.distantFuture, countsDown: false)
                        .font(.system(size: 13, weight: .semibold))
                        .monospacedDigit()
                        .foregroundStyle(.white.opacity(0.7))
                }
            }

            Spacer(minLength: 8)

            if activeStage == .recording {
                HStack(spacing: 6) {
                    Button(intent: CancelSpextDictationIntent()) {
                        Image(systemName: "xmark")
                            .font(.system(size: 12, weight: .semibold))
                            .foregroundStyle(.white.opacity(0.7))
                            .frame(width: 34, height: 34)
                            .background(.white.opacity(0.12), in: Circle())
                    }
                    .buttonStyle(.plain)
                    .accessibilityLabel(Text("common.cancel"))

                    Button(intent: StopSpextDictationIntent()) {
                        Text("common.done")
                            .font(.system(size: 13, weight: .semibold))
                            .foregroundStyle(.black)
                            .padding(.horizontal, 14)
                            .frame(height: 34)
                            .background(.white, in: Capsule())
                    }
                    .buttonStyle(.plain)
                    .accessibilityLabel(Text("intent.finish.title"))
                }
            }
        }
        .padding(.horizontal, 16)
        .padding(.vertical, 12)
    }
}
