import SwiftUI
import UIKit

/// SPEXT's keyboard: a candidate bar (dictation status, a dictation to paste, and the slot
/// for suggestions) over a basic English layout with a microphone key. While dictating, the
/// keys give way to the recording panel (waveform, ✕ and Done).
struct KeyboardView: View {
    @Bindable var model: KeyboardViewModel

    static let candidateBarHeight: CGFloat = 40
    static let rowHeight: CGFloat = 46
    static let rowSpacing: CGFloat = 10
    static var totalHeight: CGFloat { candidateBarHeight + 4 * rowHeight + 3 * rowSpacing + 14 }

    var body: some View {
        VStack(spacing: 0) {
            CandidateBar(model: model)
                .frame(height: Self.candidateBarHeight)
            Group {
                if model.stage.isBusy {
                    RecordingPanel(model: model)
                } else {
                    KeyRows(model: model)
                }
            }
            .frame(height: 4 * Self.rowHeight + 3 * Self.rowSpacing + 14)
        }
        .frame(maxWidth: .infinity)
        .background(KeyboardColors.background)
    }
}

enum KeyboardColors {
    static let background = Color(uiColor: UIColor { $0.userInterfaceStyle == .dark
        ? UIColor(white: 0.17, alpha: 1) : UIColor(red: 0.82, green: 0.83, blue: 0.86, alpha: 1) })
    static let letterKey = Color(uiColor: UIColor { $0.userInterfaceStyle == .dark
        ? UIColor(white: 0.42, alpha: 1) : .white })
    static let functionKey = Color(uiColor: UIColor { $0.userInterfaceStyle == .dark
        ? UIColor(white: 0.27, alpha: 1) : UIColor(red: 0.67, green: 0.69, blue: 0.73, alpha: 1) })
    static let accent = Color(red: 0.13, green: 0.45, blue: 0.95)
    static let recording = Color(red: 0.93, green: 0.26, blue: 0.24)
}

// MARK: - Candidate bar

private struct CandidateBar: View {
    @Bindable var model: KeyboardViewModel

