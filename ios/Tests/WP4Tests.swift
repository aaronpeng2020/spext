import SpextCore
import UIKit
import XCTest

// Work package 4: the Sync page's logic, mode documents, voice and text translation, history
// editing and learning, and continuations. Sync against a real server is in InteropTests.

private func temporaryDirectory() throws -> URL {
    let url = FileManager.default.temporaryDirectory.appendingPathComponent("spext-wp4-\(UUID().uuidString)")
    try FileManager.default.createDirectory(at: url, withIntermediateDirectories: true)
    return url
}

private func strings(_ language: String) throws -> [String: String] {
    let bundle = Bundle(for: SyncLogicTests.self)
    let url = try XCTUnwrap(bundle.url(forResource: "Localizable", withExtension: "strings", subdirectory: nil, localization: language))
    return try XCTUnwrap(NSDictionary(contentsOf: url) as? [String: String])
}

// MARK: - Sync page

final class SyncLogicTests: XCTestCase {
    func testServerAddresses() {
        XCTAssertNil(SyncLogic.addressProblem("https://sync.example.com", allowInsecure: false))
        XCTAssertEqual(SyncLogic.addressProblem("  ", allowInsecure: false), .empty)
        XCTAssertEqual(SyncLogic.addressProblem("ftp://x.example", allowInsecure: false), .scheme)
        XCTAssertEqual(SyncLogic.addressProblem("sync.example.com", allowInsecure: false), .scheme)
        XCTAssertEqual(SyncLogic.addressProblem("http://192.168.1.5:8787", allowInsecure: false), .insecure)
        XCTAssertNil(SyncLogic.addressProblem("http://192.168.1.5:8787", allowInsecure: true))
        XCTAssertNil(SyncLogic.addressProblem("http://127.0.0.1:8787", allowInsecure: false))
        XCTAssertNil(SyncLogic.addressProblem("http://localhost:8787", allowInsecure: false))
        XCTAssertNil(SyncLogic.addressProblem("http://[::1]:8787", allowInsecure: false))
        XCTAssertNil(SyncLogic.addressProblem("http://127.9.8.7", allowInsecure: false))
        // Not loopback, whatever it starts with.
        XCTAssertEqual(SyncLogic.addressProblem("http://127.0.0.1.evil.com", allowInsecure: false), .insecure)
        XCTAssertEqual(SyncLogic.addressProblem("http://127.0.0.256", allowInsecure: false), .insecure)
    }

    func testWhatWasPasted() {
        XCTAssertEqual(SyncLogic.pastedKind(" spext://sync/join?s=https%3A%2F%2Fx&k=SPEXT1-AAAA "), .link)
        XCTAssertEqual(SyncLogic.pastedKind("spext1-abcd"), .code)
        XCTAssertEqual(SyncLogic.pastedKind("hello"), .unknown)
    }

    func testPreviewWarnings() {
        let fresh = JoinPreview(server: "http://192.168.1.5", host: "192.168.1.5", secure: false, sameSpace: false, localRecords: 3)
        XCTAssertEqual(SyncLogic.previewWarnings(fresh), ["sync.join.insecure", "sync.join.willUpload"])
        let again = JoinPreview(server: "https://x", host: "x", secure: true, sameSpace: true, localRecords: 3)
        XCTAssertEqual(SyncLogic.previewWarnings(again), ["sync.join.sameSpace"])
        let empty = JoinPreview(server: "https://x", host: "x", secure: true, sameSpace: false, localRecords: 0)
        XCTAssertEqual(SyncLogic.previewWarnings(empty), [])
    }

    func testClockSkew() {
        XCTAssertFalse(SyncLogic.clockSkewWarning(4 * 60 * 1000))
        XCTAssertTrue(SyncLogic.clockSkewWarning(-6 * 60 * 1000))
    }

    /// No join without a preview: confirm does nothing until one is shown.
    func testJoinNeedsAPreviewFirst() {
        let p = JoinPreview(server: "https://x", host: "x", secure: true, sameSpace: false, localRecords: 2)
        var flow = JoinFlow.input
        XCTAssertEqual(flow.reduce(.confirm), .input)
        flow = flow.reduce(.submit)
        XCTAssertEqual(flow, .previewing)
        XCTAssertEqual(flow.reduce(.confirm), .previewing)
        flow = flow.reduce(.previewed(p))
        XCTAssertTrue(flow.canConfirm)
        XCTAssertTrue(flow.uploadExisting, "uploading what's here is the default")
        flow = flow.reduce(.toggleUpload(false))
        XCTAssertFalse(flow.uploadExisting)
        flow = flow.reduce(.confirm)
        XCTAssertEqual(flow, .joining(p))
        XCTAssertEqual(flow.reduce(.cancel), .joining(p), "a join under way can't be cancelled halfway")
        XCTAssertEqual(flow.reduce(.joined), .done)
        let failed = JoinFlow.previewing.reduce(.failed(SyncUIError(code: "bad_link")))
        XCTAssertEqual(failed, .error(SyncUIError(code: "bad_link")))
        XCTAssertEqual(failed.reduce(.back), .input)
        XCTAssertEqual(JoinFlow.preview(p, uploadExisting: true).reduce(.cancel), .input)
    }

    func testEngineErrorsAsThePageShowsThem() {
        XCTAssertEqual(SyncLogic.view(SyncError.Network(message: "x")).code, "network")
        XCTAssertTrue(SyncLogic.view(SyncError.Network(message: "x")).transient)
        let limited = SyncLogic.view(SyncError.Server(status: 429, code: "rate", message: "", transient: true, retryAfterSecs: 30))
        XCTAssertEqual(limited.code, "rate_limited")
        XCTAssertEqual(limited.retryAfter, 30)
        XCTAssertEqual(SyncLogic.view(SyncError.Server(status: 503, code: "", message: "", transient: true, retryAfterSecs: nil)).code, "server_error")
        XCTAssertEqual(SyncLogic.view(SyncError.Server(status: 400, code: "", message: "", transient: false, retryAfterSecs: nil)).code, "server_refused")
        XCTAssertEqual(SyncLogic.view(SyncError.ProtocolUnsupported(serverVersions: [9])).code, "protocol")
        XCTAssertEqual(SyncLogic.view(SyncError.Revoked).code, "revoked")
        XCTAssertFalse(SyncLogic.view(SyncError.Revoked).transient)
        XCTAssertEqual(SyncLogic.view(SyncError.InvalidKey(message: ""), pasted: "spext://sync/join?x").code, "bad_link")
        XCTAssertEqual(SyncLogic.view(SyncError.InvalidKey(message: ""), pasted: "SPEXT1-x").code, "bad_code")
    }

