import Foundation
import os

// MARK: - Events

/// The `stream.reload` SSE event, `{"type":"stream.reload","sessionId":"…"}`.
enum StreamReload {
    static func sessionId(in data: Data) -> String? {
        struct Body: Decodable { let type: String; let sessionId: String? }
        guard let body = try? JSONDecoder().decode(Body.self, from: data), body.type == "stream.reload" else { return nil }
        return body.sessionId
    }
}

/// `playlist.changed`: one of the account's playlists has other rows, or is gone.
enum PlaylistChanged {
    static func playlistId(in data: Data) -> Int? {
        struct Body: Decodable { let type: String; let playlistId: Int? }
        guard let body = try? JSONDecoder().decode(Body.self, from: data), body.type == "playlist.changed" else { return nil }
        return body.playlistId
    }
}

// MARK: - Paging

/// Matches the backend's `{ data, total }` list envelope (MediaService.getAll
/// and friends) — NOT `{ items, ... }` like some other Fliks list endpoints.
struct Paginated<T: Decodable>: Decodable {
    let data: [T]
    /// Rows the server sent, dropped ones included: what paging counts against `total`.
    let received: Int
    let total: Int

    private enum CodingKeys: String, CodingKey { case data, total }

    init(from decoder: Decoder) throws {
        let c = try decoder.container(keyedBy: CodingKeys.self)
        let rows = try c.decode(LossyArray<T>.self, forKey: .data)
        data = rows.elements
        received = rows.received
        total = try c.decode(Int.self, forKey: .total)
    }
}

/// A list where one row that no longer fits its model is dropped and logged instead of emptying the whole list.
/// A list whose every row fails is a contract break, not an empty list: it throws.
struct LossyArray<T: Decodable>: Decodable {
    let elements: [T]
    let received: Int

    init(from decoder: Decoder) throws {
        var container = try decoder.unkeyedContainer()
        var rows: [T] = []
        var dropped = 0
        while !container.isAtEnd {
            do {
                rows.append(try container.decode(T.self))
            } catch {
                dropped += 1
                Log.api.error("dropped a \(String(describing: T.self), privacy: .public) row: \(String(describing: error), privacy: .public)")
                _ = try container.decode(AnyRow.self)
            }
        }
        guard dropped == 0 || !rows.isEmpty else {
            throw DecodingError.dataCorrupted(.init(codingPath: decoder.codingPath,
                                                    debugDescription: "none of the \(dropped) rows decodes as \(T.self)"))
        }
        elements = rows
        received = rows.count + dropped
    }

    /// Consumes one element of any shape, so the container moves past a failed row.
    private struct AnyRow: Decodable {
        init(from decoder: Decoder) throws {}
    }
}

// MARK: - Auth

struct TokenPair: Codable {
    let accessToken: String
    let refreshToken: String
    /** UNIX seconds. */
    let accessTokenExpiresAt: Int
    let refreshTokenExpiresAt: Int
}

/// POST /auth/login response. Tokens are non-optional here — the only
/// implemented login path (local) always issues a fresh pair.
struct LoginResponse: Codable {
    let user: User
    let accessToken: String
    let refreshToken: String
    let accessTokenExpiresAt: Int
    let refreshTokenExpiresAt: Int
}

/// GET /auth/me. Field set mirrors `PublicUser` (backend) / `User` (Angular
/// client) — `safeUser()` strips `passwordHash`/`userRole`, adds `role` +
/// `permissions` + `libraryIds`.
struct User: Codable, Identifiable, Hashable {
    let id: Int
    let username: String
    let email: String?
    let role: String?
    let roleId: Int?
    let isAdmin: Bool
    let permissions: [String]
    let avatar: String?
    let requirePasswordChange: Bool
    var libraryOrder: [Int]
    var hiddenLibraryIds: [Int]
    /// The layout every device shares; nil while sync is off.
    var homeLayout: [HomeSectionPref]? = nil
    /// "public" | "private" — ProfileVisibility enum, kept as raw string.
    let profileVisibility: String
    let shareTastes: Bool
    let shareRecommendations: Bool
    let shareWatchHistory: Bool
    let shareLikes: Bool
    let shareStats: Bool
    let shareDisabled: Bool
    /// Absent on older servers; treat nil as true.
    let edlAutoSkipCommercials: Bool?
    // TODO: verify — safeUser() does not hydrate libraryIds (auth payloads
    // carry no ACL per its own comment); included here for parity with the
    // Angular User/PublicUser shape but likely always `[]` from /auth/me.
    let libraryIds: [Int]?
    /// Capability flags of the server build; present on live responses only.
    let features: [String]?
}

