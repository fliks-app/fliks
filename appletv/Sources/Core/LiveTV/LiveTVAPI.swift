import Foundation

/// The user routes of `/api/livetv/*`; the admin ones stay on the web.
@MainActor
enum LiveTvAPI {
    static let pageSize = 50
    private static var api: APIClient { .shared }

    static func status() async throws -> LiveTvStatus { try await api.get("/api/livetv/status") }

    static func channels() async throws -> [LiveChannel] { try await api.list("/api/livetv/channels") }

    static func groups() async throws -> [String] {
        if ServerVersion.shared.supports("7.1.1") { return try await api.get("/api/livetv/channels/groups") }
        return Set(try await channels().compactMap(\.groupName)).sorted()
    }

    static func onNow(page: Int, group: String? = nil, search: String? = nil) async throws -> OnNowPage {
        var query = ["page": String(page), "pageSize": String(pageSize)]
        if let group { query["group"] = group }
        if let search { query["query"] = search }
        return try await api.get("/api/livetv/channels/on-now", query: query)
    }

    static func guide(from: Date, to: Date, page: Int, group: String?, favoritesOnly: Bool) async throws -> GuidePage {
        let format = ISO8601DateFormatter()
        var query = ["from": format.string(from: from), "to": format.string(from: to),
                     "page": String(page), "pageSize": String(pageSize)]
        if let group { query["group"] = group }
        if favoritesOnly { query["favoritesOnly"] = "true" }
        return try await api.get("/api/livetv/guide", query: query)
    }

    /// The programme on air on one channel: on-now has no by-id read, only a name search.
    static func onNow(_ channel: LiveChannel) async throws -> OnNowEntry? {
        try await onNow(page: 1, search: channel.name).entries.first { $0.id == channel.id }
    }

    static func logo(_ channelId: Int) async throws -> Data {
        try await api.data("/api/livetv/channels/\(channelId)/logo", query: ["size": "thumb"])
    }

    static func setFavorite(_ channelId: Int, _ favorite: Bool) async throws {
        try await api.put("/api/livetv/channels/\(channelId)/prefs", body: ["favorite": favorite])
    }

    // MARK: - Sessions

    /// AVPlayer opens no raw MPEG-TS, so never direct play; its HLS is fMP4.
    static func play(_ channelId: Int) async throws -> LiveSessionInfo {
        struct Body: Encodable { let directPlay = false; let useTs = false }
        return try await api.post("/api/livetv/channels/\(channelId)/play", body: Body())
    }

    static func release(_ sessionId: String) async {
        try? await api.delete("/api/livetv/sessions/\(sessionId)")
    }

    // MARK: - Recordings

    private struct Items<T: Decodable>: Decodable { let items: LossyArray<T> }

    static func recordings() async throws -> [Recording] {
        let reply: Items<Recording> = try await api.get("/api/livetv/recordings")
        return reply.items.elements
    }

    static func rules() async throws -> [RecordingRule] {
        let reply: Items<RecordingRule> = try await api.get("/api/livetv/recording-rules")
        return reply.items.elements
    }

    private struct Airing: Encodable {
        let channelId: Int
        let startsAt: Date
        let options: RecordingOptions

        private enum Key: String, CodingKey { case channelId, startsAt }

        func encode(to encoder: Encoder) throws {
            try options.encode(to: encoder)
            var c = encoder.container(keyedBy: Key.self)
            try c.encode(channelId, forKey: .channelId)
            try c.encode(startsAt, forKey: .startsAt)
        }
    }

    static func record(_ channelId: Int, startsAt: Date, options: RecordingOptions) async throws -> Recording {
        try await api.post("/api/livetv/recordings",
                           body: Airing(channelId: channelId, startsAt: startsAt, options: options.oneOff))
    }

    static func createRule(_ channelId: Int, startsAt: Date, options: RecordingOptions) async throws -> RecordingRule {
        try await api.post("/api/livetv/recording-rules", body: Airing(channelId: channelId, startsAt: startsAt, options: options))
    }

    static func updateRecording(_ id: Int, _ options: RecordingOptions) async throws {
        let _: Recording = try await api.patch("/api/livetv/recordings/\(id)", body: options)
    }

    static func updateRule(_ id: Int, _ options: RecordingOptions) async throws {
        let _: RecordingRule = try await api.patch("/api/livetv/recording-rules/\(id)", body: options)
    }

    static func stop(_ id: Int) async throws { try await api.post("/api/livetv/recordings/\(id)/stop") }
    static func retry(_ id: Int) async throws { try await api.post("/api/livetv/recordings/\(id)/retry") }
    static func delete(_ id: Int) async throws { try await api.delete("/api/livetv/recordings/\(id)") }
    static func deleteRule(_ id: Int) async throws { try await api.delete("/api/livetv/recording-rules/\(id)") }
}
