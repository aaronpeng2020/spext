import Foundation
import SpextCore

/// Runs `AutocompleteMachine` in the keyboard: the pause timer, the request (cancelled when
/// anything new comes), the rate limits, and inserting what's accepted. The text before the
/// cursor lives only in this request's memory: nothing of it is stored or logged; only
/// accepted continuations are kept (`record`).
@MainActor
final class AutocompleteController {
    struct Environment {
        var settings: () -> AutocompleteSettings
        /// Whether continuations may run in this field now (privacy, Full Access, memory);
        /// nil when they may.
        var blocked: () -> AutocompletePolicy.Blocked?
        var before: () -> String?
        var maker: () -> ContinuationMaker?
        var insert: (String) -> Void
        var record: (String) -> Void
        var show: (String?) -> Void
        var splitWords: (String) -> [String]
        var now: () -> TimeInterval = { Date().timeIntervalSince1970 }
        var defaults: UserDefaults? = UserDefaults(suiteName: SpextIdentifiers.appGroup)
    }

    private(set) var machine = AutocompleteMachine()
    private let env: Environment
    private var timer: Task<Void, Never>?
    private var request: Task<Void, Never>?
    /// Why the last continuation wasn't shown (diagnostics in the app's settings).
    private(set) var lastHidden: String?

    init(environment: Environment) {
        self.env = environment
    }

    func send(_ event: AutocompleteMachine.Event) {
        var event = event
        if env.blocked() != nil, event != .reset {
            event = .reset
        }
        let effects = machine.handle(event)
        env.show(machine.shown)
        for effect in effects { run(effect) }
    }

    func typed() {
        let before = env.before() ?? ""
        send(.typed(triggers: AutocompletePolicy.typingTriggers(before: before)))
    }

    func acceptWord() {
        guard let shown = machine.shown else { return }
        send(.acceptWord(words: env.splitWords(shown)))
    }

    private func run(_ effect: AutocompleteMachine.Effect) {
        switch effect {
        case .wait(let g, _):
            timer?.cancel()
            let pause = Double(max(100, env.settings().pauseMs)) / 1000
            timer = Task { [weak self] in
                try? await Task.sleep(for: .seconds(pause))
                guard !Task.isCancelled else { return }
                self?.send(.pauseElapsed(generation: g))
            }
        case .request(let g, _):
            startRequest(generation: g)
        case .cancelRequest:
            request?.cancel()
            request = nil
        case .insert(let text):
            env.insert(text)
        case .recordAccepted(let text):
            env.record(text)
        }
    }

    private func startRequest(generation g: Int) {
        let settings = env.settings()
        var limiter = AutocompleteRateLimiter.load(env.defaults)
        // `recent` is per process: keep this controller's own.
        limiter.recent = recent
        let now = env.now()
        if let refusal = limiter.check(now: now, settings: settings) {
            lastHidden = "rate_\(refusal)"
            send(.result(generation: g, text: nil))
            return
        }
        guard let before = env.before(), !before.isEmpty, let maker = env.maker() else {
            send(.result(generation: g, text: nil))
            return
        }
        limiter.record(now: now)
        limiter.save(env.defaults)
        recent = limiter.recent
        request?.cancel()
        request = Task { [weak self] in
            let made = try? await maker.make(before: before)
            guard !Task.isCancelled else { return }
            self?.lastHidden = made?.hidden ?? (made == nil ? "failed" : nil)
            self?.send(.result(generation: g, text: made?.hidden == nil ? made?.text : nil))
        }
    }

    private var recent: [TimeInterval] = []
}
