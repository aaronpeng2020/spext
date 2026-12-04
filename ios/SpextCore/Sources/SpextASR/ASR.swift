import CTranscribe
import Foundation

// SPEXT 的识别引擎接口：transcribe.cpp（和桌面端同一个版本）的最小 Swift 包装。
//
// 用法：
//
//     let model = try ASRModel(path: url.path)                 // mmap 加载，CPU 后端
//     let session = try model.makeSession(threads: 4)
//     let r = try session.transcribe(pcm16k, language: nil)    // SenseVoice 自动判断语言；Qwen3-ASR 传 "zh"
//     print(r.text, r.wallMs)
//
// 长音频（键盘里要控制峰值内存）：先用 VAD 切段，再逐段识别拼接：
//
//     let vad = try VoiceActivityDetector(path: sileroPath)
//     let r = try session.transcribeLong(pcm16k, language: nil, vad: vad, maxSegmentSeconds: 12)
//
// 线程约定（来自 transcribe.h）：
// - `ASRModel` 加载后只读，可以在多个线程上各建一个会话；它要活得比所有会话久（会话持有它的强引用）。
// - `ASRSession` 同一时间只能跑一个识别。这里在内部加了锁：从多个线程调会排队，不会崩，但不会并行。
//   要并行就建多个会话（每个会话有自己的 KV 缓存和计算缓冲，内存翻倍，键盘里不要这样做）。
// - 所有识别调用都会阻塞（CPU 计算，几十毫秒到几秒），不要在主线程调。
// - `VoiceActivityDetector` 同样内部加锁，一次只跑一个。

/// 识别引擎报的错。
public struct ASRError: Error, CustomStringConvertible, Sendable {
    /// transcribe.cpp 的状态码（`transcribe_status`），自己检查出的错误是 -1
    public let code: Int32
    /// 哪一步出的错
    public let operation: String
    public let message: String

    public var description: String { "\(operation): \(message) (\(code))" }

    init(_ op: String, status: transcribe_status) {
        code = Int32(bitPattern: status.rawValue)
        operation = op
        message = String(cString: transcribe_status_string(Int32(bitPattern: status.rawValue)))
    }

    init(_ op: String, message: String) {
        code = -1
        operation = op
        self.message = message
    }
}

@inline(__always)
func check(_ op: String, _ status: transcribe_status) throws {
    if status != TRANSCRIBE_OK { throw ASRError(op, status: status) }
}

private let backendsReady: Void = {
    // 静态编进去的后端已经注册好，这一步在本构建里是空操作；保留是为了以后换成动态后端时不漏
    _ = transcribe_init_backends_default()
}()

/// 一个加载好的模型（SenseVoice Small、Qwen3-ASR 0.6B，或 Silero VAD）。
public final class ASRModel: @unchecked Sendable {
    let handle: OpaquePointer
    /// 模型文件路径
    public let path: String

    /// 加载模型。默认 mmap：权重是文件映射的干净页，不计入进程的 footprint（键盘扩展靠这个才放得下）。
    /// mmap 期间模型文件不能被原地改写（会 SIGBUS），更新模型要写新文件再改名覆盖。
    /// 只用 CPU 后端：键盘扩展和在后台的主应用都用不了 GPU，本构建也没编 Metal。
    public init(path: String, mmap: Bool = true) throws {
        _ = backendsReady
        var p = transcribe_model_load_params()
        transcribe_model_load_params_init(&p)
        p.backend = TRANSCRIBE_BACKEND_CPU
        p.no_mmap = !mmap
        var out: OpaquePointer?
        try check("load \((path as NSString).lastPathComponent)", transcribe_model_load_file(path, &p, &out))
        guard let out else { throw ASRError("load", message: "no model returned") }
        handle = out
        self.path = path
    }

    deinit { transcribe_model_free(handle) }

    /// 模型家族，例如 `sensevoice`、`qwen3_asr`、`silero_vad`
    public var architecture: String { String(cString: transcribe_model_arch_string(handle)) }

    /// 实际用的后端（本构建总是 CPU）
    public var backend: String { String(cString: transcribe_model_backend(handle)) }

    /// 建一个识别会话。
    /// - threads: CPU 线程数，0 = 引擎自己定。阶段 0 在模拟器里 4 线程比 2 线程快约一倍。
    /// - contextTokens: 解码器上下文上限（只对 Qwen3-ASR 这类有 KV 缓存的模型有用），0 = 模型的最大值。
    ///   调小省内存（打了 KV 补丁后按它预分配），也缩短能识别的最长音频。
    public func makeSession(threads: Int = 4, contextTokens: Int = 0) throws -> ASRSession {
        var p = transcribe_session_params()
        transcribe_session_params_init(&p)
        p.n_threads = Int32(threads)
        p.n_ctx = Int32(contextTokens)
        var out: OpaquePointer?
        try check("session", transcribe_session_init(handle, &p, &out))
        guard let out else { throw ASRError("session", message: "no session returned") }
        return ASRSession(model: self, handle: out)
    }
}

