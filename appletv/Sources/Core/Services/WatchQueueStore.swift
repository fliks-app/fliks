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
    /// The last list the server gave, which a refused change goes back to.
    private var read: [PlaylistItem] = []

    /// Ids of the last list read: an event naming another one may be a new queue (first add, or after a clear).
    @ObservationIgnored private var known = Set<Int>()
    @ObservationIgnored private var generation = 0
    @ObservationIgnored private var writing = 0

    /// Not private: the tests build their own.
    init() {}

    var offered: Bool { ServerVersion.shared.supports(Self.since) }

    var entries: [WatchQueueEntry] { rows.map(\.entry) }

    /// Empty on the server too, not only while a removal is on its way.
    var isEmpty: Bool { rows.isEmpty && read.isEmpty }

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
            adopt(items, of: queue?.id)
        } catch {
            Log.api.error("queue refresh failed: \(String(describing: error), privacy: .public)")
        }
    }

    /// Takes a list just read from the server, unless a write is on its way: it may predate it.
    func adopt(_ items: [PlaylistItem], of queueId: Int?) {
        guard writing == 0 else { return }
        playlistId = queueId
        read = items
        rows = items
    }

    /// A server event: `playlist.changed` for the queue, or for a list not read yet.
    func handle(_ data: Data) {
        guard let id = PlaylistChanged.playlistId(in: data), id == playlistId || !known.contains(id) else { return }
        Task { await refresh() }
    }

    /// A title, an episode or a whole season.
    func add(mediaId: Int? = nil, episodeId: Int? = nil, seasonId: Int? = nil) async {
        struct Create: Encodable { let name: String; let queue: String }
        struct Created: Decodable { let id: Int }
        struct Body: Encodable { let mediaId: Int?; let episodeId: Int?; let seasonId: Int? }
        struct Added: Decodable { let added: Int; let playable: Int? }
        await write {
            var message: String
            do {
                let reply: Added = try await Self.posting(to: playlistId, open: {
                    let created: Created = try await APIClient.shared.post(
                        "/api/playlists", body: Create(name: tr("queue.title"), queue: "video"))
                    return created.id
                }, post: { id in
                    try await APIClient.shared.post(
                        "/api/playlists/\(id)/items",
                        body: Body(mediaId: episodeId == nil ? mediaId : nil, episodeId: episodeId, seasonId: seasonId))
                })
                message = tr(reply.added > 0 ? "queue.added" : reply.playable == 0 ? "queue.nothing" : "queue.already")
            } catch APIError.badStatus(_, "errors.media_already_in_playlist"?) {
                message = tr("queue.already")
            } catch {
                message = Self.message(for: error)
            }
            NotificationToastService.shared.show(message)
        }
    }

    /// Posts to the queue, opened first when there is none or when it was cleared elsewhere (404).
    static func posting<T>(to id: Int?, open: () async throws -> Int, post: (Int) async throws -> T) async throws -> T {
        if let id {
            do { return try await post(id) } catch APIError.badStatus(404, _) {}
        }
        let opened = try await open()
        return try await post(opened)
    }

    /// No list is taken while a write is on its way; the last one to end reads what they all left.
    private func write(_ change: () async -> Void) async {
        writing += 1
        await change()
        writing -= 1
        await refresh()
    }

    private static func message(for error: Error) -> String {
        if case let APIError.badStatus(_, key?) = error, key.hasPrefix("errors.") { return tr(key) }
        return tr("common.error")
    }

    /// Moves a row one step among the rows `shown`. A refused (stale) order shows the server's again.
    func move(itemId: Int, by delta: Int, shown: [Int],
              send: (Int, [Int]) async throws -> Void = WatchQueueStore.sendOrder) async {
        guard let playlistId,
              let order = Self.moved(rows.map(\.itemId), itemId, by: delta, among: shown) else { return }
        let byId = Dictionary(rows.map { ($0.itemId, $0) }, uniquingKeysWith: { first, _ in first })
        rows = order.compactMap { byId[$0] }
        await write {
            do {
                try await send(playlistId, order)
            } catch {
                refused(error, on: playlistId)
            }
        }
    }

    nonisolated static func sendOrder(_ queueId: Int, _ order: [Int]) async throws {
        struct Order: Encodable { let itemIds: [Int] }
        try await APIClient.shared.put("/api/playlists/\(queueId)/items/order", body: Order(itemIds: order))
    }

    /// Nothing to say once the account or the queue has changed.
    private func refused(_ error: Error, on queueId: Int) {
        guard queueId == playlistId else { return }
        rows = read
        NotificationToastService.shared.show(Self.message(for: error))
    }

    /// The whole order with `id` swapped with its neighbour in `shown`; a row not shown keeps its place.
    nonisolated static func moved(_ all: [Int], _ id: Int, by delta: Int, among shown: [Int]) -> [Int]? {
        guard let from = shown.firstIndex(of: id), shown.indices.contains(from + delta),
              let a = all.firstIndex(of: id), let b = all.firstIndex(of: shown[from + delta]) else { return nil }
        var order = all
        order.swapAt(a, b)
        return order
    }

    func remove(itemId: Int) async {
        guard let playlistId else { return }
        // Gone at once: the next-item rule must not offer a row being removed.
        rows.removeAll { $0.itemId == itemId }
        await write {
            do {
                try await APIClient.shared.delete("/api/playlists/\(playlistId)/items/\(itemId)")
            } catch APIError.badStatus(404, _) {
                // Already gone, as wanted.
            } catch {
                refused(error, on: playlistId)
            }
        }
    }

    /// The next add recreates it.
    func clear() async {
        guard let playlistId else { return }
        await write {
            do {
                try await APIClient.shared.delete("/api/playlists/\(playlistId)")
            } catch APIError.badStatus(404, _) {
                // Already gone, as wanted.
            } catch {
                refused(error, on: playlistId)
            }
        }
    }

    /// Plays the first of `candidates` that has a file, unless the page that asked is gone.
    func playFirst(_ candidates: [PlaylistItem], while onScreen: () -> Bool,
                   onPlay: (_ mediaFileId: Int, _ mediaId: Int, _ episodeId: Int?) -> Void) async {
        for item in candidates {
            let found: Int?
            do {
                found = try await fileId(mediaId: item.media.id, episodeId: item.episode?.id)
            } catch {
                // The server cannot be asked: the rows after would fail the same way.
                if onScreen() { NotificationToastService.shared.show(tr("player.next_unavailable")) }
                return
            }
            // The viewer may have left meanwhile.
            guard onScreen() else { return }
            if let found { return onPlay(found, item.media.id, item.episode?.id) }
            NotificationToastService.shared.show(tr("player.next_unavailable"))
        }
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
        read = []
        rows = []
    }
}
