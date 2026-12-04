import CryptoKit
import Foundation
import Observation

/// Where one model's download stands. A pure value: `ModelDownloadMachine` moves it on events.
nonisolated enum ModelDownloadState: Equatable, Sendable {
    case notDownloaded
    case downloading(received: Int64, total: Int64)
    case paused(received: Int64, total: Int64)
    case verifying
    case installed
    case failed(ModelDownloadFailure)

    var isActive: Bool {
        switch self {
        case .downloading, .verifying: true
        default: false
        }
    }

    var fraction: Double? {
        switch self {
        case .downloading(let received, let total), .paused(let received, let total):
            total > 0 ? min(1, Double(received) / Double(total)) : nil
        default: nil
        }
    }
}

nonisolated enum ModelDownloadFailure: String, Equatable, Sendable {
    /// Every address failed to download.
    case network
    /// Every download's sha256 differed from the catalog's.
    case checksum
    /// Not enough free space.
    case disk
    /// Moving the file into place failed.
    case install
}

nonisolated enum ModelDownloadEvent: Equatable, Sendable {
    case start(total: Int64)
    case progress(received: Int64, total: Int64)
    case pause
    case resume
    /// The file arrived; it is being checked.
    case downloaded
    case verified
    /// The sha256 differed, or the transfer failed: `hasNextURL` says whether another address is left to try.
    case checksumMismatch(hasNextURL: Bool)
    case transferFailed(hasNextURL: Bool)
    case installFailed
    case noSpace
    case deleted
    case found
}

/// The download state machine (docs/m6.md, work package 3): not downloaded → downloading
/// (progress) ⇄ paused → verifying → installed; a failed transfer or a wrong sha256 moves on
/// to the next address, and fails when none is left. Deleting goes back to not downloaded.
nonisolated enum ModelDownloadMachine {
    static func reduce(_ state: ModelDownloadState, _ event: ModelDownloadEvent) -> ModelDownloadState {
        switch (state, event) {
        case (_, .deleted): return .notDownloaded
        case (_, .found): return .installed
        case (_, .noSpace): return .failed(.disk)
        case (.notDownloaded, .start(let total)), (.failed, .start(let total)):
            return .downloading(received: 0, total: total)
        case (.downloading, .progress(let received, let total)):
            return .downloading(received: received, total: total)
        case (.downloading(let received, let total), .pause):
            return .paused(received: received, total: total)
        case (.paused(let received, let total), .resume):
            return .downloading(received: received, total: total)
        case (.downloading, .downloaded):
            return .verifying
        case (.verifying, .verified):
            return .installed
        case (.verifying, .checksumMismatch(let next)):
            return next ? .downloading(received: 0, total: 0) : .failed(.checksum)
        case (.downloading, .transferFailed(let next)), (.paused, .transferFailed(let next)):
            return next ? .downloading(received: 0, total: 0) : .failed(.network)
        case (.verifying, .installFailed):
            return .failed(.install)
        default:
            return state
        }
    }
}

/// Moves bytes for `ModelDownloader`: a background `URLSession` in the app, a stub in tests.
@MainActor
protocol ModelDownloadTransport: AnyObject {
    var events: ((ModelTransportEvent) -> Void)? { get set }
    func start(id: String, url: URL, resumeData: Data?, allowsCellular: Bool)
    /// Stops and returns what resuming needs (nil if it can't resume).
    func pause(id: String) async -> Data?
    func cancel(id: String)
    /// Transfers still running from before (the app was relaunched), by id.
    func running() async -> Set<String>
}

nonisolated enum ModelTransportEvent: Sendable {
    case progress(id: String, received: Int64, total: Int64)
    /// The file, already moved somewhere stable (the system deletes its temporary file).
    case finished(id: String, file: URL)
    case failed(id: String, resumeData: Data?)
}

