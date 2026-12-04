import Foundation
import XCTest

@testable import SpextCore

/// 每个测试一个临时的「App Group 目录」。
class SpextTestCase: XCTestCase {
    var files: SpextFiles!

    override func setUpWithError() throws {
        let dir = FileManager.default.temporaryDirectory
            .appendingPathComponent("spext-tests-\(UUID().uuidString)", isDirectory: true)
        try FileManager.default.createDirectory(at: dir, withIntermediateDirectories: true)
        files = SpextFiles(directory: dir)
    }

    override func tearDownWithError() throws {
        try? FileManager.default.removeItem(at: files.directory)
    }

    func entry(_ raw: String, _ final: String? = nil, app: String? = nil) -> NewHistoryEntry {
        NewHistoryEntry(
            timestamp: 0, title: "", transcriptionText: raw, postProcessedText: final,
            postProcessPrompt: nil, postProcessRequested: final != nil, sourceName: app, language: "zh",
            languageSource: nil, mode: HistoryMode(id: "correct", name: "听写并校正"),
            correction: final == nil ? nil : HistoryCorrection(status: "corrected", reason: nil, latencyMs: 300),
            asr: HistoryAsr(engine: "local", provider: nil, model: "sensevoice-small", error: nil, latencyMs: 80),
            translation: nil)
    }
}

final class CorrectionTests: SpextTestCase {
    func testRulesPromptAndOutputCheck() {
        XCTAssertFalse(spextCoreVersion().isEmpty)
        let rule = applyRules(text: "嗯那个我们明天开会", removeFillers: true)
        XCTAssertFalse(rule.contains("嗯"))
        let req = buildCorrectionRequest(rules: "", transcript: rule, hints: [])
        XCTAssertTrue(req.user.contains(rule))
        XCTAssertFalse(req.system.isEmpty)

        let ok = finishCorrection(ruleText: rule, systemPrompt: req.system, reply: .output(text: "我们明天开会。"))
        XCTAssertEqual(ok.status, "corrected")
        XCTAssertEqual(ok.text, "我们明天开会。")
        let bad = finishCorrection(
            ruleText: rule, systemPrompt: req.system, reply: .output(text: "以下是修改后的文字：我们明天开会。"))
        XCTAssertEqual(bad.status, "fallback")
        XCTAssertEqual(bad.reason, "looks_like_reply")
        XCTAssertEqual(bad.text, rule)
        XCTAssertEqual(finishCorrection(ruleText: rule, systemPrompt: req.system, reply: .timeout).reason, "timeout")
        XCTAssertTrue(correctionFallbackReasons().contains("looks_like_reply"))

        let undo = undoPlan(pasted: "我们周四开会。", original: "我们周三开会", trailingSpace: false)
        XCTAssertEqual(undo?.backspaces, 4)
        XCTAssertEqual(undo?.insert, "三开会")
    }

    func testLexiconHintsGoIntoThePrompt() throws {
        let lexicon = try Lexicon.open(path: files.lexicon.path)
        _ = try lexicon.addPair(wrong: "会画", right: "会话", confirmed: true)
        let text = "这个会画太长了"
        let hints = try lexicon.hints(ruleText: text)
        let hint = try XCTUnwrap(hints.first { $0.suggestion == "会话" }, "\(hints)")
        // 偏移是 UTF-8 字节
        let bytes = Array(text.utf8)
        XCTAssertEqual(String(decoding: bytes[Int(hint.start)..<Int(hint.end)], as: UTF8.self), "会画")
        let req = buildCorrectionRequest(rules: "", transcript: text, hints: hints)
        XCTAssertTrue(req.user.hasPrefix("<hints>"), req.user)
    }
}

