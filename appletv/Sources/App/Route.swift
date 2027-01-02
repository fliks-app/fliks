import Foundation

/// App-wide navigation targets, pushed onto the single root `NavigationPath`.
enum Route: Hashable {
    // Onboarding (P2)
    case quickConnect(userId: Int?, username: String?)
    case login(username: String?)

    // Main shell: its root content is Home, so there is no route for it.
    case libraries
    case library(id: Int)
    case mediaDetail(id: Int)
    case episodeDetail(mediaId: Int, episodeId: Int)
    case album(id: Int)
    case artist(id: Int)
    case podcast(id: Int)
    case audiobook(id: Int)
    case nowPlaying
    case search
    case playlists
    case playlistDetail(id: Int)
    case partyLobby
    case partyDetail(id: Int)
    case liveTv
    case livePlayer(channelId: Int)
    case settings

    // `episodeId` is nil for a movie; `startAt` is an explicit start in seconds
    // (0 = from start, nil = the server resumes); `startPaused` and `launch` carry a remote handoff's pause and track picks.
    case player(mediaFileId: Int, mediaId: Int, episodeId: Int?, startAt: Double?, startPaused: Bool = false,
                launch: LaunchTracks? = nil, handover: PlaybackHandover? = nil)
}

extension Route {
    /// The page of a media: albums, podcasts and books open their own.
    static func forMedia(_ id: Int, _ kind: MediaKind) -> Route {
        switch kind {
        case .album: .album(id: id)
        case .podcast: .podcast(id: id)
        case .book: .audiobook(id: id)
        default: .mediaDetail(id: id)
        }
    }
}
