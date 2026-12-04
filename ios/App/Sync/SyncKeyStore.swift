import Foundation
import Security

/// Where the sync key lives: the app's own keychain item (never `UserDefaults`, never the
/// group the keyboard shares: the keyboard doesn't sync). Service `ai.spext.ios.sync`, account
/// the sync space id; readable after the first unlock (background refresh) and only on this
/// device (`ThisDeviceOnly`: not in iCloud Keychain or backups).
protocol SyncKeyStoring: Sendable {
    func read(space: String) -> Result<String?, SyncUIError>
    func write(_ code: String, space: String) throws
    func delete(space: String)
}

nonisolated struct KeychainSyncKeyStore: SyncKeyStoring {
    let service: String
    /// The app's own access group (`<Team prefix>ai.spext.ios`, its application-identifier),
    /// set explicitly: left out, a new item goes to the first group in the entitlements, which
    /// is the one shared with the keyboard. Unsigned builds have no prefix and use the default.
    let accessGroup: String?

    init(service: String = "ai.spext.ios.sync", accessGroup: String? = KeychainSyncKeyStore.appOwnGroup) {
        self.service = service
        self.accessGroup = accessGroup
    }

    static var appOwnGroup: String? {
        guard let prefix = Bundle.main.object(forInfoDictionaryKey: "SPEXTAppIdentifierPrefix") as? String,
              !prefix.isEmpty, !prefix.hasPrefix("$("), let bundleID = Bundle.main.bundleIdentifier else { return nil }
        return prefix + bundleID
    }

    private func query(_ space: String) -> [String: Any] {
        var q: [String: Any] = [
            kSecClass as String: kSecClassGenericPassword,
            kSecAttrService as String: service,
            kSecAttrAccount as String: space,
            kSecAttrSynchronizable as String: false,
        ]
        if let accessGroup { q[kSecAttrAccessGroup as String] = accessGroup }
        return q
    }

    func read(space: String) -> Result<String?, SyncUIError> {
        var q = query(space)
        q[kSecReturnData as String] = true
        q[kSecMatchLimit as String] = kSecMatchLimitOne
        var item: CFTypeRef?
        let status = SecItemCopyMatching(q as CFDictionary, &item)
        switch status {
        case errSecSuccess:
            guard let data = item as? Data, let code = String(data: data, encoding: .utf8) else {
                return .failure(SyncUIError(code: "key_unavailable"))
            }
            return .success(code)
        case errSecItemNotFound:
            return .success(nil)
        default:
            // Locked before the first unlock (`errSecInteractionNotAllowed`), or no access.
            return .failure(SyncUIError(code: "key_unavailable", detail: "keychain \(status)"))
        }
    }

    func write(_ code: String, space: String) throws {
        SecItemDelete(query(space) as CFDictionary)
        var q = query(space)
        q[kSecValueData as String] = Data(code.utf8)
        q[kSecAttrAccessible as String] = kSecAttrAccessibleAfterFirstUnlockThisDeviceOnly
        let status = SecItemAdd(q as CFDictionary, nil)
        guard status == errSecSuccess else { throw SyncUIError(code: "key_store_failed", detail: "keychain \(status)") }
    }

    func delete(space: String) {
        SecItemDelete(query(space) as CFDictionary)
    }
}

/// Keys in memory: tests (they never touch the real keychain).
nonisolated final class MemorySyncKeyStore: SyncKeyStoring, @unchecked Sendable {
    private var keys: [String: String] = [:]
    private let lock = NSLock()
    /// Set to make reads fail as a locked keychain would.
    var unavailable = false

    func read(space: String) -> Result<String?, SyncUIError> {
        lock.withLock { unavailable ? .failure(SyncUIError(code: "key_unavailable")) : .success(keys[space]) }
    }

    func write(_ code: String, space: String) throws {
        lock.withLock { keys[space] = code }
    }

    func delete(space: String) {
        lock.withLock { keys[space] = nil }
    }
}

/// Sync's settings (the app's own `UserDefaults`: the keyboard doesn't sync). No key here.
nonisolated struct SyncConfig: Codable, Equatable, Sendable {
    var server = ""
    var invite: String?
    var deviceName = ""
    /// The sync space this device is in; nil: sync is off.
    var spaceID: String?
    /// Joined without uploading what was here (the page offers to upload it later).
    var skippedUpload = false
    /// Plain `http://` to a LAN server (Advanced; off by default).
    var allowInsecureHttp = false
    /// The permanent error that stopped automatic sync, until the user retries.
    var stoppedCode: String?

    var isOn: Bool { spaceID != nil }
}

nonisolated struct SyncConfigStore: @unchecked Sendable {
    let defaults: UserDefaults
    static let key = "spext.sync"

    init(defaults: UserDefaults = .standard) {
        self.defaults = defaults
    }

    var config: SyncConfig {
        get {
            guard let data = defaults.data(forKey: Self.key), let c = try? JSONDecoder().decode(SyncConfig.self, from: data) else { return SyncConfig() }
            return c
        }
        nonmutating set { defaults.set(try? JSONEncoder().encode(newValue), forKey: Self.key) }
    }
}
