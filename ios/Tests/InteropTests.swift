import SpextCore
import XCTest

// The iPhone side of the sync interop test (docs/m6.md, work package 4), run by
// tools/run-interop.sh between the "desktop device" phases of
// crates/spext-ffi/tests/ios_desktop.rs, against the reference server on 127.0.0.1. Skipped
// unless SPEXT_INTEROP_PHASE (ios-join / ios-final) and SPEXT_INTEROP_DIR are set.
//
// The iPhone here is the app's own code: SyncService (preview → confirm), the App Group's
// databases (HistoryStore, Lexicon), ModeStore through ModeSyncDocs, the dictation pipeline
// with a fake LLM, HistoryEditor and the lexicon's learning.

/// The sync key in a file of the test's directory (the real app keeps it in the keychain).
final class FileSyncKeyStore: SyncKeyStoring, @unchecked Sendable {
    let directory: URL
    init(_ directory: URL) { self.directory = directory }
    private func url(_ space: String) -> URL { directory.appendingPathComponent("key-\(space).txt") }
    func read(space: String) -> Result<String?, SyncUIError> { .success(try? String(contentsOf: url(space), encoding: .utf8)) }
    func write(_ code: String, space: String) throws { try code.write(to: url(space), atomically: true, encoding: .utf8) }
    func delete(space: String) { try? FileManager.default.removeItem(at: url(space)) }
}

@MainActor
final class InteropTests: XCTestCase {
    private static let suite = "spext-interop-ios"
    private let d1 = "handy-1764800000.wav"
    private let d2 = "handy-1764800050.wav"
    private let d3 = "handy-1764800070.wav"
    private let d4 = "handy-1764800900.wav"

    private struct Env {
        var phase: String
        var shared: URL
        var ios: URL { shared.appendingPathComponent("ios", isDirectory: true) }
    }

    private func env() throws -> Env {
        let e = ProcessInfo.processInfo.environment
        guard let phase = e["SPEXT_INTEROP_PHASE"], let dir = e["SPEXT_INTEROP_DIR"] else {
            throw XCTSkip("run by tools/run-interop.sh")
        }
        return Env(phase: phase, shared: URL(fileURLWithPath: dir))
    }

    private func service(_ env: Env, defaults: UserDefaults) -> SyncService {
        SyncService(.init(
            files: SpextFiles(directory: env.ios),
            keys: FileSyncKeyStore(env.ios),
            config: SyncConfigStore(defaults: defaults),
            modes: ModeStore(defaults: defaults, language: "zh-Hans"),
            transport: { URLSessionTransport(timeout: 20) },
            schedules: false,
            platform: "ios"
        ))
    }

    func testInterop() async throws {
        let env = try env()
        switch env.phase {
        case "ios-join": try await join(env)
        case "ios-final": try await final(env)
        default: XCTFail("unknown phase \(env.phase)")
        }
    }