    func testStatusLine() {
        XCTAssertEqual(SyncPhase.off.statusKey, "sync.status.off")
        XCTAssertEqual(SyncPhase.idle(lastSyncMs: nil).statusKey, "sync.status.notYet")
        XCTAssertEqual(SyncPhase.stopped(SyncUIError(code: "revoked")).statusKey, "sync.status.stopped")
        XCTAssertFalse(SyncPhase.off.isOn)
        XCTAssertTrue(SyncPhase.keyUnavailable.isOn)
    }

    /// Every error, fix and status the page can show has words in both languages.
    func testEveryCodeHasText() throws {
        for language in ["en", "zh-Hans"] {
            let table = try strings(language)
            for code in SyncLogic.errorCodes + ["unknown"] {
                XCTAssertNotNil(table[SyncLogic.errorKey(code)], "\(language): \(code)")
            }
            for code in SyncLogic.fixCodes {
                XCTAssertNotNil(table[try XCTUnwrap(SyncLogic.fixKey(code))], "\(language): fix \(code)")
            }
            let phases: [SyncPhase] = [.off, .idle(lastSyncMs: nil), .idle(lastSyncMs: 1), .syncing,
                                       .retrying(SyncUIError(code: "network")), .stopped(SyncUIError(code: "revoked")), .keyUnavailable]
            for phase in phases { XCTAssertNotNil(table[phase.statusKey], "\(language): \(phase.statusKey)") }
            for p in ["empty", "scheme", "insecure"] { XCTAssertNotNil(table["sync.address.\(p)"]) }
            for key in ["sync.join.insecure", "sync.join.sameSpace", "sync.join.willUpload"] { XCTAssertNotNil(table[key]) }
        }
        XCTAssertEqual(SyncLogic.errorKey("something_new"), "sync.errors.unknown")
    }

    func testTheKeyStaysOutOfSettings() throws {
        let suite = "spext-wp4-\(UUID().uuidString)"
        let defaults = try XCTUnwrap(UserDefaults(suiteName: suite))
        defer { defaults.removePersistentDomain(forName: suite) }
        let store = SyncConfigStore(defaults: defaults)
        store.config = SyncConfig(server: "https://x", deviceName: "iPhone", spaceID: "space")
        let raw = String(data: try XCTUnwrap(defaults.data(forKey: SyncConfigStore.key)), encoding: .utf8) ?? ""
        XCTAssertFalse(raw.contains("SPEXT1"))
        XCTAssertEqual(store.config.spaceID, "space")
        let keys = MemorySyncKeyStore()
        try keys.write("SPEXT1-secret", space: "space")
        XCTAssertEqual(try keys.read(space: "space").get(), "SPEXT1-secret")
        keys.unavailable = true
        XCTAssertThrowsError(try keys.read(space: "space").get())
    }

    /// The real keychain, under a service name of this test's own, deleted at the end.
    func testKeychainKeyStoreRoundTrip() throws {
        let store = KeychainSyncKeyStore(service: "ai.spext.ios.tests.sync.\(UUID().uuidString)", accessGroup: nil)
        do {
            try store.write("SPEXT1-test", space: "s1")
        } catch {
            throw XCTSkip("no keychain in this test process: \(error)")
        }
        defer { store.delete(space: "s1") }
        XCTAssertEqual(try store.read(space: "s1").get(), "SPEXT1-test")
        store.delete(space: "s1")
        XCTAssertNil(try store.read(space: "s1").get())
    }
}

// MARK: - Mode documents

final class ModeDocsTests: XCTestCase {
    private var suite = ""
    private var defaults: UserDefaults!

    override func setUp() {
        suite = "spext-wp4-\(UUID().uuidString)"
        defaults = UserDefaults(suiteName: suite)
    }

    override func tearDown() {
        defaults.removePersistentDomain(forName: suite)
    }

    /// A desktop mode comes in (with a field a newer desktop added), is renamed here, and goes
    /// back out with the desktop's fields as they were.
    func testDesktopModeRoundTrip() throws {
        let store = ModeStore(defaults: defaults, language: "zh-Hans")
        let docs = ModeSyncDocs(store: store)
        let desktop = #"{"name":"翻译成日文","post_process":true,"prompt_id":null,"target_language":"ja","future_field":{"x":[1,2]}}"#
        try docs.put(collection: "mode", key: "mode_abc123", json: desktop)
        var mode = try XCTUnwrap(store.modes.first { $0.id == "mode_abc123" })
        XCTAssertEqual(mode.targetLanguage, "ja")
        XCTAssertTrue(mode.enabled, "a new mode from another device is on")
        XCTAssertNil(mode.activation)

        // Device-only fields here survive the next merge.
        mode.enabled = false
        mode.name = "日文"
        store.save(mode)
        let out = try XCTUnwrap(try docs.list(collection: "mode").first { $0.key == "mode_abc123" })
        let json = try XCTUnwrap(JSONSerialization.jsonObject(with: Data(out.json.utf8)) as? [String: Any])
        XCTAssertEqual(json["name"] as? String, "日文")
        XCTAssertEqual(json["target_language"] as? String, "ja")
        XCTAssertEqual(json["post_process"] as? Bool, true)
        XCTAssertEqual((json["future_field"] as? [String: Any])?["x"] as? [Int], [1, 2])
        XCTAssertNil(json["enabled"], "enabled belongs to the device")
        XCTAssertNil(json["activation"])

        try docs.put(collection: "mode", key: "mode_abc123", json: desktop)
        let merged = try XCTUnwrap(store.modes.first { $0.id == "mode_abc123" })
        XCTAssertFalse(merged.enabled, "a merge keeps what's this device's")
        XCTAssertEqual(merged.name, "翻译成日文")

        // The stored JSON keeps the desktop's field names.
        let data = try XCTUnwrap(defaults.data(forKey: "spext_modes"))
        let stored = try XCTUnwrap(JSONSerialization.jsonObject(with: data) as? [String: Any])
        let modes = try XCTUnwrap(stored["modes"] as? [[String: Any]])
        XCTAssertNotNil(modes.first { $0["target_language"] as? String == "ja" })
    }

