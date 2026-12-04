import Foundation

/// One HTTP request, abstracted so tests can stand in for the network (`URLProtocol` stubs
/// go through `URLSessionHTTPClient` with an ephemeral session).
protocol HTTPClient: Sendable {
    func send(_ request: URLRequest) async throws -> (status: Int, body: Data)
}

nonisolated struct URLSessionHTTPClient: HTTPClient {
    let session: URLSession

    init(session: URLSession = URLSessionHTTPClient.defaultSession) {
        self.session = session
    }

    /// No cookies, no cache, no credentials stored: every request carries its own key.
    static let defaultSession: URLSession = {
        let config = URLSessionConfiguration.ephemeral
        config.waitsForConnectivity = false
        config.requestCachePolicy = .reloadIgnoringLocalCacheData
        return URLSession(configuration: config)
    }()

    func send(_ request: URLRequest) async throws -> (status: Int, body: Data) {
        let (data, response) = try await session.data(for: request)
        return ((response as? HTTPURLResponse)?.statusCode ?? 0, data)
    }
}

/// Classifies a transport error as the desktop's reason codes do (`timeout` or `connect`).
nonisolated enum HTTPFailure {
    static func reason(_ error: Error) -> String {
        if error is CancellationError { return "timeout" }
        if let url = error as? URLError, url.code == .timedOut { return "timeout" }
        return "connect"
    }
}

/// Runs `work` with a time budget: past it the work is cancelled and `onTimeout` is returned.
nonisolated func withTimeBudget<T: Sendable>(
    seconds: Double,
    _ work: @escaping @Sendable () async -> T,
    onTimeout: @escaping @Sendable () -> T
) async -> T {
    await withTaskGroup(of: T?.self) { group in
        group.addTask { await work() }
        group.addTask {
            try? await Task.sleep(for: .seconds(seconds))
            return nil
        }
        let first = await group.next() ?? nil
        group.cancelAll()
        return first ?? onTimeout()
    }
}
