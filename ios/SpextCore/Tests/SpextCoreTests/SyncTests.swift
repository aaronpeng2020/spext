import Foundation
import XCTest

@testable import SpextCore

/// 对本机起的参考服务端（`server/`，只听 127.0.0.1）跑一遍同步，HTTP 走 Swift 的 `URLSessionTransport`。
/// 服务端地址由 `SPEXT_SYNC_TEST_SERVER` 给（xcodebuild 用 `TEST_RUNNER_SPEXT_SYNC_TEST_SERVER` 传进模拟器），
/// 没给就跳过。ios/scripts/test-core.sh 会起服务端、跑完关掉。
final class SyncTests: SpextTestCase {
    var server: String!

    override func setUpWithError() throws {
        try super.setUpWithError()
        guard let s = ProcessInfo.processInfo.environment["SPEXT_SYNC_TEST_SERVER"], !s.isEmpty else {
            throw XCTSkip("SPEXT_SYNC_TEST_SERVER not set")
        }
        server = s
    }

    final class Docs: SyncDocStore, @unchecked Sendable {
        let lock = NSLock()
        var docs: [String: [String: String]] = [:]
        func collections() -> [String] { ["mode", "prompt"] }
        func list(collection: String) throws -> [SyncDoc] {
            lock.lock()
            defer { lock.unlock() }
            return (docs[collection] ?? [:]).map { SyncDoc(key: $0.key, json: $0.value) }
        }
        func put(collection: String, key: String, json: String) throws {
            lock.lock()
            defer { lock.unlock() }
            docs[collection, default: [:]][key] = json
        }
        func remove(collection: String, key: String) throws {
            lock.lock()
            defer { lock.unlock() }
            docs[collection]?[key] = nil
        }
    }

    final class Progress: SyncProgressListener, @unchecked Sendable {
        let lock = NSLock()
        var events = 0
        func onProgress(progress: SyncProgress) {
            lock.lock()
            events += 1
            lock.unlock()
        }
    }

    struct Device {
        let files: SpextFiles
        let history: HistoryStore
        let lexicon: Lexicon
        let docs: Docs
        let sync: SyncClient
    }

    func device(_ name: String) throws -> Device {
        let dir = files.directory.appendingPathComponent(name, isDirectory: true)
        try FileManager.default.createDirectory(at: dir, withIntermediateDirectories: true)
        let f = SpextFiles(directory: dir)
        let history = try HistoryStore.open(path: f.history.path)
        let lexicon = try Lexicon.open(path: f.lexicon.path)
        let docs = Docs()
        let sync = try SyncClient.open(
            historyPath: f.history.path, lexiconPath: f.lexicon.path, statePath: f.syncState.path,
            transport: URLSessionTransport(timeout: 30), docs: docs, allowInsecureHttp: false)
        return Device(files: f, history: history, lexicon: lexicon, docs: docs, sync: sync)
    }

    func account(_ key: String, _ name: String) -> SyncAccount {
        SyncAccount(server: server, keyCode: key, invite: nil, deviceName: name, platform: "ios")
    }

