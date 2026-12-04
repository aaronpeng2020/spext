import SpextCore
import UIKit

/// Work package 4 in the keyboard: which modes can run here (the mode button's menu), text
/// translation (the candidate bar's translate button), and continuations (`AutocompleteController`).
/// The keyboard view controller only calls in.
@MainActor
final class KeyboardExtras {
    private unowned let controller: UIInputViewController
    private let model: KeyboardViewModel
    private(set) var autocomplete: AutocompleteController!
    private var autocompleteSettings = AutocompleteSettings()
    private var retriever: Retriever?
    private var translation: Task<Void, Never>?
    private var statusClear: Task<Void, Never>?

    init(controller: UIInputViewController, model: KeyboardViewModel) {
        self.controller = controller
        self.model = model
        autocomplete = AutocompleteController(environment: AutocompleteController.Environment(
            settings: { [weak self] in self?.autocompleteSettings ?? AutocompleteSettings() },
            blocked: { [weak self] in self?.autocompleteBlocked() ?? .off },
            before: { [weak self] in self?.proxy.documentContextBeforeInput },
            maker: { [weak self] in self?.continuationMaker() },
            insert: { [weak self] text in self?.proxy.insertText(text) },
            record: { text in
                let lexicon = SpextStores.shared.lexicon
                Task.detached(priority: .utility) { try? lexicon?.recordAccepted(text: text, app: "") }
            },
            show: { [weak self] text in
                if self?.model.continuation != text { self?.model.continuation = text }
            },
            splitWords: { [weak self] text in splitSuggestionWords(text: text, terms: self?.retrieverTerms ?? []) }
        ))
    }

    private var proxy: UITextDocumentProxy { controller.textDocumentProxy }
    private var retrieverTerms: [String] = []

    // MARK: - Showing and hiding

    func willAppear() {
        autocompleteSettings = SpextSettings().autocomplete
        refreshModes()
    }

    func willDisappear() {
        autocomplete.send(.reset)
        translation?.cancel()
        // The retriever holds recent history in memory: let it go with the keyboard.
        retriever = nil
    }

    // MARK: - Modes

    /// Whether a mode can run in this keyboard: translation needs an LLM and Full Access (the network).
    func unavailable(_ mode: SpextMode) -> String? {
        guard mode.isTranslation || mode.postProcess else { return nil }
        if !SpextSettings().llmConfigured { return mode.isTranslation ? "keyboard.mode.needsLLM" : nil }
        if !controller.hasFullAccess { return mode.isTranslation ? "keyboard.mode.needsFullAccess" : nil }
        return nil
    }

    func refreshModes() {
        let store = ModeStore()
        let active = store.active
        model.modeName = active.name
        model.modeCorrects = active.postProcess
        model.modeTranslates = active.isTranslation
        model.modes = store.modes.filter(\.enabled).map {
            KeyboardModeItem(id: $0.id, name: $0.name, translates: $0.isTranslation, unavailable: unavailable($0))
        }
        model.translateAvailable = SpextSettings().llmConfigured && controller.hasFullAccess
    }

    func toggleMode() {
        ModeStore().toggle { [weak self] in self?.unavailable($0) == nil }
        refreshModes()
    }

    func selectMode(_ id: String) {
        ModeStore().setActive(id)
        refreshModes()
    }

    // MARK: - Text translation

    func translate() {
        guard translation == nil else { return }
        autocomplete.send(.reset)
        let settings = SpextSettings()
        let secrets = KeychainSecretStore()
        let lexicon = settings.useLexicon ? SpextStores.shared.lexicon : nil
        let lexiconOK = KeyboardMemoryBudget.fitsLexicon(availableMB: ProcessMemory.availableMB(), dictionaryLoaded: lexicon?.isIndexLoaded() ?? false)
        let translator = TextTranslator(
            endpoint: LLMEndpoint(baseURL: settings.llmBaseURL, model: settings.llmModel, apiKey: secrets.read(KeychainSecretStore.llmAccount)),
            llm: LLMClient(http: URLSessionHTTPClient()),
            baseMs: settings.translationBaseMs,
            lexiconTerms: { text in lexiconOK ? ((try? lexicon?.latinTermsIn(text: text)) ?? []) : [] }
        )
        let host = ProxyHost(proxy: proxy)
        model.translating = true
        translation = Task { [weak self] in
            let outcome = await TextTranslationFlow().run(
                host: host,
                direction: { settings.textTranslationTarget(for: $0) },
                translate: { await translator.translate($0, target: $1) }
            )
            self?.finishTranslation(outcome)
        }
    }

