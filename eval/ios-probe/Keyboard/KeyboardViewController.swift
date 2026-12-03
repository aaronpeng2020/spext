import UIKit

/// On-device probe keyboard: shows this keyboard's memory limit (footprint +
/// os_proc_available_memory) and runs a bundled model on the first bundled clip inside
/// the keyboard process, so the real limit and peak can be read on an iPhone.
/// Models are read from the containing app's bundle (the keyboard sits in its PlugIns/).
final class KeyboardViewController: UIInputViewController {
    private let label = UILabel()
    private let stack = UIStackView()

    override func viewDidLoad() {
        super.viewDidLoad()
        label.numberOfLines = 0
        label.font = .monospacedSystemFont(ofSize: 11, weight: .regular)
        stack.axis = .vertical
        stack.spacing = 6
        stack.translatesAutoresizingMaskIntoConstraints = false
        view.addSubview(stack)
        NSLayoutConstraint.activate([
            stack.leadingAnchor.constraint(equalTo: view.leadingAnchor, constant: 8),
            stack.trailingAnchor.constraint(equalTo: view.trailingAnchor, constant: -8),
            stack.topAnchor.constraint(equalTo: view.topAnchor, constant: 8),
            stack.bottomAnchor.constraint(lessThanOrEqualTo: view.bottomAnchor, constant: -8),
            view.heightAnchor.constraint(equalToConstant: 260),
        ])
        let row = UIStackView()
        row.spacing = 8
        row.addArrangedSubview(button("🌐") { [weak self] in self?.advanceToNextInputMode() })
        let app = Bundle.main.bundleURL.deletingLastPathComponent().deletingLastPathComponent()
        let bundled = ProbeRunner.bundled(in: app)
        for m in bundled.models {
            row.addArrangedSubview(button(String(m.lastPathComponent.prefix(12))) { [weak self] in
                self?.run(m, clips: Array(bundled.clips.prefix(3)))
            })
        }
        stack.addArrangedSubview(row)
        stack.addArrangedSubview(label)
        show("core: \(pinyinKey(text: "会话"))  models: \(bundled.models.count)  clips: \(bundled.clips.count)")
    }

    private func button(_ title: String, _ action: @escaping () -> Void) -> UIButton {
        let b = UIButton(type: .system, primaryAction: UIAction { _ in action() })
        b.setTitle(title, for: .normal)
        return b
    }

    private func show(_ extra: String) {
        let fp = Footprint.read()
        let limit = Footprint.limitMB().map { String(format: "%.0f", $0) } ?? "n/a"
        label.text = String(format: "footprint %.1f MB  peak %.1f MB  limit %@ MB\n", fp.current, fp.peak, limit) + extra
    }

    private func run(_ model: URL, clips: [(id: String, url: URL)]) {
        show("running \(model.lastPathComponent)…")
        var c = ProbeRunner.Config(model: model)
        c.language = ProbeRunner.language(for: model)
        c.nCtx = model.lastPathComponent.contains("Qwen") ? 512 : 0
        Thread.detachNewThread {
            var out: [String] = []
            ProbeRunner.run(c, clips: clips) { d in
                switch d["event"] as? String {
                case "loaded": out.append(String(format: "load %.0f ms, fp %.0f MB", d["load_ms"] as? Double ?? 0, d["fp_after_load"] as? Double ?? 0))
                case "clip":
                    let text = String((d["text"] as? String ?? "").prefix(24))
                    out.append(String(format: "%.1fs audio %.0f ms peak %.0f MB ", d["audio_s"] as? Double ?? 0,
                                      d["wall_ms"] as? Double ?? 0, d["fp_peak"] as? Double ?? 0) + text)
                default: out.append("\(d)")
                }
            }
            DispatchQueue.main.async { self.show(out.joined(separator: "\n")) }
        }
    }
}
