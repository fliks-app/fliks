import Foundation

/// The span of time the guide shows, filling the screen's width.
struct GuideWindow: Equatable {
    static let length: TimeInterval = 3 * 3600
    static let step: TimeInterval = 5400

    var start: Date
    var end: Date { start.addingTimeInterval(Self.length) }

    /// Aligned on the half hour before `date`.
    static func at(_ date: Date) -> GuideWindow {
        GuideWindow(start: Date(timeIntervalSince1970: (date.timeIntervalSince1970 / 1800).rounded(.down) * 1800))
    }

    func shifted(_ seconds: TimeInterval) -> GuideWindow { GuideWindow(start: start.addingTimeInterval(seconds)) }

    /// Where a half-hour ruler puts its marks.
    var marks: [Date] { stride(from: 0, to: Self.length, by: 1800).map { start.addingTimeInterval($0) } }
}

/// One cell of a guide row, clipped to the window; without a programme it is a hole in the guide.
struct GuideCell: Identifiable, Equatable {
    let program: LiveProgram?
    let start: Date
    let end: Date
    var id: TimeInterval { start.timeIntervalSince1970 }

    /// The row of `programs` over `window`, with no hole and no overlap.
    static func row(_ programs: [LiveProgram], in window: GuideWindow) -> [GuideCell] {
        var cells: [GuideCell] = []
        var cursor = window.start
        func fill(to date: Date) {
            if date > cursor { cells.append(GuideCell(program: nil, start: cursor, end: date)) }
        }
        for program in programs.sorted(by: { $0.startsAt < $1.startsAt }) {
            let start = max(program.startsAt, cursor)
            let end = min(program.endsAt, window.end)
            guard end > start else { continue }
            // A hole under a minute is a guide's rounding: the programme takes it.
            if start.timeIntervalSince(cursor) >= 60 {
                fill(to: start)
                cells.append(GuideCell(program: program, start: start, end: end))
            } else {
                cells.append(GuideCell(program: program, start: cursor, end: end))
            }
            cursor = end
        }
        fill(to: window.end)
        return cells
    }
}

/// The guide's channels and programmes, fetched over a span wider than the window so a shift is instant.
@MainActor @Observable
final class GuideModel {
    typealias Fetch = (_ from: Date, _ to: Date, _ page: Int, _ group: String?, _ favoritesOnly: Bool) async throws -> GuidePage

    private static let before: TimeInterval = 3 * 3600
    private static let after: TimeInterval = 12 * 3600

    private(set) var window: GuideWindow
    private(set) var channels: [LiveChannel] = []
    private(set) var programs: [Int: [LiveProgram]] = [:]
    private(set) var total = 0
    private(set) var loading = true
    private(set) var failed = false
    var group: String?
    var favoritesOnly = false

    @ObservationIgnored private var span: (from: Date, to: Date) = (.distantPast, .distantPast)
    @ObservationIgnored private var pages = 0
    @ObservationIgnored private var generation = 0
    @ObservationIgnored private var loadingMore = false
    @ObservationIgnored private let fetch: Fetch

    init(window: GuideWindow = .at(Date()), fetch: @escaping Fetch = LiveTvAPI.guide) {
        self.window = window
        self.fetch = fetch
    }

    func cells(_ channel: LiveChannel) -> [GuideCell] { GuideCell.row(programs[channel.id] ?? [], in: window) }

    /// From the first page, for a new filter or span.
    func reload() async {
        generation += 1
        let mine = generation
        loading = true
        failed = false
        loadingMore = false
        span = (window.start - Self.before, window.start + Self.after)
        let wanted = max(1, pages)
        var rows: [LiveChannel] = []
        var found: [Int: [LiveProgram]] = [:]
        var count = 0
        do {
            for page in 1...wanted {
                let reply = try await fetch(span.from, span.to, page, group, favoritesOnly)
                guard mine == generation else { return }
                rows += reply.channels
                for channel in reply.channels { found[channel.id] = reply.programs(of: channel) }
                count = reply.total
                pages = page
                if rows.count >= count { break }
            }
            channels = rows
            programs = found
            total = count
        } catch {
            guard mine == generation else { return }
            failed = true
        }
        loading = false
    }

    func refilter() async {
        pages = 0
        channels = []
        await reload()
    }

    /// The next page once the row of `channel` is near the end.
    func reached(_ channel: LiveChannel) async {
        guard !loading, !loadingMore, channels.count < total,
              channels.suffix(10).contains(where: { $0.id == channel.id }) else { return }
        loadingMore = true
        let mine = generation
        defer { if mine == generation { loadingMore = false } }
        guard let reply = try? await fetch(span.from, span.to, pages + 1, group, favoritesOnly),
              mine == generation else { return }
        pages += 1
        let known = Set(channels.map(\.id))
        channels += reply.channels.filter { !known.contains($0.id) }
        for channel in reply.channels { programs[channel.id] = reply.programs(of: channel) }
        total = reply.total
    }

    func move(to next: GuideWindow) async {
        window = next
        if next.start < span.from || next.end > span.to { await reload() }
    }
}
