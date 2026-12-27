import Foundation

/// What plays after the current title: the account queue's head, else the series context.
enum NextItem: Hashable {
    case queued(WatchQueueEntry)
    case episode(mediaId: Int, mediaFileId: Int, episodeId: Int)

    /// A party decides for itself: the queue waits.
    static func after(mediaId: Int, episodeId: Int?, queue: [WatchQueueEntry], series: SeriesContext?,
                      partyDriven: Bool) -> NextItem? {
        if partyDriven { return nil }
        if let head = queue.first(where: { !$0.isTitle(mediaId, episodeId) }) { return .queued(head) }
        return series?.next
    }

    /// "Next episode" for an episode, "Play next" for a queued film.
    var labelKey: String {
        if case let .queued(row) = self, row.episodeId == nil { return "player.play_next" }
        return "player.next_episode"
    }
}

/// What a player leaves to the one replacing it: the sitting goes on.
struct PlaybackHandover: Hashable {
    let series: SeriesContext?
    let spentRows: Set<Int>
}

/// The series the viewer is in, which a queued title suspends.
struct SeriesContext: Hashable {
    let mediaId: Int
    let episodeId: Int
    /// The episode after the one the context is on; nil after the last.
    let next: NextItem?

    init?(_ media: Media, episodeId: Int?) {
        guard media.type.hasChildren, let episodeId else { return nil }
        mediaId = media.id
        self.episodeId = episodeId
        next = media.episodeAfter(episodeId).map {
            .episode(mediaId: media.id, mediaFileId: $0.mediaFileId, episodeId: $0.episodeId)
        }
    }

    /// The context once `media` starts. A queued title leaves it, unless it is further ahead in the same series.
    static func starting(_ media: Media, episodeId: Int?, queued: Bool, from context: SeriesContext?) -> SeriesContext? {
        if queued, let context,
           context.mediaId != media.id || !media.isEpisode(episodeId, after: context.episodeId) { return context }
        return SeriesContext(media, episodeId: episodeId)
    }
}
