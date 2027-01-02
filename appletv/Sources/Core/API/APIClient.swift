import Foundation
import os

/// The `X-Fliks-Client` value every request to the server carries.
enum FliksClient {
    static let value = "tvos/" + ((Bundle.main.object(forInfoDictionaryKey: "CFBundleShortVersionString") as? String) ?? "0")
}

enum APIError: Error, CustomStringConvertible {
    case badURL
    /// `message` is the server's error body message, a translation key for the party routes.
    case badStatus(Int, message: String? = nil)
    /// The account's playback limits refuse the open (409 `stream_user_at_capacity` / `transcode_user_at_capacity`).
    case capacity(PlaybackCapacity)
    /// A refusal retrying cannot help with; `code` names its `errors.` text.
    case refused(String)
    /// A live TV refusal, with the source and limit its message names.
    case liveTv(LiveTvRefusal)
    case transport(String)
    case decoding(String)

    var description: String {
        switch self {
        case .badURL: return "Invalid URL"
        case .badStatus(let code, _): return "HTTP \(code)"
        case .capacity(let c): return "capacity \(c.kind) \(c.limit)"
        case .refused(let code): return "refused \(code)"
        case .liveTv(let refusal): return "refused \(refusal.code)"
        case .transport(let msg): return msg
        case .decoding(let msg): return "decode: \(msg)"
        }
    }
}

/// The server emits `Date` with milliseconds (`2024-01-01T12:00:00.123Z`); the plain
/// `.iso8601` strategy has no fractional-seconds support and fails to decode those.
private enum ISO8601 {
    static let withFraction: ISO8601DateFormatter = {
        let f = ISO8601DateFormatter()
        f.formatOptions = [.withInternetDateTime, .withFractionalSeconds]
        return f
    }()
    static let plain = ISO8601DateFormatter()
}

extension JSONDecoder {
    static let fliks: JSONDecoder = {
        let d = JSONDecoder()
        d.dateDecodingStrategy = .custom { decoder in
            let container = try decoder.singleValueContainer()
            let str = try container.decode(String.self)
            if let date = ISO8601.withFraction.date(from: str) ?? ISO8601.plain.date(from: str) {
                return date
            }
            throw DecodingError.dataCorruptedError(in: container, debugDescription: "Invalid ISO8601 date: \(str)")
        }
        return d
    }()
}

extension JSONEncoder {
    static let fliks: JSONEncoder = {
        let e = JSONEncoder()
        e.dateEncodingStrategy = .custom { date, encoder in
            var container = encoder.singleValueContainer()
            try container.encode(ISO8601.withFraction.string(from: date))
        }
        return e
    }()
}

/// Carries a request across a server-side redirect. Left alone, URLSession
/// turns a 301/302 POST into a bodyless GET and drops `Authorization` when the
/// scheme changes — which is precisely what a server entered as `http://` but
/// redirecting to `https://` does to every write.
private final class RedirectKeeper: NSObject, URLSessionTaskDelegate {
    func urlSession(_ session: URLSession, task: URLSessionTask,
                    willPerformHTTPRedirection response: HTTPURLResponse,
                    newRequest request: URLRequest) async -> URLRequest? {
        guard let original = task.originalRequest,
              let from = original.url, let to = request.url,
              // Credentials follow the redirect only within the same host, never down to clear text.
              from.host == to.host, to.scheme == "https" || to.scheme == from.scheme else { return request }

        if from.scheme == "http", to.scheme == "https" {
            await ServerStore.shared.upgradeToHTTPS(redirectedTo: to)
        }

        var rebuilt = request
        rebuilt.httpMethod = original.httpMethod
        rebuilt.httpBody = original.httpBody
        for (key, value) in original.allHTTPHeaderFields ?? [:]
        where rebuilt.value(forHTTPHeaderField: key) == nil {
            rebuilt.setValue(value, forHTTPHeaderField: key)
        }
        return rebuilt
    }
}

