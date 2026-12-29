import SwiftUI

/// GET /api/playlists/:id + /api/playlists/:id/items -> ContentGrid, in
/// playlist (position) order. "Play all" and item taps resolve the target
/// file the same way `MediaDetailView` does — the item payload's `media`
/// carries no `files`, so a fresh GET /api/media/:id backs the lookup.
struct PlaylistDetailView: View {
    let playlistId: Int
    var onPlay: (_ mediaFileId: Int, _ mediaId: Int, _ episodeId: Int?, _ startAt: Double?) -> Void

    private enum LoadState {
        case loading
        case loaded
        case failed
    }

    @State private var state: LoadState = .loading
    @State private var playlist: Playlist?
    @State private var items: [PlaylistItem] = []
    @State private var resolving = false
    @State private var onScreen = false
    @Environment(Backdrop.self) private var backdrop
    @Environment(PartyService.self) private var party

    var body: some View {
        ScrollView {
            content
                .padding(.horizontal, 60)
                .padding(.vertical, 48)
        }
        .task { await load() }
        .onAppear { onScreen = true }
        .onDisappear { onScreen = false }
    }

    @ViewBuilder
    private var content: some View {
        switch state {
        case .loading:
            ProgressView()
                .controlSize(.large)
                .frame(maxWidth: .infinity, maxHeight: .infinity)
        case .failed:
            VStack(spacing: 16) {
                Text(tr("playlists.load_error"))
                Button(tr("common.retry")) { Task { await load() } }
            }
            .frame(maxWidth: .infinity, maxHeight: .infinity)
        case .loaded:
            VStack(alignment: .leading, spacing: 32) {
                header
                if items.isEmpty {
                    Text(tr("playlists.detail_empty")).foregroundStyle(.secondary)
                } else {
                    ContentGrid(title: nil, items: items) { item in
                        if let track = item.track {
                            AlbumTile(imagePath: track.posterUrl, title: track.title,
                                      subtitle: track.artists.joined(separator: ", ")) { playTrack(item) }
                        } else {
                        MediaCard(imagePath: itemImage(item), title: itemTitle(item),
                                  progressPercent: item.progressPercent,
                                  mediaId: item.media.id, episodeId: item.episode?.id, kind: item.media.type,
                                  pushesBackdrop: false) {
                            Task { await play(item) }
                        }
                        }
                    }
                }
            }
        }
    }

    @ViewBuilder
    private var header: some View {
        HStack(spacing: 24) {
            Text(playlist?.name ?? "").font(.title.bold())
            if playlist?.rules != nil {
                Label(tr("playlists.smart_readonly_hint"), systemImage: "wand.and.stars")
                    .font(.callout).foregroundStyle(.secondary).lineLimit(1)
            }
            if !items.isEmpty {
                Button(action: { Task { await playAll() } }) {
                    Label(tr("common.play"), systemImage: "play.fill")
                }
                .buttonStyle(.borderedProminent)
                .disabled(resolving)

                if party.canCreate {
                    Button {
                        party.openCreate(PartyCreateTarget(name: playlist?.name ?? "", playlistId: playlistId))
                    } label: {
                        Label(tr("party.watch_together"), systemImage: "person.2.fill")
                    }
                    .buttonStyle(.bordered)
                }
            }
        }
        .focusSection()
    }

    private func itemTitle(_ item: PlaylistItem) -> String {
        item.episodeCode.map { "\(item.media.title) · \($0)" } ?? item.media.title
    }

    private func itemImage(_ item: PlaylistItem) -> String? {
        item.episode?.stillUrl ?? item.media.posterUrl
    }

    private func load() async {
        state = .loading
        async let playlistTask: Playlist = APIClient.shared.get("/api/playlists/\(playlistId)")
        async let itemsTask: [PlaylistItem] = APIClient.shared.get("/api/playlists/\(playlistId)/items")
        do {
            let (p, i) = try await (playlistTask, itemsTask)
            playlist = p
            items = i
            state = .loaded
            backdrop.seed(i.first?.media.fanartUrl)
        } catch {
            state = .failed
        }
    }

    /// Play the first unwatched item, else the first — playlist (position) order.
    // ponytail: launches only the starting item — PlayerView (P5) has no
    // cross-media queue to auto-advance into the next playlist item yet.
    // Add a queue (mirroring the web PlaybackQueueService) if that's needed.
    private func playAll() async {
        guard let first = items.first else { return }
        if first.track != nil { return playTrack(first) }
        await play(items.first(where: { !$0.watched }) ?? first)
    }

    /// The playlist's tracks as a queue, started at `item`.
    private func playTrack(_ item: PlaylistItem) {
        let entries = items.compactMap(\.track)
        guard let start = item.track.flatMap({ t in entries.firstIndex { $0.itemId == t.itemId } }) else { return }
        MusicPlayer.shared.play(entries.map(QueueTrack.init(entry:)), from: start)
    }

    /// Resolve the file id via a fresh GET /media/:id (the item payload has no
    /// `files`) and hand off to the player, exactly like MediaDetailView.
    private func play(_ item: PlaylistItem) async {
        guard !resolving else { return }
        resolving = true
        defer { resolving = false }
        let found = try? await WatchQueueStore.shared.fileId(mediaId: item.media.id, episodeId: item.episode?.id)
        // The viewer may have opened another page meanwhile.
        guard onScreen else { return }
        guard let fileId = found else { return NotificationToastService.shared.show(tr("player.next_unavailable")) }
        onPlay(fileId, item.media.id, item.episode?.id, nil)
    }
}