final class TranslateTests: SpextTestCase {
    func testVoiceTranslationRoundTrip() throws {
        let src = "帮我看一下这个 PR 为什么 CI 没过"
        XCTAssertEqual(detectLanguage(text: src), "zh-Hans")
        XCTAssertFalse(try alreadyInTarget(text: src, targetValue: "en"))
        let terms = protectedTerms(source: src, lexiconTerms: [])
        XCTAssertTrue(terms.contains("PR"))
        let req = try voiceTranslateRequest(targetValue: "en", transcript: src, terms: terms, hints: [])
        let ok = try finishTranslation(
            source: src, targetValue: "en", terms: terms, systemPrompt: req.system,
            reply: .output(text: "Can you check why this PR didn't pass CI?"))
        XCTAssertEqual(ok.text, "Can you check why this PR didn't pass CI?")
        // 原样返回（没翻）要被拦下
        let same = try finishTranslation(
            source: src, targetValue: "en", terms: terms, systemPrompt: req.system, reply: .output(text: src))
        XCTAssertNil(same.text)
        XCTAssertTrue(same.llmAnswered)
        XCTAssertThrowsError(try textTranslateRequest(targetValue: "", text: "x", terms: []))
        XCTAssertFalse(translationLanguages().isEmpty)
    }

    func testLongTextSplitsAndJoins() throws {
        let text = "第一句话。第二句话。\n\n第三段。"
        let pieces = splitForTranslation(text: text, maxChars: 6)
        XCTAssertGreaterThan(pieces.count, 1)
        XCTAssertEqual(pieces.map { $0.text + $0.sep }.joined(), text)
        let joined = try joinTranslations(pieces: pieces, translations: pieces.map(\.text), targetValue: "zh-Hans")
        XCTAssertEqual(joined, text)
        XCTAssertGreaterThanOrEqual(translateBudgetMs(source: "hello", baseMs: 0), 1000)
    }
}

final class AutocompleteTests: SpextTestCase {
    func testWindowCleanWordsAndPersonalRetrieval() throws {
        let history = try HistoryStore.open(path: files.history.path)
        let lexicon = try Lexicon.open(path: files.lexicon.path)
        _ = try lexicon.addTerm(term: "SPEXT")
        _ = try history.add(entry: entry("我们用飞书开周会", "我们用飞书开周会，SPEXT 的进度在周会上讲。"))
        let retriever = try Retriever.fromStores(history: history, lexicon: lexicon, limit: 1000)
        XCTAssertEqual(retriever.len(), 1)

        let before = "周会改到周四上午十点，我们在飞书上开。下周的 Spe"
        let w = autocompleteWindow(before: before, maxChars: 200, step: 50)
        XCTAssertEqual(w.partial, " Spe")
        let personal = retriever.query(before: w.before, partial: "Spe")
        XCTAssertTrue(personal.terms.contains("SPEXT"), "\(personal)")
        let p = autocompletePrompt(window: w, personal: personal)
        XCTAssertTrue(p.prompt.hasSuffix(w.prompt))

        let mismatch = cleanSuggestion(
            before: w.before, raw: " 发布会也在飞书上开", partial: w.partial, known: p.known, complete: true)
        XCTAssertEqual(mismatch.hideReason, "partial_mismatch")
        let shown = cleanSuggestion(
            before: w.before, raw: " Spext 发布会也在飞书上开", partial: w.partial, known: p.known, complete: true)
        XCTAssertNotNil(shown.text)
        let words = splitSuggestionWords(text: "发布会也在飞书上开", terms: ["飞书"])
        XCTAssertEqual(words.joined(), "发布会也在飞书上开")
        XCTAssertTrue(words.contains("飞书"))
        XCTAssertGreaterThan(autocompleteDefaultThreshold(), 0)
    }
}

final class LexiconTests: SpextTestCase {
    func testTermsAndPairsCrud() throws {
        let lex = try Lexicon.open(path: files.lexicon.path)
        let id = try XCTUnwrap(try lex.addTerm(term: "Kafka"))
        XCTAssertEqual(try lex.addTerm(term: "kafka"), id, "同一个词（不分大小写）不重复加，返回已有的")
        try lex.updateTerm(id: id, term: "Apache Kafka")
        XCTAssertEqual(try lex.listTerms().map(\.term), ["Apache Kafka"])
        XCTAssertEqual(try lex.latinTermsIn(text: "我们用 Apache Kafka 做队列"), ["Apache Kafka"])
        try lex.deleteTerm(id: id)
        XCTAssertTrue(try lex.listTerms().isEmpty)

        let pid = try lex.addPair(wrong: "卡夫卡", right: "Kafka", confirmed: true)
        XCTAssertEqual(try lex.applyReplacements(text: "我们用卡夫卡做队列").text, "我们用Kafka做队列")
        try lex.setPairDisabled(id: pid, disabled: true)
        XCTAssertEqual(try lex.applyReplacements(text: "我们用卡夫卡做队列").text, "我们用卡夫卡做队列")
        try lex.updatePair(id: pid, wrong: "卡夫卡", right: "Kafka", confirmed: false)
        try lex.deletePair(id: pid)
        XCTAssertTrue(try lex.listPairs(withStatus: true).isEmpty)

        // 导出 → 导入到另一个库
        _ = try lex.addTerm(term: "飞书")
        let json = try lex.exportJson()
        let other = try Lexicon.open(path: files.directory.appendingPathComponent("other.db").path)
        let r = try other.import(content: json)
        XCTAssertGreaterThanOrEqual(r.terms, 1)
        XCTAssertTrue(try other.listTerms().contains { $0.term == "飞书" })
        XCTAssertFalse(try lex.deviceId().isEmpty)
    }

