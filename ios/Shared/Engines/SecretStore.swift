import Foundation
import Security

/// Where API keys live: the keychain, never `UserDefaults`.
protocol SecretStore: Sendable {
    func read(_ account: String) -> String?
    func write(_ value: String?, for account: String) throws
}

/// API keys in the keychain (generic passwords), shared by the app and the keyboard through
/// the access group `<Team ID>.ai.spext.ios.shared` (both targets' `keychain-access-groups`
/// entitlement): the keyboard corrects its own dictations, so it reads the LLM's key. They are
/// readable after the first unlock (a keyboard runs on a locked iPhone too) and stay on this
/// device (`ThisDeviceOnly`: not in iCloud Keychain or backups).
///
/// Simulator builds sign without a Team, where the access group can't be claimed; the store
/// then falls back to the app's own keychain (the keyboard won't see the key there).
nonisolated struct KeychainSecretStore: SecretStore {
    /// `ai.spext.ios.secrets`; tests pass their own and delete what they made.
    let service: String
    /// The shared access group, nil to use the process's default.
    let accessGroup: String?

    static let llmAccount = "llm.apiKey"
    static let onlineASRAccount = "asr.apiKey"
    /// Continuations' own key (Settings › Continuations), when not correction's.
    static let autocompleteAccount = "autocomplete.apiKey"
    static let sharedGroupSuffix = "ai.spext.ios.shared"

    init(service: String = "ai.spext.ios.secrets", accessGroup: String? = KeychainSecretStore.sharedAccessGroup) {
        self.service = service
        self.accessGroup = accessGroup
    }

    /// `<App ID prefix>.ai.spext.ios.shared`: the prefix comes from the signed app's
    /// `AppIdentifierPrefix` (Info.plist `SPEXTAppIdentifierPrefix`). Unsigned builds have none.
    static var sharedAccessGroup: String? {
        guard let prefix = Bundle.main.object(forInfoDictionaryKey: "SPEXTAppIdentifierPrefix") as? String,
              !prefix.isEmpty, !prefix.hasPrefix("$(") else { return nil }
        return prefix + sharedGroupSuffix
    }

    struct Failure: Error, CustomStringConvertible {
        let status: OSStatus
        var description: String { "keychain error \(status)" }
    }

    private func query(_ account: String, group: String?) -> [String: Any] {
        var q: [String: Any] = [
            kSecClass as String: kSecClassGenericPassword,
            kSecAttrService as String: service,
            kSecAttrAccount as String: account,
        ]
        if let group { q[kSecAttrAccessGroup as String] = group }
        return q
    }

    func read(_ account: String) -> String? {
        for group in groups {
            var q = query(account, group: group)
            q[kSecReturnData as String] = true
            q[kSecMatchLimit as String] = kSecMatchLimitOne
            var item: CFTypeRef?
            if SecItemCopyMatching(q as CFDictionary, &item) == errSecSuccess,
               let data = item as? Data, let value = String(data: data, encoding: .utf8) {
                return value
            }
        }
        return nil
    }

    func write(_ value: String?, for account: String) throws {
        let trimmed = value?.trimmingCharacters(in: .whitespacesAndNewlines) ?? ""
        for group in groups {
            let status = SecItemDelete(query(account, group: group) as CFDictionary)
            guard status == errSecSuccess || status == errSecItemNotFound || status == errSecMissingEntitlement else {
                throw Failure(status: status)
            }
        }
        guard !trimmed.isEmpty else { return }
        var lastStatus: OSStatus = errSecSuccess
        for group in groups {
            var q = query(account, group: group)
            q[kSecValueData as String] = Data(trimmed.utf8)
            q[kSecAttrAccessible as String] = kSecAttrAccessibleAfterFirstUnlockThisDeviceOnly
            lastStatus = SecItemAdd(q as CFDictionary, nil)
            if lastStatus == errSecSuccess { return }
            // The shared group isn't ours (an unsigned build): use the default group.
            if lastStatus != errSecMissingEntitlement { break }
        }
        throw Failure(status: lastStatus)
    }

    /// The shared group first, then the process's default.
    private var groups: [String?] {
        accessGroup == nil ? [nil] : [accessGroup, nil]
    }
}

/// Secrets in memory, for tests and previews.
nonisolated final class MemorySecretStore: SecretStore, @unchecked Sendable {
    private var values: [String: String]
    private let lock = NSLock()

    init(_ values: [String: String] = [:]) { self.values = values }

    func read(_ account: String) -> String? {
        lock.withLock { values[account] }
    }

    func write(_ value: String?, for account: String) throws {
        lock.withLock { values[account] = value?.isEmpty == false ? value : nil }
    }
}