extension User {
    /// The profile a stored session kept, standing in until the next `/auth/me` answers.
    init(restoring profile: StoredProfile) {
        self.init(id: profile.id, username: profile.username, email: nil, role: nil, roleId: nil,
                  isAdmin: profile.isAdmin, permissions: profile.permissions, avatar: profile.avatar,
                  requirePasswordChange: false, libraryOrder: profile.libraryOrder,
                  hiddenLibraryIds: profile.hiddenLibraryIds, profileVisibility: "private",
                  shareTastes: false, shareRecommendations: false, shareWatchHistory: false, shareLikes: false,
                  shareStats: false, shareDisabled: false, edlAutoSkipCommercials: profile.edlAutoSkipCommercials,
                  libraryIds: nil, features: profile.features)
        homeLayout = profile.homeLayout
    }
}

/// GET /auth/users-public — pre-login picker. Deliberately thin: no email,
/// role, or lastLogin.
struct PublicUser: Codable, Identifiable, Hashable {
    let id: Int
    let username: String
    let avatar: String?
}

/// GET /auth/branding: the server's name and logo, shown before sign-in.
struct Branding: Codable {
    let name: String?
    let logoUrl: String?
}

// MARK: - Pairing (quick connect)

struct PairingRequestResponse: Codable {
    let pairingId: String
    /// Absent from servers that predate approval by code.
    let code: String?
    let expiresIn: Int
}

struct PairingStatusResponse: Codable {
    /// "pending" | "approved" | "denied" | "expired"
    let status: String
    let accessToken: String?
    let refreshToken: String?
    let accessTokenExpiresAt: Int?
    let refreshTokenExpiresAt: Int?
}

// MARK: - Library

struct Library: Codable, Identifiable, Hashable {
    let id: Int
    let name: String
    let icon: String?
    let color: String?
    let mediaTypes: [MediaKind]

    var isPlayable: Bool { mediaTypes.contains(where: \.isPlayable) }
}

// MARK: - Media file / stream info

struct VideoStreamInfo: Codable, Hashable {
    let streamIndex: Int
    let codec: String
    let profile: String?
    let level: Int?
    let width: Int?
    let height: Int?
    let displayAspectRatio: String?
    let pixelFormat: String?
    let frameRate: String?
    let bitRate: Int?
    let bitDepth: Int?
    let colorSpace: String?
    let colorTransfer: String?
    let colorPrimaries: String?
    let hdrFormat: String?
    let dvProfile: Int?
    let dvBlSignalCompatId: Int?
}

struct AudioStreamInfo: Codable, Hashable {
    let streamIndex: Int
    let codec: String
    let language: String
    /// BCP-47 tag (`pt-PT`) when the container carries a region/script: the variant a remembered pick pins down.
    let languageTag: String?
    let title: String?
    let channels: Int?
    let channelLayout: String?
    let sampleRate: Int?
    let bitRate: Int?
    let isDefault: Bool?
    let commentary: Bool?
    let audioDescription: Bool?
}

struct SubtitleStreamInfo: Codable, Hashable {
    let streamIndex: Int
    let codec: String
    let language: String
    let languageTag: String?
    let title: String?
    let forced: Bool
    let hearingImpaired: Bool
}

/// GET /api/media/:id/subtitles row, reduced to what track selection reads.
struct SubtitleFileRow: Decodable {
    let id: Int
    let mediaFileId: Int
    let language: String
    let forced: Bool?
    let hearingImpaired: Bool?
    let providerType: String?
    let codec: String?
    /// Set for sidecar files; embedded rows carry none.
    let relativePath: String?
    /// Position in the container; set for embedded rows only.
    let streamIndex: Int?
    /// The server's decision to burn this track into the video.
    let burnIn: Bool?
}

