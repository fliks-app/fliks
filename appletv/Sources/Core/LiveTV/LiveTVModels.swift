import Foundation

/// The wire types of `/api/livetv/*` (server `docs/spec/livetv-*.md`).
struct LiveChannel: Decodable, Identifiable, Hashable {
    let id: Int
    let name: String
    let number: Int?
    let logoPath: String?
    let groupName: String?
    var favorite: Bool
    /// Records into the restricted library; absent from a server without recordings.
    var restricted: Bool?
    var guideChannelId: String?

    static let ungrouped = "__livetv_ungrouped__"
    static func groupLabel(_ raw: String?) -> String {
        guard let raw, raw != ungrouped else { return tr("liveTv.ungrouped") }
        return raw
    }
}

struct LiveProgram: Decodable, Identifiable, Hashable {
    let id: Int
    let startsAt: Date
    let endsAt: Date
    let title: String
    let subtitle: String?
    let description: String?
    let seasonNumber: Int?
    let episodeNumber: Int?

    /// 0-100 of the programme already aired at `now`.
    func progress(at now: Date = Date()) -> Double {
        let length = endsAt.timeIntervalSince(startsAt)
        guard length > 0 else { return 0 }
        return min(100, max(0, now.timeIntervalSince(startsAt) / length * 100))
    }

    func isOn(at now: Date = Date()) -> Bool { startsAt <= now && now < endsAt }
}

struct OnNowEntry: Decodable, Identifiable, Hashable {
    var channel: LiveChannel
    let now: LiveProgram?
    let next: LiveProgram?
    var id: Int { channel.id }
}

struct OnNowPage: Decodable {
    let entries: [OnNowEntry]
    let total: Int
}

struct GuidePage: Decodable {
    let channels: [LiveChannel]
    /// Keyed by guide channel id: what servers before `channelPrograms` send.
    let programs: [String: [LiveProgram]]
    /// Keyed by channel id, each channel's own time shift applied.
    let channelPrograms: [String: [LiveProgram]]?
    let total: Int

    func programs(of channel: LiveChannel) -> [LiveProgram] {
        channelPrograms?[String(channel.id)] ?? channel.guideChannelId.flatMap { programs[$0] } ?? []
    }
}

struct LiveSessionInfo: Decodable {
    let sessionId: String
    let url: String
    let mode: String
    let segmentSeconds: Double
}

struct LiveTvStatus: Decodable {
    let available: Bool
    /// Absent on a server without recordings.
    let recording: RecordingStatus?
}

struct RecordingStatus: Decodable, Equatable {
    let series: String
    let movie: String
    let restricted: String
    /// False when the guide never marks a programme new.
    let newFlag: Bool
}

struct Recording: Decodable, Identifiable, Hashable {
    struct Plan: Decodable, Hashable {
        struct Other: Decodable, Hashable {
            let id: Int
            let title: String?
            let startsAt: Date
        }
        let status: String
        let with: [Other]
    }
    struct Can: Decodable, Hashable {
        let edit: Bool
        let stop: Bool
        let delete: Bool
        let retry: Bool
    }

    let id: Int
    let channelId: Int?
    let channelName: String
    let title: String
    let subtitle: String?
    let seasonNumber: Int?
    let episodeNumber: Int?
    let startsAt: Date
    let padBefore: Int
    let padAfter: Int
    /// `scheduled` | `recording` | `importing` | `done` | `failed` | `cancelled`.
    let state: String
    let reason: String?
    let mediaId: Int?
    let mediaFileId: Int?
    let plan: Plan?
    let mine: Bool
    let ruleId: Int?
    let can: Can
}

struct RecordingRule: Decodable, Identifiable, Hashable {
    let id: Int
    let mine: Bool
    let anyChannel: Bool
    let channelId: Int?
    let channelName: String?
    let title: String
    let mediaType: String
    let newOnly: Bool
    let padBefore: Int
    let padAfter: Int
    let keepLast: Int?
    let deleteWatched: Bool
    let enabled: Bool
    let upcoming: [Recording]
}

/// Options of a recording and of a rule; an absent one keeps the server's default.
struct RecordingOptions: Encodable, Equatable {
    var mediaType: String?
    var padBefore: Int?
    var padAfter: Int?
    var anyChannel: Bool?
    var newOnly: Bool?
    var keepLast: Int?
    /// Sends `keepLast: null`, which clears a rule's limit.
    var keepAll = false
    var deleteWatched: Bool?
    var enabled: Bool?

    /// What one airing takes: series options belong to a rule, and the route refuses them.
    var oneOff: RecordingOptions { RecordingOptions(mediaType: mediaType, padBefore: padBefore, padAfter: padAfter) }

    private enum Key: String, CodingKey {
        case mediaType, padBefore, padAfter, anyChannel, newOnly, keepLast, deleteWatched, enabled
    }

    func encode(to encoder: Encoder) throws {
        var c = encoder.container(keyedBy: Key.self)
        try c.encodeIfPresent(mediaType, forKey: .mediaType)
        try c.encodeIfPresent(padBefore, forKey: .padBefore)
        try c.encodeIfPresent(padAfter, forKey: .padAfter)
        try c.encodeIfPresent(anyChannel, forKey: .anyChannel)
        try c.encodeIfPresent(newOnly, forKey: .newOnly)
        if keepAll { try c.encodeNil(forKey: .keepLast) } else { try c.encodeIfPresent(keepLast, forKey: .keepLast) }
        try c.encodeIfPresent(deleteWatched, forKey: .deleteWatched)
        try c.encodeIfPresent(enabled, forKey: .enabled)
    }
}

/// The `code` body of a live TV 409 or 503.
struct LiveTvRefusal: Decodable, Equatable {
    let code: String
    let sourceName: String?
    let limit: Int?

    init?(body: Data) {
        guard let decoded = try? JSONDecoder().decode(LiveTvRefusal.self, from: body),
              decoded.code.hasPrefix("livetv_") else { return nil }
        self = decoded
    }

    /// What the viewer reads when a channel does not open.
    static func playMessage(_ error: Error) -> String {
        guard case APIError.liveTv(let refusal) = error else { return tr("liveTv.error_play_failed") }
        let limit = String(refusal.limit ?? 0)
        let source = refusal.sourceName ?? ""
        switch refusal.code {
        case "livetv_source_at_capacity":
            return trp("liveTv.error_at_capacity", ["sourceName": source, "limit": limit])
        case "livetv_user_at_capacity": return trp("liveTv.error_user_at_capacity", ["limit": limit])
        case "livetv_account_expired": return trp("liveTv.error_account_expired", ["sourceName": source])
        case "livetv_conversion_off": return tr("liveTv.error_conversion_off")
        default: return tr("liveTv.error_play_failed")
        }
    }
}
