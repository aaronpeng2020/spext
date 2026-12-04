import Foundation
import Observation
import SpextCore

/// Sync in the app (docs/m6.md, work package 4): one `SyncClient` used on a serial queue, the
/// schedule (launch and coming forward, after local changes, every 5 minutes in the
/// foreground, by hand, background refresh), what a sync's result means for the pages, and the
/// Sync page's actions. The keyboard never syncs: what it writes, the triggers record, and the
/// next sync here pushes it.
///
/// The engine keeps SQLite connections to the App Group's databases open, so the client is
/// let go when the app goes to the background (iOS ends a suspended app holding a lock on a
/// file in a shared container) and opened again when needed.
@MainActor
@Observable
final class SyncService {
    struct Dependencies {
        var files: SpextFiles?
        var keys: any SyncKeyStoring
        var config: SyncConfigStore
        var modes: ModeStore
        var transport: () -> any HttpTransport
        /// Timers and background refresh (off in tests, which drive syncs themselves).
        var schedules = true
        var platform = "ios"
    }

    static let shared = SyncService(Dependencies(
        files: SpextFiles(appGroup: SpextIdentifiers.appGroup),
        keys: KeychainSyncKeyStore(),
        config: SyncConfigStore(),
        modes: ModeStore(),
        transport: { URLSessionTransport() }
    ))

    /// Posted on the main thread after another device's changes were merged; `userInfo["collections"]`: `[String]`.
    static let didMerge = Notification.Name("ai.spext.ios.sync.didMerge")
    /// Post after a local change in the app (a dictation, an edit, the lexicon, modes): sync soon.
    static let localChange = Notification.Name("ai.spext.ios.sync.localChange")

    // Pages read these.
    private(set) var phase: SyncPhase = .off
    private(set) var config: SyncConfig
    var join: JoinFlow = .input
    private(set) var lastReport: SyncReport?
    private(set) var devices: [SyncDevice] = []
    private(set) var progress: SyncProgress?
    private(set) var status: SyncStatus?
    private(set) var serverStatus: SyncSpaceStatus?
    /// A new pairing after "Lost device" (shown once).
    private(set) var rotated: SyncRotation?
    private(set) var recentErrors: [SyncUIError] = []
    /// The last action's error, for the page to show next to it.
    var actionError: SyncUIError?
    private(set) var busy = false

    private let deps: Dependencies
    private let queue = DispatchQueue(label: "ai.spext.ios.sync", qos: .utility)
    private var client: SyncClient?
    private var pendingJoin: SyncAccount?
    private var pendingJoinText: String?
    private var backoff: TimeInterval = 0
    private var retryTask: Task<Void, Never>?
    private var nudgeTask: Task<Void, Never>?
    private var periodicTask: Task<Void, Never>?
    private var syncing = false
    private var observers: [NSObjectProtocol] = []
    let docs: ModeSyncDocs

    init(_ deps: Dependencies) {
        self.deps = deps
        config = deps.config.config
        docs = ModeSyncDocs(store: deps.modes)
        docs.onChange = {
            Task { @MainActor in NotificationCenter.default.post(name: SyncService.didMerge, object: nil, userInfo: ["collections": ["mode"]]) }
        }
        if deps.schedules {
            observers.append(NotificationCenter.default.addObserver(forName: Self.localChange, object: nil, queue: .main) { _ in
                MainActor.assumeIsolated { SyncService.shared.nudge() }
            })
            observers.append(NotificationCenter.default.addObserver(forName: DictationPipeline.didAppend, object: nil, queue: .main) { _ in
                MainActor.assumeIsolated { SyncService.shared.nudge() }
            })
            observers.append(NotificationCenter.default.addObserver(forName: ModeStore.didChange, object: nil, queue: .main) { _ in
                MainActor.assumeIsolated { SyncService.shared.nudge() }
            })
        }
    }

    var defaultDeviceName: String { "iPhone" }

    // MARK: - The engine