/// Downloads SPEXT's speech models into the App Group (Settings › Recognition › Models):
/// progress, pause and resume, sha256 against the catalog, Wi-Fi only, delete, space used.
/// Addresses come from `LocalModel.downloadURLs` (mirror → Hugging Face → upstream's
/// fallback), tried in order.
@MainActor
@Observable
final class ModelDownloader {
    private(set) var states: [LocalModel.Kind: ModelDownloadState] = [:]
    @ObservationIgnored let store: ModelStore
    @ObservationIgnored private let transport: any ModelDownloadTransport
    @ObservationIgnored private let settings: SpextSettings
    @ObservationIgnored private var urlIndex: [LocalModel.Kind: Int] = [:]
    @ObservationIgnored private var resumeData: [LocalModel.Kind: Data] = [:]
    @ObservationIgnored private let freeSpace: () -> Int64?
    @ObservationIgnored private let verify: @Sendable (URL, String) async -> Bool
    /// Called after a model is installed or deleted (the app drops models it keeps loaded).
    @ObservationIgnored var onModelsChanged: () -> Void = {}

    init(
        store: ModelStore,
        transport: any ModelDownloadTransport,
        settings: SpextSettings = SpextSettings(),
        freeSpace: @escaping () -> Int64? = ModelDownloader.systemFreeSpace,
        verify: @escaping @Sendable (URL, String) async -> Bool = { url, sha in await ModelDownloader.sha256Matches(url, sha) }
    ) {
        self.store = store
        self.transport = transport
        self.settings = settings
        self.freeSpace = freeSpace
        self.verify = verify
        for model in LocalModel.all {
            states[model.kind] = store.isInstalled(model) ? .installed : .notDownloaded
        }
        transport.events = { [weak self] event in self?.handle(event) }
        Task { [weak self] in
            guard let self else { return }
            for id in await transport.running() {
                guard let model = LocalModel.all.first(where: { $0.id == Self.modelID(of: id) }) else { continue }
                self.urlIndex[model.kind] = Self.urlIndex(of: id)
                if self.states[model.kind] != .installed {
                    self.states[model.kind] = .downloading(received: 0, total: model.size)
                }
            }
        }
    }

    func state(of model: LocalModel) -> ModelDownloadState {
        states[model.kind] ?? .notDownloaded
    }

    func start(_ model: LocalModel) {
        let state = state(of: model)
        guard !state.isActive, state != .installed else { return }
        if case .paused = state {
            resume(model)
            return
        }
        // The model plus 10% room for the system.
        if let free = freeSpace(), free < model.size + model.size / 10 {
            apply(.noSpace, to: model)
            return
        }
        urlIndex[model.kind] = 0
        apply(.start(total: model.size), to: model)
        launch(model)
    }

    func pause(_ model: LocalModel) {
        guard case .downloading = state(of: model) else { return }
        apply(.pause, to: model)
        Task {
            if let data = await transport.pause(id: taskID(model)) {
                resumeData[model.kind] = data
            }
        }
    }

    func resume(_ model: LocalModel) {
        guard case .paused = state(of: model) else { return }
        apply(.resume, to: model)
        launch(model, resumeData: resumeData.removeValue(forKey: model.kind))
    }

    func delete(_ model: LocalModel) {
        transport.cancel(id: taskID(model))
        resumeData[model.kind] = nil
        try? store.delete(model)
        apply(.deleted, to: model)
        onModelsChanged()
    }

    var bytesUsed: Int64 { store.bytesUsed() }

    // MARK: - Transport events

