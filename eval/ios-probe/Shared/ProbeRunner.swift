import Foundation
import TranscribeCpp

/// Loads one GGUF on the CPU backend and transcribes clips, reporting time and
/// phys_footprint (what iOS's memory limit counts). Shared by the app and the keyboard.
struct ProbeRunner {
    struct Config {
        var model: URL
        var language: String?      // nil = auto
        var threads: Int32 = 4
        var nCtx: Int32 = 0        // 0 = model default; Qwen3-ASR honours it only with the KV patch
        var noMmap = false
    }

    /// Emits one dictionary per event: "loaded", then one "clip" per clip, or "error".
    static func run(_ c: Config, clips: [(id: String, url: URL)], emit: ([String: Any]) -> Void) {
        let f0 = Footprint.read()
        do {
            let t0 = Date()
            let model = try Model(path: c.model.path, options: ModelOptions(backend: .cpu, noMmap: c.noMmap))
            let session = try model.session(SessionOptions(nThreads: c.threads, nCtx: c.nCtx))
            let f1 = Footprint.read()
            emit(["event": "loaded", "model": c.model.lastPathComponent, "backend": model.backend,
                  "no_mmap": c.noMmap, "n_ctx": Int(c.nCtx), "threads": Int(c.threads),
                  "load_ms": Date().timeIntervalSince(t0) * 1000,
                  "fp_before": f0.current, "fp_after_load": f1.current, "fp_peak": f1.peak,
                  "limit_mb": Footprint.limitMB() as Any,
                  "os": ProcessInfo.processInfo.operatingSystemVersionString])
            for clip in clips {
                let pcm = try Wav.load(clip.url)
                let t = Date()
                let tr = try session.run(pcm, options: RunOptions(language: c.language))
                let wall = Date().timeIntervalSince(t) * 1000
                let f = Footprint.read(), tm = session.timings
                emit(["event": "clip", "id": clip.id, "text": tr.text, "audio_s": Double(pcm.count) / 16_000,
                      "wall_ms": wall, "mel_ms": tm.melMs, "enc_ms": tm.encodeMs, "dec_ms": tm.decodeMs,
                      "fp": f.current, "fp_peak": f.peak])
            }
        } catch {
            emit(["event": "error", "message": "\(error)"])
        }
    }

    /// Models and clips that setup.sh copied into the app bundle (Resources/Probe).
    static func bundled(in bundle: URL) -> (models: [URL], clips: [(id: String, url: URL)]) {
        let dir = bundle.appendingPathComponent("Probe")
        let files = (try? FileManager.default.contentsOfDirectory(at: dir, includingPropertiesForKeys: nil)) ?? []
        let models = files.filter { $0.pathExtension == "gguf" }.sorted { $0.lastPathComponent < $1.lastPathComponent }
        let clips = files.filter { $0.pathExtension == "wav" }.sorted { $0.lastPathComponent < $1.lastPathComponent }
            .map { (id: $0.deletingPathExtension().lastPathComponent, url: $0) }
        return (models, clips)
    }

    static func language(for model: URL) -> String? {
        model.lastPathComponent.lowercased().contains("sensevoice") ? nil : "zh"
    }
}
