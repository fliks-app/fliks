import Foundation

/// `fliks://open/<media>` and `fliks://play/<media>`, what the Top Shelf items launch.
enum DeepLink: Equatable {
    case open(mediaId: Int, episodeId: Int?)
    case album(id: Int)
    /// Without a file, the title's own Play target is looked up when the link is opened.
    case play(mediaId: Int, episodeId: Int?, fileId: Int?)

    var url: URL {
        var parts = URLComponents()
        parts.scheme = "fliks"
        let ids: [(String, Int?)]
        switch self {
        case let .open(mediaId, episodeId):
            parts.host = "open"
            parts.path = "/\(mediaId)"
            ids = [("episode", episodeId)]
        case let .album(id):
            parts.host = "album"
            parts.path = "/\(id)"
            ids = []
        case let .play(mediaId, episodeId, fileId):
            parts.host = "play"
            parts.path = "/\(mediaId)"
            ids = [("episode", episodeId), ("file", fileId)]
        }
        let items = ids.compactMap { name, id in id.map { URLQueryItem(name: name, value: String($0)) } }
        if !items.isEmpty { parts.queryItems = items }
        return parts.url!
    }

    init?(_ url: URL) {
        guard url.scheme == "fliks", let mediaId = Int(url.lastPathComponent),
              let parts = URLComponents(url: url, resolvingAgainstBaseURL: false) else { return nil }
        let id = { (name: String) in parts.queryItems?.first { $0.name == name }?.value.flatMap { Int($0) } }
        switch url.host {
        case "open": self = .open(mediaId: mediaId, episodeId: id("episode"))
        case "album": self = .album(id: mediaId)
        case "play": self = .play(mediaId: mediaId, episodeId: id("episode"), fileId: id("file"))
        default: return nil
        }
    }

    /// The page to push; a title with nothing to play opens its page instead.
    @MainActor
    func route() async -> Route {
        switch self {
        case let .open(mediaId, episodeId):
            if let episodeId { return .episodeDetail(mediaId: mediaId, episodeId: episodeId) }
            return .mediaDetail(id: mediaId)
        case let .album(id):
            return .album(id: id)
        case let .play(mediaId, episodeId, fileId):
            if let fileId { return .player(mediaFileId: fileId, mediaId: mediaId, episodeId: episodeId, startAt: nil) }
            guard let target = await PlayTarget.resolve(mediaId: mediaId) else { return .mediaDetail(id: mediaId) }
            return .player(mediaFileId: target.mediaFileId, mediaId: mediaId, episodeId: target.episodeId, startAt: nil)
        }
    }
}
