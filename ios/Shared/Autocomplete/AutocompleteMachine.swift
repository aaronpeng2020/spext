import Foundation

/// The candidate bar's continuation, as a value: what shows, and what to do next. The
/// keyboard feeds it events and carries out the effects (`AutocompleteController`).
///
/// idle → waiting (a pause after a key, or after a dictation) → requesting → showing → idle.
/// Any key, delete, a new field, the keyboard hiding or a dictation starting drops what's
/// waiting, in flight or shown.
nonisolated struct AutocompleteMachine: Equatable, Sendable {
    enum Origin: Equatable, Sendable { case typing, dictation }

    enum State: Equatable, Sendable {
        case idle
        case waiting(generation: Int, origin: Origin)
        case requesting(generation: Int)
        case showing(generation: Int, text: String)
    }

    enum Event: Equatable, Sendable {
        /// A key went in; `triggers`: the text before the cursor asks for a continuation.
        case typed(triggers: Bool)
        case deleted
        /// A dictation was inserted.
        case dictated
        case pauseElapsed(generation: Int)
        case result(generation: Int, text: String?)
        case acceptAll
        /// Long press: the first word; `words` is the shown text split in words.
        case acceptWord(words: [String])
        /// A new field, the keyboard hiding, a dictation starting, the feature turning off.
        case reset
    }

    enum Effect: Equatable, Sendable {
        case wait(generation: Int, origin: Origin)
        case request(generation: Int, origin: Origin)
        case cancelRequest
        case insert(String)
        /// Keep the accepted text (`lexicon.recordAccepted`).
        case recordAccepted(String)
    }

    private(set) var state: State = .idle
    private var generation = 0

    var shown: String? {
        if case .showing(_, let text) = state { return text }
        return nil
    }

    mutating func handle(_ event: Event) -> [Effect] {
        var effects: [Effect] = []
        let wasRequesting: Bool = { if case .requesting = state { return true } else { return false } }()
        func drop() {
            if wasRequesting { effects.append(.cancelRequest) }
            state = .idle
        }
        switch event {
        case .typed(let triggers):
            drop()
            if triggers { schedule(.typing, &effects) }
        case .dictated:
            drop()
            schedule(.dictation, &effects)
        case .deleted, .reset:
            drop()
        case .pauseElapsed(let g):
            if case .waiting(g, let origin) = state {
                state = .requesting(generation: g)
                effects.append(.request(generation: g, origin: origin))
            }
        case .result(let g, let text):
            if case .requesting(g) = state {
                if let text, !text.trimmingCharacters(in: .whitespaces).isEmpty {
                    state = .showing(generation: g, text: text)
                } else {
                    state = .idle
                }
            }
        case .acceptAll:
            if case .showing(_, let text) = state {
                effects += [.insert(text), .recordAccepted(text)]
                state = .idle
            }
        case .acceptWord(let words):
            if case .showing(let g, let text) = state, let first = words.first(where: { !$0.isEmpty }), text.hasPrefix(first) {
                // Spaces that follow a word go with it, so the next word starts clean.
                var taken = first
                var rest = text.dropFirst(first.count)
                while let c = rest.first, c == " " {
                    taken.append(c)
                    rest = rest.dropFirst()
                }
                effects += [.insert(taken), .recordAccepted(taken)]
                state = rest.trimmingCharacters(in: .whitespaces).isEmpty ? .idle : .showing(generation: g, text: String(rest))
            }
        }
        return effects
    }

    private mutating func schedule(_ origin: Origin, _ effects: inout [Effect]) {
        generation += 1
        state = .waiting(generation: generation, origin: origin)
        effects.append(.wait(generation: generation, origin: origin))
    }
}