    private func join(_ env: Env) async throws {
        try FileManager.default.createDirectory(at: env.ios, withIntermediateDirectories: true)
        let files = SpextFiles(directory: env.ios)
        let history = try HistoryStore.open(path: files.history.path)
        let lexicon = try Lexicon.open(path: files.lexicon.path)
        let defaults = try XCTUnwrap(UserDefaults(suiteName: Self.suite))
        defaults.removePersistentDomain(forName: Self.suite)
        let modes = ModeStore(defaults: defaults, language: "zh-Hans")

        // A keyboard dictation from before sync was on.
        let beforeJoin = try SQLiteHistoryStore(store: history).append(DictationRecord(
            ruleText: "键盘里先有的一条", corrected: nil, prompt: nil, correctionRequested: false,
            language: "zh-CN", mode: HistoryModeValue(id: "transcribe", name: "听写"), correction: nil,
            recognition: .local(model: "sensevoice-small")
        ))

        let sync = service(env, defaults: defaults)
        let link = try String(contentsOf: env.shared.appendingPathComponent("link.txt"), encoding: .utf8)
        await sync.previewJoin(text: link, server: nil)
        guard case .preview(let preview, let upload) = sync.join else { return XCTFail("no preview: \(sync.join)") }
        XCTAssertEqual(preview.host, "127.0.0.1")
        XCTAssertFalse(preview.secure)
        XCTAssertGreaterThanOrEqual(preview.localRecords, 1)
        XCTAssertTrue(upload)
        XCTAssertFalse(sync.config.isOn, "a preview joins nothing")
        let joined = await sync.confirmJoin(deviceName: "iPhone")
        XCTAssertTrue(joined, "\(sync.join) \(String(describing: sync.actionError))")
        XCTAssertEqual(sync.join, .done)
        XCTAssertTrue(sync.config.isOn)
        guard case .idle = sync.phase else { return XCTFail("\(sync.phase)") }

        // The desktop's history, edits, translations, lexicon, modes and prompts are here.
        let e1 = try XCTUnwrap(try history.get(fileName: d1))
        XCTAssertEqual(e1.finalText, "我们用 Kafka 做消息队列，周五上线。")
        XCTAssertEqual(e1.editedText, "我们用 Kafka 做消息队列，周五上线。")
        XCTAssertEqual(e1.mode?.id, "transcribe_with_post_process")
        let e2 = try XCTUnwrap(try history.get(fileName: d2))
        XCTAssertEqual(e2.translation?.status, "translated")
        XCTAssertEqual(e2.postProcessedText, "The meeting is at 10 a.m. tomorrow.")
        XCTAssertEqual(HistoryVersions(HistoryEntry(e2)).versions.map(\.kind), ["original", "translated"])
        XCTAssertNotNil(try history.get(fileName: d3))
        let device = try XCTUnwrap(sync.status?.device)
        XCTAssertEqual(try history.remoteEntries(fileNames: [d1, beforeJoin], device: device), [d1])
        XCTAssertTrue(try lexicon.listTerms().contains { $0.term == "Kafka" })
        XCTAssertTrue(try lexicon.listPairs(withStatus: false).contains { $0.wrong == "卡夫卡" && $0.right == "Kafka" })
        let ja = try XCTUnwrap(modes.modes.first { $0.id == "mode_desk_ja" })
        XCTAssertEqual(ja.targetLanguage, "ja")
        XCTAssertNotNil(ja.syncExtras["future_field"])
        XCTAssertNil(ja.activation, "a desktop's shortcut isn't synced")
        XCTAssertEqual(modes.prompts.first { $0.id == "p_desk" }?.prompt, "整理成会议纪要。")

        // The iPhone works: a voice translation (fake LLM), an edit the lexicon learns from, an
        // Undo correction, an edit of the desktop's translation, an accepted continuation, a
        // renamed and a new mode, a delete.
        struct Fixed: SpeechRecognizing {
            var engineName: String { "Fixed" }
            func transcribe(_ audioURL: URL, hints: [String]) async throws -> RecognitionResult {
                RecognitionResult(text: "我们明天开会", language: "zh-CN", engine: engineName)
            }
        }
        let translateMode = try XCTUnwrap(modes.modes.first { $0.id == SpextMode.translateEnglishID })
        let corrector = SpextCorrector(
            options: .init(mode: translateMode, rules: "", removeFillers: true,
                           endpoint: LLMEndpoint(baseURL: "http://127.0.0.1:9/v1", model: "fake", apiKey: nil),
                           budgetMs: 2_000, networkAllowed: true, translationBaseMs: 2_000),
            lexicon: lexicon, lexiconAllowed: { true }, llm: LLMClient(http: StubHTTP.chat("We'll meet tomorrow."))
        )
        let pipeline = DictationPipeline(recognizer: Fixed(), corrector: corrector, history: SQLiteHistoryStore(store: history), mode: translateMode)
        let translated = try await pipeline.run(env.ios.appendingPathComponent("a.wav"), seconds: 2, source: .keyboard)
        XCTAssertEqual(translated.note, "translated")

        let editor = HistoryEditor(history: history, lexicon: lexicon)
        let learnedID = try SQLiteHistoryStore(store: history).append(DictationRecord(
            ruleText: "我们用非书开会", corrected: nil, prompt: nil, correctionRequested: false, language: "zh-CN",
            mode: nil, correction: nil, recognition: .local(model: "sensevoice-small")
        ))
        let learnedText = "我们用飞书开会"
        let learned = try editor.save(entry: learnedID, text: learnedText)
        let pair = try XCTUnwrap(learned.learned.first, "\(learned)")
        let rule = "明天\(pair.wrong)讨论"
        let rejectedID = try SQLiteHistoryStore(store: history).append(DictationRecord(
            ruleText: rule, corrected: "明天\(pair.right)讨论", prompt: nil, correctionRequested: true, language: "zh-CN",
            mode: nil, correction: CorrectionRecordValue(status: "corrected", reason: nil, latencyMs: 9),
            recognition: .local(model: "sensevoice-small")
        ))
        try SQLiteHistoryStore(store: history).recordUndo(id: rejectedID, original: rule)
        LearningQueue(directory: env.ios).enqueue(rejectedID)
        XCTAssertEqual(LearningQueue(directory: env.ios).process(with: editor), 1)
        XCTAssertEqual(try editor.save(entry: d2, text: "The meeting is at 10:30 a.m. tomorrow.").outcome, "translated")
        try lexicon.recordAccepted(text: "see you tomorrow", app: "")
        var renamed = ja
        renamed.name = "日文"
        renamed.enabled = false
        modes.save(renamed)
        let newMode = SpextMode(id: ModeStore.newID(), name: "翻译成法文", postProcess: true, targetLanguage: "fr", updatedAt: 0)
        modes.save(newMode)
        try editor.delete(entry: d3)

        let report = await sync.syncNow()
        let r = try XCTUnwrap(report, "\(sync.phase)")
        XCTAssertGreaterThan(r.pushed, 5)
        let ids: [String: String] = [
            "before_join": beforeJoin, "translated": try XCTUnwrap(translated.entryID), "learned": learnedID,
            "learned_text": learnedText, "rejected": rejectedID, "pair_wrong": pair.wrong, "pair_right": pair.right,
            "new_mode": newMode.id,
        ]
        try JSONSerialization.data(withJSONObject: ids).write(to: env.shared.appendingPathComponent("ios-ids.json"))
        sync.suspend()
        history.close()
        lexicon.close()
    }

