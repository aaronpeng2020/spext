import Foundation

// SPEXT 核心库的 Swift 便利层。生成的绑定在 Generated/spext_ffi.swift（ios/scripts/build-core.sh 生成，不入库）。
// 接口说明和线程约定见 docs/m6.md「给后面工作包的接口说明」。

/// App Group 共享目录里的文件（主应用和键盘扩展都从这里打开）。
public struct SpextFiles: Sendable {
    /// App Group 容器（或者测试时的临时目录）
    public let directory: URL

    public init(directory: URL) {
        self.directory = directory
    }

    /// 用 App Group 的标识找容器。没有这个 App Group（没配能力、模拟器里没签名）时返回 `nil`。
    public init?(appGroup: String) {
        guard let url = FileManager.default.containerURL(forSecurityApplicationGroupIdentifier: appGroup) else {
            return nil
        }
        directory = url
    }

    /// 历史（主应用和键盘都写）
    public var history: URL { directory.appendingPathComponent("history.db") }
    /// 个人词库（主应用和键盘都写）
    public var lexicon: URL { directory.appendingPathComponent("spext.db") }
    /// 同步自己的状态（只有主应用打开）
    public var syncState: URL { directory.appendingPathComponent("sync.db") }
    /// 识别模型（GGUF，只读 mmap）
    public var models: URL { directory.appendingPathComponent("Models", isDirectory: true) }
}

public enum Spext {
    /// 把一个会阻塞的调用（数据库、同步的网络请求）放到后台线程上，`await` 它的结果。
    public static func background<T: Sendable>(
        qos: DispatchQoS.QoSClass = .userInitiated, _ work: @escaping @Sendable () throws -> T
    ) async throws -> T {
        try await withCheckedThrowingContinuation { cont in
            DispatchQueue.global(qos: qos).async {
                cont.resume(with: Result { try work() })
            }
        }
    }
}

extension SyncError {
    /// 稳定的错误代码（存日志、做界面翻译用）。
    public var code: String {
        switch self {
        case .NotConfigured: return "not_configured"
        case .Unauthorized: return "unauthorized"
        case .Revoked: return "revoked"
        case .SpaceClosed: return "space_closed"
        case .InviteRequired: return "invite_required"
        case .Quota: return "quota"
        case .ProtocolUnsupported: return "protocol_unsupported"
        case .Cancelled: return "cancelled"
        case .Network: return "network"
        case let .Server(_, code, _, _, _): return code.isEmpty ? "server" : code
        case .BadResponse: return "bad_response"
        case .Db: return "db"
        case .Docs: return "docs"
        case .BadServer: return "bad_server"
        case .ClockAhead: return "clock_ahead"
        case .ServerFull: return "server_full"
        case .ServerRewound: return "server_rewound"
        case .InvalidKey: return "invalid_key"
        }
    }

    /// 过一会儿重试可能就好了（网络、限流、服务端 5xx、本地库暂时被锁）。为假时停掉自动同步、告诉用户。
    public var isTransient: Bool {
        switch self {
        case .Network, .Db: return true
        case let .Server(_, _, _, transient, _): return transient
        default: return false
        }
    }

    /// 服务端建议等多久再试（秒）。
    public var retryAfterSecs: UInt64? {
        if case let .Server(_, _, _, _, retry) = self { return retry }
        return nil
    }
}

/// 进程的内存占用（`phys_footprint`，iOS 的内存上限按它算）。
public enum ProcessMemory {
    /// 当前和峰值（MB）。
    public static func footprintMB() -> (current: Double, peak: Double) {
        var info = task_vm_info_data_t()
        var count = mach_msg_type_number_t(MemoryLayout<task_vm_info_data_t>.size / MemoryLayout<natural_t>.size)
        let kr = withUnsafeMutablePointer(to: &info) {
            $0.withMemoryRebound(to: integer_t.self, capacity: Int(count)) {
                task_info(mach_task_self_, task_flavor_t(TASK_VM_INFO), $0, &count)
            }
        }
        guard kr == KERN_SUCCESS else { return (-1, -1) }
        return (Double(info.phys_footprint) / 1_048_576, Double(info.ledger_phys_footprint_peak) / 1_048_576)
    }

    /// 这个进程还能用多少（MB）；模拟器和没有上限的进程返回 `nil`。键盘扩展里：上限 ≈ 当前 + 它。
    public static func availableMB() -> Double? {
        let available = os_proc_available_memory()
        return available > 0 ? Double(available) / 1_048_576 : nil
    }
}