    private func finishTranslation(_ outcome: TextTranslationFlow.Outcome) {
        translation = nil
        model.translating = false
        let message: String
        switch outcome {
        case .replaced(_, _, _, let verified):
            message = verified == false
                ? String(localized: "keyboard.translate.unverified", bundle: .spext)
                : String(localized: "keyboard.translate.done", bundle: .spext)
        case .copied:
            message = String(localized: "keyboard.translate.copied", bundle: .spext)
        case .skipped(let reason):
            message = String(localized: reason == "too_long" ? "keyboard.translate.tooLong" : "keyboard.translate.empty", bundle: .spext)
        case .failed(let reason):
            message = String(format: String(localized: "keyboard.translate.failed %@", bundle: .spext), reason)
        }
        showStatus(message)
    }

    func showStatus(_ text: String) {
        model.status = text
        statusClear?.cancel()
        statusClear = Task { [weak self] in
            try? await Task.sleep(for: .seconds(4))
            guard !Task.isCancelled else { return }
            self?.model.status = nil
        }
    }

    // MARK: - Continuations

    private func autocompleteBlocked() -> AutocompletePolicy.Blocked? {
        if model.stage.isBusy || model.translating { return .off }
        let traits = FieldTraits(
            secure: proxy.isSecureTextEntry ?? false,
            keyboardType: proxy.keyboardType ?? .default,
            contentType: proxy.textContentType ?? nil,
            fullAccess: controller.hasFullAccess
        )
        if let blocked = AutocompletePolicy.blocked(autocompleteSettings, llmConfigured: SpextSettings().llmConfigured, field: traits) {
            return blocked
        }
        let lexicon = SpextStores.shared.lexicon
        let loaded = lexicon?.isIndexLoaded() ?? false
        return KeyboardMemoryBudget.fitsLexicon(availableMB: ProcessMemory.availableMB(), dictionaryLoaded: loaded) ? nil : .memory
    }

    private func continuationMaker() -> ContinuationMaker? {
        let settings = autocompleteSettings
        let endpoint = settings.endpoint(settings: SpextSettings(), secrets: KeychainSecretStore())
        guard endpoint.isConfigured else { return nil }
        if retriever == nil, let history = SpextStores.shared.history {
            retriever = try? Retriever.fromStores(history: history, lexicon: SpextStores.shared.lexicon, limit: 200)
            retrieverTerms = (try? SpextStores.shared.lexicon?.listTerms().map(\.term)) ?? []
        }
        return ContinuationMaker(
            client: CompletionClient(http: URLSessionHTTPClient()),
            endpoint: endpoint,
            capability: settings.capability ?? .logprobs,
            retriever: retriever,
            threshold: autocompleteDefaultThreshold()
        )
    }

    func typed() { autocomplete.typed() }
    func deleted() { autocomplete.send(.deleted) }
    func dictated() { autocomplete.send(.dictated) }
    func reset() { autocomplete.send(.reset) }
    func acceptContinuation() { autocomplete.send(.acceptAll) }
    func acceptContinuationWord() { autocomplete.acceptWord() }
}

/// `UITextDocumentProxy` as text translation sees it.
@MainActor
final class ProxyHost: TextDocumentHost {
    let proxy: UITextDocumentProxy

    init(proxy: UITextDocumentProxy) {
        self.proxy = proxy
    }

    var selectedText: String? { proxy.selectedText }
    var textBeforeCursor: String? { proxy.documentContextBeforeInput }
    var documentID: UUID? { proxy.documentIdentifier }
    func deleteBackward() { proxy.deleteBackward() }
    func insert(_ text: String) { proxy.insertText(text) }
    func copy(_ text: String) { UIPasteboard.general.string = text }
}
