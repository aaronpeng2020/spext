import Foundation
import SpextCore

/// The Sync page's pure logic, the desktop's `src/spext/sync/syncLogic.ts`: error codes and
/// what to do about them, the status line, the join flow (no join without a preview), and the
/// server address check. Strings are `sync.*` keys in Localizable.strings.
nonisolated enum SyncLogic {
    /// The codes the page can show, each with a `sync.errors.<code>` string (the desktop's list).
    static let errorCodes = [
        "not_configured", "unauthorized", "revoked", "space_closed", "invite_required", "quota", "protocol",
        "cancelled", "network", "rate_limited", "server_error", "server_refused", "bad_response", "db", "docs",
        "bad_server", "clock_ahead", "server_full", "server_rewound", "key_unavailable", "key_store_failed",
        "wrong_space", "bad_code", "bad_link", "already_enabled", "no_pending_join", "not_running", "unexpected",
    ]

    /// Permanent errors with a `sync.fix.<code>` string saying what to do.
    static let fixCodes = [
        "unauthorized", "revoked", "space_closed", "invite_required", "quota", "protocol", "bad_server",
        "clock_ahead", "server_full", "server_rewound", "bad_response", "key_unavailable",
    ]

    static func errorKey(_ code: String) -> String {
        errorCodes.contains(code) ? "sync.errors.\(code)" : "sync.errors.unknown"
    }

    static func fixKey(_ code: String) -> String? {
        fixCodes.contains(code) ? "sync.fix.\(code)" : nil
    }

    /// Past this, the page asks to set the clock (the desktop's `CLOCK_SKEW_WARN_MS`).
    static let clockSkewWarnMs: Int64 = 5 * 60 * 1000

    static func clockSkewWarning(_ skewMs: Int64) -> Bool { abs(skewMs) > clockSkewWarnMs }

    /// What to show a joining user (string keys), as the desktop's `previewWarnings`.
    static func previewWarnings(_ p: JoinPreview) -> [String] {
        var out: [String] = []
        if !p.secure { out.append("sync.join.insecure") }
        if p.sameSpace { out.append("sync.join.sameSpace") } else if p.localRecords > 0 { out.append("sync.join.willUpload") }
        return out
    }

    enum AddressProblem: String, Equatable { case empty, scheme, insecure }

    /// `https://` only, or `http://` to this device (localhost, 127.0.0.0/8, ::1); other
    /// `http://` only with the insecure switch on. The engine checks again (`check_server`).
    static func addressProblem(_ server: String, allowInsecure: Bool) -> AddressProblem? {
        let s = server.trimmingCharacters(in: .whitespacesAndNewlines)
        if s.isEmpty { return .empty }
        guard let url = URL(string: s), let scheme = url.scheme?.lowercased(), url.host != nil else { return .scheme }
        if scheme == "https" { return nil }
        if scheme != "http" { return .scheme }
        var host = (url.host ?? "").lowercased()
        if host.hasPrefix("[") { host = String(host.dropFirst().dropLast()) }
        return isLoopback(host) || allowInsecure ? nil : .insecure
    }

    static func isLoopback(_ host: String) -> Bool {
        if host == "localhost" || host == "::1" { return true }
        let parts = host.split(separator: ".", omittingEmptySubsequences: false)
        guard parts.count == 4, parts[0] == "127" else { return false }
        return parts.allSatisfy { p in
            !p.isEmpty && p.count <= 3 && p.allSatisfy(\.isASCII) && p.allSatisfy(\.isNumber) && (Int(p) ?? 999) <= 255
        }
    }

    enum Pasted: Equatable { case link, code, unknown }

    static func pastedKind(_ text: String) -> Pasted {
        let t = text.trimmingCharacters(in: .whitespacesAndNewlines)
        if t.hasPrefix("spext://sync/join?") { return .link }
        if t.uppercased().hasPrefix("SPEXT1-") { return .code }
        return .unknown
    }

    /// The engine's error as the page shows it (the desktop's `error_code`).
    static func view(_ error: Error, pasted: String? = nil) -> SyncUIError {
        guard let e = error as? SyncError else {
            if let ui = error as? SyncUIError { return ui }
            return SyncUIError(code: "unexpected", transient: false, detail: "\(error)")
        }
        let code: String
        switch e {
        case .NotConfigured: code = "not_configured"
        case .Unauthorized: code = "unauthorized"
        case .Revoked: code = "revoked"
        case .SpaceClosed: code = "space_closed"
        case .InviteRequired: code = "invite_required"
        case .Quota: code = "quota"
        case .ProtocolUnsupported: code = "protocol"
        case .Cancelled: code = "cancelled"
        case .Network: code = "network"
        case let .Server(status, _, _, _, _):
            code = status == 429 ? "rate_limited" : status >= 500 ? "server_error" : "server_refused"
        case .BadResponse: code = "bad_response"
        case .Db: code = "db"
        case .Docs: code = "docs"
        case .BadServer: code = "bad_server"
        case .ClockAhead: code = "clock_ahead"
        case .ServerFull: code = "server_full"
        case .ServerRewound: code = "server_rewound"
        case .InvalidKey: code = pasted.map { pastedKind($0) == .link } == true ? "bad_link" : "bad_code"
        }
        return SyncUIError(code: code, transient: e.isTransient, detail: "\(e)", retryAfter: e.retryAfterSecs)
    }
}

