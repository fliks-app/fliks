import Foundation

/// `book` of a list item carries `formats`; the detail's `book` does not.
struct BookFormats: Codable, Hashable { let formats: [String]? }

/// The page of a book or a podcast: `GET /api/media/:id`.
struct SpokenMedia: Decodable {
    let id: Int
    let title: String
    let type: MediaKind
    let overview: String?
    let posterUrl: String?
    let fanartUrl: String?
    let book: BookDetail?
    let podcast: PodcastDetail?
}

struct PersonName: Decodable, Hashable, Identifiable {
    let id: Int
    let name: String
}

struct BookDetail: Decodable {
    struct Series: Decodable {
        struct Sibling: Decodable { let id: Int }
        let name: String
        let positionLabel: String?
        let next: Sibling?
    }

    struct Progress: Decodable {
        let editionId: Int
        let progression: Double
    }

    let authors: [PersonName]
    let series: [Series]
    let editions: [BookEdition]
    let progress: Progress?

    /// Editions the app can play: audio with a file.
    var audioEditions: [BookEdition] { editions.filter { $0.family == "audio" && $0.hasFile && $0.itemId != nil } }

    /// The edition last listened to, else the first one with a file.
    var listenEdition: BookEdition? {
        audioEditions.first { $0.id == progress?.editionId } ?? audioEditions.first
    }
}

struct BookEdition: Decodable, Identifiable, Hashable {
    let id: Int
    let itemId: Int?
    let family: String
    let format: String?
    let language: String?
    let label: String?
    let durationSeconds: Double?
    let coverUrl: String?
    let narrators: [PersonName]
    let hasFile: Bool

    /// What tells two editions of one work apart.
    var name: String {
        let parts: [String?] = [label, narrators.map(\.name).joined(separator: ", "), format?.uppercased(), language]
        let text = parts.compactMap { $0 }.filter { !$0.isEmpty }.joined(separator: " · ")
        return text.isEmpty ? "#\(id)" : text
    }
}

struct PodcastDetail: Decodable {
    let author: String?
    let refreshedAt: String?
    let episodeCount: Int
    let episodes: [PodcastEpisode]
}

struct PodcastEpisode: Decodable, Identifiable, Hashable {
    let itemId: Int
    let title: String
    let publishedAt: String?
    let durationSeconds: Double?
    let hasFile: Bool
    let monitored: Bool
    let positionSeconds: Double
    let played: Bool

    var id: Int { itemId }

    /// 0-100 of a started, unfinished episode.
    var percent: Double? {
        guard hasFile, !played, positionSeconds > 0, let d = durationSeconds, d > 0 else { return nil }
        return min(100, positionSeconds / d * 100)
    }

    /// An episode nobody started, published within the last week.
    func isNew(now: Date = Date()) -> Bool {
        guard !played, positionSeconds == 0, let raw = publishedAt, let date = SpokenTimeline.date(raw) else { return false }
        return now.timeIntervalSince(date) <= 7 * 86_400
    }
}
