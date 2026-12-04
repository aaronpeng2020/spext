import AVFAudio
import Foundation
import SpextCore
import XCTest

// Work package 3: correction, online recognition, the recognizer plan, history in SQLite and
// its migration, modes, the keychain, model downloads, and (when the models are on this Mac)
// real recognition with the memory of each stage.

/// Answers HTTP requests in-process, as a fake LLM or speech service.
final class StubHTTP: HTTPClient, @unchecked Sendable {
    private let lock = NSLock()
    private var sent: [URLRequest] = []
    let respond: @Sendable (URLRequest) async throws -> (Int, Data)

    init(_ respond: @escaping @Sendable (URLRequest) async throws -> (Int, Data)) {
        self.respond = respond
    }

    static func chat(_ content: String, delay: Double = 0) -> StubHTTP {
        StubHTTP { _ in
            if delay > 0 { try await Task.sleep(for: .seconds(delay)) }
            let body = try JSONSerialization.data(withJSONObject: [
                "choices": [["message": ["role": "assistant", "content": content]]],
            ])
            return (200, body)
        }
    }

    var requests: [URLRequest] { lock.withLock { sent } }

    func send(_ request: URLRequest) async throws -> (status: Int, body: Data) {
        lock.withLock { sent.append(request) }
        let (status, body) = try await respond(request)
        return (status, body)
    }
}

private func temporaryDirectory() throws -> URL {
    let url = FileManager.default.temporaryDirectory.appendingPathComponent("spext-tests-\(UUID().uuidString)")
    try FileManager.default.createDirectory(at: url, withIntermediateDirectories: true)
    return url
}

/// A 16 kHz mono 16-bit WAV with a tone, so silence detection lets it through.
private func writeToneWAV(seconds: Double, to url: URL) throws {
    let rate = 16_000
    let count = Int(Double(rate) * seconds)
    var data = Data()
    func append<T: FixedWidthInteger>(_ value: T) { withUnsafeBytes(of: value.littleEndian) { data.append(contentsOf: $0) } }
    data.append(contentsOf: Array("RIFF".utf8)); append(UInt32(36 + count * 2))
    data.append(contentsOf: Array("WAVE".utf8)); data.append(contentsOf: Array("fmt ".utf8))
    append(UInt32(16)); append(UInt16(1)); append(UInt16(1)); append(UInt32(rate)); append(UInt32(rate * 2))
    append(UInt16(2)); append(UInt16(16))
    data.append(contentsOf: Array("data".utf8)); append(UInt32(count * 2))
    for i in 0..<count {
        append(Int16(sin(Double(i) * 2 * .pi * 440 / Double(rate)) * 8_000))
    }
    try data.write(to: url)
}

final class CorrectionTests: XCTestCase {
    private let correct = ModeStore.defaultModes(language: "zh-Hans", now: 0)[1]
    private let dictate = ModeStore.defaultModes(language: "zh-Hans", now: 0)[0]
    private let endpoint = LLMEndpoint(baseURL: "http://127.0.0.1:9/v1", model: "fake", apiKey: "sk-test")

    private func corrector(
        mode: SpextMode? = nil, endpoint: LLMEndpoint? = nil, http: StubHTTP, lexicon: Lexicon? = nil,
        budgetMs: Int = 1_500, network: Bool = true
    ) -> SpextCorrector {
        SpextCorrector(
            options: .init(mode: mode ?? correct, rules: defaultCorrectionRules(), removeFillers: true,
                           endpoint: endpoint ?? self.endpoint, budgetMs: budgetMs, networkAllowed: network),
            lexicon: lexicon,
            lexiconAllowed: { true },
            llm: LLMClient(http: http)
        )
    }

    func testWithoutAnEndpointOnlyTheRulesRun() async {
        let http = StubHTTP.chat("不该用到")
        let empty = LLMEndpoint(baseURL: "", model: "", apiKey: nil)
        let result = await corrector(endpoint: empty, http: http).correct("嗯那个我们明天开会", language: "zh-CN")
        XCTAssertEqual(result.text, applyRules(text: "嗯那个我们明天开会", removeFillers: true))
        XCTAssertEqual(result.record?.status, "fallback")
        XCTAssertEqual(result.record?.reason, "not_configured")
        XCTAssertTrue(http.requests.isEmpty)
    }

    func testTheLLMsAnswerIsCheckedAndUsed() async throws {
        let http = StubHTTP.chat("我们明天开会。")
        let result = await corrector(http: http).correct("嗯那个我们明天开会", language: "zh-CN")
        XCTAssertEqual(result.text, "我们明天开会。")
        XCTAssertEqual(result.record?.status, "corrected")
        XCTAssertTrue(result.changed)
        let request = try XCTUnwrap(http.requests.first)
        XCTAssertEqual(request.url?.absoluteString, "http://127.0.0.1:9/v1/chat/completions")
        XCTAssertEqual(request.value(forHTTPHeaderField: "Authorization"), "Bearer sk-test")
        let body = try XCTUnwrap(JSONSerialization.jsonObject(with: request.httpBody ?? Data()) as? [String: Any])
        XCTAssertEqual(body["model"] as? String, "fake")
        XCTAssertEqual((body["messages"] as? [[String: String]])?.count, 2)
    }

