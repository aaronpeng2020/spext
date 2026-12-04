import Foundation
import XCTest

@testable import SpextASR

// 识别引擎的测试。
//
// 不要模型的（CI 里跑）：拼接、合并、VAD 模型加载和静音检测（VAD 模型在仓库里，按源文件路径找；
// 模拟器里的测试进程能直接读宿主机的文件）。
//
// 要模型的（本机跑，模型不在就跳过）。xcodebuild 用 TEST_RUNNER_ 前缀把环境变量传进模拟器：
//   TEST_RUNNER_SPEXT_ASR_MODELS  放 GGUF 的目录（SenseVoiceSmall-Q8_0.gguf、Qwen3-ASR-0.6B-Q8_0.gguf）
//   TEST_RUNNER_SPEXT_ASR_MANIFEST  ASCEND 的 manifest.jsonl（每行 id、wav）
//   TEST_RUNNER_SPEXT_ASR_N       跑前几条（默认 20；第 1 条当预热）
//   TEST_RUNNER_SPEXT_ASR_OUT     结果 JSONL 写到这个目录（每个模型一个文件）
//   TEST_RUNNER_SPEXT_ASR_THREADS 线程数（默认 4）
// 峰值 footprint 是整个进程的历史峰值：每个模型要单独起一次测试（-only-testing）才分得开。

