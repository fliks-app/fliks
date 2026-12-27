import SwiftUI

/// Full page for one episode: still, S/E label, air date + runtime, synopsis,
/// play/resume, the rest of its season, then the series' other seasons, collection and cast.
struct EpisodeDetailView: View {
    let mediaId: Int
    let episodeId: Int
    var onPlay: (_ mediaFileId: Int, _ episodeId: Int?, _ startAt: Double?) -> Void
    var onSelectEpisode: (_ episodeId: Int) -> Void
    var onSelectMedia: (_ mediaId: Int) -> Void

    private enum LoadState {
        case loading
        case loaded(Media)
        case failed
    }

    @State private var state: LoadState = .loading
    @State private var resumeInfo: MediaResumeInfo?
    @State private var cast: [MediaCastEntry] = []
    @State private var collection: MediaCollection?
    @FocusState private var playFocused: Bool
    @Environment(Backdrop.self) private var backdrop
    @Environment(WatchedStore.self) private var watched
    @Environment(PlaylistPicker.self) private var playlistPicker
    @Environment(PartyService.self) private var party

    private var isWatched: Bool { watched.isWatched(mediaId: mediaId, episodeId: episodeId) }

    var body: some View {
        Group {
            switch state {
            case .loading:
                ProgressView()
                    .controlSize(.large)
                    .frame(maxWidth: .infinity, maxHeight: .infinity)
            case .failed:
                VStack(spacing: 20) {
                    Text(tr("media_detail.load_error")).font(.title3)
                    Button(tr("common.retry")) { Task { await load() } }
                }
                .frame(maxWidth: .infinity, maxHeight: .infinity)
            case .loaded(let media):
                if let season = season(of: media), let episode = episode(in: season) {
                    content(media: media, season: season, episode: episode)
                } else {
                    Text(tr("media_detail.not_found"))
                        .font(.title3)
                        .frame(maxWidth: .infinity, maxHeight: .infinity)
                }
            }
        }
        .task(id: episodeId) { await load() }
    }

    @ViewBuilder
    private func content(media: Media, season: Season, episode: Episode) -> some View {
        ScrollView {
            VStack(alignment: .leading, spacing: 40) {
                header(media: media, season: season, episode: episode)

                let others = season.episodes
                    .filter { $0.id != episode.id }
                    .sorted { $0.episodeNumber < $1.episodeNumber }
                if !others.isEmpty {
                    Rail(title: MediaDetailView.seasonLabel(season), items: others) { ep in
                        MediaCard(imagePath: ep.stillUrl, title: ep.cardTitle,
                                  subtitle: ep.cardSubtitle, portrait: false,
                                  mediaId: mediaId, episodeId: ep.id,
                                  missing: !ep.hasFile, cornerLabel: ep.numberLabel) {
                            onSelectEpisode(ep.id)
                        }
                    }
                }

                otherSeasonsRail(media: media, current: season)
                if let collection {
                    RelatedRail(title: trp("media_detail.part_of", ["name": collection.name]),
                                items: collection.others(than: mediaId), onSelect: onSelectMedia)
                }
                CastRail(cast: cast)
            }
            .padding(.horizontal, 60)
            .padding(.vertical, 48)
        }
        .onAppear { backdrop.url = episode.stillUrl ?? media.fanartUrl ?? media.posterUrl }
    }

    /// A season opens on its first episode, as on the web.
    @ViewBuilder
    private func otherSeasonsRail(media: Media, current: Season) -> some View {
        let seasons = (media.seasons ?? [])
            .filter { $0.id != current.id && !$0.episodes.isEmpty }
            .sorted { $0.seasonNumber < $1.seasonNumber }
        if !seasons.isEmpty {
            Rail(title: trp("media_detail.other_seasons_of", ["title": media.title]), items: seasons) { season in
                MediaCard(imagePath: season.posterUrl ?? media.posterUrl, title: MediaDetailView.seasonLabel(season),
                          subtitle: "\(season.episodes.count) \(tr("media_detail.episodes"))") {
                    if let first = season.episodes.min(by: { $0.episodeNumber < $1.episodeNumber }) {
                        onSelectEpisode(first.id)
                    }
                }
            }
        }
    }