    private func openClient() throws -> SyncClient {
        if let client { return client }
        guard let files = deps.files else { throw SyncUIError(code: "db", detail: "no App Group") }
        // The engine expects both databases' tables: they exist only once the stores opened them
        // (with the personal lexicon off, `spext.db` may never have been).
        try FileManager.default.createDirectory(at: files.directory, withIntermediateDirectories: true)
        try HistoryStore.open(path: files.history.path).close()
        try Lexicon.open(path: files.lexicon.path).close()
        let made = try SyncClient.open(
            historyPath: files.history.path,
            lexiconPath: files.lexicon.path,
            statePath: files.syncState.path,
            transport: deps.transport(),
            docs: docs,
            allowInsecureHttp: config.allowInsecureHttp
        )
        made.setProgressListener(listener: ProgressRelay { [weak self] p in
            Task { @MainActor in self?.progress = p }
        })
        client = made
        return made
    }

    /// Runs blocking engine calls on the sync queue.
    private func engine<T: Sendable>(_ work: @escaping @Sendable (SyncClient) throws -> T) async throws -> T {
        let client = try openClient()
        return try await withCheckedThrowingContinuation { cont in
            queue.async { cont.resume(with: Result { try work(client) }) }
        }
    }

    /// Lets go of the engine's database connections (going to the background).
    func suspend() {
        client?.cancel()
        let released = client
        client = nil
        // Drop it on the queue, after anything still running there.
        queue.async { _ = released }
        retryTask?.cancel()
        nudgeTask?.cancel()
        periodicTask?.cancel()
    }

    private func account(_ code: String) -> SyncAccount {
        SyncAccount(server: config.server, keyCode: code, invite: config.invite, deviceName: config.deviceName.isEmpty ? defaultDeviceName : config.deviceName, platform: deps.platform)
    }

    private func save(_ change: (inout SyncConfig) -> Void) {
        var c = config
        change(&c)
        config = c
        deps.config.config = c
    }

    // MARK: - Launch and foreground

    /// At launch and coming forward: set the account up from the keychain and sync.
    func resume() {
        guard config.isOn, let space = config.spaceID else {
            phase = .off
            return
        }
        switch deps.keys.read(space: space) {
        case .failure, .success(nil):
            phase = .keyUnavailable
            return
        case .success(let code?):
            let acct = account(code)
            Task {
                do {
                    _ = try await engine { try $0.setAccount(account: acct) }
                    if let stopped = config.stoppedCode {
                        phase = .stopped(SyncUIError(code: stopped))
                    } else {
                        if case .off = phase { phase = .idle(lastSyncMs: nil) }
                        if case .keyUnavailable = phase { phase = .idle(lastSyncMs: nil) }
                        await refreshStatus()
                        if deps.schedules { schedule(after: 1) }
                    }
                } catch {
                    record(SyncLogic.view(error))
                }
            }
        }
        if deps.schedules { startPeriodic() }
    }

    private func startPeriodic() {
        periodicTask?.cancel()
        periodicTask = Task { [weak self] in
            while !Task.isCancelled {
                try? await Task.sleep(for: .seconds(300))
                guard !Task.isCancelled else { return }
                _ = await self?.syncNow(manual: false)
            }
        }
    }

    /// A local change: sync within 5 seconds, several changes at once.
    func nudge() {
        guard config.isOn, deps.schedules else { return }
        nudgeTask?.cancel()
        nudgeTask = Task { [weak self] in
            try? await Task.sleep(for: .seconds(5))
            guard !Task.isCancelled else { return }
            _ = await self?.syncNow(manual: false)
        }
    }

    private func schedule(after seconds: TimeInterval) {
        retryTask?.cancel()
        retryTask = Task { [weak self] in
            try? await Task.sleep(for: .seconds(seconds))
            guard !Task.isCancelled else { return }
            _ = await self?.syncNow(manual: false)
        }
    }

    // MARK: - Syncing

