import Foundation

/// 同步引擎的 HTTP 传输：用 `URLSession` 发（系统的证书校验、代理、VPN、蜂窝数据开关都照系统来）。
///
/// 和桌面端的 `UreqClient` 要求一样：
/// - **不跟重定向**：被劫持的服务端不能把带凭证的请求引到别的地址（3xx 原样交给引擎，引擎当错误处理）；
/// - 响应体超过 64 MB 报错；HTTP 错误码不算失败（原样返回，引擎按协议的错误体处理）。
///
/// 引擎在调用它的线程上同步等待结果，所以 `send` 是阻塞的（`SyncClient` 的方法本来就不能在主线程调）。
public final class URLSessionTransport: HttpTransport, @unchecked Sendable {
    public static let maxResponseBytes = 64 * 1024 * 1024

    private let session: URLSession

    /// `timeout`：一次请求的总时长上限（秒），和桌面端一样默认 60 秒。
    public init(timeout: TimeInterval = 60, configuration: URLSessionConfiguration = .ephemeral) {
        let config = configuration
        config.timeoutIntervalForRequest = timeout
        config.timeoutIntervalForResource = timeout
        config.httpCookieStorage = nil
        config.urlCache = nil
        config.requestCachePolicy = .reloadIgnoringLocalCacheData
        session = URLSession(configuration: config, delegate: RedirectBlocker(), delegateQueue: nil)
    }

    deinit {
        session.finishTasksAndInvalidate()
    }

    public func send(request: HttpRequest) throws -> HttpResponse {
        guard let url = URL(string: request.url) else {
            throw TransportError.Failed(message: "bad url")
        }
        var req = URLRequest(url: url)
        req.httpMethod = request.method
        for h in request.headers {
            req.setValue(h.value, forHTTPHeaderField: h.name)
        }
        if let body = request.body {
            req.httpBody = body
            req.setValue("application/json", forHTTPHeaderField: "Content-Type")
        }

        let done = DispatchSemaphore(value: 0)
        let box = ResultBox()
        let task = session.dataTask(with: req) { data, response, error in
            box.set(data: data, response: response, error: error)
            done.signal()
        }
        task.resume()
        done.wait()

        if let error = box.error {
            throw TransportError.Failed(message: error.localizedDescription)
        }
        guard let http = box.response as? HTTPURLResponse else {
            throw TransportError.Failed(message: "not an HTTP response")
        }
        let body = box.data ?? Data()
        if body.count > Self.maxResponseBytes {
            throw TransportError.Failed(message: "response too large")
        }
        let retryAfter = (http.value(forHTTPHeaderField: "Retry-After"))
            .flatMap { UInt64($0.trimmingCharacters(in: .whitespaces)) }
        return HttpResponse(status: UInt16(clamping: http.statusCode), retryAfterSecs: retryAfter, body: body)
    }
}

/// 拒绝一切重定向：返回 `nil`，`URLSession` 就把 3xx 响应原样交回来。
private final class RedirectBlocker: NSObject, URLSessionTaskDelegate, @unchecked Sendable {
    func urlSession(
        _ session: URLSession, task: URLSessionTask, willPerformHTTPRedirection response: HTTPURLResponse,
        newRequest request: URLRequest, completionHandler: @escaping (URLRequest?) -> Void
    ) {
        completionHandler(nil)
    }
}

private final class ResultBox: @unchecked Sendable {
    private let lock = NSLock()
    private(set) var data: Data?
    private(set) var response: URLResponse?
    private(set) var error: Error?

    func set(data: Data?, response: URLResponse?, error: Error?) {
        lock.lock()
        defer { lock.unlock() }
        self.data = data
        self.response = response
        self.error = error
    }
}