    @ViewBuilder
    private func header(media: Media, season: Season, episode: Episode) -> some View {
        HStack(alignment: .top, spacing: 44) {
            CachedAsyncImage(url: ImageURL.build(episode.stillUrl, size: .medium)) {
                Color.white.opacity(0.08)
            }
            .frame(width: 620, height: 349)
            .clipShape(RoundedRectangle(cornerRadius: 16))

            VStack(alignment: .leading, spacing: 18) {
                Text(media.title)
                    .font(.title3)
                    .foregroundStyle(.secondary)

                Text(Self.episodeLabel(season: season, episode: episode))
                    .font(.system(size: 40, weight: .bold))

                HStack(spacing: 16) {
                    if let aired = AppDate.medium(episode.airDate) { Text(aired) }
                    if let runtime = runtime(media: media, episode: episode), runtime > 0 {
                        Text(tr("media_detail.runtime_minutes", runtime))
                    }
                }
                .font(.callout)
                .foregroundStyle(.secondary)

                if let overview = episode.overview, !overview.isEmpty {
                    Text(overview)
                        .font(.body)
                        .lineLimit(6)
                }

                HStack(spacing: 20) {
                    let fileId = media.fileId(episodeId: episode.id)
                    if let fileId {
                        let resuming = resumePosition(episode: episode) > 0
                        Button(action: { onPlay(fileId, episode.id, nil) }) {
                            Label(resuming ? tr("common.resume") : tr("common.play"),
                                  systemImage: "play.fill")
                        }
                        .buttonStyle(.borderedProminent)
                        .focused($playFocused)
                        .onAppear { playFocused = true }
                        if resuming {
                            Button(action: { onPlay(fileId, episode.id, 0) }) {
                                Label(tr("player.play_from_start"), systemImage: "gobackward")
                            }
                            .buttonStyle(.bordered)
                        }
                    }
                    IconAction(systemImage: isWatched ? "checkmark.circle.fill" : "checkmark.circle",
                               label: isWatched ? tr("media_card.mark_unwatched") : tr("media_card.mark_watched")) {
                        Task { await watched.toggle(mediaId: mediaId, episodeId: episode.id) }
                    }
                    if let fileId, party.canCreate {
                        IconAction(systemImage: "person.2.fill", label: tr("party.watch_together")) {
                            party.openCreate(PartyCreateTarget(name: media.title, mediaId: mediaId, mediaFileId: fileId,
                                                               episodeId: episode.id))
                        }
                    }
                    if fileId != nil { QueueButton(mediaId: mediaId, episodeId: episode.id) }
                    IconAction(systemImage: "text.badge.plus", label: tr("playlists.add_to_playlist_title")) {
                        playlistPicker.open(mediaId: mediaId, episodeId: episode.id)
                    }
                }
                .fixedSize()
                .padding(.top, 8)
            }
            .frame(maxWidth: .infinity, alignment: .leading)
        }
        .focusSection()
    }

    private func season(of media: Media) -> Season? {
        media.seasons?.first { $0.episodes.contains { $0.id == episodeId } }
    }

    private func episode(in season: Season) -> Episode? {
        season.episodes.first { $0.id == episodeId }
    }

    private func resumePosition(episode: Episode) -> Double {
        guard let resumeInfo, resumeInfo.episodeId == episode.id else { return 0 }
        return resumeInfo.positionSeconds
    }

    /// The file duration beats the provider runtime: a multi-episode file
    /// (S07E25-E26) runs longer than what TMDB reports per episode.
    private func runtime(media: Media, episode: Episode) -> Int? {
        if let seconds = media.files?.first(where: { $0.episodeId == episode.id })?
            .streamInfo?.durationSeconds, seconds > 0 {
            return Int((seconds / 60).rounded())
        }
        return episode.runtime
    }

    static func episodeLabel(season: Season, episode: Episode) -> String {
        let number = String(format: "S%02d:E%02d", season.seasonNumber, episode.episodeNumber)
        let range = episode.endEpisodeNumber.flatMap { end in
            end > episode.episodeNumber ? String(format: "-E%02d", end) : nil
        } ?? ""
        guard let title = episode.title, !title.isEmpty else { return number + range }
        return "\(number)\(range) - \(title)"
    }

    private func load() async {
        state = .loading
        resumeInfo = nil
        cast = []
        collection = nil
        do {
            let media: Media = try await APIClient.shared.get("/api/media/\(mediaId)")
            state = .loaded(media)
        } catch {
            state = .failed
            return
        }
        await watched.loadSeries(mediaId)
        async let castTask: [MediaCastEntry] = APIClient.shared.get("/api/media/\(mediaId)/cast")
        async let collectionTask: MediaCollection = APIClient.shared.get("/api/media/\(mediaId)/collection")
        resumeInfo = try? await APIClient.shared.get("/api/playback/media/\(mediaId)")
        cast = (try? await castTask) ?? []
        collection = try? await collectionTask
    }
}
