import SwiftUI

/// A podcast: its episodes, newest first. A tap plays one from where the account stopped.
struct PodcastView: View {
    let mediaId: Int
    var onPlaying: () -> Void

    @State private var media: SpokenMedia?
    @State private var failed = false
    @Environment(Backdrop.self) private var backdrop

    private let player = MusicPlayer.shared

    var body: some View {
        Group {
            if let media, let podcast = media.podcast {
                content(media, podcast)
            } else if failed {
                SpokenFailure { await load() }
            } else {
                ProgressView().controlSize(.large).frame(maxWidth: .infinity, maxHeight: .infinity)
            }
        }
        // Runs again on the way back from the player: progress is read anew.
        .task { await load() }
    }

    private func content(_ media: SpokenMedia, _ podcast: PodcastDetail) -> some View {
        let latest = podcast.episodes.first(where: \.hasFile)
        return ScrollView {
            VStack(alignment: .leading, spacing: 36) {
                SpokenHeader(cover: media.posterUrl, title: media.title, facts: facts(podcast), overview: media.overview) {
                    Button { if let latest { play(media, latest) } } label: {
                        Label(tr("podcast.latest"), systemImage: "play.fill")
                    }
                    .buttonStyle(.borderedProminent)
                    .disabled(latest == nil)
                }
                VStack(alignment: .leading, spacing: 10) {
                    Text(tr("podcast.episodes")).font(.title3.bold())
                    if podcast.episodes.isEmpty { Text(tr("podcast.no_episodes")).foregroundStyle(.secondary) }
                    LazyVStack(spacing: 10) {
                        ForEach(podcast.episodes) { e in
                            // An episode with no file stays focusable, or the list could not scroll past it.
                            TrackLine(number: e.played ? "✓" : nil, title: e.title, subtitle: subtitle(e),
                                      duration: time(e), playing: player.current?.itemId == e.itemId,
                                      progress: e.percent) { play(media, e) }
                                .opacity(!e.hasFile ? 0.45 : e.played ? 0.7 : 1)
                        }
                    }
                }
                .focusSection()
            }
            .padding(.horizontal, 60)
            .padding(.vertical, 48)
        }
        .onAppear { backdrop.url = media.fanartUrl ?? media.posterUrl }
    }

    private func facts(_ p: PodcastDetail) -> [String] {
        let count = trp(p.episodeCount == 1 ? "podcast.episode_count_one" : "podcast.episode_count_other",
                        ["count": String(p.episodeCount)])
        let updated = AppDate.medium(p.refreshedAt).map { trp("podcast.updated", ["date": $0]) }
        return [p.author, count, updated].compactMap { $0 }
    }

    private func subtitle(_ e: PodcastEpisode) -> String {
        let state = e.hasFile ? nil : tr(e.monitored ? "podcast.waiting" : "podcast.not_downloaded")
        return [e.isNew() ? tr("podcast.new") : nil, AppDate.medium(e.publishedAt), state]
            .compactMap { $0 }.joined(separator: " · ")
    }

    /// Time left of a started episode, else its length.
    private func time(_ e: PodcastEpisode) -> String {
        guard let d = e.durationSeconds else { return "" }
        guard e.percent != nil else { return MusicFormat.duration(d) }
        return MusicFormat.duration(max(0, d - e.positionSeconds)) + " " + tr("media_info.remaining")
    }

    private func play(_ media: SpokenMedia, _ e: PodcastEpisode) {
        guard let track = SpokenLoader.track(media, itemId: e.itemId) else { return }
        player.playSpoken(track)
        onPlaying()
    }

    private func load() async {
        failed = false
        if let fresh = try? await SpokenLoader.media(mediaId) { media = fresh } else { failed = media == nil }
    }
}