struct Chapter: Codable, Hashable {
    let startSeconds: Double
    let endSeconds: Double
    let title: String?
}

struct MediaFileInfo: Codable, Hashable {
    let video: [VideoStreamInfo]
    let audio: [AudioStreamInfo]
    let subtitles: [SubtitleStreamInfo]
    let formatBitRate: Int?
    let durationSeconds: Double?
    let chapters: [Chapter]?
    let error: String?
}

struct MediaFile: Codable, Identifiable, Hashable {
    let id: Int
    let quality: String
    let relativePath: String
    let size: Int
    let episodeId: Int?
    let streamInfo: MediaFileInfo?
}

extension Media {
    /// The file backing a movie (`episodeId == nil`) or a specific episode —
    /// same match `MediaDetailView` uses to resolve its play target.
    func fileId(episodeId: Int?) -> Int? {
        files?.first(where: { $0.episodeId == episodeId })?.id
    }
}

extension Media {
    /// Released but nothing on disk (monitored or not); mirrors the web `computeMediaBarStatus`.
    var isMissing: Bool {
        if type == .album || type.isSpoken { return false }
        let hasFiles = type.hasChildren ? (episodeStats?.downloadedEpisodes ?? 0) > 0 : !(files ?? []).isEmpty
        if hasFiles { return false }
        if type.hasChildren { return status == "continuing" || status == "ended" }
        let today = String(ISO8601DateFormatter().string(from: Date()).prefix(10))
        return [releaseDate, inCinemas, digitalRelease, physicalRelease]
            .contains { d in d.map { String($0.prefix(10)) <= today } ?? false }
    }
}

// MARK: - Season / Episode

struct Episode: Codable, Identifiable, Hashable {
    let id: Int
    let episodeNumber: Int
    /// Last episode number for multi-episode files (S07E25-E26 → 26); nil = single.
    let endEpisodeNumber: Int?
    let title: String?
    let overview: String?
    let airDate: String?
    let monitored: Bool
    let hasFile: Bool
    let runtime: Int?
    let stillUrl: String?
}

extension Media {
    /// Episodes with a file, in season and episode order, specials left out: the rule of the web client's
    /// `resolveNextEpisodeItem`.
    private var playableEpisodes: [(mediaFileId: Int, episodeId: Int)] {
        (seasons ?? [])
            .filter { $0.seasonNumber > 0 }
            .sorted { $0.seasonNumber < $1.seasonNumber }
            .flatMap { $0.episodes.sorted { $0.episodeNumber < $1.episodeNumber } }
            .compactMap { episode in
                files?.first { $0.episodeId == episode.id }.map { (mediaFileId: $0.id, episodeId: episode.id) }
            }
    }

    func isEpisode(_ episodeId: Int?, after other: Int) -> Bool {
        let order = playableEpisodes.map(\.episodeId)
        guard let at = order.firstIndex(where: { $0 == episodeId }), let from = order.firstIndex(of: other) else {
            return false
        }
        return at > from
    }

    func episodeAfter(_ episodeId: Int) -> (mediaFileId: Int, episodeId: Int)? {
        let playable = playableEpisodes
        guard let index = playable.firstIndex(where: { $0.episodeId == episodeId }) else { return nil }
        return playable.indices.contains(index + 1) ? playable[index + 1] : nil
    }
}

extension Episode {
    /// "3" or "3-4" for a multi-episode file; the card's corner badge.
    var numberLabel: String {
        guard let end = endEpisodeNumber, end > episodeNumber else { return String(episodeNumber) }
        return "\(episodeNumber)-\(end)"
    }

    /// Episode name, or "Episode 3" when the provider has none.
    var cardTitle: String {
        if let title, !title.isEmpty { return title }
        return tr("media_detail.episode_title", numberLabel)
    }

    /// "air date · N min", as on the web episode card.
    @MainActor var cardSubtitle: String? {
        var parts: [String] = []
        if let aired = AppDate.short(airDate) { parts.append(aired) }
        if let runtime, runtime > 0 { parts.append(tr("media_detail.runtime_minutes", runtime)) }
        return parts.isEmpty ? nil : parts.joined(separator: " · ")
    }
}

