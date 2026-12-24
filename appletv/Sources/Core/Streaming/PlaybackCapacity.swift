import Foundation

/// A playback the account's limits refuse: its other sessions (one per device), which the viewer may stop to free a slot.
struct PlaybackCapacity: Equatable {
    enum Kind { case stream, transcode }

    struct Device: Decodable, Equatable, Identifiable {
        let sid: String
        let sids: [String]?
        let device: String
        let title: String?
        /// Epoch milliseconds.
        let startedAt: Double?
        var id: String { sid }
        var allSids: [String] { sids ?? [sid] }
    }

    let kind: Kind
    let limit: Int
    let sessions: [Device]

    /// The 409 body of a playback-info request, or nil when it is another refusal.
    init?(body: Data) {
        struct Body: Decodable { let code: String?; let limit: Int?; let sessions: [Device]? }
        guard let b = try? JSONDecoder().decode(Body.self, from: body) else { return nil }
        switch b.code {
        case "stream_user_at_capacity": kind = .stream
        case "transcode_user_at_capacity": kind = .transcode
        default: return nil
        }
        limit = b.limit ?? 0
        sessions = b.sessions ?? []
    }

    /// The `code` of a playback-info refusal no retry can change, nil for any other body.
    static func finalRefusal(_ body: Data) -> String? {
        struct Body: Decodable { let code: String? }
        let code = (try? JSONDecoder().decode(Body.self, from: body))?.code
        return code == "playback_node_unavailable" || code == "video_conversion_off" ? code : nil
    }

    /// The data-plane refusal's `code` (`above_caps`, `transcode_at_capacity`), nil for any other body.
    static func dataPlaneCode(_ body: Data) -> String? {
        struct Body: Decodable { let code: String? }
        let code = (try? JSONDecoder().decode(Body.self, from: body))?.code
        return code == "above_caps" || code == "transcode_at_capacity" ? code : nil
    }
}
