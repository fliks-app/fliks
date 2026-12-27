import Foundation
import os

/// One row of the account's queue, as the next-item rule reads it.
struct WatchQueueEntry: Hashable {
    let itemId: Int
    let mediaId: Int
    let episodeId: Int?

    func isTitle(_ mediaId: Int, _ episodeId: Int?) -> Bool {
        self.mediaId == mediaId && self.episodeId == episodeId
    }
}

/// The account's video queue, a system playlist: the one reader and writer of it on the Apple TV.
@MainActor
@Observable final class WatchQueueStore {
    static let shared = WatchQueueStore()
    nonisolated static let since = "7.9.0"

    private(set) var playlistId: Int?
    private(set) var rows: [PlaylistItem] = []

    /// Ids of the last list read: an event naming another one may be a new queue (first add, or after a clear).
    @ObservationIgnored private var known = Set<Int>()
    @ObservationIgnored private var generation = 0

    private init() {}

    var offered: Bool { ServerVersion.shared.supports(Self.since) }

    var entries: [WatchQueueEntry] {
        rows.map { WatchQueueEntry(itemId: $0.itemId, mediaId: $0.media.id, episodeId: $0.episode?.id) }
    }

    func refresh() async {
        guard AuthService.shared.currentUser != nil else { return }
        // Also when the version known is an older server's: nothing else asks again after a server switch.
        if !offered { await ServerVersion.shared.refresh() }
        guard offered else { return }
        generation += 1
        let asked = generation
        do {
            let all: [Playlist] = try await APIClient.shared.list("/api/playlists")
            let queue = all.first { $0.queue != nil }
            var items: [PlaylistItem] = []
            if let queue { items = try await APIClient.shared.list("/api/playlists/\(queue.id)/items") }
            guard asked == generation else { return }
            known = Set(all.map(\.id))
            playlistId = queue?.id
            rows = items
        } catch {
            Log.api.error("queue refresh failed: \(String(describing: error), privacy: .public)")
        }
    }

    /// A server event: `playlist.changed` for the queue, or for a list not read yet.
    func handle(_ data: Data) {
        guard let id = PlaylistChanged.playlistId(in: data), id == playlistId || !known.contains(id) else { return }
        Task { await refresh() }
    }

    func add(mediaId: Int, episodeId: Int?) async {
        struct Create: Encodable { let name: String; let queue: String }
        struct Created: Decodable { let id: Int }
        struct Body: Encodable { let mediaId: Int?; let episodeId: Int? }
        struct Added: Decodable { let added: Int }
        var message: String
        do {
            var id = playlistId
            if id == nil {
                let created: Created = try await APIClient.shared.post(
                    "/api/playlists", body: Create(name: tr("queue.title"), queue: "video"))
                id = created.id
            }
            let reply: Added = try await APIClient.shared.post(
                "/api/playlists/\(id ?? 0)/items",
                body: Body(mediaId: episodeId == nil ? mediaId : nil, episodeId: episodeId))
            message = tr(reply.added > 0 ? "queue.added" : "queue.already")
        } catch APIError.badStatus(_, "errors.media_already_in_playlist"?) {
            message = tr("queue.already")
        } catch APIError.badStatus(_, let key?) where key.hasPrefix("errors.") {
            message = tr(key)
        } catch {
            message = tr("common.error")
        }
        NotificationToastService.shared.show(message)
        await refresh()
    }

    func remove(itemId: Int) async {
        guard let playlistId else { return }
        // Gone at once: the next-item rule must not offer a row being removed.
        rows.removeAll { $0.itemId == itemId }
        try? await APIClient.shared.delete("/api/playlists/\(playlistId)/items/\(itemId)")
        await refresh()
    }

    /// The next add recreates it.
    func clear() async {
        guard let playlistId else { return }
        try? await APIClient.shared.delete("/api/playlists/\(playlistId)")
        await refresh()
    }

    /// The file a queued title plays, nil without one or once deleted. Throws when the server could not say.
    func fileId(mediaId: Int, episodeId: Int?) async throws -> Int? {
        try await Self.askingTwice {
            let media: Media = try await APIClient.shared.get("/api/media/\(mediaId)")
            return media.fileId(episodeId: episodeId)
        }
    }

    /// A 404 is an answer; one other failure must not break the chain at the end of a title.
    static func askingTwice(_ ask: () async throws -> Int?) async throws -> Int? {
        do {
            return try await ask()
        } catch APIError.badStatus(404, _) {
            return nil
        } catch {
            do {
                return try await ask()
            } catch APIError.badStatus(404, _) {
                return nil
            }
        }
    }

    /// The account is gone.
    func reset() {
        generation += 1
        known = []
        playlistId = nil
        rows = []
    }
}