    func testAChattyAnswerFallsBackToTheRuleText() async {
        let http = StubHTTP.chat("以下是修改后的文字：我们明天开会。")
        let result = await corrector(http: http).correct("嗯那个我们明天开会", language: "zh-CN")
        XCTAssertEqual(result.text, result.ruleText)
        XCTAssertEqual(result.record?.reason, "looks_like_reply")
    }

    func testPastTheBudgetTheRuleTextGoesIn() async {
        let http = StubHTTP.chat("我们明天开会。", delay: 3)
        let started = Date()
        let result = await corrector(http: http, budgetMs: 500).correct("嗯那个我们明天开会", language: "zh-CN")
        XCTAssertLessThan(Date().timeIntervalSince(started), 2)
        XCTAssertEqual(result.text, result.ruleText)
        XCTAssertEqual(result.record?.status, "fallback")
        XCTAssertEqual(result.record?.reason, "timeout")
    }

    func testServerErrorsFallBack() async {
        let http = StubHTTP { _ in (500, Data("oops".utf8)) }
        let result = await corrector(http: http).correct("我们明天开会", language: "zh-CN")
        XCTAssertEqual(result.record?.status, "fallback")
        XCTAssertEqual(result.text, result.ruleText)
    }

    func testAKeyboardWithoutFullAccessStaysLocal() async {
        let http = StubHTTP.chat("我们明天开会。")
        let result = await corrector(http: http, network: false).correct("嗯那个我们明天开会", language: "zh-CN")
        XCTAssertTrue(http.requests.isEmpty)
        XCTAssertEqual(result.record?.reason, "not_configured")
    }

    func testDictateModeDoesNotAskTheLLM() async {
        let http = StubHTTP.chat("我们明天开会。")
        let result = await corrector(mode: dictate, http: http).correct("嗯那个我们明天开会", language: "zh-CN")
        XCTAssertTrue(http.requests.isEmpty)
        XCTAssertNil(result.record)
        XCTAssertEqual(result.text, applyRules(text: "嗯那个我们明天开会", removeFillers: true))
    }

    func testTheLexiconReplacesBeforeTheLLMAndHintsGoInThePrompt() async throws {
        let directory = try temporaryDirectory()
        defer { try? FileManager.default.removeItem(at: directory) }
        let lexicon = try Lexicon.open(path: directory.appendingPathComponent("spext.db").path)
        _ = try lexicon.addPair(wrong: "卡夫卡", right: "Kafka", confirmed: true)
        let empty = LLMEndpoint(baseURL: "", model: "", apiKey: nil)
        let local = await corrector(endpoint: empty, http: StubHTTP.chat(""), lexicon: lexicon)
            .correct("我们用卡夫卡做队列", language: "zh-CN")
        XCTAssertEqual(local.text, "我们用Kafka做队列")

        let http = StubHTTP.chat("我们用Kafka做消息队列。")
        let llm = await corrector(http: http, lexicon: lexicon).correct("我们用卡夫卡做队列", language: "zh-CN")
        XCTAssertEqual(llm.ruleText, "我们用Kafka做队列")
        let body = String(decoding: http.requests.first?.httpBody ?? Data(), as: UTF8.self)
        XCTAssertTrue(body.contains("Kafka"), body)
        lexicon.close()
    }

    func testThePipelineKeepsOriginalAndCorrectedAndUndoIsRecorded() async throws {
        let directory = try temporaryDirectory()
        defer { try? FileManager.default.removeItem(at: directory) }
        let store = SQLiteHistoryStore(store: try HistoryStore.open(path: directory.appendingPathComponent("history.db").path))
        struct Heard: SpeechRecognizing {
            var engineName: String { "Heard" }
            func transcribe(_ audioURL: URL, hints: [String]) async throws -> RecognitionResult {
                RecognitionResult(text: "嗯那个我们明天开会", language: "zh-CN", engine: engineName, record: .local(model: "test/model.gguf", latencyMs: 12))
            }
        }
        let pipeline = DictationPipeline(
            recognizer: Heard(), corrector: corrector(http: StubHTTP.chat("我们明天开会。")), history: store, mode: correct
        )
        let outcome = try await pipeline.run(directory.appendingPathComponent("a.wav"), seconds: 2, source: .keyboard)
        XCTAssertEqual(outcome.text, "我们明天开会。")
        XCTAssertTrue(outcome.canUndoCorrection)
        let entry = try XCTUnwrap(try store.recent(limit: 1).first)
        XCTAssertEqual(entry.id, outcome.entryID)
        XCTAssertEqual(entry.original, outcome.original)
        XCTAssertEqual(entry.corrected, "我们明天开会。")
        XCTAssertEqual(entry.correctionStatus, "corrected")
        XCTAssertEqual(entry.modeName, correct.name)
        XCTAssertEqual(entry.asrModel, "test/model.gguf")
        try store.recordUndo(id: entry.id, original: outcome.original)
        let undone = try XCTUnwrap(try store.recent(limit: 1).first)
        XCTAssertEqual(undone.edited, outcome.original)
        XCTAssertEqual(undone.text, outcome.original)
    }