/// Generic async REST client. Base URL comes from `ServerStore`, the Bearer
/// token from `TokenStore` — every `/api/*` request except `/auth/refresh`
/// carries `Authorization: Bearer <access>` (mirrors the native branch of
/// the Angular `credentialsInterceptor`).
///
/// AuthService doesn't exist yet in P1 — `refreshTokens` is the seam P2
/// wires up. It must rotate the tokens in `TokenStore` on success and throw
/// on failure; a 401 triggers one single-flight refresh + one replay.
/// No answer from the server itself: the front door has no upstream, or the server is still starting.
func isUnreachable(status: Int, body: Data) -> Bool {
    if status == 502 || status == 504 { return true }
    let message = (try? JSONSerialization.jsonObject(with: body) as? [String: Any])?["message"] as? String
    return status == 503 && message == "errors.starting"
}

final class APIClient {
    static let shared = APIClient()

    var refreshTokens: (() async throws -> Void)?

    private let session: URLSession
    private let redirects: RedirectKeeper
    private var refreshTask: Task<Void, Error>?

    init(session: URLSession? = nil) {
        let keeper = RedirectKeeper()
        redirects = keeper
        self.session = session ?? URLSession(configuration: .default, delegate: keeper, delegateQueue: nil)
    }

    func get<T: Decodable>(_ path: String, query: [String: String] = [:], headers: [String: String] = [:]) async throws -> T {
        try await request(path, method: "GET", query: query, body: nil, headers: headers)
    }

    /// A list endpoint: rows that fail to decode are dropped and logged, the others survive.
    func list<T: Decodable>(_ path: String, query: [String: String] = [:]) async throws -> [T] {
        let rows: LossyArray<T> = try await get(path, query: query)
        return rows.elements
    }

    func post<T: Decodable, B: Encodable>(_ path: String, body: B, headers: [String: String] = [:]) async throws -> T {
        try await request(path, method: "POST", query: [:], body: try JSONEncoder.fliks.encode(body), headers: headers)
    }

    func post<T: Decodable>(_ path: String) async throws -> T {
        try await request(path, method: "POST", query: [:], body: nil)
    }

    func post<B: Encodable>(_ path: String, body: B, headers: [String: String] = [:]) async throws {
        try await requestVoid(path, method: "POST", body: try JSONEncoder.fliks.encode(body), headers: headers)
    }

    func post(_ path: String) async throws {
        try await requestVoid(path, method: "POST", body: nil)
    }

    func put<T: Decodable, B: Encodable>(_ path: String, body: B, headers: [String: String] = [:]) async throws -> T {
        try await request(path, method: "PUT", query: [:], body: try JSONEncoder.fliks.encode(body), headers: headers)
    }

    func patch<T: Decodable, B: Encodable>(_ path: String, body: B) async throws -> T {
        try await request(path, method: "PATCH", query: [:], body: try JSONEncoder.fliks.encode(body))
    }

    func put<B: Encodable>(_ path: String, body: B) async throws {
        try await requestVoid(path, method: "PUT", body: try JSONEncoder.fliks.encode(body))
    }

    func delete(_ path: String, headers: [String: String] = [:]) async throws {
        try await requestVoid(path, method: "DELETE", body: nil, headers: headers)
    }

    /// A file only an authenticated caller reads.
    func data(_ path: String, query: [String: String] = [:]) async throws -> Data {
        try await raw(path, method: "GET", query: query, body: nil, isRetry: false).0
    }

    /// The session's bearer as it is now, for a request that is sent after the session ended.
    @MainActor
    static var bearerHeader: [String: String] {
        TokenStore.shared.accessToken.map { ["Authorization": "Bearer \($0)"] } ?? [:]
    }

    func delete<B: Encodable>(_ path: String, body: B) async throws {
        try await requestVoid(path, method: "DELETE", body: try JSONEncoder.fliks.encode(body))
    }

    /// Whether the server answers at all; its liveness route reads neither disk nor database.
    func serverAnswers() async -> Bool {
        guard let url = URL(string: ServerStore.shared.resolveUrl("/api/system/liveness")) else { return false }
        var req = URLRequest(url: url, cachePolicy: .reloadIgnoringLocalCacheData, timeoutInterval: 10)
        req.setValue(FliksClient.value, forHTTPHeaderField: "X-Fliks-Client")
        guard let (data, response) = try? await session.data(for: req),
              let status = (response as? HTTPURLResponse)?.statusCode else { return false }
        return !isUnreachable(status: status, body: data)
    }

    // MARK: -

