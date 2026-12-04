import SpextCore
import XCTest

/// SPEXT's own parts: the dictation pipeline, history, the keyboard layout, insertion
/// spacing, the launch URLs and the two string tables.
final class DictationPipelineTests: XCTestCase {
    private var directory: URL!

    override func setUpWithError() throws {
        directory = FileManager.default.temporaryDirectory.appendingPathComponent("spext-tests-\(UUID().uuidString)")
        try FileManager.default.createDirectory(at: directory, withIntermediateDirectories: true)
    }

    override func tearDownWithError() throws {
        try? FileManager.default.removeItem(at: directory)
    }

    private struct Fixed: SpeechRecognizing {
        let text: String
        var engineName: String { "Fixed" }
        func transcribe(_ audioURL: URL, hints: [String]) async throws -> RecognitionResult {
            RecognitionResult(text: text, language: "zh-CN", engine: engineName)
        }
    }

    private struct Uppercasing: TextCorrecting {
        var name: String { "Upper" }
        func correct(_ text: String, language: String) async -> CorrectionResult {
            CorrectionResult(text: text.uppercased(), changed: true)
        }
    }

    private func openHistory() throws -> SQLiteHistoryStore {
        SQLiteHistoryStore(store: try HistoryStore.open(path: directory.appendingPathComponent("history.db").path))
    }

    func testRecognizesCorrectsAndKeepsHistory() async throws {
        let store = try openHistory()
        let pipeline = DictationPipeline(recognizer: Fixed(text: "ship it"), corrector: Uppercasing(), history: store)
        let outcome = try await pipeline.run(directory.appendingPathComponent("a.wav"), seconds: 2.5, source: .keyboard)
        XCTAssertEqual(outcome.text, "SHIP IT")
        XCTAssertEqual(outcome.heard, "ship it")
        let entries = try store.recent(limit: 10)
        XCTAssertEqual(entries.count, 1)
        XCTAssertEqual(entries.first?.text, "SHIP IT")
        XCTAssertEqual(entries.first?.original, "SHIP IT", "a corrector without a record reports its text as the rule text")
        XCTAssertEqual(entries.first?.id, outcome.entryID)
    }

    func testNothingHeardEndsQuietlyAndKeepsNoHistory() async throws {
        let store = try openHistory()
        let pipeline = DictationPipeline(recognizer: Fixed(text: "  "), corrector: PassthroughCorrector(), history: store)
        do {
            _ = try await pipeline.run(directory.appendingPathComponent("a.wav"), seconds: 1, source: .app)
            XCTFail("expected NothingHeard")
        } catch {
            XCTAssertTrue(EmptyCapture.endsQuietly(error))
        }
        XCTAssertEqual(try store.recent(limit: 10).count, 0)
    }

    func testPlaceholderSaysHowLongTheRecordingWas() async throws {
        let url = directory.appendingPathComponent("silence.wav")
        try Self.writeSilentWAV(seconds: 1.5, to: url)
        let result = try await PlaceholderRecognizer(language: "en-US").transcribe(url, hints: [])
        XCTAssertTrue(result.text.contains("1.5"), result.text)
        XCTAssertEqual(result.engine, PlaceholderRecognizer(language: "en-US").engineName)
    }

    func testHistoryListsNewestFirstDeletesAndClears() throws {
        let store = try openHistory()
        for index in 0..<5 {
            _ = try store.append(DictationRecord(
                createdAt: Date(timeIntervalSince1970: TimeInterval(1_800_000_000 + index)),
                ruleText: "entry \(index)", corrected: nil, prompt: nil, correctionRequested: false,
                language: "en-US", mode: nil, correction: nil, recognition: .local(model: "test")
            ))
        }
        let entries = try store.recent(limit: 3)
        XCTAssertEqual(entries.map(\.text), ["entry 4", "entry 3", "entry 2"])
        try store.delete(id: entries[1].id)
        XCTAssertEqual(try store.recent(limit: 10).map(\.text), ["entry 4", "entry 2", "entry 1", "entry 0"])
        try store.clear()
        XCTAssertTrue(try store.recent(limit: 10).isEmpty)
    }