    func testUndoPlanDeletesTheCorrectionAndTypesTheOriginal() throws {
        let plan = try XCTUnwrap(undoPlan(pasted: "我们明天开会。", original: "我们明天开会", trailingSpace: false))
        XCTAssertGreaterThan(plan.backspaces, 0)
    }
}

final class OnlineRecognitionTests: XCTestCase {
    private var directory: URL!
    private var audio: URL!

    override func setUpWithError() throws {
        directory = try temporaryDirectory()
        audio = directory.appendingPathComponent("tone.wav")
        try writeToneWAV(seconds: 1, to: audio)
    }

    override func tearDownWithError() throws {
        try? FileManager.default.removeItem(at: directory)
    }

    private var settings: OnlineASRSettings {
        var s = OnlineASRSettings()
        s.baseURL = "https://asr.example.test/v1"
        s.model = "whisper-test"
        s.consentedAt = Date()
        return s
    }

    func testSendsMultipartAndReadsTheText() async throws {
        let http = StubHTTP { _ in (200, Data(#"{"text":"你好 world"}"#.utf8)) }
        let result = try await OnlineRecognizer(settings: settings, apiKey: "k", language: "zh-CN", words: ["Kafka"], http: http)
            .transcribe(audio, hints: [])
        XCTAssertEqual(result.text, "你好 world")
        XCTAssertEqual(result.record.engine, "online")
        XCTAssertEqual(result.record.provider, "asr.example.test")
        let request = try XCTUnwrap(http.requests.first)
        XCTAssertEqual(request.url?.absoluteString, "https://asr.example.test/v1/audio/transcriptions")
        XCTAssertTrue(request.value(forHTTPHeaderField: "Content-Type")?.hasPrefix("multipart/form-data") == true)
        XCTAssertEqual(request.value(forHTTPHeaderField: "Authorization"), "Bearer k")
        let body = String(decoding: request.httpBody ?? Data(), as: UTF8.self)
        XCTAssertTrue(body.contains("whisper-test"))
        XCTAssertTrue(body.contains("Kafka"))
    }

    func testAFailureFallsBackToTheLocalRecognizerAndIsRecorded() async throws {
        let http = StubHTTP { _ in (401, Data(#"{"error":{"message":"bad key"}}"#.utf8)) }
        struct Local: SpeechRecognizing {
            var engineName: String { "Local" }
            func transcribe(_ audioURL: URL, hints: [String]) async throws -> RecognitionResult {
                RecognitionResult(text: "本机", language: "zh-CN", engine: engineName)
            }
        }
        let online = OnlineRecognizer(settings: settings, apiKey: "k", language: "zh-CN", words: [], http: http)
        let result = try await FallbackRecognizer(primary: online, fallback: Local()).transcribe(audio, hints: [])
        XCTAssertEqual(result.text, "本机")
        XCTAssertEqual(result.record.provider, "asr.example.test")
        XCTAssertEqual(result.record.error, "auth")
    }

    func testSilenceIsNotSent() async throws {
        let silent = directory.appendingPathComponent("silent.wav")
        try DictationPipelineTests.writeSilentWAV(seconds: 1, to: silent)
        let http = StubHTTP { _ in (200, Data(#"{"text":"x"}"#.utf8)) }
        do {
            _ = try await OnlineRecognizer(settings: settings, apiKey: nil, language: "zh-CN", words: [], http: http)
                .transcribe(silent, hints: [])
            XCTFail("expected NothingHeard")
        } catch {
            XCTAssertTrue(EmptyCapture.endsQuietly(error))
        }
        XCTAssertTrue(http.requests.isEmpty)
    }
}

final class RecognitionPlannerTests: XCTestCase {
    private func context(
        _ process: RecognitionContext.Process, choice: RecognizerChoice = .local, high: Bool = false,
        installed: Set<LocalModel.Kind> = [.senseVoice], available: Double? = 200, online: Bool = false,
        network: Bool = true, apple: Bool = true
    ) -> RecognitionContext {
        RecognitionContext(process: process, choice: choice, highAccuracy: high, installed: installed, availableMB: available,
                           onlineReady: online, networkAllowed: network, appleSpeechAvailable: apple)
    }

    func testTheAppUsesQwenForHighAccuracyAndSenseVoiceOtherwise() {
        XCTAssertEqual(RecognitionPlanner.plan(context(.app)).primary, .local(.senseVoice))
        let high = RecognitionPlanner.plan(context(.app, high: true, installed: [.senseVoice, .qwen3]))
        XCTAssertEqual(high, RecognitionPlan(primary: .local(.qwen3), fallback: .local(.senseVoice)))
        XCTAssertEqual(RecognitionPlanner.plan(context(.app, high: true)).primary, .local(.senseVoice))
    }

    func testTheKeyboardUsesSenseVoiceWhenItFits() {
        XCTAssertEqual(RecognitionPlanner.plan(context(.keyboard)).primary, .local(.senseVoice))
        XCTAssertEqual(RecognitionPlanner.plan(context(.keyboard, available: 40)).primary, .appleSpeech)
        XCTAssertEqual(RecognitionPlanner.plan(context(.keyboard, high: true, installed: [.senseVoice, .qwen3])).primary, .local(.senseVoice))
        XCTAssertTrue(RecognitionPlanner.keyboardHandsToApp(context(.keyboard, high: true, installed: [.senseVoice, .qwen3])))
        XCTAssertFalse(RecognitionPlanner.keyboardHandsToApp(context(.keyboard, high: true)))
        XCTAssertTrue(RecognitionPlanner.keyboardHasMemory(context(.keyboard, available: 100), captureHeadroomMB: 32))
        XCTAssertFalse(RecognitionPlanner.keyboardHasMemory(context(.keyboard, available: 90), captureHeadroomMB: 32))
        XCTAssertTrue(RecognitionPlanner.keyboardHasMemory(context(.keyboard, installed: [], available: 10), captureHeadroomMB: 32))
    }

    func testWithoutAModelAppleOrOnlineStandsIn() {
        XCTAssertEqual(RecognitionPlanner.plan(context(.app, installed: [])), RecognitionPlan(primary: .appleSpeech, fallback: nil))
        XCTAssertEqual(RecognitionPlanner.plan(context(.app, installed: [], apple: false)).primary, .placeholder)
        XCTAssertEqual(RecognitionPlanner.plan(context(.app, installed: [], online: true)), RecognitionPlan(primary: .online, fallback: .appleSpeech))
    }

    func testOnlineFallsBackToLocalAndNeedsTheNetwork() {
        XCTAssertEqual(RecognitionPlanner.plan(context(.keyboard, choice: .online, online: true)),
                       RecognitionPlan(primary: .online, fallback: .local(.senseVoice)))
        XCTAssertEqual(RecognitionPlanner.plan(context(.keyboard, choice: .online, online: true, network: false)).primary, .local(.senseVoice))
        XCTAssertEqual(RecognitionPlanner.plan(context(.app, choice: .online, online: false)).primary, .local(.senseVoice))
    }

    func testMemoryBudgets() {
        XCTAssertTrue(KeyboardMemoryBudget.fitsRecognition(availableMB: nil))
        XCTAssertFalse(KeyboardMemoryBudget.fitsRecognition(availableMB: 63))
        XCTAssertFalse(KeyboardMemoryBudget.fitsLexicon(availableMB: 80, dictionaryLoaded: false))
        XCTAssertTrue(KeyboardMemoryBudget.fitsLexicon(availableMB: 80, dictionaryLoaded: true))
        XCTAssertTrue(KeyboardMemoryBudget.fitsLexicon(availableMB: 100, dictionaryLoaded: false))
    }
}

final class HistoryMigrationTests: XCTestCase {
    func testWorkPackageTwosJSONMovesIntoSQLiteOnce() throws {
        let directory = try temporaryDirectory()
        defer { try? FileManager.default.removeItem(at: directory) }
        let json = """
        [{"id":"7B0E0E5C-0000-4000-8000-000000000002","createdAt":"2026-11-20T10:00:05Z","text":"第二条","heard":"第二条","engine":"Apple Speech","language":"zh-CN","source":"keyboard","seconds":2.5},
         {"id":"7B0E0E5C-0000-4000-8000-000000000001","createdAt":"2026-11-20T10:00:00Z","text":"First, corrected.","heard":"first corrected","engine":"Placeholder","language":"en-US","source":"app","seconds":1}]
        """
        try Data(json.utf8).write(to: directory.appendingPathComponent("history.json"))
        let store = try HistoryStore.open(path: directory.appendingPathComponent("history.db").path)
        XCTAssertEqual(try LegacyJSONHistory.migrate(folder: directory, into: store), 2)
        XCTAssertFalse(FileManager.default.fileExists(atPath: directory.appendingPathComponent("history.json").path))
        XCTAssertFalse(FileManager.default.fileExists(atPath: directory.appendingPathComponent("history.json.migrating").path))
        let entries = try SQLiteHistoryStore(store: store).recent(limit: 10)
        XCTAssertEqual(entries.map(\.text), ["第二条", "First, corrected."])
        XCTAssertEqual(entries[1].original, "first corrected")
        XCTAssertEqual(entries[0].asrModel, "apple-speech")
        XCTAssertEqual(entries[0].createdAt.timeIntervalSince1970, 1_795_168_805, accuracy: 1)
        XCTAssertEqual(try LegacyJSONHistory.migrate(folder: directory, into: store), 0)
        XCTAssertEqual(try store.count(), 2)
    }

    func testAMigrationCutShortResumesFromTheClaimedFile() throws {
        let directory = try temporaryDirectory()
        defer { try? FileManager.default.removeItem(at: directory) }
        try Data(#"[{"createdAt":"2026-11-20T10:00:00Z","text":"a","heard":"a","engine":"x","language":"en-US"}]"#.utf8)
            .write(to: directory.appendingPathComponent("history.json.migrating"))
        let store = try HistoryStore.open(path: directory.appendingPathComponent("history.db").path)
        XCTAssertEqual(try LegacyJSONHistory.migrate(folder: directory, into: store), 1)
        XCTAssertEqual(try store.count(), 1)
    }
}

final class ModesTests: XCTestCase {
    private var defaults: UserDefaults!
    private var suite: String!

    override func setUp() {
        suite = "spext-tests-\(UUID().uuidString)"
        defaults = UserDefaults(suiteName: suite)
    }

    override func tearDown() {
        defaults.removePersistentDomain(forName: suite)
    }

    func testDefaultsMatchTheDesktop() {
        let store = ModeStore(defaults: defaults, language: "zh-Hans")
        // The desktop's new installs (M4 adds the translation mode, `translate::default_mode`).
        XCTAssertEqual(store.modes.map(\.id), ["transcribe", "transcribe_with_post_process", "mode_translate_en"])
        XCTAssertEqual(store.modes.map(\.name), ["听写", "听写并校正", "说中文出英文"])
        XCTAssertEqual(store.modes.last?.targetLanguage, "en")
        XCTAssertEqual(store.active.id, "transcribe_with_post_process")
        XCTAssertEqual(store.prompts.first?.id, "spext_correct_zh")
        XCTAssertEqual(store.prompts.first?.prompt, defaultCorrectionRules())
        XCTAssertEqual(store.prompt(for: store.active)?.id, "spext_correct_zh")
    }

    func testToggleAndTheStoredJSONUsesTheDesktopsFieldNames() throws {
        let store = ModeStore(defaults: defaults, language: "en")
        XCTAssertEqual(store.toggle().id, "mode_translate_en")
        XCTAssertTrue(store.active.isTranslation)
        XCTAssertEqual(store.toggle().id, "transcribe")
        XCTAssertFalse(store.active.postProcess)
        XCTAssertEqual(store.toggle().id, "transcribe_with_post_process")
        // A mode that can't run here is skipped (translation without an LLM).
        XCTAssertEqual(store.toggle { !$0.isTranslation }.id, "transcribe")
        store.setModes(store.modes)
        let data = try XCTUnwrap(defaults.data(forKey: "spext_modes"))
        let json = try XCTUnwrap(JSONSerialization.jsonObject(with: data) as? [String: Any])
        XCTAssertEqual(json["version"] as? Int, 1)
        let first = try XCTUnwrap((json["modes"] as? [[String: Any]])?.first)
        XCTAssertNotNil(first["post_process"])
        XCTAssertEqual(first["id"] as? String, "transcribe")
        XCTAssertEqual(ModeStore(defaults: defaults).modes, store.modes)
    }
}

final class SecretStoreTests: XCTestCase {
    /// A service name of its own, deleted at the end: never the app's real items.
    func testWritesReadsAndDeletesInTheKeychain() throws {
        let store = KeychainSecretStore(service: "ai.spext.ios.tests.\(UUID().uuidString)", accessGroup: nil)
        do {
            try store.write("sk-one", for: "llm.apiKey")
        } catch {
            throw XCTSkip("no keychain in this test process: \(error)")
        }
        defer { try? store.write(nil, for: "llm.apiKey") }
        XCTAssertEqual(store.read("llm.apiKey"), "sk-one")
        try store.write("sk-two", for: "llm.apiKey")
        XCTAssertEqual(store.read("llm.apiKey"), "sk-two")
        try store.write(nil, for: "llm.apiKey")
        XCTAssertNil(store.read("llm.apiKey"))
    }

    func testMemoryStore() throws {
        let store = MemorySecretStore()
        try store.write("x", for: "a")
        XCTAssertEqual(store.read("a"), "x")
    }
}

// MARK: - Model downloads

@MainActor
final class StubTransport: ModelDownloadTransport {
    var events: ((ModelTransportEvent) -> Void)?
    var started: [(id: String, url: URL, resumeData: Data?, cellular: Bool)] = []
    var paused: [String] = []
    var cancelled: [String] = []
    var pauseData: Data? = Data("resume".utf8)

    func start(id: String, url: URL, resumeData: Data?, allowsCellular: Bool) {
        started.append((id, url, resumeData, allowsCellular))
    }

    func pause(id: String) async -> Data? {
        paused.append(id)
        return pauseData
    }

    func cancel(id: String) { cancelled.append(id) }
    func running() async -> Set<String> { [] }
}

@MainActor
final class ModelDownloaderTests: XCTestCase {
    private var directory: URL!
    private var suite: String!
    private var settings: SpextSettings!

    override func setUp() async throws {
        directory = try temporaryDirectory()
        suite = "spext-tests-\(UUID().uuidString)"
        settings = SpextSettings(defaults: UserDefaults(suiteName: suite))
    }

    override func tearDown() async throws {
        try? FileManager.default.removeItem(at: directory)
        UserDefaults().removePersistentDomain(forName: suite)
    }

    private func downloader(_ transport: StubTransport, free: Int64 = 1 << 40, verify: Bool = true) -> ModelDownloader {
        ModelDownloader(store: ModelStore(directory: directory.appendingPathComponent("Models")), transport: transport,
                        settings: settings, freeSpace: { free }, verify: { _, _ in verify })
    }

    /// A sparse file the model's size (no real bytes on APFS).
    private func downloadedFile(_ model: LocalModel) throws -> URL {
        let url = directory.appendingPathComponent("dl-\(UUID().uuidString)")
        FileManager.default.createFile(atPath: url.path, contents: nil)
        let handle = try FileHandle(forWritingTo: url)
        try handle.truncate(atOffset: UInt64(model.size))
        try handle.close()
        return url
    }

    private func wait(until condition: () -> Bool) async {
        for _ in 0..<200 where !condition() {
            try? await Task.sleep(for: .milliseconds(10))
        }
    }

    func testTheStateMachine() {
        typealias M = ModelDownloadMachine
        XCTAssertEqual(M.reduce(.notDownloaded, .start(total: 10)), .downloading(received: 0, total: 10))
        XCTAssertEqual(M.reduce(.downloading(received: 3, total: 10), .pause), .paused(received: 3, total: 10))
        XCTAssertEqual(M.reduce(.paused(received: 3, total: 10), .resume), .downloading(received: 3, total: 10))
        XCTAssertEqual(M.reduce(.downloading(received: 10, total: 10), .downloaded), .verifying)
        XCTAssertEqual(M.reduce(.verifying, .verified), .installed)
        XCTAssertEqual(M.reduce(.verifying, .checksumMismatch(hasNextURL: false)), .failed(.checksum))
        XCTAssertEqual(M.reduce(.verifying, .checksumMismatch(hasNextURL: true)), .downloading(received: 0, total: 0))
        XCTAssertEqual(M.reduce(.downloading(received: 1, total: 10), .transferFailed(hasNextURL: false)), .failed(.network))
        XCTAssertEqual(M.reduce(.installed, .deleted), .notDownloaded)
        XCTAssertEqual(M.reduce(.installed, .pause), .installed)
        XCTAssertEqual(M.reduce(.failed(.network), .start(total: 5)), .downloading(received: 0, total: 5))
    }

    func testDownloadsPausesResumesVerifiesInstallsAndDeletes() async throws {
        let transport = StubTransport()
        let models = downloader(transport)
        var changes = 0
        models.onModelsChanged = { changes += 1 }
        let model = LocalModel.senseVoiceSmall
        models.start(model)
        XCTAssertEqual(transport.started.count, 1)
        XCTAssertEqual(transport.started[0].url.host(), "huggingface.co")
        XCTAssertTrue(transport.started[0].url.path().contains(model.revision))
        XCTAssertFalse(transport.started[0].cellular, "Wi-Fi only by default")
        let id = transport.started[0].id
        transport.events?(.progress(id: id, received: 1_000, total: model.size))
        XCTAssertEqual(models.state(of: model), .downloading(received: 1_000, total: model.size))

        models.pause(model)
        XCTAssertEqual(models.state(of: model), .paused(received: 1_000, total: model.size))
        await wait { !transport.paused.isEmpty }
        transport.events?(.failed(id: id, resumeData: nil))
        XCTAssertEqual(models.state(of: model), .paused(received: 1_000, total: model.size), "a pause's cancel is not a failure")
        models.resume(model)
        XCTAssertEqual(transport.started.count, 2)
        XCTAssertEqual(transport.started[1].resumeData, Data("resume".utf8))

        transport.events?(.finished(id: id, file: try downloadedFile(model)))
        XCTAssertEqual(models.state(of: model), .verifying)
        await wait { models.state(of: model) == .installed }
        XCTAssertEqual(models.state(of: model), .installed)
        XCTAssertTrue(models.store.isInstalled(model))
        XCTAssertEqual(models.bytesUsed, model.size)
        XCTAssertEqual(changes, 1)

        models.delete(model)
        XCTAssertEqual(models.state(of: model), .notDownloaded)
        XCTAssertFalse(models.store.isInstalled(model))
        XCTAssertEqual(changes, 2)
    }

    func testABadChecksumTriesTheNextAddressThenFails() async throws {
        let transport = StubTransport()
        settings.modelMirror = "https://hf-mirror.com"
        settings.wifiOnly = false
        let models = downloader(transport, verify: false)
        let model = LocalModel.senseVoiceSmall
        models.start(model)
        XCTAssertEqual(transport.started.map { $0.url.host() }, ["hf-mirror.com"])
        XCTAssertTrue(transport.started[0].cellular)
        for expected in ["huggingface.co", "blob.handy.computer"] {
            let id = transport.started.last!.id
            let file = try downloadedFile(model)
            transport.events?(.finished(id: id, file: file))
            await wait { transport.started.last?.url.host() == expected }
            XCTAssertEqual(transport.started.last?.url.host(), expected)
            XCTAssertFalse(FileManager.default.fileExists(atPath: file.path), "a bad file is deleted")
        }
        transport.events?(.finished(id: transport.started.last!.id, file: try downloadedFile(model)))
        await wait { models.state(of: model) == .failed(.checksum) }
        XCTAssertEqual(models.state(of: model), .failed(.checksum))
        XCTAssertFalse(models.store.isInstalled(model))
    }

    func testNetworkFailuresMoveOnAndStaleEventsAreIgnored() async throws {
        let transport = StubTransport()
        let models = downloader(transport)
        let model = LocalModel.qwen3ASR
        models.start(model)
        let first = transport.started[0].id
        transport.events?(.failed(id: first, resumeData: nil))
        XCTAssertEqual(transport.started.count, 2)
        // A late event from the first address changes nothing.
        transport.events?(.progress(id: first, received: 5, total: 10))
        XCTAssertEqual(models.state(of: model), .downloading(received: 0, total: 0))
        transport.events?(.failed(id: transport.started[1].id, resumeData: nil))
        XCTAssertEqual(models.state(of: model), .failed(.network))
    }

    func testNotEnoughSpace() {
        let transport = StubTransport()
        let models = downloader(transport, free: 100 << 20)
        models.start(.senseVoiceSmall)
        XCTAssertEqual(models.state(of: .senseVoiceSmall), .failed(.disk))
        XCTAssertTrue(transport.started.isEmpty)
    }

    func testMirrorAddresses() {
        XCTAssertEqual(ModelMirror.normalize(""), .some(nil))
        XCTAssertEqual(ModelMirror.normalize(" https://hf-mirror.com/ "), .some("https://hf-mirror.com"))
        XCTAssertNil(ModelMirror.normalize("ftp://x"))
        let urls = LocalModel.senseVoiceSmall.downloadURLs(mirror: nil).map(\.absoluteString)
        XCTAssertEqual(urls, [
            "https://huggingface.co/handy-computer/SenseVoiceSmall-gguf/resolve/4a08b8e900b38a977e32eb08d5d0697d6e72ba04/SenseVoiceSmall-Q8_0.gguf",
            "https://blob.handy.computer/handy-computer/SenseVoiceSmall-gguf/4a08b8e900b38a977e32eb08d5d0697d6e72ba04/SenseVoiceSmall-Q8_0.gguf",
        ])
    }
}

// MARK: - Real models

/// Runs only when `SPEXT_TEST_MODELS` names a folder with the GGUF models
/// (`~/.cache/spext-eval/models`; through `simctl spawn`, set `SIMCTL_CHILD_SPEXT_TEST_MODELS`)
/// and `SPEXT_TEST_AUDIO` an ASCEND folder (`manifest.jsonl` + `wav/`). Skipped in CI.
final class RealModelTests: XCTestCase {
    private struct Case: Decodable {
        let id: String
        let ref: String
        let duration: Double
    }

    private func folders() throws -> (models: URL, audio: URL) {
        let env = ProcessInfo.processInfo.environment
        guard let models = env["SPEXT_TEST_MODELS"], let audio = env["SPEXT_TEST_AUDIO"] else {
            throw XCTSkip("set SPEXT_TEST_MODELS and SPEXT_TEST_AUDIO")
        }
        return (URL(fileURLWithPath: models), URL(fileURLWithPath: audio))
    }

    private func cases(_ audio: URL, count: Int) throws -> [Case] {
        let lines = try String(contentsOf: audio.appendingPathComponent("manifest.jsonl"), encoding: .utf8).split(separator: "\n")
        let all = lines.compactMap { try? JSONDecoder().decode(Case.self, from: Data($0.utf8)) }
        // The longest first: VAD splits them into segments.
        return Array(all.sorted { $0.duration > $1.duration }.prefix(count))
    }

    private static func mb() -> String {
        let m = ProcessMemory.footprintMB()
        return String(format: "%.1f MB (peak %.1f)", m.current, m.peak)
    }

    /// The keyboard's path, one stage at a time: recognition with SenseVoice (model loaded for
    /// the dictation and freed after), then the rule layer and the lexicon. Prints the footprint
    /// after each stage (`MEMORY …` lines). Simulator numbers: see docs/m6.md for what they mean.
    func testKeyboardPathWithSenseVoiceAndItsMemory() async throws {
        let (models, audio) = try folders()
        let modelURL = models.appendingPathComponent(LocalModel.senseVoiceSmall.fileName)
        guard FileManager.default.fileExists(atPath: modelURL.path) else { throw XCTSkip("no SenseVoice") }
        let directory = try temporaryDirectory()
        defer { try? FileManager.default.removeItem(at: directory) }
        print("MEMORY start \(Self.mb())")
        for item in try cases(audio, count: 3) {
            let recognizer = TranscribeCppRecognizer(model: .senseVoiceSmall, modelURL: modelURL, language: "zh-CN", keepsModelLoaded: false)
            recognizer.onStage = { stage in print("MEMORY \(item.id) \(stage) \(Self.mb())") }
            let wav = audio.appendingPathComponent("wav/\(item.id).wav")
            let result = try await recognizer.transcribe(wav, hints: [])
            print("ASR \(item.id) \(String(format: "%.1f", item.duration)) s ref=\(item.ref) hyp=\(result.text) latency=\(result.record.latencyMs ?? 0) ms")
            XCTAssertFalse(result.text.isEmpty)
            XCTAssertFalse(recognizer.isLoaded)
            XCTAssertEqual(result.record.model, "handy-computer/SenseVoiceSmall-gguf/SenseVoiceSmall-Q8_0.gguf")
        }
        print("MEMORY recognition done \(Self.mb())")
        let lexicon = try Lexicon.open(path: directory.appendingPathComponent("spext.db").path)
        _ = try lexicon.addPair(wrong: "卡夫卡", right: "Kafka", confirmed: true)
        print("MEMORY lexicon opened \(Self.mb()) dictionary=\(dictionaryLoaded())")
        let replaced = try lexicon.applyReplacements(text: applyRules(text: "嗯我们用卡夫卡做队列", removeFillers: true))
        XCTAssertEqual(replaced.text, "我们用Kafka做队列")
        print("MEMORY lexicon index built \(Self.mb()) dictionary=\(dictionaryLoaded())")
        _ = try lexicon.hints(ruleText: replaced.text)
        print("MEMORY hints \(Self.mb())")
        lexicon.close()
        print("MEMORY lexicon closed \(Self.mb())")
        // The next dictation in the same keyboard process: jieba's dictionary stays loaded.
        let again = TranscribeCppRecognizer(model: .senseVoiceSmall, modelURL: modelURL, language: "zh-CN", keepsModelLoaded: false)
        again.onStage = { stage in print("MEMORY second dictation \(stage) \(Self.mb())") }
        let first = try XCTUnwrap(try cases(audio, count: 1).first)
        _ = try await again.transcribe(audio.appendingPathComponent("wav/\(first.id).wav"), hints: [])
    }

    func testHighAccuracyWithQwen3InTheApp() async throws {
        let (models, audio) = try folders()
        let modelURL = models.appendingPathComponent(LocalModel.qwen3ASR.fileName)
        guard FileManager.default.fileExists(atPath: modelURL.path) else { throw XCTSkip("no Qwen3-ASR") }
        print("MEMORY qwen start \(Self.mb())")
        let recognizer = TranscribeCppRecognizer(model: .qwen3ASR, modelURL: modelURL, language: "zh-CN", keepsModelLoaded: true)
        recognizer.onStage = { stage in print("MEMORY qwen \(stage) \(Self.mb())") }
        for item in try cases(audio, count: 2) {
            let result = try await recognizer.transcribe(audio.appendingPathComponent("wav/\(item.id).wav"), hints: [])
            print("ASR qwen \(item.id) \(String(format: "%.1f", item.duration)) s ref=\(item.ref) hyp=\(result.text) latency=\(result.record.latencyMs ?? 0) ms")
            XCTAssertFalse(result.text.isEmpty)
        }
        XCTAssertTrue(recognizer.isLoaded)
        recognizer.unload()
        print("MEMORY qwen unloaded \(Self.mb())")
    }

    /// The keyboard's WebView capture writes 48 kHz: the loader resamples to 16 kHz.
    func testAudioLoaderResamples() throws {
        let directory = try temporaryDirectory()
        defer { try? FileManager.default.removeItem(at: directory) }
        let url = directory.appendingPathComponent("48k.wav")
        let format = try XCTUnwrap(AVAudioFormat(commonFormat: .pcmFormatInt16, sampleRate: 48_000, channels: 1, interleaved: true))
        let buffer = try XCTUnwrap(AVAudioPCMBuffer(pcmFormat: format, frameCapacity: 48_000))
        buffer.frameLength = 48_000
        for i in 0..<48_000 { buffer.int16ChannelData![0][i] = Int16(sin(Double(i) / 10) * 5_000) }
        do {
            let file = try AVAudioFile(forWriting: url, settings: format.settings, commonFormat: .pcmFormatInt16, interleaved: true)
            try file.write(from: buffer)
            file.close()
        }
        let samples = try AudioLoader.load16kMono(url)
        XCTAssertEqual(Double(samples.count), 16_000, accuracy: 200)
    }
}