    private func request<T: Decodable>(
        _ path: String,
        method: String,
        query: [String: String],
        body: Data?,
        headers: [String: String] = [:],
        isRetry: Bool = false
    ) async throws -> T {
        let (data, _) = try await raw(path, method: method, query: query, body: body, headers: headers, isRetry: isRetry)
        do {
            return try JSONDecoder.fliks.decode(T.self, from: data)
        } catch {
            Log.api.error("decode \(method, privacy: .public) \(Self.loggable(path), privacy: .public) as \(String(describing: T.self), privacy: .public): \(String(describing: error), privacy: .public)")
            throw APIError.decoding("\(T.self): \(error)")
        }
    }

    private func requestVoid(
        _ path: String, method: String, body: Data?, headers: [String: String] = [:], isRetry: Bool = false
    ) async throws {
        _ = try await raw(path, method: method, query: [:], body: body, headers: headers, isRetry: isRetry)
    }

    private func raw(
        _ path: String,
        method: String,
        query: [String: String],
        body: Data?,
        headers: [String: String] = [:],
        isRetry: Bool
    ) async throws -> (Data, HTTPURLResponse) {
        guard var comps = URLComponents(string: ServerStore.shared.resolveUrl(path)) else {
            throw APIError.badURL
        }
        if !query.isEmpty {
            comps.queryItems = query.map { URLQueryItem(name: $0.key, value: $0.value) }
        }
        guard let url = comps.url else { throw APIError.badURL }

        var req = URLRequest(url: url)
        req.httpMethod = method
        req.setValue("application/json", forHTTPHeaderField: "Content-Type")
        req.setValue(MediaKind.known.map(\.rawValue).joined(separator: ","), forHTTPHeaderField: "X-Fliks-Kinds")
        req.setValue(FliksClient.value, forHTTPHeaderField: "X-Fliks-Client")

        // The refresh endpoint itself never gets a Bearer header or a retry —
        // if it 401s, it's terminal (matches the Angular interceptor).
        let isRefreshCall = path.hasSuffix("/auth/refresh")
        if !isRefreshCall, let token = TokenStore.shared.accessToken {
            req.setValue("Bearer \(token)", forHTTPHeaderField: "Authorization")
        }
        for (key, value) in headers {
            req.setValue(value, forHTTPHeaderField: key)
        }
        req.httpBody = body

        let (data, response): (Data, URLResponse)
        do {
            (data, response) = try await session.data(for: req)
        } catch {
            Log.api.error("transport \(method, privacy: .public) \(Self.loggable(path), privacy: .public): \(error.localizedDescription, privacy: .public)")
            throw APIError.transport(error.localizedDescription)
        }
        guard let http = response as? HTTPURLResponse else {
            Log.api.error("non-HTTP response \(method, privacy: .public) \(Self.loggable(path), privacy: .public)")
            throw APIError.transport("non-HTTP response")
        }

        // A logout's 401 means the session is already dead: nothing to refresh.
        if http.statusCode == 401, !isRefreshCall, !path.hasSuffix("/auth/logout"), !isRetry, refreshTokens != nil {
            try await refreshOnce()
            return try await raw(path, method: method, query: query, body: body, headers: headers, isRetry: true)
        }
        guard (200..<300).contains(http.statusCode) else {
            // Validation errors answer a list of messages.
            let rawMessage = (try? JSONSerialization.jsonObject(with: data) as? [String: Any])?["message"]
            let message = (rawMessage as? String) ?? (rawMessage as? [String])?.joined(separator: "; ")
            Log.api.error("\(method, privacy: .public) \(Self.loggable(path), privacy: .public) answered \(http.statusCode, privacy: .public)")
            if let refusal = LiveTvRefusal(body: data) { throw APIError.liveTv(refusal) }
            if http.statusCode == 409, let capacity = PlaybackCapacity(body: data) { throw APIError.capacity(capacity) }
            if let code = PlaybackCapacity.finalRefusal(data) { throw APIError.refused(code) }
            throw APIError.badStatus(http.statusCode, message: message)
        }
        return (data, http)
    }

    /// The path without its query: a query can carry a token.
    private static func loggable(_ path: String) -> String {
        String(path.prefix { $0 != "?" })
    }

    /// Concurrent 401s share one in-flight refresh so the server only rotates once.
    private func refreshOnce() async throws {
        if let task = refreshTask {
            try await task.value
            return
        }
        guard let refresh = refreshTokens else { return }
        let task = Task { try await refresh() }
        refreshTask = task
        defer { refreshTask = nil }
        try await task.value
    }
}
