import SwiftUI
import Foundation

/// Lifecycle of a zone's async fetch.
enum ZoneState<T> {
    case loading
    case loaded([T])
    case failed

    var items: [T] {
        if case .loaded(let items) = self { return items }
        return []
    }
}

/// One zone row: title + its data lifecycle — skeleton while loading, the
/// rail once loaded, nothing when loaded-but-empty (mirrors the Angular
/// `@if (x().length)` gate), or a compact retry line on failure.
struct ZoneRow<Item: Identifiable, Card: View>: View {
    let title: String
    var portrait = true
    let state: ZoneState<Item>
    var onRetry: (() -> Void)?
    let card: (Item) -> Card

    init(title: String, portrait: Bool = true, state: ZoneState<Item>, onRetry: (() -> Void)? = nil,
         @ViewBuilder card: @escaping (Item) -> Card) {
        self.title = title
        self.portrait = portrait
        self.state = state
        self.onRetry = onRetry
        self.card = card
    }

    var body: some View {
        switch state {
        case .loading:
            SkeletonRail(title: title, portrait: portrait)
        case .loaded(let items):
            if items.isEmpty {
                ZoneEmpty(title: title)
            } else {
                Rail(title: title, items: items, card: card)
            }
        case .failed:
            VStack(alignment: .leading, spacing: 12) {
                Text(title).font(.title2.bold())
                HStack(spacing: 20) {
                    Text(tr("home.zone_error")).foregroundStyle(.secondary)
                    if let onRetry {
                        Button(tr("common.retry"), action: onRetry).zoneFocusable()
                    }
                }
            }
        }
    }
}

/// A zone with nothing to show: absent from Home, there to be moved while the zones are edited.
private struct ZoneEmpty: View {
    let title: String
    @Environment(\.zonesEditing) private var editing

    var body: some View {
        if editing {
            VStack(alignment: .leading, spacing: 12) {
                Text(title).font(.title2.bold())
                Text(tr("home_settings.zone_empty")).foregroundStyle(.secondary)
            }
            .frame(maxWidth: .infinity, alignment: .leading)
        }
    }
}

extension EnvironmentValues {
    @Entry var zonesEditing = false
}

/// Dispatches one resolved zone to its row implementation.
struct HomeRow: View {
    let section: ResolvedHomeSection
    let librariesState: ZoneState<Library>
    var onRetryLibraries: () -> Void
    var onSelectMedia: (Int) -> Void
    var onSelectEpisode: (_ mediaId: Int, _ episodeId: Int) -> Void
    var onSelectLibrary: (Int) -> Void
    var onSelectPlaylist: (Int) -> Void
    var onOpenQueue: () -> Void
    var onSelectParty: (Int) -> Void
    var onPlay: (_ mediaFileId: Int, _ mediaId: Int, _ episodeId: Int?) -> Void
    /// The carousel's titles leave the recommendations row so the two never repeat.
    var featuredIds: Set<Int> = []

    var body: some View {
        switch section.type {
        case .heroCarousel:
            EmptyView() // drawn full-bleed above the rows by HomeView
        case .watchParties:
            WatchPartiesRow(onSelect: onSelectParty)
        case .libraries:
            LibrariesRow(state: librariesState, onRetry: onRetryLibraries, onSelect: onSelectLibrary)
        case .continueWatching:
            ContinueWatchingRow(onSelect: onSelectMedia, onSelectEpisode: onSelectEpisode)
        case .queue:
            QueueRow(onOpen: onOpenQueue, onPlay: onPlay)
        case .recommendations:
            RecommendationsRow(onSelect: onSelectMedia, excluded: featuredIds)
        case .likes:
            LikesRow(onSelect: onSelectMedia)
        case .recentlyAdded:
            RecentlyAddedRow(title: tr("home.recent_media"), libraryId: nil, onSelect: onSelectMedia)
        case .playlists:
            PlaylistsRow(onSelect: onSelectPlaylist)
        case .comingSoon:
            ComingSoonRow(onSelect: onSelectMedia)
        case .requestsRecent:
            RequestsRecentRow(onSelect: onSelectMedia)
        case .libraryRecent:
            RecentlyAddedRow(
                title: tr("home.recent_media_in", section.libraryName ?? ""),
                libraryId: section.libraryId,
                onSelect: onSelectMedia
            )
        }
    }
}

// MARK: - Watch parties

