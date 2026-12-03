import SwiftUI

/// Two modes.
/// - Headless (simulator): PROBE_MODEL + PROBE_LIST (lines "id<TAB>wav path") via SIMCTL_CHILD_*;
///   prints one JSON line per event to stdout and exits. PROBE_CORE=1 runs the spext-core check.
/// - UI (iPhone): runs each model bundled by setup.sh over the bundled clips and shows the JSON lines.
@main
struct ProbeApp: App {
    init() {
        let env = ProcessInfo.processInfo.environment
        if env["PROBE_CORE"] == "1" {
            Thread.detachNewThread { CoreCheck.run(print: Self.printLine); exit(0) }
        } else if let model = env["PROBE_MODEL"], let list = env["PROBE_LIST"] {
            Thread.detachNewThread {
                let clips: [(id: String, url: URL)] = ((try? String(contentsOfFile: list, encoding: .utf8)) ?? "")
                    .split(separator: "\n").compactMap {
                        let p = $0.split(separator: "\t", maxSplits: 1).map(String.init)
                        return p.count == 2 ? (p[0], URL(fileURLWithPath: p[1])) : nil
                    }
                var c = ProbeRunner.Config(model: URL(fileURLWithPath: model))
                c.language = env["PROBE_LANG"].flatMap { $0 == "auto" ? nil : $0 }
                c.threads = Int32(env["PROBE_THREADS"] ?? "4") ?? 4
                c.nCtx = Int32(env["PROBE_NCTX"] ?? "0") ?? 0
                c.noMmap = env["PROBE_NO_MMAP"] == "1"
                ProbeRunner.run(c, clips: clips, emit: Self.printLine)
                exit(0)
            }
        }
    }

    static func printLine(_ d: [String: Any]) {
        FileHandle.standardOutput.write(ProbeView.json(d) + Data("\n".utf8))
    }

    var body: some Scene { WindowGroup { ProbeView() } }
}

struct ProbeView: View {
    @State private var lines: [String] = []
    @State private var busy = false
    private let bundled = ProbeRunner.bundled(in: Bundle.main.bundleURL)

    static func json(_ d: [String: Any]) -> Data {
        (try? JSONSerialization.data(withJSONObject: d, options: [.sortedKeys])) ?? Data()
    }

    var body: some View {
        NavigationStack {
            List {
                Section("Run (CPU backend, mmap)") {
                    ForEach(bundled.models, id: \.self) { m in
                        Button(m.lastPathComponent) { start { emit in
                            var c = ProbeRunner.Config(model: m); c.language = ProbeRunner.language(for: m)
                            c.nCtx = m.lastPathComponent.contains("Qwen") ? 1024 : 0
                            ProbeRunner.run(c, clips: bundled.clips, emit: emit)
                        } }
                    }
                    Button("spext-core (UniFFI)") { start { CoreCheck.run(print: $0) } }
                    if bundled.models.isEmpty { Text("No models bundled: run eval/ios-probe/setup.sh") }
                }
                Section("Output (\(bundled.clips.count) clips)") {
                    ForEach(Array(lines.enumerated()), id: \.offset) { Text($0.element).font(.caption.monospaced()) }
                }
            }
            .navigationTitle(busy ? "Running…" : "SPEXT probe")
            .toolbar { ShareLink(item: lines.joined(separator: "\n")) }
        }
    }

    private func start(_ work: @escaping (@escaping ([String: Any]) -> Void) -> Void) {
        busy = true; lines = []
        Thread.detachNewThread {
            work { d in
                let s = String(decoding: Self.json(d), as: UTF8.self)
                DispatchQueue.main.async { lines.append(s) }
            }
            DispatchQueue.main.async { busy = false }
        }
    }
}

enum CoreCheck {
    static func run(print: ([String: Any]) -> Void) {
        let before = Footprint.read().current
        let path = NSTemporaryDirectory() + "lexicon.sqlite"
        try? FileManager.default.removeItem(atPath: path)
        do {
            let lex = try Lexicon.open(path: path)
            for w in ["会话", "会话", "绘画", "Kubernetes", "灰化"] { try lex.add(word: w) }
            print(["event": "core", "pinyin": pinyinKey(text: "说的是会话不是绘画 Swift"),
                   "homophones_of_绘画": try lex.homophones(heard: "绘画"),
                   "fp_delta_mb": Footprint.read().current - before])
        } catch {
            print(["event": "core-error", "message": "\(error)"])
        }
    }
}