struct Season: Codable, Identifiable, Hashable {
    let id: Int
    let seasonNumber: Int
    let monitored: Bool
    let preferredProvider: String?
    /// Season-specific poster; nil falls back to the series `posterUrl`.
    let posterUrl: String?
    let episodes: [Episode]
}

// MARK: - Media

struct EpisodeStats: Codable, Hashable {
    let totalEpisodes: Int?
    let downloadedEpisodes: Int?
}

struct Media: Codable, Identifiable, Hashable {
    let id: Int
    let title: String
    let originalTitle: String?
    let year: Int?
    let type: MediaKind
    let tmdbId: Int?
    let overview: String?
    let status: String?
    let monitored: Bool?
    let posterUrl: String?
    let fanartUrl: String?
    /// Transparent PNG clearlogo (title treatment), or nil.
    let logoUrl: String?
    /// Extra fanarts (variants `fanart-1`..`fanart-N`), mixed with `fanartUrl`
    /// for a randomised background.
    let additionalFanartUrls: [String]
    let rating: Double?
    let genres: [String]?
    let runtime: Int?
    let releaseDate: String?
    let inCinemas: String?
    let digitalRelease: String?
    let physicalRelease: String?
    /// Series only; absent on older servers or when the series has no episodes.
    let episodeStats: EpisodeStats?
    let seasons: [Season]?
    let files: [MediaFile]?
    /// Fully watched (movie completed / series all episodes watched), per user.
    let watched: Bool?
    /// Resume progress 0-100 (movies only; 0 for series).
    let progressPercent: Double?
    let imdbId: String?
    /// The country's age classification ("16+", "PG-13"); nil when unknown.
    let contentRating: String?
    let book: BookFormats?

    /// A book with no audio has nothing to play here.
    var isPlayable: Bool { type.isPlayable && book?.formats?.contains("audio") != false }
}

// MARK: - Cast / crew

struct MediaPerson: Codable, Hashable {
    let id: Int
    let name: String
    let avatarUrl: String?
}

/// GET /media/:id/cast row.
struct MediaCastEntry: Codable, Identifiable, Hashable {
    let id: Int
    let character: String
    let order: Int
    let person: MediaPerson
}

// MARK: - Related titles

/// GET /media/:id/similar row, also a collection's item.
struct RelatedMedia: Decodable, Identifiable, Hashable {
    let id: Int
    let title: String
    let year: Int?
    let posterUrl: String?
    let fanartUrl: String?
    let hasFile: Bool
}

/// GET /media/:id/collection: every title of the collection, the requested one included; an empty body without one.
struct MediaCollection: Decodable {
    let name: String
    let items: [RelatedMedia]

    func others(than mediaId: Int) -> [RelatedMedia] { items.filter { $0.id != mediaId } }
}

// MARK: - Continue watching / recommendations

struct ContinueWatchingItem: Codable, Identifiable {
    let mediaId: Int
    let mediaFileId: Int?
    let episodeId: Int?
    let positionSeconds: Double
    /// The server types it nullable: a null row must not empty the rail.
    let durationSeconds: Double?
    let progressPercent: Double
    let lastPlayedAt: Date
    let mediaTitle: String
    let mediaType: MediaKind
    let posterUrl: String?
    let fanartUrl: String?
    /// Episode still — nil for movie rows or when TMDB had no still.
    let stillUrl: String?
    let episodeLabel: String?

    /// The backend join id can be null/duplicated across rows — identify by
    /// media (+episode) so ForEach never drops a card (mirrors web #797).
    var id: String { "\(mediaId)-\(episodeId ?? 0)" }
}

/// GET /api/home/featured: the hero carousel picks.
struct FeaturedItem: Codable, Identifiable {
    let media: Media
    var id: Int { media.id }

    /// Older servers have no carousel.
    @MainActor static var supported: Bool { ServerVersion.shared.supports("7.2.0") }
}

struct RecommendationItem: Codable, Identifiable {
    struct MediaSummary: Codable, Hashable {
        let id: Int
        let title: String
        let type: MediaKind
        let year: Int?
        let posterUrl: String?
        let fanartUrl: String?
        let additionalFanartUrls: [String]
        let genres: [String]
        /// True when actually playable (≥1 downloaded file/episode).
        let available: Bool
    }

    let media: MediaSummary
    let becauseTitle: String
    let score: Double