/// Live and scheduled parties of the viewer, live first (server order), after the "New party" entry. Without
/// any party the Home's closing cards offer to start one instead.
private struct WatchPartiesRow: View {
    var onSelect: (Int) -> Void
    @Environment(PartyService.self) private var service
    private enum Entry: Identifiable {
        case new
        case party(Party)
        var id: Int { if case let .party(p) = self { return p.id } else { return -1 } }
    }

    var body: some View {
        if !service.homeParties.isEmpty {
            rail((service.canCreate ? [Entry.new] : []) + service.homeParties.map(Entry.party))
        } else {
            ZoneEmpty(title: tr("party.rail_title"))
        }
    }

    private func rail(_ entries: [Entry]) -> some View {
        Rail(title: tr("party.rail_title"), items: entries) { entry in
            switch entry {
            case .new:
                VStack(alignment: .leading, spacing: 10) {
                    Button { service.openCreate() } label: {
                        Image(systemName: "plus").font(.system(size: 60, weight: .semibold))
                            .frame(width: 360, height: 202)
                            .background(Color.white.opacity(0.12))
                    }
                    .buttonStyle(.card)
                    .zoneFocusable()
                    Text(tr("party.new_party")).font(.callout.weight(.semibold)).lineLimit(1).frame(width: 360, alignment: .leading)
                }
            case let .party(party):
                MediaCard(imagePath: party.item?.fanartUrl ?? party.item?.posterUrl, title: party.name,
                          subtitle: party.cardSubtitle, portrait: false, backdropPath: party.item?.fanartUrl,
                          cornerLabel: party.status == "live" ? tr("party.live") : nil) {
                    onSelect(party.id)
                }
            }
        }
    }
}

// MARK: - Libraries

private struct LibrariesRow: View {
    let state: ZoneState<Library>
    var onRetry: () -> Void
    var onSelect: (Int) -> Void

    var body: some View {
        ZoneRow(title: tr("home.libraries"), portrait: false, state: state, onRetry: onRetry) { lib in
            LibraryTile(library: lib) { onSelect(lib.id) }
        }
    }
}

struct LibraryTile: View {
    let library: Library
    var onSelect: () -> Void
    @FocusState private var focused: Bool

    private var tint: Color { library.tint }

    var body: some View {
        Button(action: onSelect) {
            HStack(spacing: 14) {
                Image(systemName: library.symbol)
                    .font(.title3)
                    .foregroundStyle(tint)
                // Long names shrink before they truncate — a library called
                // "Les petits" shouldn't read as "Les pe…".
                Text(library.name)
                    .font(.body.weight(.semibold))
                    .lineLimit(1)
                    .minimumScaleFactor(0.7)
            }
            .padding(.horizontal, 22)
            .frame(width: 360, height: 110, alignment: .leading)
            .background(tint.opacity(focused ? 0.42 : 0.16), in: RoundedRectangle(cornerRadius: 16))
            .overlay(RoundedRectangle(cornerRadius: 16)
                .strokeBorder(tint.opacity(focused ? 0.9 : 0.3), lineWidth: 2))
        }
        .buttonStyle(.card)
        .focused($focused)
        .zoneFocusable()
    }
}

// MARK: - Continue watching

private struct ContinueWatchingRow: View {
    var onSelect: (Int) -> Void
    var onSelectEpisode: (_ mediaId: Int, _ episodeId: Int) -> Void
    @Environment(Backdrop.self) private var backdrop
    @Environment(HomeRefresh.self) private var refresh
    @State private var state: ZoneState<ContinueWatchingItem> = .loading

    var body: some View {
        ZoneRow(title: tr("home.continue_watching"), portrait: false, state: state, onRetry: { Task { await load() } }) { item in
            MediaCard(imagePath: item.stillUrl ?? item.fanartUrl ?? item.posterUrl,
                      title: item.mediaTitle, subtitle: item.episodeLabel, portrait: false,
                      progressPercent: item.progressPercent, backdropPath: item.fanartUrl,
                      mediaId: item.mediaId, episodeId: item.episodeId, kind: item.mediaType) {
                // An episode in progress opens on its own page, ready to resume.
                if let episodeId = item.episodeId { onSelectEpisode(item.mediaId, episodeId) } else { onSelect(item.mediaId) }
            }
        }
        .task(id: refresh.tick) { await load() }
    }

    private func load() async {
        await revalidateZone("continue-watching", apply: { next in
            state = next
            backdrop.seed(next.items.first?.fanartUrl)
        }) {
            try await HomeFeed.continueWatching()
        }
    }
}