    private func handle(_ event: ModelTransportEvent) {
        switch event {
        case .progress(let id, let received, let total):
            guard let model = model(for: id), case .downloading = state(of: model) else { return }
            apply(.progress(received: received, total: total > 0 ? total : model.size), to: model)
        case .finished(let id, let file):
            guard let model = model(for: id) else {
                try? FileManager.default.removeItem(at: file)
                return
            }
            apply(.downloaded, to: model)
            let verify = self.verify
            Task {
                let ok = await verify(file, model.sha256)
                self.finishVerifying(model, file: file, ok: ok)
            }
        case .failed(let id, let data):
            guard let model = model(for: id) else { return }
            if case .paused = state(of: model) {
                if let data { resumeData[model.kind] = data }
                return
            }
            // Cancelled by Delete, or a stale task: nothing to retry.
            guard case .downloading = state(of: model) else { return }
            let next = nextURL(model)
            apply(.transferFailed(hasNextURL: next), to: model)
            if next { launch(model) }
        }
    }

    private func finishVerifying(_ model: LocalModel, file: URL, ok: Bool) {
        guard ok else {
            try? FileManager.default.removeItem(at: file)
            let next = nextURL(model)
            apply(.checksumMismatch(hasNextURL: next), to: model)
            if next { launch(model) }
            return
        }
        do {
            try store.install(file, as: model)
            apply(.verified, to: model)
            onModelsChanged()
        } catch {
            try? FileManager.default.removeItem(at: file)
            apply(.installFailed, to: model)
        }
    }

    // MARK: - Helpers

    private func launch(_ model: LocalModel, resumeData: Data? = nil) {
        let urls = model.downloadURLs(mirror: settings.modelMirror)
        let index = min(urlIndex[model.kind] ?? 0, urls.count - 1)
        transport.start(id: taskID(model), url: urls[index], resumeData: resumeData, allowsCellular: !settings.wifiOnly)
    }

    /// Moves on to the next address; false when there is none.
    private func nextURL(_ model: LocalModel) -> Bool {
        let count = model.downloadURLs(mirror: settings.modelMirror).count
        let next = (urlIndex[model.kind] ?? 0) + 1
        guard next < count else { return false }
        urlIndex[model.kind] = next
        return true
    }

    private func apply(_ event: ModelDownloadEvent, to model: LocalModel) {
        states[model.kind] = ModelDownloadMachine.reduce(state(of: model), event)
    }

    private func taskID(_ model: LocalModel) -> String {
        "\(model.id)|\(urlIndex[model.kind] ?? 0)"
    }

    private func model(for taskID: String) -> LocalModel? {
        let id = Self.modelID(of: taskID)
        guard let model = LocalModel.all.first(where: { $0.id == id }),
              Self.urlIndex(of: taskID) == (urlIndex[model.kind] ?? 0) else { return nil }
        return model
    }

    nonisolated private static func modelID(of taskID: String) -> String {
        String(taskID.split(separator: "|").first ?? "")
    }

    nonisolated private static func urlIndex(of taskID: String) -> Int {
        taskID.split(separator: "|").dropFirst().first.flatMap { Int($0) } ?? 0
    }

    nonisolated static func systemFreeSpace() -> Int64? {
        let home = URL(fileURLWithPath: NSHomeDirectory())
        return (try? home.resourceValues(forKeys: [.volumeAvailableCapacityForImportantUsageKey]))?
            .volumeAvailableCapacityForImportantUsage
    }

    /// Reads the file in 4 MB pieces (an 850 MB model never sits in memory whole).
    nonisolated static func sha256Matches(_ url: URL, _ expected: String) async -> Bool {
        await Task.detached(priority: .utility) {
            guard let handle = try? FileHandle(forReadingFrom: url) else { return false }
            defer { try? handle.close() }
            var hasher = SHA256()
            while true {
                let chunk = autoreleasepool { try? handle.read(upToCount: 4 << 20) }
                guard let chunk, !chunk.isEmpty else { break }
                hasher.update(data: chunk)
            }
            let hex = hasher.finalize().map { String(format: "%02x", $0) }.joined()
            return hex == expected.lowercased()
        }.value
    }
}

