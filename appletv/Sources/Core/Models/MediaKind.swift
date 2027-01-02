import Foundation

/// Wire `mediaType`; mirrors `MediaKind` in the server and `KIND_REGISTRY` in the client.
enum MediaKind: Hashable, Codable {
    case movie, series, book, comic, album, podcast
    /// A kind this build doesn't know yet; keeps the raw value.
    case unknown(String)

    /// The kinds this build renders, sent as `X-Fliks-Kinds`: the server omits any other kind.
    static let known: [MediaKind] = [.movie, .series, .book, .comic, .album, .podcast]

    /// Kinds offered by the type filters.
    static let filterable: [MediaKind] = [.movie, .series, .album, .book, .podcast]

    var rawValue: String {
        switch self {
        case .movie: "movie"
        case .series: "series"
        case .book: "book"
        case .comic: "comic"
        case .album: "album"
        case .podcast: "podcast"
        case .unknown(let raw): raw
        }
    }

    init(rawValue: String) {
        switch rawValue {
        case "movie": self = .movie
        case "series": self = .series
        case "book": self = .book
        case "comic": self = .comic
        case "album": self = .album
        case "podcast": self = .podcast
        default: self = .unknown(rawValue)
        }
    }

    init(from decoder: Decoder) throws {
        self.init(rawValue: try decoder.singleValueContainer().decode(String.self))
    }

    func encode(to encoder: Encoder) throws {
        var c = encoder.singleValueContainer()
        try c.encode(rawValue)
    }

    /// The app can play it (a book by its audio); comics and future kinds need a reader it doesn't have.
    var isPlayable: Bool {
        switch self {
        case .movie, .series, .album, .book, .podcast: true
        case .comic, .unknown: false
        }
    }

    /// Audiobooks and podcasts: long items the music player resumes.
    var isSpoken: Bool { self == .book || self == .podcast }

    /// Its titles go to the video queue.
    var isQueueable: Bool { self == .movie || self == .series }

    /// The kind is made of seasons and episodes.
    var hasChildren: Bool {
        switch self {
        case .series: true
        case .movie, .book, .comic, .album, .podcast, .unknown: false
        }
    }

    /// i18n key of the badge the web client shows on a hero; none for a kind it has no badge for.
    var requestLabelKey: String? {
        switch self {
        case .movie: "requests.type_movie"
        case .series: "requests.type_series"
        case .book: "kinds.book"
        case .comic: "kinds.comic"
        case .album: "kinds.album"
        case .podcast: "kinds.podcast"
        case .unknown: nil
        }
    }

    /// i18n key of the type-filter label.
    var labelKey: String {
        switch self {
        case .movie: "library.type.movie"
        case .series: "library.type.series"
        case .book: "library.type.book"
        case .comic: "library.type.comic"
        case .album: "library.type.album"
        case .podcast: "search.scope_podcast"
        case .unknown: "library.type.all"
        }
    }
}