private let repoRoot = URL(fileURLWithPath: #filePath)
    .deletingLastPathComponent().deletingLastPathComponent().deletingLastPathComponent()
    .deletingLastPathComponent().deletingLastPathComponent()
private let vadPath = repoRoot.appendingPathComponent("src-tauri/resources/models/silero-vad-v6.2-F32.gguf").path
private let env = ProcessInfo.processInfo.environment

final class SpextASRUnitTests: XCTestCase {
    func testJoinPutsSpacesOnlyBetweenLatinWords() {
        XCTAssertEqual(ASRSession.join(["你好。", "今天开会"]), "你好。今天开会")
        XCTAssertEqual(ASRSession.join(["hello", "world"]), "hello world")
        XCTAssertEqual(ASRSession.join(["看一下 PR", "CI 没过"]), "看一下 PR CI 没过")
        XCTAssertEqual(ASRSession.join(["好的，", "OK"]), "好的，OK")
    }

    func testMergeKeepsChunksUnderTheLimit() {
        let r = VoiceActivityDetector.merge([0..<100, 150..<300, 320..<900, 1000..<1100], maxSamples: 400)
        XCTAssertEqual(r, [0..<300, 320..<900, 1000..<1100])
    }

    func testVadFindsNoSpeechInSilence() throws {
        let vad = try VoiceActivityDetector(path: vadPath)
        XCTAssertEqual(vad.model.architecture.lowercased().contains("vad"), true, vad.model.architecture)
        XCTAssertEqual(try vad.segments([Float](repeating: 0, count: 16_000 * 3)), [])
    }

    func testMissingModelThrows() {
        XCTAssertThrowsError(try ASRModel(path: "/nonexistent/model.gguf")) { e in
            XCTAssertTrue(e is ASRError, "\(e)")
        }
    }
}

final class SpextASRModelTests: XCTestCase {
    struct Clip { let id: String; let wav: URL }

    private func clips() throws -> [Clip] {
        guard let man = env["SPEXT_ASR_MANIFEST"] else { throw XCTSkip("SPEXT_ASR_MANIFEST 没设") }
        let n = Int(env["SPEXT_ASR_N"] ?? "") ?? 20
        let lines = try String(contentsOfFile: man, encoding: .utf8).split(separator: "\n")
        return try lines.prefix(n).map { line in
            let o = try JSONSerialization.jsonObject(with: Data(line.utf8)) as? [String: Any] ?? [:]
            return Clip(id: o["id"] as? String ?? "", wav: URL(fileURLWithPath: o["wav"] as? String ?? ""))
        }
    }

    private func model(_ file: String) throws -> String {
        guard let dir = env["SPEXT_ASR_MODELS"] else { throw XCTSkip("SPEXT_ASR_MODELS 没设") }
        let path = (dir as NSString).appendingPathComponent(file)
        guard FileManager.default.fileExists(atPath: path) else { throw XCTSkip("没有模型 \(path)") }
        return path
    }

    private final class Writer {
        let handle: FileHandle?
        init(_ name: String) {
            if let dir = env["SPEXT_ASR_OUT"] {
                try? FileManager.default.createDirectory(atPath: dir, withIntermediateDirectories: true)
                let p = (dir as NSString).appendingPathComponent("\(name).jsonl")
                FileManager.default.createFile(atPath: p, contents: nil)
                handle = FileHandle(forWritingAtPath: p)
            } else {
                handle = nil
            }
        }
        func emit(_ o: [String: Any]) {
            guard let d = try? JSONSerialization.data(withJSONObject: o, options: [.sortedKeys]) else { return }
            handle?.write(d + Data("\n".utf8))
        }
    }

    private func run(file: String, name: String, language: String?, contextTokens: Int) throws {
        let path = try model(file)
        let clips = try clips()
        let out = Writer(name)
        let threads = Int(env["SPEXT_ASR_THREADS"] ?? "") ?? 4
        let f0 = Footprint.read()
        let t0 = Date()
        let model = try ASRModel(path: path)
        let session = try model.makeSession(threads: threads, contextTokens: contextTokens)
        let f1 = Footprint.read()
        out.emit(["event": "loaded", "model": file, "arch": model.architecture, "backend": model.backend,
                  "threads": threads, "n_ctx": contextTokens, "load_ms": Date().timeIntervalSince(t0) * 1000,
                  "fp_before": f0.current, "fp_after_load": f1.current, "fp_peak": f1.peak])
        var nonEmpty = 0
        for c in clips {
            let (pcm, rate) = try PCM.readWav(c.wav)
            XCTAssertEqual(rate, 16_000)
            let r = try session.transcribe(pcm, language: language)
            if !r.text.isEmpty { nonEmpty += 1 }
            let f = Footprint.read()
            out.emit(["event": "clip", "id": c.id, "text": r.text, "audio_s": r.audioSeconds, "wall_ms": r.wallMs,
                      "mel_ms": r.melMs, "enc_ms": r.encodeMs, "dec_ms": r.decodeMs, "fp": f.current, "fp_peak": f.peak])
        }
        XCTAssertGreaterThan(nonEmpty, clips.count * 8 / 10, "大部分音频应该识别出文字")

        // 30 秒长音频：把前面的音频拼起来，先按 VAD 切段识别（键盘的做法），再整段识别一次对比峰值
        var long: [Float] = []
        for c in try self.clips().prefix(40) where long.count < 16_000 * 30 {
            long += try PCM.readWav(c.wav).samples
        }
        long = Array(long.prefix(16_000 * 30))
        let vad = try VoiceActivityDetector(path: vadPath)
        let segmented = try session.transcribeLong(long, language: language, vad: vad, maxSegmentSeconds: 12)
        XCTAssertFalse(segmented.text.isEmpty)
        var f = Footprint.read()
        out.emit(["event": "long", "mode": "vad", "audio_s": segmented.audioSeconds, "segments": segmented.segments.count,
                  "segment_s": segmented.segments.map { Double($0.count) / 16_000 },
                  "wall_ms": segmented.wallMs, "text": segmented.text, "fp": f.current, "fp_peak": f.peak])
        let whole = try session.transcribe(long, language: language)
        f = Footprint.read()
        out.emit(["event": "long", "mode": "whole", "audio_s": whole.audioSeconds, "segments": 1,
                  "wall_ms": whole.wallMs, "text": whole.text, "fp": f.current, "fp_peak": f.peak])
    }

    func testSenseVoiceSmall() throws {
        try run(file: "SenseVoiceSmall-Q8_0.gguf", name: "sensevoice-small", language: nil, contextTokens: 0)
    }

    /// 主应用里的高精度模型。n_ctx 1024（KV 补丁后按它预分配，30 秒音频够用）。
    func testQwen3ASR06B() throws {
        try run(file: "Qwen3-ASR-0.6B-Q8_0.gguf", name: "qwen3-asr-0.6b", language: "zh", contextTokens: 1024)
    }
}