    /// One sync. `manual` ("Sync now") also runs when automatic sync stopped, and resets the backoff.
    @discardableResult
    func syncNow(manual: Bool = true) async -> SyncReport? {
        guard config.isOn, !syncing else { return nil }
        if case .keyUnavailable = phase { return nil }
        if !manual, config.stoppedCode != nil { return nil }
        if manual {
            backoff = 0
            save { $0.stoppedCode = nil }
        }
        syncing = true
        phase = .syncing
        defer {
            syncing = false
            progress = nil
        }
        do {
            let report = try await engine { try $0.sync() }
            backoff = 0
            lastReport = report
            phase = .idle(lastSyncMs: Int64(Date().timeIntervalSince1970 * 1000))
            await refreshStatus()
            handle(report)
            return report
        } catch {
            let e = SyncLogic.view(error)
            record(e)
            return nil
        }
    }

    private func handle(_ report: SyncReport) {
        if !report.changed.isEmpty {
            NotificationCenter.default.post(name: Self.didMerge, object: nil, userInfo: ["collections": report.changed])
        }
        // `removedFiles`: other devices' deletes name recordings; SPEXT for iPhone keeps none
        // (history's `file_name` is only a key), so there is nothing to delete here.
    }

    private func record(_ e: SyncUIError) {
        recentErrors = Array(([e] + recentErrors).prefix(5))
        if e.code == "cancelled" {
            phase = .idle(lastSyncMs: status?.lastSyncMs)
            return
        }
        if e.transient {
            phase = .retrying(e)
            backoff = backoff == 0 ? 2 : min(backoff * 2, 300)
            let wait = max(backoff, Double(e.retryAfter ?? 0))
            if deps.schedules { schedule(after: wait) }
        } else {
            phase = .stopped(e)
            save { $0.stoppedCode = e.code }
        }
    }

    func refreshStatus() async {
        status = try? await engine { try $0.status() }
        if case .idle = phase, let last = status?.lastSyncMs { phase = .idle(lastSyncMs: last) }
    }

    // MARK: - Starting and joining

    /// The first device: a new key and a new sync space on `server`.
    func start(server: String, invite: String?, deviceName: String) async -> Bool {
        actionError = nil
        let server = server.trimmingCharacters(in: .whitespacesAndNewlines)
        if let problem = SyncLogic.addressProblem(server, allowInsecure: config.allowInsecureHttp) {
            actionError = SyncUIError(code: "bad_server", detail: problem.rawValue)
            return false
        }
        busy = true
        defer { busy = false }
        let code = generateSyncKey()
        do {
            let pairing = try makePairing(server: server, keyCode: code)
            save {
                $0.server = server
                $0.invite = invite?.trimmingCharacters(in: .whitespacesAndNewlines).nilIfEmpty
                $0.deviceName = deviceName.trimmingCharacters(in: .whitespacesAndNewlines)
            }
            try deps.keys.write(code, space: pairing.spaceId)
            let acct = account(code)
            _ = try await engine { try $0.join(account: acct, uploadExisting: true) }
            save {
                $0.spaceID = pairing.spaceId
                $0.skippedUpload = false
                $0.stoppedCode = nil
            }
            phase = .idle(lastSyncMs: nil)
            await syncNow()
            if deps.schedules { startPeriodic() }
            return true
        } catch {
            actionError = SyncLogic.view(error)
            if let space = try? parsePairing(text: code, defaultServer: server, allowInsecureHttp: config.allowInsecureHttp).spaceId {
                deps.keys.delete(space: space)
            }
            await dropTriggersIfOff()
            return false
        }
    }

    /// The preview before joining: where to, HTTPS or not, how many records go up. Nothing is
    /// joined until `confirmJoin`.
    func previewJoin(text: String, server: String?) async {
        actionError = nil
        join = join.reduce(.submit)
        let trimmed = text.trimmingCharacters(in: .whitespacesAndNewlines)
        do {
            let pairing = try parsePairing(text: trimmed, defaultServer: server?.trimmingCharacters(in: .whitespacesAndNewlines).nilIfEmpty,
                                           allowInsecureHttp: config.allowInsecureHttp)
            let acct = SyncAccount(server: pairing.server, keyCode: pairing.keyCode, invite: config.invite,
                                   deviceName: config.deviceName.isEmpty ? defaultDeviceName : config.deviceName, platform: deps.platform)
            let preview = try await engine { try $0.previewJoin(account: acct) }
            pendingJoin = acct
            pendingJoinText = trimmed
            join = join.reduce(.previewed(preview))
        } catch {
            join = join.reduce(.failed(SyncLogic.view(error, pasted: trimmed)))
            await dropTriggersIfOff()
        }
    }