    var id: Int { media.id }
}

// MARK: - Playback info

struct TranscodeReason: Codable, Hashable {
    let flag: String
    let message: String
}

struct AudioPlan: Codable, Hashable {
    /// "copy" | "transcode"
    let mode: String
    let codec: String
    let bitrateBps: Int?
}

/// Per-audio-track copy/transcode decision, one entry per source audio
/// stream (source order == `streamInfo.audio` order).
struct AudioTrackPlan: Codable, Hashable {
    let index: Int
    let language: String?
    let codec: String
    let channels: Int?
    let copy: Bool
    let outputCodec: String
    let outputChannels: Int?
    let reasonFlags: [String]
}

struct QualityOption: Codable, Hashable, Identifiable {
    /// "original" | "2160p" | "1080p" | ... | "144p"
    let id: String
    let label: String
    let height: Int
    let width: Int?
    let totalBitrateBps: Int
    let isRemux: Bool
    let lowBandwidth: Bool?
}

struct PlaybackSourceInfo: Codable, Hashable {
    let container: String
    let videoCodec: String
    let width: Int?
    let height: Int?
    let frameRate: String?
    let audioCodec: String
    let audioChannels: Int?
    let audioLanguage: String?
    let durationSeconds: Double?
    let hdrFormat: String?
}

struct PlaybackMarker: Codable, Hashable {
    let startSeconds: Double
    let endSeconds: Double
}

struct PlaybackMarkers: Codable, Hashable {
    let intro: PlaybackMarker?
    let outro: PlaybackMarker?
}

/// GET /playback/media/:id — which file/episode to resume, or nil when
/// nothing is in progress. `positionSeconds` is pre-zeroed by the backend
/// when under its "resume from start" threshold.
struct MediaResumeInfo: Codable, Hashable {
    let mediaFileId: Int
    let episodeId: Int?
    let positionSeconds: Double
    let durationSeconds: Double
    let seasonNumber: Int?
    let episodeNumber: Int?
}

// MARK: - Home zones (calendar / playlists / likes / requests)

/// GET /media/calendar row. Coming-soon filtering (`!hasFile` + event kind)
/// and mediaId dedup happen client-side, matching the Angular home page.
struct CalendarEntry: Codable, Identifiable {
    let id: Int
    let mediaId: Int
    let title: String
    /// "digital" | "airing" | "release" | ...
    let event: String
    /// "YYYY-MM-DD"
    let date: String
    let posterUrl: String?
    let hasFile: Bool?
}

/// GET /playlists row (lean projection — full item list is a later phase).
struct Playlist: Codable, Identifiable {
    let id: Int
    let name: String
    let itemCount: Int
    let updatedAt: Date
    /// First up-to-4 poster URLs for the card mosaic.
    let posters: [String]
    /// Present for a smart playlist, whose entries follow its rules.
    let rules: SmartRules?
    /// Present on the account's queue only, which is never listed as a playlist.
    let queue: String?
}

/// The rules of a smart playlist: only their presence matters here.
struct SmartRules: Codable, Hashable {}

/// GET /playlists/:id/items row. `media` is the movie, or the parent series
/// when the item is an episode; it carries no `files` (unhydrated
/// server-side) — playback resolves the file via a fresh GET /media/:id
/// (see `Media.fileId(episodeId:)`).
struct PlaylistItem: Codable, Identifiable {
    let itemId: Int
    let media: Media
    /// Set when the item is a single episode; nil for a movie item.
    let episode: PlaylistEpisode?
    let progressPercent: Double
    let watched: Bool
    /// Set for a music entry.
    let track: PlaylistTrack?

    var id: Int { itemId }

    var entry: WatchQueueEntry { WatchQueueEntry(itemId: itemId, mediaId: media.id, episodeId: episode?.id) }

    /// "S2E7" of an episode row.
    var episodeCode: String? {
        episode.map { ep in ep.season.map { "S\($0.seasonNumber)E\(ep.episodeNumber)" } ?? "E\(ep.episodeNumber)" }
    }
}