/// 一次识别的结果。
public struct ASRResult: Sendable {
    /// 识别出的文字（引擎已去掉特殊标记）
    public var text: String
    /// 引擎判断的语言（模型支持时），例如 `zh`、`en`
    public var language: String?
    /// 音频长度（秒）
    public var audioSeconds: Double
    /// 这次调用的墙钟耗时（毫秒），含分段时各段之和
    public var wallMs: Double
    /// 引擎内部各阶段耗时（毫秒）：特征、编码器、解码器；分段识别时是各段之和
    public var melMs: Double
    public var encodeMs: Double
    public var decodeMs: Double
    /// 分段识别时每段在原音频里的位置（样本下标）；整段识别时只有一段
    public var segments: [Range<Int>]
}

/// 识别会话。见文件开头的线程约定。
public final class ASRSession: @unchecked Sendable {
    /// 采样率：只收 16 kHz 单声道 Float32（-1～1）
    public static let sampleRate = 16_000

    public let model: ASRModel
    let handle: OpaquePointer
    private let lock = NSLock()

    init(model: ASRModel, handle: OpaquePointer) {
        self.model = model
        self.handle = handle
    }

    deinit { transcribe_session_free(handle) }

    /// 识别一段音频。`language` 为 nil 时让模型自己判断（SenseVoice 用这个）；Qwen3-ASR 传 `"zh"`。
    public func transcribe(_ pcm: [Float], language: String? = nil) throws -> ASRResult {
        lock.lock()
        defer { lock.unlock() }
        let t0 = DispatchTime.now()
        try runLocked(pcm, language: language)
        let wall = Double(DispatchTime.now().uptimeNanoseconds - t0.uptimeNanoseconds) / 1e6
        var t = transcribe_timings()
        transcribe_timings_init(&t)
        _ = transcribe_get_timings(handle, &t)
        let lang = transcribe_detected_language(handle).map { String(cString: $0) }
        return ASRResult(
            text: String(cString: transcribe_full_text(handle)).trimmingCharacters(in: .whitespacesAndNewlines),
            language: (lang?.isEmpty ?? true) ? nil : lang,
            audioSeconds: Double(pcm.count) / Double(Self.sampleRate),
            wallMs: wall,
            melMs: Double(t.mel_ms), encodeMs: Double(t.encode_ms), decodeMs: Double(t.decode_ms),
            segments: [0..<pcm.count]
        )
    }

    private func runLocked(_ pcm: [Float], language: String?) throws {
        guard !pcm.isEmpty else { throw ASRError("run", message: "empty audio") }
        var p = transcribe_run_params()
        transcribe_run_params_init(&p)
        let status: transcribe_status = pcm.withUnsafeBufferPointer { buf in
            if let language {
                return language.withCString { lp in
                    p.language = lp
                    return transcribe_run(handle, buf.baseAddress, Int32(buf.count), &p)
                }
            }
            return transcribe_run(handle, buf.baseAddress, Int32(buf.count), &p)
        }
        try check("run", status)
    }

    /// 长音频：不超过 `maxSegmentSeconds` 的整段识别；更长的先用 VAD 切成不超过这个长度的段，
    /// 逐段识别再拼起来（只有静音时返回空文字）。键盘里用它控制峰值内存：SenseVoice 的峰值随音频长度增长
    /// （阶段 0 模拟器实测：短句约 55 MB、30 秒 129 MB、60 秒 272 MB）。
    public func transcribeLong(
        _ pcm: [Float], language: String? = nil, vad: VoiceActivityDetector,
        maxSegmentSeconds: Double = 12
    ) throws -> ASRResult {
        let maxSamples = Int(maxSegmentSeconds * Double(Self.sampleRate))
        if pcm.count <= maxSamples {
            return try transcribe(pcm, language: language)
        }
        var opts = VADOptions()
        opts.maxSpeechMs = Int(maxSegmentSeconds * 1000)
        let ranges = VoiceActivityDetector.merge(try vad.segments(pcm, options: opts), maxSamples: maxSamples)
        var out = ASRResult(text: "", language: nil, audioSeconds: Double(pcm.count) / Double(Self.sampleRate),
                            wallMs: 0, melMs: 0, encodeMs: 0, decodeMs: 0, segments: ranges)
        var parts: [String] = []
        for r in ranges {
            let piece = try transcribe(Array(pcm[r]), language: language)
            out.wallMs += piece.wallMs
            out.melMs += piece.melMs
            out.encodeMs += piece.encodeMs
            out.decodeMs += piece.decodeMs
            if out.language == nil { out.language = piece.language }
            if !piece.text.isEmpty { parts.append(piece.text) }
        }
        out.text = Self.join(parts)
        return out
    }

    /// 拼接分段的文字：两边都是拉丁字母、数字时加一个空格，中文之间不加。
    static func join(_ parts: [String]) -> String {
        var s = ""
        for p in parts {
            if let last = s.unicodeScalars.last, let first = p.unicodeScalars.first,
               Self.isWordChar(last) && Self.isWordChar(first) {
                s += " "
            }
            s += p
        }
        return s
    }

    private static func isWordChar(_ c: Unicode.Scalar) -> Bool {
        c.isASCII && (CharacterSet.alphanumerics.contains(c) || c == "," || c == "." || c == "?" || c == "!")
    }
}