    func testHotwordsFromHistory() throws {
        let history = try HistoryStore.open(path: files.history.path)
        let lex = try Lexicon.open(path: files.lexicon.path)
        for _ in 0..<4 { _ = try history.add(entry: entry("明天的 Kubernetes 分享会", "明天的 Kubernetes 分享会。")) }
        let ingest = try lex.ingestHistory(history: history)
        XCTAssertEqual(ingest.scanned, 4)
        XCTAssertEqual(try lex.ingestHistory(history: history).scanned, 0, "水位线：不重复统计")
        XCTAssertTrue(try lex.hotwords(limit: 20, exclude: []).contains("Kubernetes"))
    }

    func testLearnFromEditAndReject() throws {
        let history = try HistoryStore.open(path: files.history.path)
        let lex = try Lexicon.open(path: files.lexicon.path)
        let e = try history.add(entry: entry("这个会画太长了", "这个会画太长了。"))
        // 用户在历史页把「会画」改成「会话」
        let edit = try history.setEdited(fileName: e.fileName, text: "这个会话太长了。", source: "history")
        XCTAssertTrue(edit.learn)
        let report = try lex.learnFromEdit(entry: edit.fileName, rules: edit.rules, output: edit.output, user: edit.user)
        XCTAssertTrue(report.learned.contains(WordPair(wrong: "会画", right: "会话")), "\(report)")
        XCTAssertTrue(try lex.listPairs(withStatus: false).contains { $0.wrong == "会画" && $0.right == "会话" })
        // 学到的会进下一句的提示
        XCTAssertTrue(try lex.hints(ruleText: "那个会画呢").contains { $0.suggestion == "会话" })
        // 撤销这次学习
        try lex.forget(entry: e.fileName)
        XCTAssertFalse(try lex.listPairs(withStatus: false).contains { $0.wrong == "会画" && $0.count > 0 })

        // 否定：校正把对的改错了，用户撤销
        let report2 = try lex.rejectCorrection(entry: "x", rules: "我们周三开会", output: "我们周四开会")
        XCTAssertFalse(report2.outcome.isEmpty)
    }
}

final class HistoryTests: SpextTestCase {
    func testAddListEditDelete() throws {
        let h = try HistoryStore.open(path: files.history.path)
        let a = try h.add(entry: entry("第一句", "第一句。", app: "com.apple.MobileSMS"))
        XCTAssertTrue(a.fileName.hasPrefix("spext-ios-"))
        XCTAssertEqual(a.finalText, "第一句。")
        let b = try h.add(entry: entry("第二句 100%_done"))
        XCTAssertEqual(try h.count(), 2)
        XCTAssertEqual(try h.latest()?.fileName, b.fileName)
        XCTAssertEqual(try h.list(offset: 0, limit: 10, query: "100%_").map(\.fileName), [b.fileName])
        XCTAssertEqual(try h.list(offset: 0, limit: 10, query: "%").count, 1, "LIKE 的通配符要转义")
        _ = try h.setEdited(fileName: a.fileName, text: "第一句！", source: "history")
        XCTAssertEqual(try h.get(fileName: a.fileName)?.finalText, "第一句！")
        try h.setSaved(fileName: a.fileName, saved: true)
        XCTAssertEqual(try h.forgetOlderThan(beforeTimestamp: Int64.max), 1, "收藏的不清")
        XCTAssertTrue(try h.delete(fileName: a.fileName))
        XCTAssertEqual(try h.count(), 0)
        XCTAssertThrowsError(try h.setEdited(fileName: "nope", text: "x", source: "history"))
    }
}