    private func final(_ env: Env) async throws {
        let files = SpextFiles(directory: env.ios)
        let history = try HistoryStore.open(path: files.history.path)
        let defaults = try XCTUnwrap(UserDefaults(suiteName: Self.suite))
        defer { defaults.removePersistentDomain(forName: Self.suite) }
        let modes = ModeStore(defaults: defaults, language: "zh-Hans")
        let sync = service(env, defaults: defaults)
        XCTAssertTrue(sync.config.isOn)
        // Coming back: the key from its store, the account to the engine, then a sync.
        sync.resume()
        for _ in 0..<50 where sync.phase == .off || sync.phase == .keyUnavailable {
            try await Task.sleep(for: .milliseconds(100))
        }
        try await Task.sleep(for: .milliseconds(300))
        let report = await sync.syncNow()
        XCTAssertNotNil(report, "\(sync.phase)")
        XCTAssertTrue(report?.changed.contains("entry") == true, "\(String(describing: report))")

        // The desktop's delete reached the iPhone; its new entry and prompt too; what's this
        // device's stayed (the renamed mode is still off here).
        XCTAssertNil(try history.get(fileName: d1))
        XCTAssertNotNil(try history.get(fileName: d4))
        XCTAssertEqual(modes.prompts.first { $0.id == "p_desk" }?.prompt, "整理成会议纪要，列出待办。")
        let ja = try XCTUnwrap(modes.modes.first { $0.id == "mode_desk_ja" })
        XCTAssertEqual(ja.name, "日文")
        XCTAssertFalse(ja.enabled)

        await sync.loadDevices()
        XCTAssertEqual(sync.devices.count, 2)
        XCTAssertTrue(sync.devices.allSatisfy(\.verified))
        XCTAssertEqual(sync.devices.first { !$0.thisDevice }?.platform, "macos")

        // Stop and wipe the server: the key goes, the local data stays.
        let stopped = await sync.stop(wipeServer: true)
        XCTAssertTrue(stopped, "\(String(describing: sync.actionError))")
        XCTAssertEqual(sync.phase, .off)
        XCTAssertFalse(sync.config.isOn)
        XCTAssertNotNil(try history.get(fileName: d4))
        let keys = try FileManager.default.contentsOfDirectory(atPath: env.ios.path).filter { $0.hasPrefix("key-") }
        XCTAssertTrue(keys.isEmpty, "\(keys)")
        history.close()
    }
}

/// The Sync page's actions against the reference server (run by tools/run-interop.sh with
/// SPEXT_SYNC_TEST_SERVER): start, preview and cancel, join without uploading then upload,
/// revoke (the revoked device stops), an unreadable key put back with the sync code, Lost device
/// (revoke + a new key), and stop with wiping the server. Two or three "iPhones", each with its
/// own folder, settings and in-memory key store.
@MainActor
final class SyncServiceTests: XCTestCase {
    private var made: [(URL, String)] = []