// MARK: - Queue

/// Absent while the queue is empty; `HomeView` reads it.
private struct QueueRow: View {
    var onOpen: () -> Void
    var onPlay: (_ mediaFileId: Int, _ mediaId: Int, _ episodeId: Int?) -> Void
    @State private var resolving = false
    @State private var onScreen = false

    var body: some View {
        let queue = WatchQueueStore.shared
        if !queue.rows.isEmpty {
            Rail(title: tr("queue.title"), items: queue.rows, onTitle: onOpen) { row in
                MediaCard(imagePath: row.episode?.stillUrl ?? row.media.fanartUrl ?? row.media.posterUrl,
                          title: row.media.title, subtitle: row.episodeCode, portrait: false,
                          progressPercent: row.progressPercent, backdropPath: row.media.fanartUrl,
                          mediaId: row.media.id, episodeId: row.episode?.id, queueRow: row.itemId) {
                    guard !resolving else { return }
                    resolving = true
                    Task {
                        defer { resolving = false }
                        await queue.playFirst([row], while: { onScreen }, onPlay: onPlay)
                    }
                }
            }
            .onAppear { onScreen = true }
            .onDisappear { onScreen = false }
        } else {
            ZoneEmpty(title: tr("queue.title"))
        }
    }
}

// MARK: - Recommendations

private struct RecommendationsRow: View {
    var onSelect: (Int) -> Void
    var excluded: Set<Int>
    @Environment(Backdrop.self) private var backdrop
    @Environment(HomeRefresh.self) private var refresh
    @State private var state: ZoneState<RecommendationItem> = .loading

    var body: some View {
        ZoneRow(title: tr("home.recommendations"), state: shown, onRetry: { Task { await load() } }) { rec in
            MediaCard(imagePath: rec.media.posterUrl, title: rec.media.title,
                      subtitle: rec.media.year.map(String.init), backdropPath: rec.media.fanartUrl,
                      mediaId: rec.media.id, kind: rec.media.type, missing: !rec.media.available) {
                onSelect(rec.media.id)
            }
        }
        .task(id: refresh.tick) { await load() }
    }

    private var shown: ZoneState<RecommendationItem> {
        guard case let .loaded(items) = state else { return state }
        return .loaded(items.filter { !excluded.contains($0.media.id) })
    }

    private func load() async {
        await revalidateZone("recommendations", apply: { next in
            state = next
            backdrop.seed(next.items.first?.media.fanartUrl)
        }) {
            // The server default is 15: the carousel's 4 on top keep the row's length.
            let items: [RecommendationItem] = try await APIClient.shared.list("/api/playback/recommendations",
                                                                               query: ["limit": "19"])
            return items.filter { $0.media.type.isPlayable && $0.media.type != .book }
        }
    }
}

// MARK: - Likes

private struct LikesRow: View {
    var onSelect: (Int) -> Void
    @Environment(Backdrop.self) private var backdrop
    @Environment(HomeRefresh.self) private var refresh
    @State private var state: ZoneState<LikedItem> = .loading

    var body: some View {
        ZoneRow(title: tr("home.likes"), portrait: false, state: state, onRetry: { Task { await load() } }) { item in
            MediaCard(imagePath: item.stillUrl ?? item.fanartUrl ?? item.posterUrl,
                      title: item.title, subtitle: item.label, portrait: false, backdropPath: item.fanartUrl,
                      mediaId: item.mediaId, episodeId: item.episodeId, kind: item.mediaType) {
                onSelect(item.mediaId)
            }
        }
        .task(id: refresh.tick) { await load() }
    }

    private func load() async {
        await revalidateZone("likes", apply: { next in
            state = next
            backdrop.seed(next.items.first?.fanartUrl)
        }) {
            try await APIClient.shared.list("/api/likes")
        }
    }
}

// MARK: - Recently added (shared by the built-in row and per-library rows)

private struct RecentlyAddedRow: View {
    let title: String
    let libraryId: Int?
    var onSelect: (Int) -> Void
    @Environment(Backdrop.self) private var backdrop
    @Environment(HomeSettingsStore.self) private var homeSettings
    @Environment(HomeRefresh.self) private var refresh
    @State private var state: ZoneState<Media> = .loading

    var body: some View {
        ZoneRow(title: title, state: state, onRetry: { Task { await load() } }) { m in
            MediaCard(imagePath: m.posterUrl, title: m.title, subtitle: m.year.map(String.init),
                      backdropPath: m.fanartUrl, mediaId: m.id, kind: m.type, missing: m.isMissing) {
                onSelect(m.id)
            }
        }
        .task(id: "\(refresh.tick)|\(homeSettings.settings.recentlyAddedMode.rawValue)") { await load() }
    }