    func setUploadExisting(_ on: Bool) {
        join = join.reduce(.toggleUpload(on))
    }

    /// Joins what the preview showed.
    func confirmJoin(deviceName: String) async -> Bool {
        guard join.canConfirm, let acct0 = pendingJoin else {
            actionError = SyncUIError(code: "no_pending_join")
            return false
        }
        let upload = join.uploadExisting
        join = join.reduce(.confirm)
        var acct = acct0
        let name = deviceName.trimmingCharacters(in: .whitespacesAndNewlines)
        if !name.isEmpty { acct.deviceName = name }
        busy = true
        defer { busy = false }
        do {
            let pairing = try parsePairing(text: acct.keyCode, defaultServer: acct.server, allowInsecureHttp: config.allowInsecureHttp)
            try deps.keys.write(acct.keyCode, space: pairing.spaceId)
            let joining = acct
            _ = try await engine { try $0.join(account: joining, uploadExisting: upload) }
            save {
                $0.server = acct.server
                $0.deviceName = acct.deviceName
                $0.spaceID = pairing.spaceId
                $0.skippedUpload = !upload
                $0.stoppedCode = nil
            }
            pendingJoin = nil
            pendingJoinText = nil
            phase = .idle(lastSyncMs: nil)
            join = join.reduce(.joined)
            await syncNow()
            if deps.schedules { startPeriodic() }
            return true
        } catch {
            join = join.reduce(.failed(SyncLogic.view(error, pasted: pendingJoinText)))
            if let space = try? parsePairing(text: acct.keyCode, defaultServer: acct.server, allowInsecureHttp: true).spaceId {
                deps.keys.delete(space: space)
            }
            pendingJoin = nil
            await dropTriggersIfOff()
            return false
        }
    }

    func cancelJoin() async {
        pendingJoin = nil
        pendingJoinText = nil
        join = join.reduce(.cancel)
        await dropTriggersIfOff()
    }

    func resetJoin() {
        join = .input
        actionError = nil
    }

    /// Sync isn't on (a cancelled preview, a failed start): the databases keep no triggers.
    private func dropTriggersIfOff() async {
        guard !config.isOn, let files = deps.files else { return }
        let paths = (files.history.path, files.lexicon.path)
        _ = try? await engine { try $0.uninstallTriggers(historyPath: paths.0, lexiconPath: paths.1) }
        let released = client
        client = nil
        queue.async { _ = released }
    }

    // MARK: - While on

    func uploadExisting() async {
        do {
            try await engine { try $0.uploadExisting() }
            save { $0.skippedUpload = false }
            await syncNow()
        } catch {
            actionError = SyncLogic.view(error)
        }
    }

    /// The pairing link and QR code for another device (the page hides it until asked).
    func pairing() -> SyncPairing? {
        guard let space = config.spaceID, case .success(let code?) = deps.keys.read(space: space) else { return nil }
        return try? makePairing(server: config.server, keyCode: code)
    }

    func loadDevices() async {
        do {
            devices = try await engine { try $0.devices() }
        } catch {
            actionError = SyncLogic.view(error)
        }
    }

    func loadServerStatus() async {
        serverStatus = try? await engine { try $0.serverStatus() }
    }

    func revoke(_ id: String) async {
        do {
            try await engine { try $0.revoke(deviceId: id) }
            await loadDevices()
        } catch {
            actionError = SyncLogic.view(error)
        }
    }