/// Inlined episode fields for a playlist episode item (no standalone episode fetch).
struct PlaylistEpisode: Codable, Hashable {
    let id: Int
    let episodeNumber: Int
    let endEpisodeNumber: Int?
    let title: String?
    let stillUrl: String?
    let runtime: Int?
    let season: PlaylistEpisodeSeason?
}

struct PlaylistEpisodeSeason: Codable, Hashable {
    let seasonNumber: Int
}

/// GET /likes row. No `id` field on the wire — Identifiable via a synthetic
/// key mirroring the Angular `@for` track expression.
struct LikedItem: Codable {
    let mediaId: Int
    let mediaType: MediaKind?
    let title: String
    let posterUrl: String?
    let fanartUrl: String?
    let seasonId: Int?
    let episodeId: Int?
    let label: String?
    let stillUrl: String?
}

extension LikedItem: Identifiable {
    var id: String { "\(mediaId)-\(seasonId ?? -1)-\(episodeId ?? -1)" }
}

/// GET /likes/state/:mediaId — the caller's like state for a media.
struct LikeState: Codable, Hashable {
    let media: Bool
    let seasonIds: [Int]
    let episodeIds: [Int]
}

/// Thin projection of a `FliksRequestRow` (backend `requests` module) for the
/// home "recent requests" zone card — status + art only, not the full
/// requests-feature shape (profiles, decline reason, etc. are a later phase).
struct RequestSummary: Codable, Identifiable {
    let id: Int
    let title: String
    let mediaId: Int?
    /// "pending" | "approved" | "declined" | "processing" | "available" | "failed"
    let status: String
    let posterUrl: String?
    let fanartUrl: String?
}

/// POST /streaming/{mediaFileId}/playback-info response — the backend's
/// DirectPlay/DirectStream/Transcode decision. Admin/overlay-only fields
/// (tonemapAlgo, tonemapCurve, transcodeBitrateByQuality,
/// remuxMasterBandwidthBps) are intentionally not modelled yet — not needed
/// until the player phase, cheap to add then.
struct PlaybackInfoResponse: Codable {
    let mediaFileId: Int
    /// "DirectPlay" | "DirectStream" | "Transcode"
    let playMethod: String
    let playUrl: String
    let contentType: String
    let transcodeReasons: [TranscodeReason]
    let videoCopyStream: Bool
    let audioCopyStream: Bool
    let outputVideoCodec: String
    let outputAudioCodec: String
    let audioPlan: AudioPlan
    let outputContainer: String
    /// Rung the session locked in ("original" on copy paths, "auto" when unpinned).
    let quality: String?
    let hwAccel: String
    let tonemapping: Bool
    let qualities: [QualityOption]?
    let audioTracks: [AudioTrackPlan]?
    let source: PlaybackSourceInfo
    let durationSeconds: Double?
    let markers: PlaybackMarkers?
    let chapters: [Chapter]?
    let edl: [EdlRange]?
    let sessionId: String
    let profileHash: String?
    /// Where the server opened the session: the saved position when the request named none.
    let startAtSeconds: Double?
    /// Subtitle id of a burn-in the server refused; the session plays without it.
    let burnInDropped: Int?
}

/// Skip/mute range from a sidecar EDL. `action` is "cut" | "mute" | "commercial";
/// `EdlPolicy` ignores anything else.
struct EdlRange: Codable {
    let start: Double
    let end: Double
    let action: String
}

// MARK: - Remote control

/// POST /api/remote/register response.
struct RemoteRegisterResponse: Codable {
    let targetId: String
}

/// A pending command polled from the server. Absolute/state-setting, never a
/// delta: see `RemoteControlService`. Field set mirrors the `remote.command`
/// SSE payload other clients receive over the wire.
/// The sender's audio and subtitle picks on a remote `load`: `subtitleSent` tells an explicit Off (nil id) from no pick.
struct LaunchTracks: Hashable {
    let audioId: String?
    let subtitleId: String?
    let subtitleSent: Bool
}

/// One entry of the polled queue: the server serialises every `SseEvent` there, not only `remote.command`.
enum RemoteQueueEntry: Decodable {
    case command(RemoteCommand)
    case superseded(sessionId: String, byDeviceName: String?)
    case other

    private enum Keys: String, CodingKey { case type, sessionId, byDeviceName }

