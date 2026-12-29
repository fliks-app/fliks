import SwiftUI

/// GET /api/playlists/:id + /api/playlists/:id/items -> ContentGrid, in
/// playlist (position) order. "Play all" and item taps resolve the target
/// file the same way `MediaDetailView` does — the item payload's `media`
/// carries no `files`, so a fresh GET /api/media/:id backs the lookup.
/// The account's queue opens here too, as a list to reorder, trim or clear.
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
    @State private var confirmClear = false
    private let queue = WatchQueueStore.shared
    private var isQueue: Bool { playlist?.queue != nil }
    /// The queue page follows the store: a change from another device shows at once.
    private var rows: [PlaylistItem] { isQueue ? queue.rows : items }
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
        .confirmationDialog(tr("queue.clear"), isPresented: $confirmClear, titleVisibility: .visible) {
            Button(tr("queue.clear"), role: .destructive) { Task { await queue.clear() } }
            Button(tr("common.cancel"), role: .cancel) {}
        }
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
                if rows.isEmpty {
                    Text(tr("playlists.detail_empty")).foregroundStyle(.secondary)
                } else if isQueue {
                    WatchQueueList { row in Task { await play([row]) } }
                } else {
                    ContentGrid(title: nil, items: rows) { item in
                        if let track = item.track {
                            AlbumTile(imagePath: track.posterUrl, title: track.title,
                                      subtitle: track.artists.joined(separator: ", ")) { playTrack(item) }
                        } else {
                        MediaCard(imagePath: itemImage(item), title: itemTitle(item),
                                  progressPercent: item.progressPercent,
                                  mediaId: item.media.id, episodeId: item.episode?.id, kind: item.media.type,
                                  pushesBackdrop: false) {
                            Task { await play([item]) }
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
            Text(playlist?.displayName ?? "").font(.title.bold())
            if playlist?.rules != nil {
                Label(tr("playlists.smart_readonly_hint"), systemImage: "wand.and.stars")
                    .font(.callout).foregroundStyle(.secondary).lineLimit(1)
            }
            if !rows.isEmpty {
                Button(action: { Task { await playAll() } }) {
                    Label(tr("common.play"), systemImage: "play.fill")
                }
                .buttonStyle(.borderedProminent)
                .disabled(resolving)

                if party.canCreate {
                    Button {
                        // A cleared queue comes back under another id.
                        party.openCreate(PartyCreateTarget(name: playlist?.displayName ?? "",
                                                           playlistId: isQueue ? queue.playlistId ?? playlistId : playlistId))
                    } label: {
                        Label(tr("party.watch_together"), systemImage: "person.2.fill")
                    }
                    .buttonStyle(.bordered)
                }
                if isQueue {
                    Button(role: .destructive) { confirmClear = true } label: {
                        Label(tr("queue.clear"), systemImage: "trash")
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
            if p.queue != nil { await queue.refresh() }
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
        guard let first = rows.first else { return }
        if first.track != nil { return playTrack(first) }
        // The queue plays from its head, watched or not, past the rows without a file.
        await play(isQueue ? rows : [rows.first(where: { !$0.watched }) ?? first])
    }

    /// The playlist's tracks as a queue, started at `item`.
    private func playTrack(_ item: PlaylistItem) {
        let entries = items.compactMap(\.track)
        guard let start = item.track.flatMap({ t in entries.firstIndex { $0.itemId == t.itemId } }) else { return }
        MusicPlayer.shared.play(entries.map(QueueTrack.init(entry:)), from: start)
    }

    /// Resolve the file id via a fresh GET /media/:id (the item payload has no
    /// `files`) and hand off to the player, exactly like MediaDetailView.
    private func play(_ candidates: [PlaylistItem]) async {
        guard !resolving else { return }
        resolving = true
        defer { resolving = false }
        for item in candidates {
            let found: Int?
            do {
                found = try await queue.fileId(mediaId: item.media.id, episodeId: item.episode?.id)
            } catch {
                // The server cannot be asked: the rows after would fail the same way.
                if onScreen { NotificationToastService.shared.show(tr("player.next_unavailable")) }
                return
            }
            // The viewer may have opened another page meanwhile.
            guard onScreen else { return }
            if let fileId = found {
                return onPlay(fileId, item.media.id, item.episode?.id, nil)
            }
            NotificationToastService.shared.show(tr("player.next_unavailable"))
        }
    }
}
