import Foundation

/// A `notification` SSE event, already rendered in the connection's language by the server.
struct ServerNotification: Decodable, Equatable {
    let id: String
    let title: String
    let body: String
    let image: String?
    let tag: String?
    let ttl: Double?
}

/// The foreground event stream (toasts, stream reloads, the queue) and the one toast it shows. No `device` is sent, so the
/// connection is never a remote target; a notification with the same `tag` replaces the shown one.
@MainActor @Observable
final class NotificationToastService {
    static let shared = NotificationToastService()
    static let seconds = 6.0

    private(set) var current: ServerNotification?
    @ObservationIgnored private let stream = ServerEventStream()
    @ObservationIgnored private var dismiss: Task<Void, Never>?
    @ObservationIgnored private var seen = Set<String>()
    @ObservationIgnored private var seenOrder: [String] = []
    private static let seenLimit = 100

    /// The player of the session a `stream.reload` names reopens it; set while a player is up.
    @ObservationIgnored var onStreamReload: ((String) -> Void)?

    init() {
        stream.onStreamReload = { [weak self] sid in self?.onStreamReload?(sid) }
        stream.onEvent = { [weak self] data in
            if let event = Self.decode(data) { self?.show(event) }
            else {
                WatchQueueStore.shared.handle(data)
                LiveTvStore.shared.handle(data)
            }
        }
        // Events sent while the stream was down are lost: read again.
        stream.onConnectionChange = { connected in
            if connected { Task { await WatchQueueStore.shared.refresh() } }
        }
    }

    func start() { stream.start(deviceId: nil) }

    func stop() {
        stream.stop()
        dismiss?.cancel()
        current = nil
    }

    nonisolated static func decode(_ data: Data) -> ServerNotification? {
        struct Head: Decodable { let type: String }
        guard let head = try? JSONDecoder().decode(Head.self, from: data), head.type == "notification" else { return nil }
        return try? JSONDecoder().decode(ServerNotification.self, from: data)
    }

    /// A line from the app itself.
    func show(_ text: String) {
        show(ServerNotification(id: UUID().uuidString, title: text, body: "", image: nil, tag: nil, ttl: nil))
    }

    func show(_ event: ServerNotification) {
        guard seen.insert(event.id).inserted else { return }
        seenOrder.append(event.id)
        if seenOrder.count > Self.seenLimit { seen.remove(seenOrder.removeFirst()) }
        current = event
        dismiss?.cancel()
        dismiss = Task { [weak self] in
            try? await Task.sleep(for: .seconds(Self.seconds))
            if !Task.isCancelled { self?.current = nil }
        }
    }
}