    func testTwoPhonesSyncThroughTheServer() async throws {
        let key = generateSyncKey()
        let pairing = try makePairing(server: server, keyCode: key)
        XCTAssertEqual(try parsePairing(text: pairing.link, defaultServer: nil, allowInsecureHttp: false).keyCode, key)
        XCTAssertTrue(try checkSyncServer(url: server, allowInsecureHttp: false).loopback)
        XCTAssertThrowsError(try checkSyncServer(url: "http://example.com", allowInsecureHttp: false))

        let a = try device("a")
        let b = try device("b")
        let mine = try a.history.add(entry: entry("这个会画太长了", "这个会话太长了。"))
        _ = try a.lexicon.addPair(wrong: "会画", right: "会话", confirmed: true)
        try a.docs.put(collection: "mode", key: "m1", json: #"{"id":"m1","name":"写邮件"}"#)
        let progress = Progress()
        a.sync.setProgressListener(listener: progress)

        let preview = try a.sync.previewJoin(account: account(key, "iPhone A"))
        XCTAssertEqual(preview.host, "127.0.0.1")
        XCTAssertGreaterThanOrEqual(preview.localRecords, 2)
        _ = try await Spext.background { try a.sync.join(account: self.account(key, "iPhone A"), uploadExisting: true) }
        let ra = try await Spext.background { try a.sync.sync() }
        XCTAssertGreaterThanOrEqual(ra.pushed, 3, "\(ra)")
        XCTAssertGreaterThan(progress.events, 0)

        _ = try await Spext.background { try b.sync.join(account: self.account(key, "iPad B"), uploadExisting: true) }
        let rb = try await Spext.background { try b.sync.sync() }
        XCTAssertGreaterThanOrEqual(rb.applied, 3, "\(rb)")
        XCTAssertTrue(rb.changed.contains("entry"))
        XCTAssertEqual(try b.history.get(fileName: mine.fileName)?.finalText, "这个会话太长了。")
        XCTAssertTrue(try b.lexicon.listPairs(withStatus: false).contains { $0.wrong == "会画" && $0.confirmed })
        XCTAssertEqual(try b.docs.list(collection: "mode").map(\.key), ["m1"])

        // 改字、删除都传过去
        _ = try b.history.setEdited(fileName: mine.fileName, text: "这个会话太长了！", source: "history")
        _ = try await Spext.background { try b.sync.sync() }
        _ = try await Spext.background { try a.sync.sync() }
        XCTAssertEqual(try a.history.get(fileName: mine.fileName)?.finalText, "这个会话太长了！")
        XCTAssertTrue(try a.history.delete(fileName: mine.fileName))
        _ = try await Spext.background { try a.sync.sync() }
        let rb2 = try await Spext.background { try b.sync.sync() }
        XCTAssertNil(try b.history.get(fileName: mine.fileName))
        XCTAssertTrue(rb2.removedFiles.contains(mine.fileName) || rb2.applied > 0)

        let status = try a.sync.status()
        XCTAssertTrue(status.configured)
        XCTAssertEqual(status.pendingPush, 0)
        let space = try await Spext.background { try a.sync.serverStatus() }
        XCTAssertEqual(space.devices, 2)

        // 设备列表、撤销（错误代码走 Swift 的扩展）
        let devices = try await Spext.background { try a.sync.devices() }
        XCTAssertEqual(devices.count, 2)
        let other = try XCTUnwrap(devices.first { !$0.thisDevice })
        try await Spext.background { try a.sync.revoke(deviceId: other.id) }
        do {
            _ = try await Spext.background { try b.sync.sync() }
            XCTFail("revoked device should fail")
        } catch let e as SyncError {
            XCTAssertEqual(e.code, "revoked")
            XCTAssertFalse(e.isTransient)
        }

        // 换密钥、停止
        let rot = try await Spext.background { try a.sync.rotate() }
        XCTAssertNotEqual(rot.pairing.keyCode, key)
        XCTAssertNil(rot.error)
        try await Spext.background { try a.sync.leave(wipeServer: true) }
        XCTAssertFalse(try a.sync.status().configured)
        try a.sync.uninstallTriggers(historyPath: a.files.history.path, lexiconPath: a.files.lexicon.path)
    }

    func testWrongKeyAndUnreachableServer() async throws {
        let a = try device("a")
        // 端口 9（discard）没人听：网络错误，可以重试
        let dead = SyncAccount(
            server: "http://127.0.0.1:9", keyCode: generateSyncKey(), invite: nil, deviceName: "x", platform: "ios")
        _ = try a.sync.join(account: dead, uploadExisting: true)
        do {
            _ = try await Spext.background { try a.sync.sync() }
            XCTFail("should fail")
        } catch let e as SyncError {
            XCTAssertEqual(e.code, "network")
            XCTAssertTrue(e.isTransient)
        }
        XCTAssertThrowsError(try a.sync.setAccount(account: account("not a key", "x"))) { e in
            XCTAssertEqual((e as? SyncError)?.code, "invalid_key")
        }
    }
}