/// An error as the Sync page shows it.
nonisolated struct SyncUIError: Error, Equatable, Sendable {
    var code: String
    var transient: Bool
    var detail: String?
    var retryAfter: UInt64?

    init(code: String, transient: Bool = false, detail: String? = nil, retryAfter: UInt64? = nil) {
        self.code = code
        self.transient = transient
        self.detail = detail
        self.retryAfter = retryAfter
    }
}

/// Where sync stands (the page's status line).
nonisolated enum SyncPhase: Equatable, Sendable {
    case off
    case idle(lastSyncMs: Int64?)
    case syncing
    /// A transient error; retries by itself.
    case retrying(SyncUIError)
    /// A permanent error: automatic sync stopped until the user acts.
    case stopped(SyncUIError)
    /// Sync is set up but its key can't be read from the keychain.
    case keyUnavailable

    var isOn: Bool { self != .off }

    /// The status line's string key.
    var statusKey: String {
        switch self {
        case .off: "sync.status.off"
        case .idle(let last): last == nil ? "sync.status.notYet" : "sync.status.syncedAt"
        case .syncing: "sync.status.syncing"
        case .retrying: "sync.status.retrying"
        case .stopped: "sync.status.stopped"
        case .keyUnavailable: "sync.status.keyUnavailable"
        }
    }
}

/// Joining an existing sync: input → previewing → preview → joining → done; an error goes back
/// to where it can be fixed. `confirm` only works on a preview (the security review: never
/// join without showing where to).
nonisolated enum JoinFlow: Equatable, Sendable {
    case input
    case previewing
    case preview(JoinPreview, uploadExisting: Bool)
    case joining(JoinPreview)
    case done
    case error(SyncUIError)

    var isPreview: Bool {
        if case .preview = self { return true }
        return false
    }

    enum Action: Equatable, Sendable {
        case submit
        case previewed(JoinPreview)
        case toggleUpload(Bool)
        case confirm
        case joined
        case failed(SyncUIError)
        case back
        case cancel
    }

    func reduce(_ a: Action) -> JoinFlow {
        switch (a, self) {
        case (.submit, .input): return .previewing
        // Uploading what's here is the default (it merges with the other devices); it can be unticked.
        case (.previewed(let p), .previewing): return .preview(p, uploadExisting: true)
        case (.toggleUpload(let on), .preview(let p, _)): return .preview(p, uploadExisting: on)
        case (.confirm, .preview(let p, _)): return .joining(p)
        case (.joined, .joining): return .done
        case (.failed(let e), .previewing), (.failed(let e), .joining): return .error(e)
        case (.back, .error): return .input
        case (.cancel, .joining): return self
        case (.cancel, _): return .input
        default: return self
        }
    }

    var canConfirm: Bool {
        if case .preview = self { return true }
        return false
    }

    var uploadExisting: Bool {
        if case .preview(_, let on) = self { return on }
        return true
    }
}