    /// "Lost device": revoke it and change the key. The new key goes in the keychain before
    /// anything else (even when the new space didn't finish syncing).
    func lostDevice(_ id: String) async {
        busy = true
        defer { busy = false }
        do {
            try await engine { try $0.revoke(deviceId: id) }
        } catch {
            // Rotating still shuts the lost device out; go on.
            recentErrors = Array(([SyncLogic.view(error)] + recentErrors).prefix(5))
        }
        do {
            let rotation = try await engine { try $0.rotate() }
            let oldSpace = config.spaceID
            try deps.keys.write(rotation.pairing.keyCode, space: rotation.pairing.spaceId)
            save {
                $0.spaceID = rotation.pairing.spaceId
                $0.stoppedCode = nil
            }
            if let oldSpace, oldSpace != rotation.pairing.spaceId { deps.keys.delete(space: oldSpace) }
            rotated = rotation
            if let report = rotation.report { lastReport = report }
            if let e = rotation.error { record(SyncLogic.view(e)) } else { phase = .idle(lastSyncMs: Int64(Date().timeIntervalSince1970 * 1000)) }
            await loadDevices()
        } catch {
            actionError = SyncLogic.view(error)
        }
    }

    func dismissRotation() { rotated = nil }

    /// Stops syncing here; `wipeServer` also empties and closes the server's space (every
    /// device stops). Local data stays; the key leaves the keychain.
    func stop(wipeServer: Bool) async -> Bool {
        busy = true
        defer { busy = false }
        do {
            try await engine { try $0.leave(wipeServer: wipeServer) }
        } catch {
            let e = SyncLogic.view(error)
            // Wiping needs the server; leaving locally doesn't.
            if wipeServer {
                actionError = e
                return false
            }
        }
        if let space = config.spaceID { deps.keys.delete(space: space) }
        let keep = config
        save {
            $0 = SyncConfig()
            $0.server = keep.server
            $0.deviceName = keep.deviceName
            $0.allowInsecureHttp = keep.allowInsecureHttp
        }
        suspend()
        phase = .off
        devices = []
        lastReport = nil
        status = nil
        join = .input
        return true
    }

    /// Advanced: plain `http://` to LAN servers. The engine takes it when opened, so it reopens.
    func setAllowInsecureHttp(_ on: Bool) {
        save { $0.allowInsecureHttp = on }
        suspend()
        if config.isOn { resume() }
    }

    func setDeviceName(_ name: String) {
        save { $0.deviceName = name }
    }

    // MARK: - The key

    func retryKey() {
        resume()
    }

    /// The key couldn't be read: the sync code from another device's Add device puts it back,
    /// if it belongs to this sync space.
    func restoreKey(_ text: String) async -> Bool {
        actionError = nil
        guard let space = config.spaceID else { return false }
        do {
            let pairing = try parsePairing(text: text.trimmingCharacters(in: .whitespacesAndNewlines), defaultServer: config.server,
                                           allowInsecureHttp: config.allowInsecureHttp)
            guard pairing.spaceId == space else {
                actionError = SyncUIError(code: "wrong_space")
                return false
            }
            try deps.keys.write(pairing.keyCode, space: space)
            phase = .idle(lastSyncMs: nil)
            resume()
            return true
        } catch {
            actionError = SyncLogic.view(error, pasted: text)
            return false
        }
    }

    // MARK: - Background refresh

    /// One sync in a background refresh; `expired` stops it at the next page.
    func backgroundSync() async -> Bool {
        guard config.isOn else { return true }
        if client == nil { resume() }
        let report = await syncNow(manual: false)
        suspend()
        return report != nil
    }

    func cancelForExpiry() {
        client?.cancel()
    }
}

/// The engine's progress callback, back to the page.
private final class ProgressRelay: SyncProgressListener, @unchecked Sendable {
    let send: (SyncProgress) -> Void
    init(_ send: @escaping (SyncProgress) -> Void) { self.send = send }
    func onProgress(progress: SyncProgress) { send(progress) }
}

extension String {
    var nilIfEmpty: String? { isEmpty ? nil : self }
}