    var body: some View {
        HStack(spacing: 8) {
            if !model.modeName.isEmpty, !model.stage.isBusy {
                Button(action: model.onToggleMode) {
                    Label(model.modeName, systemImage: model.modeTranslates ? "globe" : model.modeCorrects ? "text.badge.checkmark" : "waveform")
                        .labelStyle(.titleAndIcon)
                        .lineLimit(1)
                }
                .font(.footnote.weight(.medium))
                .buttonStyle(.bordered)
                .controlSize(.small)
                .accessibilityIdentifier("keyboard.mode")
                .contextMenu {
                    ForEach(model.modes) { item in
                        Button {
                            model.onSelectMode(item.id)
                        } label: {
                            if let why = item.unavailable {
                                Label("\(item.name) — \(String(localized: String.LocalizationValue(why), bundle: .spext))", systemImage: "nosign")
                            } else {
                                Label(item.name, systemImage: item.translates ? "globe" : "checkmark.circle")
                            }
                        }
                        .disabled(item.unavailable != nil)
                    }
                }
            }
            if model.translateAvailable, !model.stage.isBusy {
                Button(action: model.onTranslate) {
                    if model.translating {
                        ProgressView().controlSize(.small)
                    } else {
                        Image(systemName: "character.bubble")
                    }
                }
                .font(.footnote.weight(.medium))
                .buttonStyle(.bordered)
                .controlSize(.small)
                .disabled(model.translating)
                .accessibilityLabel(Text(String(localized: "keyboard.translate", bundle: .spext)))
                .accessibilityIdentifier("keyboard.translate")
            }
            if let notice = model.notice {
                Text(notice.text)
                    .font(.footnote)
                    .foregroundStyle(.secondary)
                    .lineLimit(2)
                    .minimumScaleFactor(0.8)
                    .accessibilityIdentifier("keyboard.notice")
                Spacer(minLength: 4)
                if notice.opensApp {
                    Button(String(localized: "keyboard.openApp", bundle: .spext)) { model.onOpenApp() }
                        .font(.footnote.weight(.semibold))
                        .buttonStyle(.borderedProminent)
                        .controlSize(.small)
                }
            } else if case .failed(let message) = model.stage {
                Label(message, systemImage: "exclamationmark.triangle")
                    .font(.footnote)
                    .foregroundStyle(.secondary)
                    .lineLimit(2)
                Spacer()
            } else if let status = model.status {
                Text(status)
                    .font(.footnote)
                    .foregroundStyle(.secondary)
                    .lineLimit(2)
                    .minimumScaleFactor(0.8)
                    .accessibilityIdentifier("keyboard.status")
                Spacer()
            } else if model.undoAvailable {
                Button(action: model.onUndoCorrection) {
                    Label(String(localized: model.undoRestoresOriginal ? "keyboard.undoTranslation" : "keyboard.undoCorrection", bundle: .spext),
                          systemImage: "arrow.uturn.backward")
                        .lineLimit(1)
                }
                .font(.footnote)
                .accessibilityIdentifier("keyboard.undoCorrection")
                Spacer()
            } else if let offered = model.offeredDictation {
                Button {
                    model.onPasteOffered()
                } label: {
                    Label(String(format: String(localized: "keyboard.pasteDictation %@", bundle: .spext), offered), systemImage: "doc.on.clipboard")
                        .lineLimit(1)
                }
                .font(.footnote)
                .accessibilityIdentifier("keyboard.pasteOffered")
                Spacer()
            } else if let continuation = model.continuation {
                Text(continuation)
                    .font(.callout)
                    .foregroundStyle(.secondary)
                    .lineLimit(1)
                    .truncationMode(.tail)
                    .frame(maxWidth: .infinity, alignment: .leading)
                    .contentShape(Rectangle())
                    .onTapGesture(perform: model.onAcceptContinuation)
                    .onLongPressGesture(minimumDuration: 0.35, perform: model.onAcceptContinuationWord)
                    .accessibilityAddTraits(.isButton)
                    .accessibilityHint(Text(String(localized: "keyboard.continuation.hint", bundle: .spext)))
                    .accessibilityIdentifier("keyboard.continuation")
            } else if !model.suggestions.isEmpty {
                ForEach(model.suggestions, id: \.self) { word in
                    Button(word) { model.onInsert(word) }
                        .frame(maxWidth: .infinity)
                }
            } else {
                Spacer()
            }
        }
        .padding(.horizontal, 10)
    }
}

// MARK: - Keys

private struct KeyRows: View {
    @Bindable var model: KeyboardViewModel

    var body: some View {
        let rows = model.layout.characterRows
        VStack(spacing: KeyboardView.rowSpacing) {
            characterRow(rows[0])
            characterRow(rows[1])
                .padding(.horizontal, model.layout.page == .letters ? 18 : 0)
            HStack(spacing: 6) {
                if model.layout.page == .letters {
                    FunctionKey(symbol: shiftSymbol, label: "keyboard.shift", width: 44,
                                highlighted: model.layout.shift != .off) { model.tap(.shift) }
                } else {
                    FunctionKey(text: model.layout.page == .symbols ? "123" : "#+=", label: "keyboard.symbols", width: 44) {
                        model.tap(.symbolsToggle)
                    }
                }
                Spacer(minLength: 4)
                ForEach(Array(rows[2].enumerated()), id: \.offset) { _, key in
                    CharacterKey(text: key) { model.tap(.character(key)) }
                }
                Spacer(minLength: 4)
                RepeatingKey(symbol: "delete.left", label: "keyboard.delete", width: 44) { model.tap(.delete) }
            }
            HStack(spacing: 6) {
                FunctionKey(text: model.layout.page == .letters ? "123" : "ABC", label: "keyboard.pageToggle", width: 44) {
                    model.tap(.pageToggle)
                }
                if model.needsGlobeKey {
                    FunctionKey(symbol: "globe", label: "keyboard.globe", width: 40) { model.tap(.globe) }
                }
                MicrophoneKey(model: model)
                CharacterKey(text: String(localized: "keyboard.space", bundle: .spext), font: .system(size: 15), action: { model.tap(.space) })
                    .accessibilityIdentifier("keyboard.space")
                FunctionKey(text: model.returnKeyTitle, label: "keyboard.return", width: 80) { model.tap(.returnKey) }
            }
        }
        .padding(.horizontal, 4)
        .padding(.vertical, 7)
    }

