import Foundation

/// Runs the core's request recipes. No cookies, no cache, no redirects: every request carries exactly the
/// headers the core built, and a key never follows a redirect to another host.
enum HTTP {
    struct Response {
        /// 0 when the request never got an answer (offline, timeout, TLS failure).
        var status: UInt16
        var body: String
    }

    private static let session: URLSession = {
        let config = URLSessionConfiguration.ephemeral
        config.httpCookieStorage = nil
        config.httpShouldSetCookies = false
        config.urlCache = nil
        config.requestCachePolicy = .reloadIgnoringLocalCacheData
        config.timeoutIntervalForRequest = 20
        config.timeoutIntervalForResource = 40
        let version = Bundle.main.object(forInfoDictionaryKey: "CFBundleShortVersionString") as? String ?? "dev"
        config.httpAdditionalHeaders = ["User-Agent": "Usaige/\(version) (macOS)"]
        return URLSession(configuration: config, delegate: NoRedirects(), delegateQueue: nil)
    }()

    static func send(_ request: HttpRequest) async -> Response {
        guard let url = URL(string: request.url), url.scheme == "https" else {
            return Response(status: 0, body: "")
        }
        var r = URLRequest(url: url)
        r.httpMethod = request.method
        for header in request.headers {
            r.setValue(header.value, forHTTPHeaderField: header.name)
        }
        r.httpBody = request.body.map { Data($0.utf8) }
        do {
            let (data, response) = try await session.data(for: r)
            let status = (response as? HTTPURLResponse)?.statusCode ?? 0
            return Response(status: UInt16(clamping: status), body: String(decoding: data, as: UTF8.self))
        } catch {
            return Response(status: 0, body: "")
        }
    }

    private final class NoRedirects: NSObject, URLSessionTaskDelegate {
        func urlSession(
            _ session: URLSession, task: URLSessionTask, willPerformHTTPRedirection response: HTTPURLResponse,
            newRequest request: URLRequest, completionHandler: @escaping (URLRequest?) -> Void
        ) {
            completionHandler(nil)
        }
    }
}
