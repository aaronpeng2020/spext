import Foundation

/// A speech model SPEXT downloads and runs with transcribe.cpp (`SpextASR`). The repository,
/// pinned revision, file, size and sha256 are copied from the desktop's model catalog
/// (`src-tauri/src/catalog/catalog.json`, the Q8_0 file the desktop downloads by default), so
/// both download the same bytes and transcribe alike.
nonisolated struct LocalModel: Equatable, Hashable, Sendable, Identifiable {
    enum Kind: String, Sendable {
        /// SenseVoice Small: fits the keyboard (CPU, mmap; peak about 60 MB with VAD segments).
        case senseVoice
        /// Qwen3-ASR 0.6B: more accurate, 300–450 MB peak, so the app only.
        case qwen3
    }

    let kind: Kind
    let repository: String
    let revision: String
    let fileName: String
    let size: Int64
    let sha256: String

    var id: String { kind.rawValue }

    /// The language to pass transcribe.cpp: SenseVoice detects it (nil); Qwen3-ASR is told.
    func languageHint(for bcp47: String) -> String? {
        switch kind {
        case .senseVoice: nil
        case .qwen3: bcp47.hasPrefix("en") ? "en" : "zh"
        }
    }

    /// For history (`asr.model`), as the desktop records the model it ran.
    var historyName: String { "\(repository)/\(fileName)" }

    static let senseVoiceSmall = LocalModel(
        kind: .senseVoice,
        repository: "handy-computer/SenseVoiceSmall-gguf",
        revision: "4a08b8e900b38a977e32eb08d5d0697d6e72ba04",
        fileName: "SenseVoiceSmall-Q8_0.gguf",
        size: 252_684_608,
        sha256: "6c759ee4c9748c9b3f7a5a60ca74f0f7e685fb9d45d1378fce7cfd62f59adf29"
    )

    static let qwen3ASR = LocalModel(
        kind: .qwen3,
        repository: "handy-computer/Qwen3-ASR-0.6B-gguf",
        revision: "e4e16599b900eb0cb36e524514756bb92eb092b7",
        fileName: "Qwen3-ASR-0.6B-Q8_0.gguf",
        size: 850_423_456,
        sha256: "f081b2d5e23bd669d92cc331d722a8a0681943b8e6f34b48996fd5c319b5acd8"
    )

    static let all: [LocalModel] = [.senseVoiceSmall, .qwen3ASR]

    /// Where to download from, in order, as the desktop does: the mirror the user set
    /// (`{mirror}/{repo}/resolve/{revision}/{file}`, `src-tauri/src/spext/mirror.rs`), Hugging
    /// Face, then upstream's fallback (`https://blob.handy.computer/{repo}/{revision}/{file}`,
    /// `src-tauri/src/catalog/mod.rs`). Mirrors are untrusted: the sha256 decides.
    func downloadURLs(mirror: String?) -> [URL] {
        var urls: [String] = []
        if let mirror = ModelMirror.normalize(mirror ?? "") ?? nil {
            urls.append("\(mirror)/\(repository)/resolve/\(revision)/\(fileName)")
        }
        urls.append("https://huggingface.co/\(repository)/resolve/\(revision)/\(fileName)")
        urls.append("https://blob.handy.computer/\(repository)/\(revision)/\(fileName)")
        return urls.compactMap(URL.init(string:))
    }
}

/// The download mirror setting, normalized as the desktop's `normalize_mirror`.
nonisolated enum ModelMirror {
    static let hfMirror = "https://hf-mirror.com"

    /// nil: not a usable address; `.some(nil)`: empty (no mirror); `.some(url)`: use it.
    static func normalize(_ input: String) -> String?? {
        var trimmed = input.trimmingCharacters(in: .whitespacesAndNewlines)
        while trimmed.hasSuffix("/") { trimmed.removeLast() }
        if trimmed.isEmpty { return .some(nil) }
        let rest: Substring
        if trimmed.hasPrefix("https://") {
            rest = trimmed.dropFirst("https://".count)
        } else if trimmed.hasPrefix("http://") {
            rest = trimmed.dropFirst("http://".count)
        } else {
            return nil
        }
        let host = rest.split(separator: "/", omittingEmptySubsequences: false).first ?? ""
        if host.isEmpty || rest.contains(where: \.isWhitespace) || rest.contains("?") || rest.contains("#") {
            return nil
        }
        return .some(trimmed)
    }
}

/// The models on this iPhone: `Models/` in the App Group, which the keyboard maps read-only.
/// A model counts as installed once its file is there at the catalog's size; the downloader
/// only moves a file there after its sha256 matched, and replaces files whole (`rename`), so
/// a keyboard that has the old one mapped never sees it change under it.
nonisolated struct ModelStore: Sendable {
    let directory: URL

    init(directory: URL) {
        self.directory = directory
    }

    /// The App Group's `Models/`, nil without the App Group (a keyboard without Full Access).
    static func shared() -> ModelStore? {
        guard let group = FileManager.default.containerURL(
            forSecurityApplicationGroupIdentifier: SpextIdentifiers.appGroup
        ) else { return nil }
        return ModelStore(directory: group.appendingPathComponent("Models", isDirectory: true))
    }

    func url(of model: LocalModel) -> URL {
        directory.appendingPathComponent(model.fileName)
    }

    func isInstalled(_ model: LocalModel) -> Bool {
        let path = url(of: model).path
        guard let attributes = try? FileManager.default.attributesOfItem(atPath: path),
              let size = attributes[.size] as? NSNumber else { return false }
        return size.int64Value == model.size
    }

    var installed: Set<LocalModel.Kind> {
        Set(LocalModel.all.filter(isInstalled).map(\.kind))
    }

    /// Bytes the models take on disk.
    func bytesUsed() -> Int64 {
        LocalModel.all.reduce(0) { total, model in
            let size = (try? FileManager.default.attributesOfItem(atPath: url(of: model).path)[.size] as? NSNumber)?.int64Value ?? 0
            return total + size
        }
    }

    func delete(_ model: LocalModel) throws {
        let target = url(of: model)
        if FileManager.default.fileExists(atPath: target.path) {
            try FileManager.default.removeItem(at: target)
        }
    }

    /// Moves a verified download into place in one step (a new inode: whoever has the old
    /// file mapped keeps reading the old one).
    func install(_ downloaded: URL, as model: LocalModel) throws {
        try FileManager.default.createDirectory(at: directory, withIntermediateDirectories: true)
        let target = url(of: model)
        if FileManager.default.fileExists(atPath: target.path) {
            _ = try FileManager.default.replaceItemAt(target, withItemAt: downloaded)
        } else {
            try FileManager.default.moveItem(at: downloaded, to: target)
        }
    }
}

/// The Silero VAD model (the desktop's `silero-vad-v6.2-F32.gguf`), bundled with the app.
/// The keyboard reads it from the app that contains it, as it loads the app's frameworks.
nonisolated enum VADModel {
    static let fileName = "silero-vad-v6.2-F32.gguf"

    static var url: URL? {
        if let own = Bundle.main.url(forResource: fileName, withExtension: nil) { return own }
        // SPEXT.app/PlugIns/SPEXTKeyboard.appex → SPEXT.app
        let app = Bundle.main.bundleURL.deletingLastPathComponent().deletingLastPathComponent()
        let candidate = app.appendingPathComponent(fileName)
        if FileManager.default.fileExists(atPath: candidate.path) { return candidate }
        // Unit tests: the test bundle carries a copy.
        for bundle in Bundle.allBundles {
            if let url = bundle.url(forResource: fileName, withExtension: nil) { return url }
        }
        return nil
    }
}