    private func load() async {
        let mode = homeSettings.settings.recentlyAddedMode
        await revalidateZone("recently-added:\(libraryId ?? 0):\(mode.rawValue)", apply: { next in
            state = next
            backdrop.seed(next.items.first?.fanartUrl)
        }) {
            try await HomeFeed.recentlyAdded(libraryId: libraryId, mode: mode)
        }
    }
}

// MARK: - Playlists

private struct PlaylistsRow: View {
    var onSelect: (Int) -> Void
    @Environment(HomeRefresh.self) private var refresh
    @State private var state: ZoneState<Playlist> = .loading

    var body: some View {
        ZoneRow(title: tr("home.playlists"), state: state, onRetry: { Task { await load() } }) { p in
            // ponytail: the first poster stands in for Angular's 4-up mosaic
            // card; swap in a real mosaic if a single poster reads as too thin.
            MediaCard(imagePath: p.posters.first, title: p.name, subtitle: String(p.itemCount)) {
                onSelect(p.id)
            }
        }
        .task(id: refresh.tick) { await load() }
    }

    private func load() async {
        await revalidateZone("playlists", apply: { state = $0 }) {
            let items: [Playlist] = try await APIClient.shared.list("/api/playlists")
            return Array(items.filter { $0.queue == nil }.sorted { $0.updatedAt > $1.updatedAt }.prefix(20))
        }
    }
}

// MARK: - Coming soon

private struct ComingSoonRow: View {
    var onSelect: (Int) -> Void
    @Environment(HomeRefresh.self) private var refresh
    @State private var state: ZoneState<CalendarEntry> = .loading

    var body: some View {
        ZoneRow(title: tr("home.coming_soon"), state: state, onRetry: { Task { await load() } }) { entry in
            MediaCard(imagePath: entry.posterUrl, title: entry.title, subtitle: AppDate.short(entry.date)) {
                onSelect(entry.mediaId)
            }
        }
        .task(id: refresh.tick) { await load() }
    }

    private func load() async {
        let df = DateFormatter()
        df.dateFormat = "yyyy-MM-dd"
        df.timeZone = TimeZone(identifier: "UTC")
        let today = Date()
        let start = Calendar.current.date(byAdding: .day, value: -3, to: today) ?? today
        let end = Calendar.current.date(byAdding: .day, value: 30, to: today) ?? today
        await revalidateZone("coming-soon", apply: { state = $0 }) {
            let entries: [CalendarEntry] = try await APIClient.shared.list(
                "/api/media/calendar",
                query: ["start": df.string(from: start), "end": df.string(from: end), "monitoredOnly": "true"]
            )
            let upcoming = entries
                .filter { !($0.hasFile ?? false) && ["digital", "airing", "release"].contains($0.event) }
                .sorted { $0.date < $1.date }
            var seen = Set<Int>()
            return upcoming.filter { seen.insert($0.mediaId).inserted }
        }
    }
}

// MARK: - Recent requests (permission-gated by HomeSettingsStore.resolve)

private struct RequestsRecentRow: View {
    var onSelect: (Int) -> Void
    @Environment(HomeRefresh.self) private var refresh
    @State private var state: ZoneState<RequestSummary> = .loading

    var body: some View {
        ZoneRow(title: tr("home.requests_recent"), state: state, onRetry: { Task { await load() } }) { req in
            if let mediaId = req.mediaId {
                MediaCard(imagePath: req.posterUrl ?? req.fanartUrl, title: req.title, subtitle: Self.statusLabel(req.status)) {
                    onSelect(mediaId)
                }
            } else {
                CastCard(imagePath: req.posterUrl ?? req.fanartUrl, name: req.title, character: Self.statusLabel(req.status))
            }
        }
        .task(id: refresh.tick) { await load() }
    }

    /// The web's translated status, the raw one for a status this build does not know.
    private static func statusLabel(_ status: String) -> String {
        let key = "requests.status.\(status)"
        let label = tr(key)
        return label == key ? status : label
    }

    private func load() async {
        await revalidateZone("requests-recent", apply: { state = $0 }) {
            let page: Paginated<RequestSummary> = try await APIClient.shared.get("/api/requests", query: ["limit": "12"])
            return page.data
        }
    }
}