    init(from decoder: Decoder) throws {
        let c = try decoder.container(keyedBy: Keys.self)
        switch try c.decodeIfPresent(String.self, forKey: .type) {
        case "session.superseded":
            self = .superseded(sessionId: try c.decode(String.self, forKey: .sessionId),
                               byDeviceName: try c.decodeIfPresent(String.self, forKey: .byDeviceName))
        case "remote.command": self = .command(try RemoteCommand(from: decoder))
        default: self = .other
        }
    }
}

/// Which `session.superseded` signals to act on: only the player's current sid, once.
/// Both the beat answer and the queued event fire for one takeover.
struct SupersededGate {
    private var handled = Set<String>()

    mutating func accept(_ sessionId: String, current: String?) -> Bool {
        sessionId == current && handled.insert(sessionId).inserted
    }
}

struct RemoteCommand: Decodable {
    let cmdId: String
    /// "load" | "play" | "pause" | "playpause" | "stop" | "seek" | "volume" |
    /// "mute" | "next" | "audio" | "subtitle" | "quality"
    let action: String
    let positionSeconds: Double?
    let level: Double?
    let muted: Bool?
    let trackId: String?
    let subtitleId: String?
    let qualityId: String?
    let mediaFileId: Int?
    let mediaId: Int?
    let episodeId: Int?
    /// `load` only: the sender was paused, so the player opens paused. Absent means play.
    let paused: Bool?
    /// `load` only: absent means video; `album` and `book` are audio.
    let kind: String?
    let itemId: Int?
    let queueItemIds: [Int]?
    let queueIndex: Int?
    /// `enqueue` only: the tracks to add, `next` (after the playing one) or `last`.
    let itemIds: [Int]?
    let enqueueAt: String?
    let shuffle: Bool?
    let repeatMode: String?
    /// The key was sent: a nil `subtitleId` is then an explicit Off rather than no pick.
    let subtitleIdSent: Bool

    var launchTracks: LaunchTracks {
        LaunchTracks(audioId: trackId, subtitleId: subtitleId, subtitleSent: subtitleIdSent)
    }

    private enum CodingKeys: String, CodingKey {
        case cmdId, action, positionSeconds, level, muted, trackId, subtitleId, qualityId
        case mediaFileId, mediaId, episodeId, paused, kind, itemId, queue, itemIds, shuffle
        case repeatMode = "repeat"
        case enqueueAt = "where"
    }

    init(from decoder: Decoder) throws {
        let c = try decoder.container(keyedBy: CodingKeys.self)
        cmdId = try c.decode(String.self, forKey: .cmdId)
        action = try c.decode(String.self, forKey: .action)
        positionSeconds = try c.decodeIfPresent(Double.self, forKey: .positionSeconds)
        level = try c.decodeIfPresent(Double.self, forKey: .level)
        muted = try c.decodeIfPresent(Bool.self, forKey: .muted)
        trackId = try c.decodeIfPresent(String.self, forKey: .trackId)
        subtitleId = try c.decodeIfPresent(String.self, forKey: .subtitleId)
        subtitleIdSent = c.contains(.subtitleId)
        qualityId = try c.decodeIfPresent(String.self, forKey: .qualityId)
        mediaFileId = try c.decodeIfPresent(Int.self, forKey: .mediaFileId)
        mediaId = try c.decodeIfPresent(Int.self, forKey: .mediaId)
        episodeId = try c.decodeIfPresent(Int.self, forKey: .episodeId)
        paused = try c.decodeIfPresent(Bool.self, forKey: .paused)
        kind = try c.decodeIfPresent(String.self, forKey: .kind)
        itemId = try c.decodeIfPresent(Int.self, forKey: .itemId)
        struct Queue: Decodable { let itemIds: [Int]; let index: Int }
        let q = try c.decodeIfPresent(Queue.self, forKey: .queue)
        queueItemIds = q?.itemIds
        queueIndex = q?.index
        itemIds = try c.decodeIfPresent([Int].self, forKey: .itemIds)
        enqueueAt = try c.decodeIfPresent(String.self, forKey: .enqueueAt)
        shuffle = try c.decodeIfPresent(Bool.self, forKey: .shuffle)
        repeatMode = try c.decodeIfPresent(String.self, forKey: .repeatMode)
    }
}