    override func tearDown() async throws {
        for (dir, suite) in made {
            try? FileManager.default.removeItem(at: dir)
            UserDefaults(suiteName: suite)?.removePersistentDomain(forName: suite)
        }
        made = []
    }

    private struct Phone {
        let sync: SyncService
        let keys: MemorySyncKeyStore
        let history: HistoryStore
        let files: SpextFiles
        let defaults: UserDefaults
    }

    private func phone(_ name: String, keys: MemorySyncKeyStore = MemorySyncKeyStore(), reuse: Phone? = nil) throws -> Phone {
        let dir = reuse?.files.directory ?? FileManager.default.temporaryDirectory.appendingPathComponent("spext-sync-\(name)-\(UUID().uuidString)")
        let suite = "spext-sync-test-\(name)"
        if reuse == nil {
            try FileManager.default.createDirectory(at: dir, withIntermediateDirectories: true)
            UserDefaults(suiteName: suite)?.removePersistentDomain(forName: suite)
            made.append((dir, suite))
        }
        let defaults = try XCTUnwrap(UserDefaults(suiteName: suite))
        let files = SpextFiles(directory: dir)
        let sync = SyncService(.init(
            files: files, keys: keys, config: SyncConfigStore(defaults: defaults),
            modes: ModeStore(defaults: defaults, language: "zh-Hans"),
            transport: { URLSessionTransport(timeout: 20) }, schedules: false, platform: "ios"
        ))
        return Phone(sync: sync, keys: keys, history: try reuse?.history ?? HistoryStore.open(path: files.history.path),
                     files: files, defaults: defaults)
    }

    private func dictate(_ p: Phone, _ text: String) throws -> String {
        try SQLiteHistoryStore(store: p.history).append(DictationRecord(
            ruleText: text, corrected: nil, prompt: nil, correctionRequested: false, language: "zh-CN",
            mode: nil, correction: nil, recognition: .local(model: "sensevoice-small")
        ))
    }

    private func waitWhile(_ condition: () -> Bool) async throws {
        for _ in 0..<100 where condition() { try await Task.sleep(for: .milliseconds(50)) }
    }