    func testBadDocumentsAndTheLastMode() throws {
        let store = ModeStore(defaults: defaults, language: "en")
        let docs = ModeSyncDocs(store: store)
        try docs.put(collection: "mode", key: "../evil", json: #"{"name":"x","post_process":false}"#)
        XCTAssertNil(store.modes.first { $0.id == "../evil" })
        XCTAssertThrowsError(try docs.put(collection: "mode", key: "m1", json: "[1]"))
        // A target that isn't a language name stays out.
        try docs.put(collection: "mode", key: "m2", json: #"{"name":"<b>","post_process":true,"target_language":"<script>"}"#)
        XCTAssertNil(try XCTUnwrap(store.modes.first { $0.id == "m2" }).targetLanguage)
        // A long name is cut to the desktop's 40 characters.
        try docs.put(collection: "mode", key: "m3", json: "{\"name\":\"\(String(repeating: "a", count: 90))\",\"post_process\":false}")
        XCTAssertEqual(store.modes.first { $0.id == "m3" }?.name.count, 40)
        for mode in store.modes { try docs.remove(collection: "mode", key: mode.id) }
        XCTAssertEqual(store.modes.count, 1, "the last mode stays")
    }

    func testPromptsAndTheSelectedOne() throws {
        let store = ModeStore(defaults: defaults, language: "en")
        let docs = ModeSyncDocs(store: store)
        try docs.put(collection: "prompt", key: "p_mine", json: #"{"name":"Mine","prompt":"Fix it.","x":1}"#)
        XCTAssertEqual(store.prompts.map(\.id), [SpextPrompt.correctID, "p_mine"])
        store.selectedPromptID = "p_mine"
        let out = try XCTUnwrap(try docs.list(collection: "prompt").first { $0.key == "p_mine" })
        XCTAssertTrue(out.json.contains("\"x\":1"))
        try docs.remove(collection: "prompt", key: "p_mine")
        XCTAssertEqual(store.selectedPromptID, SpextPrompt.correctID)
    }

    func testNormalizedTargets() {
        XCTAssertEqual(ModeDocs.normalizeTarget("English"), "en")
        XCTAssertEqual(ModeDocs.normalizeTarget("  en "), "en")
        XCTAssertEqual(ModeDocs.normalizeTarget("Klingon"), "Klingon")
        XCTAssertNil(ModeDocs.normalizeTarget(""))
        XCTAssertNil(ModeDocs.normalizeTarget("a\nb"))
    }
}

// MARK: - Voice translation

final class VoiceTranslationTests: XCTestCase {
    private let endpoint = LLMEndpoint(baseURL: "http://127.0.0.1:9/v1", model: "fake", apiKey: nil)
    private var directory: URL!

    override func setUpWithError() throws { directory = try temporaryDirectory() }
    override func tearDownWithError() throws { try? FileManager.default.removeItem(at: directory) }

    private func translator(_ http: StubHTTP, target: String = "en", endpoint: LLMEndpoint? = nil, network: Bool = true) -> SpextCorrector {
        let mode = SpextMode(id: "mode_translate_en", name: "T", postProcess: true, targetLanguage: target, updatedAt: 0)
        return SpextCorrector(
            options: .init(mode: mode, rules: defaultCorrectionRules(), removeFillers: true, endpoint: endpoint ?? self.endpoint,
                           budgetMs: 1_500, networkAllowed: network, translationBaseMs: 1_500),
            lexicon: nil, lexiconAllowed: { true }, llm: LLMClient(http: http)
        )
    }

    func testOneCallTranslates() async throws {
        let http = StubHTTP.chat("We'll have the meeting tomorrow.")
        let r = await translator(http).correct("我们明天开会", language: "zh-CN")
        XCTAssertEqual(r.text, "We'll have the meeting tomorrow.")
        XCTAssertEqual(r.translation?.status, "translated")
        XCTAssertEqual(r.translation?.target, "en")
        XCTAssertEqual(http.requests.count, 1, "correct and translate in one call")
        XCTAssertTrue(r.llmTextUsed)
        XCTAssertEqual(r.ruleText, "我们明天开会")
    }

    func testAlreadyChineseIntoChineseIsOnlyCorrected() async throws {
        let http = StubHTTP.chat("我们明天开会。")
        let r = await translator(http, target: "zh-Hans").correct("我们明天开会", language: "zh-CN")
        XCTAssertEqual(r.translation?.status, "same_language")
        XCTAssertEqual(r.text, "我们明天开会。")
        XCTAssertEqual(r.record?.status, "corrected")
    }

    func testWithoutAnLLMTheOriginalGoesIn() async {
        let http = StubHTTP.chat("never")
        let r = await translator(http, endpoint: LLMEndpoint(baseURL: "", model: "", apiKey: nil)).correct("我们明天开会", language: "zh-CN")
        XCTAssertEqual(r.text, "我们明天开会")
        XCTAssertEqual(r.translation?.status, "fallback")
        XCTAssertEqual(r.translation?.reason, "not_configured")
        XCTAssertTrue(http.requests.isEmpty)
        let noAccess = await translator(http, network: false).correct("我们明天开会", language: "zh-CN")
        XCTAssertEqual(noAccess.translation?.reason, "not_configured")
    }

    func testAnUnusableAnswerFallsBackWithTheReason() async {
        // Still Chinese: the translation check refuses it, and correction runs once.
        let http = StubHTTP.chat("我们明天开会。")
        let r = await translator(http).correct("我们明天开会", language: "zh-CN")
        XCTAssertEqual(r.translation?.status, "fallback")
        XCTAssertNotNil(r.translation?.reason)
        XCTAssertFalse(r.text.isEmpty)
        let timeout = await translator(StubHTTP.chat("Hello.", delay: 5)).correct("我们明天开会", language: "zh-CN")
        XCTAssertEqual(timeout.translation?.status, "fallback")
        XCTAssertEqual(timeout.text, "我们明天开会")
    }

    /// Recording → recognition → correct + translate → history keeps both; the keyboard's note.
    func testThePipelineKeepsTheOriginalAndTheTranslation() async throws {
        struct Fixed: SpeechRecognizing {
            var engineName: String { "Fixed" }
            func transcribe(_ audioURL: URL, hints: [String]) async throws -> RecognitionResult {
                RecognitionResult(text: "我们明天开会", language: "zh-CN", engine: engineName)
            }
        }
        let history = SQLiteHistoryStore(store: try HistoryStore.open(path: directory.appendingPathComponent("history.db").path))
        let corrector = translator(StubHTTP.chat("We'll meet tomorrow."))
        let pipeline = DictationPipeline(recognizer: Fixed(), corrector: corrector, history: history, mode: corrector.options.mode)
        let outcome = try await pipeline.run(directory.appendingPathComponent("a.wav"), seconds: 2, source: .keyboard)
        XCTAssertEqual(outcome.text, "We'll meet tomorrow.")
        XCTAssertEqual(outcome.note, "translated")
        XCTAssertTrue(outcome.canUndoCorrection)
        let entry = try XCTUnwrap(try history.store.get(fileName: try XCTUnwrap(outcome.entryID)))
        XCTAssertEqual(entry.transcriptionText, "我们明天开会")
        XCTAssertEqual(entry.postProcessedText, "We'll meet tomorrow.")
        XCTAssertEqual(entry.translation?.status, "translated")
        XCTAssertEqual(entry.translation?.target, "en")
        XCTAssertEqual(HistoryEntry(entry).isTranslated, true)
        XCTAssertEqual(HistoryVersions(HistoryEntry(entry)).versions.map(\.kind), ["original", "translated"])
    }
}

// MARK: - Text translation

@MainActor
final class FakeDocument: TextDocumentHost {
    var text: String
    var selection: String?
    var documentID: UUID? = UUID()
    var clipboard: String?
    var deletes = 0
    /// Runs while the translation is in flight (the user typing, switching fields).
    var during: (() -> Void)?
    /// The host shows only this much before the cursor (apps cut the context).
    var visible = Int.max

    init(_ text: String, selection: String? = nil) {
        self.text = text
        self.selection = selection
    }

    var selectedText: String? { selection }
    var textBeforeCursor: String? { String(text.suffix(visible)) }
    func deleteBackward() {
        deletes += 1
        if !text.isEmpty { text.removeLast() }
    }

    func insert(_ s: String) {
        if let selection, text.hasSuffix(selection) {
            text.removeLast(selection.count)
            self.selection = nil
        }
        text += s
    }

    func copy(_ s: String) { clipboard = s }
}

@MainActor
final class TextTranslationTests: XCTestCase {
    private func run(_ doc: FakeDocument, reply: String = "Hello world", maxChars: Int = 5000) async -> TextTranslationFlow.Outcome {
        await TextTranslationFlow(maxChars: maxChars, chunkChars: 1000).run(
            host: doc,
            direction: { detectLanguage(text: $0).hasPrefix("zh") ? "en" : "zh-Hans" },
            translate: { _, _ in
                doc.during?()
                return .success(reply)
            }
        )
    }

    func testTheSelectionIsReplaced() async {
        let doc = FakeDocument("第一行\n你好世界", selection: "你好世界")
        let outcome = await run(doc)
        XCTAssertEqual(doc.text, "第一行\nHello world")
        XCTAssertEqual(doc.deletes, 0)
        guard case .replaced(let source, _, let target, _) = outcome else { return XCTFail("\(outcome)") }
        XCTAssertEqual(source, "你好世界")
        XCTAssertEqual(target, "en")
    }

    func testWithoutASelectionTheTextBackToTheLastLineBreak() async {
        let doc = FakeDocument("Dear team,\n你好世界")
        _ = await run(doc)
        XCTAssertEqual(doc.text, "Dear team,\nHello world")
        XCTAssertEqual(doc.deletes, 4, "only what was read is deleted")
    }

    /// The app shows only the end of a long paragraph: only that end is translated, nothing before it touched.
    func testOnlyWhatTheKeyboardCanSee() async {
        let doc = FakeDocument("看不到的开头。你好世界")
        doc.visible = 4
        _ = await run(doc)
        XCTAssertEqual(doc.text, "看不到的开头。Hello world")
        XCTAssertEqual(doc.deletes, 4)
    }

    func testSurroundingSpacesStay() async {
        let doc = FakeDocument("你好世界 ")
        _ = await run(doc)
        XCTAssertEqual(doc.text, "Hello world ")
    }

    func testTextThatChangedMeanwhileGoesToTheClipboard() async {
        let doc = FakeDocument("你好世界")
        doc.during = { doc.text += "！" }
        let outcome = await run(doc)
        XCTAssertEqual(doc.text, "你好世界！")
        XCTAssertEqual(doc.clipboard, "Hello world")
        XCTAssertEqual(outcome, .copied(translation: "Hello world", reason: "selection_changed"))

        let moved = FakeDocument("你好世界")
        moved.during = { moved.documentID = UUID() }
        let away = await run(moved)
        XCTAssertEqual(moved.text, "你好世界")
        XCTAssertEqual(away, .copied(translation: "Hello world", reason: "field_changed"))

        let selected = FakeDocument("你好世界", selection: "世界")
        selected.during = { selected.selection = nil }
        _ = await run(selected)
        XCTAssertEqual(selected.text, "你好世界")
        XCTAssertEqual(selected.clipboard, "Hello world")
    }

    func testNothingTooLongOrFailed() async {
        let empty = FakeDocument("line\n  ")
        let e = await run(empty)
        XCTAssertEqual(e, .skipped(reason: "empty"))
        let long = FakeDocument(String(repeating: "字", count: 50))
        let l = await run(long, maxChars: 10)
        XCTAssertEqual(l, .skipped(reason: "too_long"))
        XCTAssertEqual(long.deletes, 0)
        let failing = FakeDocument("你好世界")
        let outcome = await TextTranslationFlow().run(host: failing, direction: { _ in "en" }, translate: { _, _ in .failure(TranslateFailure(code: "timeout")) })
        XCTAssertEqual(outcome, .failed(reason: "timeout"))
        XCTAssertEqual(failing.text, "你好世界")
    }

    func testTheDirectionFollowsTheDesktop() {
        let suite = "spext-wp4-\(UUID().uuidString)"
        let settings = SpextSettings(defaults: UserDefaults(suiteName: suite))
        defer { UserDefaults().removePersistentDomain(forName: suite) }
        XCTAssertEqual(settings.textTranslationTarget(for: "我们明天开会"), "en")
        XCTAssertEqual(settings.textTranslationTarget(for: "See you tomorrow"), "zh-Hans")
        settings.textForeignTarget = "ja"
        XCTAssertEqual(settings.textTranslationTarget(for: "我们明天开会"), "ja")
    }

    func testOnePieceThroughTheLLMAndItsCheck() async {
        let ok = TextTranslator(endpoint: LLMEndpoint(baseURL: "http://127.0.0.1:9/v1", model: "m", apiKey: nil),
                                llm: LLMClient(http: StubHTTP.chat("Ship the SPEXT build today.")), baseMs: 1000,
                                lexiconTerms: { _ in ["SPEXT"] })
        let good = await ok.translate("今天把 SPEXT 的构建发出去", target: "en")
        XCTAssertEqual(good, .success("Ship the SPEXT build today."))
        // The protected term went missing: refused.
        let lost = TextTranslator(endpoint: LLMEndpoint(baseURL: "http://127.0.0.1:9/v1", model: "m", apiKey: nil),
                                  llm: LLMClient(http: StubHTTP.chat("Ship the build today.")), baseMs: 1000,
                                  lexiconTerms: { _ in ["SPEXT"] })
        if case .success = await lost.translate("今天把 SPEXT 的构建发出去", target: "en") { XCTFail("a lost term must fail") }
        let none = TextTranslator(endpoint: LLMEndpoint(baseURL: "", model: "", apiKey: nil),
                                  llm: LLMClient(http: StubHTTP.chat("x")), baseMs: 0, lexiconTerms: { _ in [] })
        let notSet = await none.translate("你好", target: "en")
        XCTAssertEqual(notSet, .failure(TranslateFailure(code: "not_configured")))
    }
}

// MARK: - History editing and learning

final class HistoryEditingTests: XCTestCase {
    private var directory: URL!
    private var history: HistoryStore!
    private var lexicon: Lexicon!

    override func setUpWithError() throws {
        directory = try temporaryDirectory()
        history = try HistoryStore.open(path: directory.appendingPathComponent("history.db").path)
        lexicon = try Lexicon.open(path: directory.appendingPathComponent("spext.db").path)
    }

    override func tearDownWithError() throws {
        history.close()
        lexicon.close()
        try? FileManager.default.removeItem(at: directory)
    }

    private func add(_ rule: String, corrected: String? = nil, mode: HistoryModeValue? = nil, translated: Bool = false, at: TimeInterval = Date().timeIntervalSince1970) throws -> String {
        try SQLiteHistoryStore(store: history).append(DictationRecord(
            createdAt: Date(timeIntervalSince1970: at), ruleText: rule, corrected: corrected, prompt: nil,
            correctionRequested: corrected != nil, language: "zh-CN", mode: mode,
            correction: corrected.map { _ in CorrectionRecordValue(status: "corrected", reason: nil, latencyMs: 10) },
            recognition: .local(model: "test"),
            translation: translated ? TranslationRecordValue(target: "en", sourceLang: "zh", status: "translated", reason: nil, latencyMs: 5, corrected: false) : nil
        ))
    }

    func testAnEditTeachesAndPuttingItBackForgets() throws {
        let editor = HistoryEditor(history: history, lexicon: lexicon)
        let id = try add("我们用非书开会")
        let learned = try editor.save(entry: id, text: "我们用飞书开会")
        XCTAssertEqual(learned.outcome, "edited")
        let pair = try XCTUnwrap(learned.learned.first)
        XCTAssertTrue(pair.wrong.contains("非") && pair.right.contains("飞"), "\(pair)")
        XCTAssertNotNil(try lexicon.listPairs(withStatus: false).first { $0.wrong == pair.wrong && $0.right == pair.right && $0.count > 0 })
        let entry = HistoryEntry(try XCTUnwrap(try history.get(fileName: id)))
        XCTAssertEqual(entry.edited, "我们用飞书开会")
        XCTAssertEqual(HistoryVersions(entry).versions.map(\.kind), ["original", "edited"])

        let restored = try editor.restore(entry: id)
        XCTAssertEqual(restored.outcome, "forgot")
        XCTAssertNil(try lexicon.listPairs(withStatus: false).first { $0.wrong == pair.wrong && $0.count > 0 })
    }

    func testTranslationsAreSavedNotLearned() throws {
        let editor = HistoryEditor(history: history, lexicon: lexicon)
        let id = try add("我们用非书开会", corrected: "We meet on Feishu", translated: true)
        let learned = try editor.save(entry: id, text: "We meet on Lark")
        XCTAssertEqual(learned.outcome, "translated")
        XCTAssertTrue(try lexicon.listPairs(withStatus: false).isEmpty)
        XCTAssertNil(try editor.reject(entry: id), "undoing a translation isn't a rejection")
    }

    /// Undo correction rejects what the LLM changed: the pair's rejected count goes up.
    func testUndoCorrectionCountsAsARejection() throws {
        let editor = HistoryEditor(history: history, lexicon: lexicon)
        // The user taught 非书 → 飞书 earlier…
        let first = try add("我们用非书开会")
        let taught = try XCTUnwrap(try editor.save(entry: first, text: "我们用飞书开会").learned.first)
        // …then a correction made that change and the user put the original back.
        let rule = "明天\(taught.wrong)讨论"
        let second = try add(rule, corrected: "明天\(taught.right)讨论")
        try SQLiteHistoryStore(store: history).recordUndo(id: second, original: rule)
        let queue = LearningQueue(directory: directory)
        queue.enqueue(second)
        queue.enqueue(second)
        XCTAssertEqual(queue.process(with: editor), 1, "queued once")
        let pair = try XCTUnwrap(try lexicon.listPairs(withStatus: false).first { $0.wrong == taught.wrong && $0.right == taught.right })
        XCTAssertEqual(pair.rejected, 1)
        XCTAssertFalse(pair.counterExamples.isEmpty)
        XCTAssertTrue(queue.drain().isEmpty)
    }

    func testDeleteForgetsWhatItTaught() throws {
        let editor = HistoryEditor(history: history, lexicon: lexicon)
        let id = try add("我们用非书开会")
        let taught = try XCTUnwrap(try editor.save(entry: id, text: "我们用飞书开会").learned.first)
        try editor.delete(entry: id)
        XCTAssertNil(try history.get(fileName: id))
        XCTAssertNil(try lexicon.listPairs(withStatus: false).first { $0.wrong == taught.wrong && $0.count > 0 })
    }

    func testSearchAndFilters() throws {
        let now = Date()
        let dictate = HistoryModeValue(id: "transcribe", name: "听写")
        let old = try add("上个月的会议", mode: dictate, at: now.addingTimeInterval(-40 * 86_400).timeIntervalSince1970)
        _ = try add("今天的会议纪要", corrected: "今天的会议纪要。", mode: HistoryModeValue(id: "transcribe_with_post_process", name: "校正"))
        let edited = try add("昨天的周报", mode: dictate, at: now.addingTimeInterval(-86_400).timeIntervalSince1970)
        _ = try HistoryEditor(history: history, lexicon: nil).save(entry: edited, text: "昨天的周报（改）")

        func ids(_ q: HistoryQuery) throws -> [String] {
            try history.listFiltered(offset: 0, limit: 50, filter: q.filter(now: now)).map(\.fileName)
        }
        XCTAssertEqual(try ids(HistoryQuery(text: "会议")).count, 2)
        XCTAssertEqual(try ids(HistoryQuery(period: .month)).count, 2)
        XCTAssertFalse(try ids(HistoryQuery(period: .week)).contains(old))
        XCTAssertEqual(try ids(HistoryQuery(modeID: "transcribe")).count, 2)
        XCTAssertEqual(try ids(HistoryQuery(editedOnly: true)), [edited])
        XCTAssertEqual(try ids(HistoryQuery(text: "改", editedOnly: true)), [edited], "search covers the edited text")
        XCTAssertEqual(Set(try history.modesInHistory().map(\.id)), ["transcribe", "transcribe_with_post_process"])
    }
}

// MARK: - Continuations

final class AutocompleteMachineTests: XCTestCase {
    func testTypingPausesRequestsAndShows() {
        var m = AutocompleteMachine()
        XCTAssertEqual(m.handle(.typed(triggers: false)), [])
        XCTAssertEqual(m.handle(.typed(triggers: true)), [.wait(generation: 1, origin: .typing)])
        XCTAssertEqual(m.handle(.pauseElapsed(generation: 1)), [.request(generation: 1, origin: .typing)])
        XCTAssertEqual(m.handle(.result(generation: 1, text: " world peace")), [])
        XCTAssertEqual(m.shown, " world peace")
        XCTAssertEqual(m.handle(.acceptAll), [.insert(" world peace"), .recordAccepted(" world peace")])
        XCTAssertNil(m.shown)
    }

    func testTypingDropsWhatsInFlightAndStaleResults() {
        var m = AutocompleteMachine()
        _ = m.handle(.typed(triggers: true))
        _ = m.handle(.pauseElapsed(generation: 1))
        XCTAssertEqual(m.handle(.typed(triggers: true)), [.cancelRequest, .wait(generation: 2, origin: .typing)])
        // The first request's answer comes late: ignored.
        _ = m.handle(.result(generation: 1, text: "late"))
        XCTAssertNil(m.shown)
        XCTAssertEqual(m.handle(.pauseElapsed(generation: 1)), [], "an old pause")
        _ = m.handle(.pauseElapsed(generation: 2))
        _ = m.handle(.result(generation: 2, text: "next"))
        XCTAssertEqual(m.shown, "next")
        XCTAssertEqual(m.handle(.deleted), [])
        XCTAssertNil(m.shown)
    }

    func testDictationAndReset() {
        var m = AutocompleteMachine()
        XCTAssertEqual(m.handle(.dictated), [.wait(generation: 1, origin: .dictation)])
        _ = m.handle(.pauseElapsed(generation: 1))
        XCTAssertEqual(m.handle(.reset), [.cancelRequest])
        XCTAssertEqual(m.state, .idle)
    }

    func testLongPressTakesOneWord() {
        var m = AutocompleteMachine()
        _ = m.handle(.typed(triggers: true))
        _ = m.handle(.pauseElapsed(generation: 1))
        _ = m.handle(.result(generation: 1, text: " world peace now"))
        // The spaces after a word go with it, so the next word starts clean.
        XCTAssertEqual(m.handle(.acceptWord(words: [" world", " peace", " now"])), [.insert(" world "), .recordAccepted(" world ")])
        XCTAssertEqual(m.shown, "peace now")
        _ = m.handle(.acceptWord(words: ["peace", " now"]))
        XCTAssertEqual(m.shown, "now")
        _ = m.handle(.acceptWord(words: ["now"]))
        XCTAssertNil(m.shown)
        // Words followed by spaces take them along.
        var n = AutocompleteMachine()
        _ = n.handle(.dictated)
        _ = n.handle(.pauseElapsed(generation: 1))
        _ = n.handle(.result(generation: 1, text: "hello  there"))
        XCTAssertEqual(n.handle(.acceptWord(words: ["hello", "  ", "there"])).first, .insert("hello  "))
        XCTAssertEqual(n.shown, "there")
    }

    func testEmptyResultsShowNothing() {
        var m = AutocompleteMachine()
        _ = m.handle(.typed(triggers: true))
        _ = m.handle(.pauseElapsed(generation: 1))
        _ = m.handle(.result(generation: 1, text: "  "))
        XCTAssertEqual(m.state, .idle)
    }
}

final class AutocompleteLimitsTests: XCTestCase {
    func testRateLimits() {
        let settings = AutocompleteSettings()
        var l = AutocompleteRateLimiter()
        let t0: TimeInterval = 1_800_000_000
        XCTAssertNil(l.check(now: t0, settings: settings))
        l.record(now: t0)
        XCTAssertEqual(l.check(now: t0 + 1, settings: settings), .tooSoon)
        var t = t0
        for _ in 1..<settings.perMinute {
            t += 2
            XCTAssertNil(l.check(now: t, settings: settings))
            l.record(now: t)
        }
        XCTAssertEqual(l.check(now: t + 2, settings: settings), .minute)
        XCTAssertNil(l.check(now: t0 + 61, settings: settings), "a minute later")
        l.dayCount = settings.perDay
        XCTAssertEqual(l.check(now: t0 + 61, settings: settings), .day)
        XCTAssertNil(l.check(now: t0 + 86_400 * 2, settings: settings), "a new day")
    }

    func testTheDayCountIsShared() throws {
        let suite = "spext-wp4-\(UUID().uuidString)"
        let defaults = try XCTUnwrap(UserDefaults(suiteName: suite))
        defer { defaults.removePersistentDomain(forName: suite) }
        let now = Date().timeIntervalSince1970
        var l = AutocompleteRateLimiter.load(defaults)
        l.record(now: now)
        l.record(now: now + 2)
        l.save(defaults)
        XCTAssertEqual(AutocompleteRateLimiter.usedToday(defaults, now: now), 2)
        XCTAssertTrue(AutocompleteRateLimiter.load(defaults).recent.isEmpty, "only the day count is stored")
    }

    func testPrivacyDecisions() {
        var on = AutocompleteSettings()
        XCTAssertEqual(AutocompletePolicy.blocked(on, llmConfigured: true, field: FieldTraits()), .off, "off by default")
        on.model = "base"
        XCTAssertEqual(AutocompletePolicy.blocked(on, llmConfigured: true, field: FieldTraits()), .off, "no consent yet")
        on.consentedAt = Date()
        XCTAssertNil(AutocompletePolicy.blocked(on, llmConfigured: true, field: FieldTraits()))
        XCTAssertEqual(AutocompletePolicy.blocked(on, llmConfigured: false, field: FieldTraits()), .notConfigured)
        XCTAssertEqual(AutocompletePolicy.blocked(on, llmConfigured: true, field: FieldTraits(fullAccess: false)), .noFullAccess)
        XCTAssertEqual(AutocompletePolicy.blocked(on, llmConfigured: true, field: FieldTraits(secure: true)), .secure)
        for type: UIKeyboardType in [.numberPad, .phonePad, .emailAddress, .URL, .decimalPad] {
            XCTAssertEqual(AutocompletePolicy.blocked(on, llmConfigured: true, field: FieldTraits(keyboardType: type)), .fieldType)
        }
        for content: UITextContentType in [.password, .newPassword, .oneTimeCode, .creditCardNumber, .username, .emailAddress, .telephoneNumber, .fullStreetAddress] {
            XCTAssertEqual(AutocompletePolicy.blocked(on, llmConfigured: true, field: FieldTraits(contentType: content)), .fieldType, "\(content.rawValue)")
        }
        XCTAssertNil(AutocompletePolicy.blocked(on, llmConfigured: true, field: FieldTraits(contentType: .jobTitle)))
        on.capability = .unsupported
        XCTAssertEqual(AutocompletePolicy.blocked(on, llmConfigured: true, field: FieldTraits()), .unsupported)
    }

    func testWhenTypingAsks() {
        XCTAssertFalse(AutocompletePolicy.typingTriggers(before: "Hi"))
        XCTAssertFalse(AutocompletePolicy.typingTriggers(before: "我们明天开会吧"))
        XCTAssertTrue(AutocompletePolicy.typingTriggers(before: "Thanks for the "))
        XCTAssertTrue(AutocompletePolicy.typingTriggers(before: "Thanks for the upd"))
        XCTAssertFalse(AutocompletePolicy.typingTriggers(before: "Thanks for the update."))
        XCTAssertFalse(AutocompletePolicy.typingTriggers(before: "Call me at 555"))
    }
}

final class CompletionClientTests: XCTestCase {
    private let endpoint = LLMEndpoint(baseURL: "http://127.0.0.1:9/v1/", model: "base", apiKey: "k")

    func testTheRequest() throws {
        let client = CompletionClient(http: StubHTTP { _ in (200, Data()) })
        let one = try XCTUnwrap(client.request(endpoint, prompt: "Hello", samples: 1))
        XCTAssertEqual(one.url?.absoluteString, "http://127.0.0.1:9/v1/completions")
        XCTAssertEqual(one.value(forHTTPHeaderField: "Authorization"), "Bearer k")
        let body = try XCTUnwrap(JSONSerialization.jsonObject(with: one.httpBody ?? Data()) as? [String: Any])
        XCTAssertEqual(body["logprobs"] as? Int, 1)
        XCTAssertEqual(body["max_tokens"] as? Int, CompletionClient.maxTokens)
        XCTAssertEqual(body["temperature"] as? Double, 0)
        XCTAssertNil(body["messages"])
        let two = try XCTUnwrap(client.request(endpoint, prompt: "Hello", samples: 2))
        let body2 = try XCTUnwrap(JSONSerialization.jsonObject(with: two.httpBody ?? Data()) as? [String: Any])
        XCTAssertEqual(body2["n"] as? Int, 2)
        XCTAssertNil(body2["logprobs"])
        XCTAssertEqual(CompletionClient.completionsURL("https://x/v1/chat/completions")?.absoluteString, "https://x/v1/completions")
    }

    func testParsingAnswers() {
        let withProbs = #"{"choices":[{"text":" world","finish_reason":"stop","logprobs":{"tokens":[" world"],"token_logprobs":[-0.05]}}]}"#
        let parsed = CompletionClient.parse(Data(withProbs.utf8))
        XCTAssertEqual(parsed?.first?.text, " world")
        XCTAssertEqual(parsed?.first?.complete, true)
        XCTAssertEqual(parsed?.first?.pieces?.first?.logprob ?? 0, -0.05, accuracy: 0.001)
        let plain = CompletionClient.parse(Data(#"{"choices":[{"text":"a","finish_reason":"length"}]}"#.utf8))
        XCTAssertNil(plain?.first?.pieces)
        XCTAssertEqual(plain?.first?.complete, false)
        XCTAssertNil(CompletionClient.parse(Data(#"{"choices":[{"message":{"content":"chat"}}]}"#.utf8)))
    }

    func testWhatTheEndpointCanDo() async {
        let probs = StubHTTP { _ in (200, Data(#"{"choices":[{"text":" lazy dog","finish_reason":"stop","logprobs":{"tokens":[" lazy"," dog"],"token_logprobs":[-0.1,-0.1]}}]}"#.utf8)) }
        let capProbs = await CompletionClient(http: probs).probe(endpoint)
        XCTAssertEqual(capProbs, .logprobs)
        let samples = StubHTTP { _ in (200, Data(#"{"choices":[{"text":" lazy dog","finish_reason":"stop"},{"text":" lazy cat","finish_reason":"stop"}]}"#.utf8)) }
        let capSamples = await CompletionClient(http: samples).probe(endpoint)
        XCTAssertEqual(capSamples, .sampling)
        let missing = StubHTTP { _ in (404, Data()) }
        let capMissing = await CompletionClient(http: missing).probe(endpoint)
        XCTAssertEqual(capMissing, .unsupported)
    }

    func testAgreementIsWholeWords() {
        XCTAssertEqual(ContinuationMaker.agreement(" for the update", " for the upgrade", terms: []), " for the")
        XCTAssertEqual(ContinuationMaker.agreement(" running late", " run fast", terms: []), "")
        XCTAssertEqual(ContinuationMaker.agreement(" see you soon", " see you soon", terms: []), " see you soon")
    }

    func testAContinuationFromTheText() async throws {
        let confident = StubHTTP { _ in
            (200, Data(#"{"choices":[{"text":" for your help","finish_reason":"stop","logprobs":{"tokens":[" for"," your"," help"],"token_logprobs":[-0.01,-0.02,-0.01]}}]}"#.utf8))
        }
        let maker = ContinuationMaker(client: CompletionClient(http: confident), endpoint: endpoint, capability: .logprobs,
                                      retriever: nil, threshold: autocompleteDefaultThreshold())
        let made = try await maker.make(before: "Thank you so much ")
        XCTAssertNil(made.hidden)
        XCTAssertEqual(made.text.trimmingCharacters(in: .whitespaces), "for your help")
        let body = try XCTUnwrap(JSONSerialization.jsonObject(with: confident.requests.first?.httpBody ?? Data()) as? [String: Any])
        XCTAssertTrue((body["prompt"] as? String)?.contains("Thank you so much") == true)

        let unsure = StubHTTP { _ in
            (200, Data(#"{"choices":[{"text":" for your help","finish_reason":"stop","logprobs":{"tokens":[" for"," your"," help"],"token_logprobs":[-3,-3,-3]}}]}"#.utf8))
        }
        let low = try await ContinuationMaker(client: CompletionClient(http: unsure), endpoint: endpoint, capability: .logprobs,
                                              retriever: nil, threshold: autocompleteDefaultThreshold()).make(before: "Thank you so much ")
        XCTAssertEqual(low.hidden, "low_confidence")

        let twoSamples = StubHTTP { _ in
            (200, Data(#"{"choices":[{"text":" for your help today","finish_reason":"stop"},{"text":" for your help!","finish_reason":"stop"}]}"#.utf8))
        }
        let sampled = try await ContinuationMaker(client: CompletionClient(http: twoSamples), endpoint: endpoint, capability: .sampling,
                                                  retriever: nil, threshold: 0).make(before: "Thank you so much ")
        XCTAssertEqual(sampled.text.trimmingCharacters(in: .whitespaces), "for your help")
    }
}

/// The keyboard's controller: the pause, the limits, nothing without a pass from the policy.
@MainActor
final class AutocompleteControllerTests: XCTestCase {
    func testOnlyAfterAPauseAndOnlyWhereAllowed() async throws {
        let suite = "spext-wp4-\(UUID().uuidString)"
        let defaults = try XCTUnwrap(UserDefaults(suiteName: suite))
        defer { defaults.removePersistentDomain(forName: suite) }
        let http = StubHTTP { _ in
            (200, Data(#"{"choices":[{"text":" for your help","finish_reason":"stop","logprobs":{"tokens":[" for"," your"," help"],"token_logprobs":[-0.01,-0.01,-0.01]}}]}"#.utf8))
        }
        var settings = AutocompleteSettings()
        settings.pauseMs = 100
        var blocked: AutocompletePolicy.Blocked?
        var text = "Thank you so much "
        var shown: [String?] = []
        var inserted: [String] = []
        var recorded: [String] = []
        let controller = AutocompleteController(environment: .init(
            settings: { settings },
            blocked: { blocked },
            before: { text },
            maker: {
                ContinuationMaker(client: CompletionClient(http: http), endpoint: LLMEndpoint(baseURL: "http://127.0.0.1:9/v1", model: "b", apiKey: nil),
                                  capability: .logprobs, retriever: nil, threshold: 0.5)
            },
            insert: { text += $0; inserted.append($0) },
            record: { recorded.append($0) },
            show: { shown.append($0) },
            splitWords: { splitSuggestionWords(text: $0, terms: []) },
            defaults: defaults
        ))
        controller.typed()
        XCTAssertTrue(http.requests.isEmpty, "nothing before the pause")
        try await Task.sleep(for: .milliseconds(600))
        XCTAssertEqual(http.requests.count, 1)
        XCTAssertNotNil(controller.machine.shown)
        controller.acceptWord()
        XCTAssertEqual(inserted.count, 1)
        XCTAssertEqual(recorded, inserted)

        // Too soon for another request.
        controller.typed()
        try await Task.sleep(for: .milliseconds(400))
        XCTAssertEqual(http.requests.count, 1)
        XCTAssertEqual(controller.lastHidden, "rate_tooSoon")

        // A password field: nothing at all.
        blocked = .secure
        try await Task.sleep(for: .milliseconds(1600))
        controller.typed()
        try await Task.sleep(for: .milliseconds(400))
        XCTAssertEqual(http.requests.count, 1)
        XCTAssertNil(controller.machine.shown)
        XCTAssertEqual(shown.last ?? "x", nil)
    }
}
