import CTranscribe
import Foundation

/// VAD 的参数（transcribe.cpp 的 `transcribe_vad_params`）。默认值按桌面端：
/// Silero 的语音阈值 0.3（`src-tauri/src/managers/audio.rs` 的 `SILERO_VAD_THRESHOLD`）。
public struct VADOptions: Sendable {
    /// 达到这个概率算语音
    public var threshold: Double = 0.3
    /// 静音持续多久算一句结束（毫秒）
    public var minSilenceMs: Int = 300
    /// 短于这个的语音段丢掉（毫秒）
    public var minSpeechMs: Int = 250
    /// 语音段前后多留的音频（毫秒），避免切掉字头字尾
    public var speechPadMs: Int = 200
    /// 一段最长多少毫秒，超过就在最长的停顿处切开；0 = 不限
    public var maxSpeechMs: Int = 0

    public init() {}
}

/// 语音活动检测：Silero VAD（仓库里的 `src-tauri/resources/models/silero-vad-v6.2-F32.gguf`，和桌面端同一个）。
/// 线程：内部加锁，一次只跑一个；阻塞，不要在主线程调。模型约 2 MB，可以和识别模型同时常驻。
public final class VoiceActivityDetector: @unchecked Sendable {
    public let model: ASRModel
    private let session: OpaquePointer
    private let lock = NSLock()

    public init(path: String, threads: Int = 1) throws {
        model = try ASRModel(path: path)
        var p = transcribe_vad_session_params()
        transcribe_vad_session_params_init(&p)
        p.n_threads = Int32(threads)
        var out: OpaquePointer?
        try check("vad session", transcribe_vad_session_init(model.handle, &p, &out))
        guard let out else { throw ASRError("vad session", message: "no session returned") }
        session = out
    }

    deinit { transcribe_vad_session_free(session) }

    /// 找出整段音频里的语音段（16 kHz 单声道 Float32），返回样本下标范围，按时间排序。
    public func segments(_ pcm: [Float], options: VADOptions = VADOptions()) throws -> [Range<Int>] {
        guard !pcm.isEmpty else { return [] }
        lock.lock()
        defer { lock.unlock() }
        var p = transcribe_vad_params()
        transcribe_vad_params_init(&p)
        p.threshold = options.threshold
        p.min_silence_ms = Int32(options.minSilenceMs)
        p.min_speech_ms = Int32(options.minSpeechMs)
        p.speech_pad_ms = Int32(options.speechPadMs)
        p.max_speech_ms = Int32(options.maxSpeechMs)
        let status = pcm.withUnsafeBufferPointer { buf in
            transcribe_vad_run(session, buf.baseAddress, Int32(buf.count), &p)
        }
        try check("vad run", status)
        var r = transcribe_vad_result()
        transcribe_vad_result_init(&r)
        try check("vad result", transcribe_vad_get_result(session, &r))
        var out: [Range<Int>] = []
        for i in 0..<Int(r.n_segments) {
            var s = transcribe_vad_segment()
            transcribe_vad_segment_init(&s)
            try check("vad segment", transcribe_vad_get_segment(session, Int32(i), &s))
            let lo = max(0, Int(s.start_sample)), hi = min(pcm.count, Int(s.end_sample))
            if hi > lo { out.append(lo..<hi) }
        }
        return out
    }

    /// 把相邻的语音段合并成不超过 `maxSamples` 的块（中间的停顿一起带上），减少识别调用次数。
    /// 单独一段就超过上限的保持原样（VAD 的 `maxSpeechMs` 已经切过）。
    public static func merge(_ ranges: [Range<Int>], maxSamples: Int) -> [Range<Int>] {
        var out: [Range<Int>] = []
        for r in ranges {
            if let last = out.last, r.upperBound - last.lowerBound <= maxSamples {
                out[out.count - 1] = last.lowerBound..<r.upperBound
            } else {
                out.append(r)
            }
        }
        return out
    }
}