    private var shiftSymbol: String {
        switch model.layout.shift {
        case .off: "shift"
        case .once: "shift.fill"
        case .locked: "capslock.fill"
        }
    }

    private func characterRow(_ keys: [String]) -> some View {
        HStack(spacing: 6) {
            ForEach(Array(keys.enumerated()), id: \.offset) { _, key in
                CharacterKey(text: key) { model.tap(.character(key)) }
            }
        }
    }
}

private struct KeyFace: View {
    let fill: Color
    var pressed = false

    var body: some View {
        RoundedRectangle(cornerRadius: 6, style: .continuous)
            .fill(pressed ? KeyboardColors.functionKey : fill)
            .shadow(color: .black.opacity(0.3), radius: 0, x: 0, y: 1)
    }
}

/// A key that acts as the finger lands, as the system keyboard does.
private struct PressableKey<Label: View>: View {
    let fill: Color
    let action: () -> Void
    var onRelease: () -> Void = {}
    @ViewBuilder let label: () -> Label
    @State private var pressed = false

    var body: some View {
        ZStack {
            KeyFace(fill: fill, pressed: pressed)
            label()
        }
        .contentShape(Rectangle())
        .gesture(
            DragGesture(minimumDistance: 0)
                .onChanged { _ in
                    guard !pressed else { return }
                    pressed = true
                    action()
                }
                .onEnded { _ in
                    pressed = false
                    onRelease()
                }
        )
    }
}

private struct CharacterKey: View {
    let text: String
    var font: Font = .system(size: 22)
    let action: () -> Void

    var body: some View {
        PressableKey(fill: KeyboardColors.letterKey, action: action) {
            Text(text)
                .font(font)
                .foregroundStyle(.primary)
        }
        .frame(maxWidth: .infinity)
        .frame(height: KeyboardView.rowHeight)
        .accessibilityElement()
        .accessibilityLabel(Text(text))
        .accessibilityAddTraits(.isKeyboardKey)
        .accessibilityIdentifier("key.\(text)")
        .accessibilityAction { action() }
    }
}

private struct FunctionKey: View {
    var text: String?
    var symbol: String?
    let label: LocalizedStringKey
    let width: CGFloat
    var highlighted = false
    let action: () -> Void

    init(text: String? = nil, symbol: String? = nil, label: LocalizedStringKey, width: CGFloat, highlighted: Bool = false, action: @escaping () -> Void) {
        self.text = text
        self.symbol = symbol
        self.label = label
        self.width = width
        self.highlighted = highlighted
        self.action = action
    }

    var body: some View {
        PressableKey(fill: highlighted ? KeyboardColors.letterKey : KeyboardColors.functionKey, action: action) {
            if let symbol {
                Image(systemName: symbol).font(.system(size: 17, weight: .medium))
            } else if let text {
                Text(text).font(.system(size: 15))
            }
        }
        .foregroundStyle(.primary)
        .frame(width: width, height: KeyboardView.rowHeight)
        .accessibilityElement()
        .accessibilityLabel(Text(label))
        .accessibilityAddTraits(.isKeyboardKey)
        .accessibilityAction { action() }
    }
}

/// Delete: one character as the finger lands, then repeating while held.
private struct RepeatingKey: View {
    let symbol: String
    let label: LocalizedStringKey
    let width: CGFloat
    let action: () -> Void
    @State private var timer: Timer?

    var body: some View {
        PressableKey(fill: KeyboardColors.functionKey, action: {
            action()
            let start = Timer(timeInterval: 0.45, repeats: false) { _ in
                MainActor.assumeIsolated {
                    timer = Timer.scheduledTimer(withTimeInterval: 0.09, repeats: true) { _ in
                        MainActor.assumeIsolated { action() }
                    }
                }
            }
            RunLoop.main.add(start, forMode: .common)
            timer = start
        }, onRelease: {
            timer?.invalidate()
            timer = nil
        }) {
            Image(systemName: symbol).font(.system(size: 17, weight: .medium))
        }
        .foregroundStyle(.primary)
        .frame(width: width, height: KeyboardView.rowHeight)
        .accessibilityElement()
        .accessibilityLabel(Text(label))
        .accessibilityAddTraits(.isKeyboardKey)
        .accessibilityIdentifier("key.delete")
        .accessibilityAction { action() }
    }
}