/// 主应用和键盘是两个进程、各开一个连接；这里在一个进程里用两组连接、两个线程同时写来模拟。
/// 真的多进程测试在 crates/spext-ffi/tests/multiprocess.rs（macOS 上起几个子进程）。
final class TwoConnectionTests: SpextTestCase {
    func testTwoConnectionsWriteConcurrently() throws {
        let path = files.history.path
        let lpath = files.lexicon.path
        let app = (try HistoryStore.open(path: path), try Lexicon.open(path: lpath))
        let keyboard = (try HistoryStore.open(path: path), try Lexicon.open(path: lpath))
        let n = 200
        let errors = ErrorBox()
        DispatchQueue.concurrentPerform(iterations: 2) { side in
            let (h, l) = side == 0 ? app : keyboard
            do {
                for i in 0..<n {
                    _ = try h.add(entry: self.entry("\(side)-\(i)", "\(side)-\(i)。"))
                    if i % 20 == 0 {
                        _ = try l.addTerm(term: "词\(side)x\(i)")
                        _ = try l.hints(ruleText: "随便一句话")
                    }
                    if i == n / 2 { h.close(); l.close() }  // 键盘消失时释放连接
                }
            } catch {
                errors.add(error)
            }
        }
        XCTAssertTrue(errors.all.isEmpty, "\(errors.all)")
        XCTAssertEqual(try app.0.count(), UInt64(2 * n))
        XCTAssertEqual(try keyboard.1.listTerms().count, 2 * n / 20)

        // 一边加的改正对，另一边的索引要跟着变（PRAGMA data_version）
        XCTAssertTrue(try keyboard.1.hints(ruleText: "这个会画太长了").isEmpty)
        XCTAssertTrue(keyboard.1.isIndexLoaded())
        _ = try app.1.addPair(wrong: "会画", right: "会话", confirmed: true)
        XCTAssertTrue(try keyboard.1.hints(ruleText: "这个会画太长了").contains { $0.suggestion == "会话" })
    }
}

/// 键盘扩展的内存：jieba 词典和索引都是按需载入的。模拟器里的数字只看增量（基数是 XCTest 进程）。
final class MemoryTests: SpextTestCase {
    func testDictionaryLoadsLazily() throws {
        let before = ProcessMemory.footprintMB()
        let h = try HistoryStore.open(path: files.history.path)
        let lex = try Lexicon.open(path: files.lexicon.path)
        _ = try h.add(entry: entry("你好", "你好。"))
        _ = try lex.addTerm(term: "SPEXT")
        let opened = ProcessMemory.footprintMB()
        XCTAssertFalse(lex.isIndexLoaded())
        // 词典是进程级的：别的测试可能已经载过了
        let dictWasLoaded = dictionaryLoaded()

        let t = Date()
        _ = try lex.hints(ruleText: "这个会画太长了")  // 第一次要建索引（会载入词典）
        let firstHintMs = Date().timeIntervalSince(t) * 1000
        XCTAssertTrue(dictionaryLoaded())
        XCTAssertTrue(lex.isIndexLoaded())
        let loaded = ProcessMemory.footprintMB()

        let t2 = Date()
        _ = try lex.hints(ruleText: "那个会画呢")
        let secondHintMs = Date().timeIntervalSince(t2) * 1000

        print(
            String(
                format:
                    "SPEXT-MEMORY start=%.1fMB opened=%.1fMB (+%.1f) dict+index=%.1fMB (+%.1f, dict already loaded: %@) peak=%.1fMB first_hints=%.0fms second_hints=%.1fms",
                before.current, opened.current, opened.current - before.current, loaded.current,
                loaded.current - opened.current, dictWasLoaded ? "yes" : "no", loaded.peak, firstHintMs, secondHintMs))
        // 键盘扩展的上限按 60 MB 算，这部分要远小于它
        if !dictWasLoaded {
            XCTAssertLessThan(loaded.current - opened.current, 40)
        }
    }
}

final class ErrorBox: @unchecked Sendable {
    private let lock = NSLock()
    private(set) var all: [Error] = []
    func add(_ e: Error) {
        lock.lock()
        all.append(e)
        lock.unlock()
    }
}