    /// A 16 kHz mono 16-bit WAV of silence, as the app's recorder and the capture page write.
    static func writeSilentWAV(seconds: Double, to url: URL) throws {
        let rate = 16_000
        let samples = Int(Double(rate) * seconds)
        var data = Data()
        func append<T: FixedWidthInteger>(_ value: T) { withUnsafeBytes(of: value.littleEndian) { data.append(contentsOf: $0) } }
        data.append(contentsOf: Array("RIFF".utf8)); append(UInt32(36 + samples * 2))
        data.append(contentsOf: Array("WAVE".utf8)); data.append(contentsOf: Array("fmt ".utf8))
        append(UInt32(16)); append(UInt16(1)); append(UInt16(1)); append(UInt32(rate)); append(UInt32(rate * 2))
        append(UInt16(2)); append(UInt16(16))
        data.append(contentsOf: Array("data".utf8)); append(UInt32(samples * 2))
        data.append(Data(count: samples * 2))
        try data.write(to: url)
    }
}

final class KeyboardLayoutStateTests: XCTestCase {
    private func type(_ keys: [KeyboardKey], into state: inout KeyboardLayoutState, start: TimeInterval = 0) -> String {
        var text = ""
        var time = start
        for key in keys {
            time += 1
            let effect = state.tap(key, at: time)
            if effect.deleteBackward, !text.isEmpty { text.removeLast() }
            if let insert = effect.insert { text += insert }
            if key != .shift { state.updateAutoShift(before: text, enabled: true) }
        }
        return text
    }

    func testTypesASentenceWithAutoCapitalization() {
        var state = KeyboardLayoutState()
        let keys: [KeyboardKey] = "hi. ok".map { $0 == " " ? .space : .character(String($0)) }
        XCTAssertEqual(type(keys, into: &state), "Hi. Ok")
    }

    func testShiftOnceThenOffAndDoubleTapLocks() {
        var state = KeyboardLayoutState(shift: .off)
        _ = state.tap(.shift, at: 10)
        XCTAssertEqual(state.shift, .once)
        XCTAssertEqual(state.tap(.character("a"), at: 11).insert, "A")
        XCTAssertEqual(state.shift, .off)
        _ = state.tap(.shift, at: 20)
        _ = state.tap(.shift, at: 20.2)
        XCTAssertEqual(state.shift, .locked)
        XCTAssertEqual(state.tap(.character("b"), at: 21).insert, "B")
        XCTAssertEqual(state.tap(.character("c"), at: 22).insert, "C")
        _ = state.tap(.shift, at: 23)
        XCTAssertEqual(state.shift, .off)
    }

    func testNumbersSymbolsAndBackToLettersAfterSpace() {
        var state = KeyboardLayoutState(shift: .off)
        _ = state.tap(.pageToggle, at: 1)
        XCTAssertEqual(state.page, .numbers)
        XCTAssertEqual(state.characterRows[0].first, "1")
        _ = state.tap(.symbolsToggle, at: 2)
        XCTAssertEqual(state.page, .symbols)
        _ = state.tap(.symbolsToggle, at: 3)
        XCTAssertEqual(state.page, .numbers)
        XCTAssertEqual(state.tap(.space, at: 4).insert, " ")
        XCTAssertEqual(state.page, .letters)
    }

    func testDeleteReturnAndKeysThatInsertNothing() {
        var state = KeyboardLayoutState()
        XCTAssertTrue(state.tap(.delete, at: 1).deleteBackward)
        XCTAssertEqual(state.tap(.returnKey, at: 2).insert, "\n")
        XCTAssertNil(state.tap(.globe, at: 3).insert)
        XCTAssertNil(state.tap(.microphone, at: 4).insert)
    }