    func testTheSyncPageActions() async throws {
        guard let server = ProcessInfo.processInfo.environment["SPEXT_SYNC_TEST_SERVER"] else {
            throw XCTSkip("needs a reference server (tools/run-interop.sh)")
        }
        let a = try phone("a")
        // A LAN http:// address needs the insecure switch: nothing starts.
        let refused = await a.sync.start(server: "http://192.168.1.5:8787", invite: nil, deviceName: "A")
        XCTAssertFalse(refused)
        XCTAssertEqual(a.sync.actionError?.code, "bad_server")
        XCTAssertFalse(a.sync.config.isOn)

        _ = try dictate(a, "第一台手机上的一条")
        let started = await a.sync.start(server: server, invite: nil, deviceName: "A")
        XCTAssertTrue(started, "\(String(describing: a.sync.actionError))")
        let spaceA = try XCTUnwrap(a.sync.config.spaceID)
        guard case .success(let codeA?) = a.keys.read(space: spaceA) else { return XCTFail("no key") }
        XCTAssertNil(a.defaults.dictionaryRepresentation().values.compactMap { $0 as? Data }
            .first { String(data: $0, encoding: .utf8)?.contains(codeA) == true }, "the key stays out of settings")
        let link = try XCTUnwrap(a.sync.pairing()?.link)

        // B: preview, cancel (nothing joined), preview again, join without uploading, then upload.
        let b = try phone("b")
        let bOwn = try dictate(b, "第二台手机原来的一条")
        await b.sync.previewJoin(text: link, server: nil)
        XCTAssertTrue(b.sync.join.isPreview)
        await b.sync.cancelJoin()
        XCTAssertFalse(b.sync.config.isOn)
        let early = await b.sync.confirmJoin(deviceName: "B")
        XCTAssertFalse(early, "no joining without a preview")
        b.sync.resetJoin()
        await b.sync.previewJoin(text: link, server: nil)
        b.sync.setUploadExisting(false)
        let joined = await b.sync.confirmJoin(deviceName: "B")
        XCTAssertTrue(joined, "\(b.sync.join)")
        XCTAssertTrue(b.sync.config.skippedUpload)
        XCTAssertTrue(try b.history.list(offset: 0, limit: 10, query: nil).contains { $0.transcriptionText == "第一台手机上的一条" })
        await a.sync.syncNow()
        XCTAssertNil(try a.history.get(fileName: bOwn), "B's own entry stayed home")
        await b.sync.uploadExisting()
        XCTAssertFalse(b.sync.config.skippedUpload)
        await a.sync.syncNow()
        XCTAssertNotNil(try a.history.get(fileName: bOwn))

        // A revokes B: B's next sync stops for good, with the page's text and what to do.
        await a.sync.loadDevices()
        XCTAssertEqual(a.sync.devices.count, 2)
        let bID = try XCTUnwrap(a.sync.devices.first { !$0.thisDevice }?.id)
        await a.sync.revoke(bID)
        XCTAssertNil(a.sync.actionError)
        let afterRevoke = await b.sync.syncNow()
        XCTAssertNil(afterRevoke)
        guard case .stopped(let why) = b.sync.phase else { return XCTFail("\(b.sync.phase)") }
        XCTAssertEqual(why.code, "revoked")
        XCTAssertEqual(b.sync.config.stoppedCode, "revoked")
        XCTAssertNotNil(SyncLogic.fixKey("revoked"))
        let automatic = await b.sync.syncNow(manual: false)
        XCTAssertNil(automatic, "automatic sync stays stopped")

        // A's key can't be read (a locked keychain, a restore): the settings stay; a wrong code
        // is refused; the right one puts it back and sync goes on.
        a.sync.suspend()
        let lockedKeys = MemorySyncKeyStore()
        lockedKeys.unavailable = true
        let a2 = try phone("a", keys: lockedKeys, reuse: a)
        a2.sync.resume()
        XCTAssertEqual(a2.sync.phase, .keyUnavailable)
        XCTAssertTrue(a2.sync.config.isOn)
        lockedKeys.unavailable = false
        let wrong = await a2.sync.restoreKey(generateSyncKey())
        XCTAssertFalse(wrong)
        XCTAssertEqual(a2.sync.actionError?.code, "wrong_space")
        let restored = await a2.sync.restoreKey(link)
        XCTAssertTrue(restored)
        try await waitWhile { a2.sync.phase == .keyUnavailable || a2.sync.status == nil }
        let resumed = await a2.sync.syncNow()
        XCTAssertNotNil(resumed, "\(a2.sync.phase)")

        // Lost device: C joins, then is reported lost: revoked, a new key (stored before shown).
        let c = try phone("c")
        await c.sync.previewJoin(text: link, server: nil)
        let cJoined = await c.sync.confirmJoin(deviceName: "C")
        XCTAssertTrue(cJoined)
        await a2.sync.loadDevices()
        let cID = try XCTUnwrap(a2.sync.devices.first { $0.name == "C" && !$0.revoked }?.id)
        await a2.sync.lostDevice(cID)
        let rotation = try XCTUnwrap(a2.sync.rotated, "\(String(describing: a2.sync.actionError))")
        XCTAssertNotEqual(rotation.pairing.spaceId, spaceA)
        XCTAssertEqual(a2.sync.config.spaceID, rotation.pairing.spaceId)
        guard case .success(let newCode?) = lockedKeys.read(space: rotation.pairing.spaceId) else { return XCTFail("new key not stored") }
        XCTAssertEqual(newCode, rotation.pairing.keyCode)
        guard case .success(nil) = lockedKeys.read(space: spaceA) else { return XCTFail("old key kept") }
        let lost = await c.sync.syncNow()
        XCTAssertNil(lost)
        XCTAssertTrue(["revoked", "space_closed"].contains(c.sync.config.stoppedCode ?? ""), "\(c.sync.phase)")

        // Stop and wipe: the key goes, the history stays.
        let stopped = await a2.sync.stop(wipeServer: true)
        XCTAssertTrue(stopped, "\(String(describing: a2.sync.actionError))")
        XCTAssertEqual(a2.sync.phase, .off)
        XCTAssertNil(a2.sync.config.spaceID)
        guard case .success(nil) = lockedKeys.read(space: rotation.pairing.spaceId) else { return XCTFail("key kept after stop") }
        XCTAssertNotNil(try a.history.get(fileName: bOwn))
        for p in [a, b, c] { p.sync.suspend(); p.history.close() }
        a2.sync.suspend()
    }
}
