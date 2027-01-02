import Foundation

/// Builds what the player plays of a book or an episode.
@MainActor
enum SpokenLoader {
    static func media(_ id: Int) async throws -> SpokenMedia {
        try await APIClient.shared.get("/api/media/\(id)")
    }

    /// The chapters of an edition; an older server without the route has none.
    static func chapters(mediaId: Int, editionId: Int) async -> [Chapter] {
        (try? await APIClient.shared.list("/api/media/\(mediaId)/editions/\(editionId)/chapters")) ?? []
    }

    /// `itemId` nil takes the edition last listened to, or the newest episode.
    static func track(_ media: SpokenMedia, itemId: Int? = nil) -> QueueTrack? {
        if let book = media.book {
            let edition = itemId.map { id in book.audioEditions.first { $0.itemId == id } } ?? book.listenEdition
            guard let edition, let item = edition.itemId else { return nil }
            return QueueTrack(spoken: item, media: media, title: media.title,
                              artists: book.authors.map(\.name).joined(separator: ", "),
                              coverUrl: edition.coverUrl ?? media.posterUrl, durationSeconds: edition.durationSeconds,
                              nextMediaId: book.series.first?.next?.id)
        }
        let episodes = media.podcast?.episodes.filter(\.hasFile) ?? []
        guard let episode = itemId.map({ id in episodes.first { $0.itemId == id } }) ?? episodes.first else { return nil }
        return QueueTrack(spoken: episode.itemId, media: media, title: episode.title, artists: media.title,
                          coverUrl: media.posterUrl, durationSeconds: episode.durationSeconds)
    }
}

extension QueueTrack {
    init(spoken itemId: Int, media: SpokenMedia, title: String, artists: String, coverUrl: String?,
         durationSeconds: Double?, nextMediaId: Int? = nil) {
        self.init(itemId: itemId, mediaId: media.id, title: title, artists: artists, albumTitle: media.title,
                  coverUrl: coverUrl, durationSeconds: durationSeconds, gain: nil, peak: nil, albumGain: nil, albumPeak: nil,
                  spoken: Spoken(podcast: media.type == .podcast, nextMediaId: nextMediaId))
    }
}