    func testSentenceStarts() {
        XCTAssertTrue(KeyboardLayoutState.startsSentence(after: nil))
        XCTAssertTrue(KeyboardLayoutState.startsSentence(after: ""))
        XCTAssertTrue(KeyboardLayoutState.startsSentence(after: "Done. "))
        XCTAssertTrue(KeyboardLayoutState.startsSentence(after: "好的。 "))
        XCTAssertTrue(KeyboardLayoutState.startsSentence(after: "line\n"))
        XCTAssertFalse(KeyboardLayoutState.startsSentence(after: "word "))
        XCTAssertFalse(KeyboardLayoutState.startsSentence(after: "Done."))
    }
}

final class DictationInsertionTests: XCTestCase {
    func testSpacesOnlyBetweenLatinWords() {
        XCTAssertEqual(DictationInsertion.text(for: "world", before: "hello"), " world")
        XCTAssertEqual(DictationInsertion.text(for: "world", before: "hello "), "world")
        XCTAssertEqual(DictationInsertion.text(for: "Next", before: "Done."), " Next")
        XCTAssertEqual(DictationInsertion.text(for: "世界", before: "你好"), "世界")
        XCTAssertEqual(DictationInsertion.text(for: "世界", before: "hello"), "世界")
        XCTAssertEqual(DictationInsertion.text(for: "hello", before: nil), "hello")
        XCTAssertEqual(DictationInsertion.text(for: "hello", before: "line\n"), "hello")
    }
}

final class SpextIdentifierTests: XCTestCase {
    func testLaunchURLsUseSpextsSchemeAndRoundTrip() throws {
        let requests: [KeyboardLaunchRequest] = [
            .setup, .home, .startSession(requestedAt: 12), .startRecording(jobID: "job-1", requestedAt: 34),
        ]
        for request in requests {
            XCTAssertEqual(request.url.scheme, "spext")
            XCTAssertEqual(KeyboardLaunchRequest(url: request.url), request)
        }
        XCTAssertNil(KeyboardLaunchRequest(url: try XCTUnwrap(URL(string: "hex://keyboard/record?job=a"))))
    }

    func testIdentifiersAreSpexts() {
        XCTAssertEqual(SpextIdentifiers.appGroup, "group.ai.spext.ios")
        XCTAssertTrue(SpextIdentifiers.fullAccessDarwinNotification.hasPrefix("ai.spext.ios"))
        XCTAssertTrue(SpextIdentifiers.controlWidgetKind.hasPrefix("ai.spext.ios"))
    }
}

final class LocalizationTests: XCTestCase {
    private func table(_ language: String, _ name: String = "Localizable") throws -> [String: String] {
        let bundle = try XCTUnwrap(Bundle(for: LocalizationTests.self).path(forResource: language, ofType: "lproj").flatMap(Bundle.init(path:)))
        let url = try XCTUnwrap(bundle.url(forResource: name, withExtension: "strings"))
        return try XCTUnwrap(NSDictionary(contentsOf: url) as? [String: String])
    }

    func testEnglishAndChineseHaveTheSameKeys() throws {
        let english = try table("en")
        let chinese = try table("zh-Hans")
        XCTAssertGreaterThan(english.count, 100)
        XCTAssertEqual(Set(english.keys).subtracting(chinese.keys), [], "missing in zh-Hans")
        XCTAssertEqual(Set(chinese.keys).subtracting(english.keys), [], "missing in en")
        XCTAssertEqual(Set(try table("en", "AppShortcuts").keys), Set(try table("zh-Hans", "AppShortcuts").keys))
    }

    func testFormatsMatchAcrossLanguages() throws {
        let english = try table("en")
        let chinese = try table("zh-Hans")
        let specifier = try NSRegularExpression(pattern: "%(@|lld|d)")
        func formats(_ text: String) -> [String] {
            specifier.matches(in: text, range: NSRange(text.startIndex..., in: text)).map { (text as NSString).substring(with: $0.range) }
        }
        for (key, value) in english {
            XCTAssertEqual(formats(value), formats(chinese[key] ?? ""), key)
        }
    }

    func testNoHexInTheInterface() throws {
        for language in ["en", "zh-Hans"] {
            for (key, value) in try table(language) where key != "licenses.intro" {
                XCTAssertNil(value.range(of: "\\bhex\\b", options: [.regularExpression, .caseInsensitive]), "\(language) \(key)")
            }
        }
    }
}