/// The app's background `URLSession` for models: transfers continue while SPEXT is suspended,
/// and iOS relaunches it to finish (`SpextAppDelegate`). Each task's description is
/// `<model id>|<address index>`. A finished file is moved next to the models at once, as
/// the system deletes its temporary file when the delegate call returns.
@MainActor
final class BackgroundDownloadTransport: NSObject, ModelDownloadTransport, URLSessionDownloadDelegate, @unchecked Sendable {
    static let identifier = "ai.spext.ios.models"
    static let shared = BackgroundDownloadTransport()

    var events: ((ModelTransportEvent) -> Void)?
    /// Set by the app delegate when iOS relaunches SPEXT for this session's events.
    nonisolated(unsafe) static var backgroundCompletion: (() -> Void)?

    private lazy var session: URLSession = {
        let config = URLSessionConfiguration.background(withIdentifier: Self.identifier)
        config.sessionSendsLaunchEvents = true
        config.isDiscretionary = false
        return URLSession(configuration: config, delegate: self, delegateQueue: nil)
    }()

    func start(id: String, url: URL, resumeData: Data?, allowsCellular: Bool) {
        let task: URLSessionDownloadTask
        if let resumeData {
            task = session.downloadTask(withResumeData: resumeData)
        } else {
            var request = URLRequest(url: url)
            request.allowsCellularAccess = allowsCellular
            request.allowsExpensiveNetworkAccess = allowsCellular
            task = session.downloadTask(with: request)
        }
        task.taskDescription = id
        task.resume()
    }

    func pause(id: String) async -> Data? {
        guard let task = await task(id) as? URLSessionDownloadTask else { return nil }
        return await task.cancelByProducingResumeData()
    }

    func cancel(id: String) {
        Task { await task(id)?.cancel() }
    }

    func running() async -> Set<String> {
        let tasks = await session.allTasks
        return Set(tasks.filter { $0.state == .running || $0.state == .suspended }.compactMap(\.taskDescription))
    }

    private func task(_ id: String) async -> URLSessionTask? {
        let model = id.split(separator: "|").first.map(String.init) ?? id
        return await session.allTasks.first { ($0.taskDescription ?? "").hasPrefix(model + "|") }
    }

    nonisolated private func send(_ event: ModelTransportEvent) {
        Task { @MainActor in self.events?(event) }
    }

    nonisolated func urlSession(_ session: URLSession, downloadTask: URLSessionDownloadTask, didWriteData _: Int64,
                                totalBytesWritten: Int64, totalBytesExpectedToWrite: Int64) {
        guard let id = downloadTask.taskDescription else { return }
        send(.progress(id: id, received: totalBytesWritten, total: totalBytesExpectedToWrite))
    }

    nonisolated func urlSession(_ session: URLSession, downloadTask: URLSessionDownloadTask, didFinishDownloadingTo location: URL) {
        guard let id = downloadTask.taskDescription else { return }
        let status = (downloadTask.response as? HTTPURLResponse)?.statusCode ?? 200
        guard (200..<300).contains(status), let models = ModelStore.shared()?.directory else {
            send(.failed(id: id, resumeData: nil))
            return
        }
        let kept = models.appendingPathComponent(".download-\(UUID().uuidString)")
        do {
            try FileManager.default.createDirectory(at: models, withIntermediateDirectories: true)
            try FileManager.default.moveItem(at: location, to: kept)
            send(.finished(id: id, file: kept))
        } catch {
            send(.failed(id: id, resumeData: nil))
        }
    }

    nonisolated func urlSession(_ session: URLSession, task: URLSessionTask, didCompleteWithError error: Error?) {
        guard let error, let id = task.taskDescription else { return }
        let data = (error as NSError).userInfo[NSURLSessionDownloadTaskResumeData] as? Data
        send(.failed(id: id, resumeData: data))
    }

    nonisolated func urlSessionDidFinishEvents(forBackgroundURLSession session: URLSession) {
        Task { @MainActor in
            Self.backgroundCompletion?()
            Self.backgroundCompletion = nil
        }
    }
}