/// The microphone key: tap to dictate. It tells the host as the finger lands so in-keyboard
/// dictation can open the microphone before the tap ends (hex's touch-down start).
private struct MicrophoneKey: View {
    @Bindable var model: KeyboardViewModel

    var body: some View {
        PressableKey(fill: KeyboardColors.accent, action: { model.onMicrophoneTouchDown() }, onRelease: { model.tap(.microphone) }) {
            Image(systemName: "mic.fill")
                .font(.system(size: 17, weight: .semibold))
                .foregroundStyle(.white)
        }
        .frame(width: 48, height: KeyboardView.rowHeight)
        .accessibilityElement()
        .accessibilityLabel(Text("keyboard.microphone"))
        .accessibilityAddTraits(.isButton)
        .accessibilityIdentifier("key.microphone")
        .accessibilityAction { model.tap(.microphone) }
    }
}

// MARK: - Recording panel

private struct RecordingPanel: View {
    @Bindable var model: KeyboardViewModel

    var body: some View {
        VStack(spacing: 14) {
            Spacer(minLength: 0)
            switch model.stage {
            case .starting:
                ProgressView()
                Text("keyboard.stage.starting").font(.subheadline).foregroundStyle(.secondary)
            case .recording(let startedAt):
                Waveform(loudnessDB: model.loudnessDB)
                    .frame(height: 56)
                    .padding(.horizontal, 24)
                TimelineView(.periodic(from: .now, by: 1)) { context in
                    let elapsed = max(0, Int(context.date.timeIntervalSince1970 - startedAt))
                    Text(String(format: "%d:%02d", elapsed / 60, elapsed % 60))
                        .font(.subheadline.monospacedDigit())
                        .foregroundStyle(.secondary)
                }
            case .transcribing:
                ProgressView()
                Text("keyboard.stage.transcribing").font(.subheadline).foregroundStyle(.secondary)
            case .idle, .failed:
                EmptyView()
            }
            Spacer(minLength: 0)
            HStack {
                Button {
                    model.onCancelDictation()
                } label: {
                    Image(systemName: "xmark")
                        .font(.system(size: 17, weight: .semibold))
                        .frame(width: 48, height: 44)
                        .background(KeyboardColors.functionKey, in: Circle())
                }
                .accessibilityLabel(Text("common.cancel"))
                .accessibilityIdentifier("keyboard.cancelDictation")
                Spacer()
                if case .recording = model.stage {
                    Button {
                        model.onFinishDictation()
                    } label: {
                        Text("common.done")
                            .font(.system(size: 16, weight: .semibold))
                            .foregroundStyle(.white)
                            .padding(.horizontal, 28)
                            .frame(height: 44)
                            .background(KeyboardColors.recording, in: Capsule())
                    }
                    .accessibilityIdentifier("keyboard.finishDictation")
                }
            }
            .foregroundStyle(.primary)
            .padding(.horizontal, 16)
            .padding(.bottom, 10)
        }
    }
}

/// Bars that follow the loudness: the newest on the right, older ones moving left.
struct Waveform: View {
    let loudnessDB: Float
    @State private var levels: [CGFloat] = Array(repeating: 0.05, count: 32)

    var body: some View {
        GeometryReader { geometry in
            let count = levels.count
            let spacing: CGFloat = 3
            let width = max(1, (geometry.size.width - spacing * CGFloat(count - 1)) / CGFloat(count))
            HStack(alignment: .center, spacing: spacing) {
                ForEach(0..<count, id: \.self) { index in
                    Capsule()
                        .fill(KeyboardColors.recording.opacity(0.35 + 0.65 * levels[index]))
                        .frame(width: width, height: max(4, geometry.size.height * levels[index]))
                }
            }
            .frame(maxWidth: .infinity, maxHeight: .infinity)
        }
        .onChange(of: loudnessDB, initial: true) { _, db in
            // -50 dB and below reads as silence; 0 dB fills the bar.
            let level = CGFloat(max(0.05, min(1, (db + 50) / 50)))
            levels.removeFirst()
            levels.append(level)
        }
        .accessibilityHidden(true)
    }
}
