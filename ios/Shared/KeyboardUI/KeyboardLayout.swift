import Foundation

/// The basic English keyboard SPEXT ships so it types without Full Access (App Review 4.4.1):
/// letters, shift and caps lock, numbers, symbols, delete, space, return and the globe key.
/// Pure logic, so tests can type on it.
nonisolated enum KeyboardPage: Equatable, Sendable {
    case letters
    case numbers
    case symbols
}

nonisolated enum ShiftState: Equatable, Sendable {
    case off
    /// The next letter is a capital, then back to `off`.
    case once
    /// Every letter is a capital until shift is tapped again.
    case locked
}

nonisolated enum KeyboardKey: Hashable, Sendable {
    case character(String)
    case shift
    case delete
    /// Switches between letters and numbers (`123` / `ABC`).
    case pageToggle
    /// On the numbers and symbols pages: `#+=` / `123`.
    case symbolsToggle
    case globe
    case microphone
    case space
    case returnKey
}

nonisolated struct KeyboardLayoutState: Equatable, Sendable {
    var page: KeyboardPage = .letters
    var shift: ShiftState = .once
    /// When shift was last tapped, for a double tap to lock it.
    var lastShiftTap: TimeInterval?

    static let doubleTapWindow: TimeInterval = 0.35

    static let letterRows: [[String]] = [
        ["q", "w", "e", "r", "t", "y", "u", "i", "o", "p"],
        ["a", "s", "d", "f", "g", "h", "j", "k", "l"],
        ["z", "x", "c", "v", "b", "n", "m"],
    ]
    static let numberRows: [[String]] = [
        ["1", "2", "3", "4", "5", "6", "7", "8", "9", "0"],
        ["-", "/", ":", ";", "(", ")", "$", "&", "@", "\""],
        [".", ",", "?", "!", "'"],
    ]
    static let symbolRows: [[String]] = [
        ["[", "]", "{", "}", "#", "%", "^", "*", "+", "="],
        ["_", "\\", "|", "~", "<", ">", "€", "£", "¥", "•"],
        [".", ",", "?", "!", "'"],
    ]

    /// The character keys of the current page, row by row, cased for shift.
    var characterRows: [[String]] {
        switch page {
        case .letters:
            let upper = shift != .off
            return Self.letterRows.map { row in row.map { upper ? $0.uppercased() : $0 } }
        case .numbers:
            return Self.numberRows
        case .symbols:
            return Self.symbolRows
        }
    }

    /// What a key does: the text to insert (nil for none) and whether to delete a character.
    struct Effect: Equatable, Sendable {
        var insert: String?
        var deleteBackward = false
    }

    /// Applies a tap on `key` at `time` and says what goes into the field.
    mutating func tap(_ key: KeyboardKey, at time: TimeInterval) -> Effect {
        switch key {
        case .character(let text):
            let inserted = page == .letters && shift != .off ? text.uppercased() : text
            if shift == .once { shift = .off }
            return Effect(insert: inserted)
        case .shift:
            if page != .letters { return Effect() }
            if shift == .locked {
                shift = .off
            } else if let last = lastShiftTap, time - last < Self.doubleTapWindow {
                shift = .locked
            } else {
                shift = shift == .off ? .once : .off
            }
            lastShiftTap = time
            return Effect()
        case .delete:
            return Effect(deleteBackward: true)
        case .pageToggle:
            page = page == .letters ? .numbers : .letters
            if page == .letters { shift = .off }
            return Effect()
        case .symbolsToggle:
            page = page == .symbols ? .numbers : .symbols
            return Effect()
        case .space:
            // A space after a number or symbol goes back to letters, as the system keyboard does.
            if page != .letters { page = .letters }
            return Effect(insert: " ")
        case .returnKey:
            return Effect(insert: "\n")
        case .globe, .microphone:
            return Effect()
        }
    }

    /// Capitalizes the next letter at the start of a sentence (auto-capitalization), given
    /// the text before the cursor. Leaves caps lock alone.
    mutating func updateAutoShift(before context: String?, enabled: Bool) {
        guard shift != .locked, page == .letters else { return }
        guard enabled else {
            if shift == .once { shift = .off }
            return
        }
        shift = Self.startsSentence(after: context) ? .once : .off
    }

    static func startsSentence(after context: String?) -> Bool {
        guard let context else { return true }
        let trimmed = context.trimmingCharacters(in: .whitespaces)
        if trimmed.isEmpty { return true }
        if context.hasSuffix("\n") { return true }
        guard context.last == " ", let last = trimmed.last else { return false }
        return ".!?。！？".contains(last)
    }
}
