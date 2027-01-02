import Foundation

/// What `playback-info` of an item answers, as far as the player reads it.
struct SpokenInfo {
    struct Part: Decodable {
        let playUrl: String?
        let offsetS: Double?
        let durationS: Double?
    }
}

/// One item's timeline: the streams that make it (one per file when direct played) and its chapters.
struct SpokenTimeline: Equatable {
    struct Stream: Equatable {
        let path: String
        let offset: Double
    }

    let streams: [Stream]
    let duration: Double
    let chapters: [Chapter]
    /// Where the server says listening resumes.
    let startAt: Double

    init(playMethod: String, playUrl: String, parts: [SpokenInfo.Part], durationSeconds: Double?,
         chapters: [Chapter], startAtSeconds: Double?) {
        let files = parts.filter { $0.playUrl != nil }
        if playMethod == "DirectPlay", !files.isEmpty {
            streams = files.map { Stream(path: $0.playUrl!, offset: $0.offsetS ?? 0) }
        } else {
            streams = [Stream(path: playUrl, offset: 0)]
        }
        duration = durationSeconds ?? parts.reduce(0) { $0 + ($1.durationS ?? 0) }
        // One chapter per file when the files carry none.
        if chapters.isEmpty, parts.count > 1 {
            self.chapters = parts.map { p in
                Chapter(startSeconds: p.offsetS ?? 0, endSeconds: (p.offsetS ?? 0) + (p.durationS ?? 0), title: nil)
            }
        } else {
            self.chapters = chapters
        }
        startAt = startAtSeconds ?? 0
    }

    /// The stream holding `position`: a boundary belongs to the one that starts there.
    func stream(at position: Double) -> Int {
        streams.lastIndex { $0.offset <= position } ?? 0
    }

    func offset(_ stream: Int) -> Double { streams.indices.contains(stream) ? streams[stream].offset : 0 }

    /// What a file that ran to its end reports: the item's end on the last one, nothing before it.
    func endPosition(stream: Int) -> Double? { stream == streams.count - 1 ? duration : nil }

    func chapterIndex(at position: Double) -> Int? {
        chapters.lastIndex { $0.startSeconds <= position }
    }

    /// The start of the current chapter, or of the one before within its first 3 s.
    func previousChapterStart(at position: Double) -> Double {
        guard let i = chapterIndex(at: position) else { return 0 }
        return position - chapters[i].startSeconds > 3 || i == 0 ? chapters[i].startSeconds : chapters[i - 1].startSeconds
    }

    /// Nil on the last chapter.
    func nextChapterStart(at position: Double) -> Double? {
        let next = (chapterIndex(at: position) ?? -1) + 1
        return chapters.indices.contains(next) ? chapters[next].startSeconds : nil
    }

    static func date(_ raw: String) -> Date? {
        let f = ISO8601DateFormatter()
        f.formatOptions = [.withInternetDateTime, .withFractionalSeconds]
        return f.date(from: raw) ?? ISO8601DateFormatter().date(from: raw)
    }
}

enum SleepTimer: Equatable {
    case minutes(Int)
    /// The end of the chapter that was playing when it was set.
    case chapter(end: Double)
}

/// Speed and jump lengths, the web player's choices and defaults.
enum SpokenPrefs {
    static let speeds: [Double] = [0.5, 0.75, 1, 1.25, 1.5, 1.75, 2, 2.5, 3]
    static let skips = [10, 15, 30, 45, 60]
    static let sleepMinutes = [5, 10, 15, 30, 45, 60]

    static var speed: Double {
        get { stored("spoken.speed", in: speeds) ?? 1 }
        set { UserDefaults.standard.set(newValue, forKey: "spoken.speed") }
    }
    static var skipBack: Int {
        get { stored("spoken.skipBack", in: skips) ?? 15 }
        set { UserDefaults.standard.set(newValue, forKey: "spoken.skipBack") }
    }
    static var skipForward: Int {
        get { stored("spoken.skipForward", in: skips) ?? 30 }
        set { UserDefaults.standard.set(newValue, forKey: "spoken.skipForward") }
    }

    private static func stored<T: Equatable>(_ key: String, in allowed: [T]) -> T? {
        (UserDefaults.standard.object(forKey: key) as? T).flatMap { allowed.contains($0) ? $0 : nil }
    }
}
