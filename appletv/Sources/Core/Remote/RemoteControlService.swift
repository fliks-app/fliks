import Foundation
import os
import UIKit

/// Makes this tvOS app a remote-controllable playback target. `APIClient` has
/// no streaming path, so unlike web/desktop (which get commands pushed over
/// SSE) this polls for pending commands every 2s: same cadence as
/// `QuickConnectView`: instead of duplicating reconnect/backoff/token
/// rotation for a second transport.
/// Body of `POST /api/remote/ack`.
struct RemoteAck: Encodable, Equatable {
    let targetId: String
    let cmdId: String
    let refused: String?
}

@MainActor @Observable final class RemoteControlService {
    static let shared = RemoteControlService()

    private let api = APIClient.shared
    /// Read by `PlaybackService` to stamp the heartbeat so a polled target can
    /// be linked to its live session.
    private(set) var targetId: String?

    /// Names this device to the server on playback-info, so its sessions count as one stream.
    var deviceHeaders: [String: String] { targetId.map { ["X-Fliks-Sse-Connection": "polled:\($0)"] } ?? [:] }
    private var pollTask: Task<Void, Never>?
    /// Echoed by every beat as `lastCmdId`, the ack a controller waits on; a `load` is acked by the player it starts.
    @ObservationIgnored private(set) var lastAppliedCmdId: String?
    /// Echoed beside `lastCmdId` when that command was refused: a short code, at most 64 characters.
    @ObservationIgnored private(set) var lastCmdRefused: String?

    /// The answer a beat carries for `cmdId`; a refusal names its reason.
    func settle(_ cmdId: String, refused: String? = nil) {
        lastAppliedCmdId = cmdId
        lastCmdRefused = refused
    }

    /// An audio `load` was applied: the Now Playing screen opens.
    var onOpenMusic: (() -> Void)?
    /// Wired by `RootView` to push a fresh player route: the app's existing
    /// "start playing this" entry point: for a `load` command.
    var onLoadRequested: ((_ mediaFileId: Int, _ mediaId: Int, _ episodeId: Int?, _ startAt: Double?, _ startPaused: Bool,
                           _ tracks: LaunchTracks) -> Void)?
    /// The on-screen player, if any. Every action but `load` needs one.
    weak var activeCoordinator: PlayerCoordinator?

    private var supersededGate = SupersededGate()

    private init() {}

    // MARK: - Poll lifecycle

    func startPolling() {
        guard pollTask == nil else { return }
        pollTask = Task { await pollLoop() }
    }

    func stopPolling() {
        pollTask?.cancel()
        pollTask = nil
    }

    private func pollLoop() async {
        while !Task.isCancelled {
            if targetId == nil { await register() }
            if let targetId { await fetchAndApply(targetId: targetId) }
            try? await Task.sleep(nanoseconds: 2_000_000_000)
        }
    }

    /// The account is gone: its target registration and acked command belong to it.
    func reset() {
        targetId = nil
        lastAppliedCmdId = nil
        lastCmdRefused = nil
    }

    // MARK: - Registration

    private func register() async {
        struct Body: Encodable { let deviceId: String; let name: String; let formFactor: String }
        do {
            let res: RemoteRegisterResponse = try await api.post(
                "/api/remote/register",
                body: Body(deviceId: DeviceId.current, name: DeviceName.current, formFactor: "tv")
            )
            targetId = res.targetId
        } catch {
            // Transient (network, server restart) or the route isn't live yet -
            // the next poll tick retries registration.
            Log.remote.error("registration failed, not controllable yet: \(String(describing: error), privacy: .public)")
        }
    }

    // MARK: - Commands

    private func fetchAndApply(targetId: String) async {
        let path = "/api/remote/commands?targetId=\(targetId.addingPercentEncoding(withAllowedCharacters: .urlQueryAllowed) ?? targetId)"
        // The server hands out live commands only: what is left is an answer read long after a suspension.
        let asked = ContinuousClock.now
        do {
            let entries: [RemoteQueueEntry] = try await api.get(path)
            for entry in entries {
                switch entry {
                case .command(let cmd) where asked.duration(to: .now) > Self.commandLife:
                    Log.remote.notice("dropping late command \(cmd.cmdId, privacy: .public) (\(cmd.action, privacy: .public))")
                case .command(let cmd): await apply(cmd)
                case .superseded(let sid, _):
                    await sessionSuperseded(sessionId: sid)
                case .other: break
                }
            }
        } catch APIError.badStatus(404, _) {
            // The registry has forgotten this target (backend restart) - only a
            // fresh register() can make us controllable again.
            Log.remote.notice("target \(targetId, privacy: .public) unknown to server (404), re-registering")
            self.targetId = nil
        } catch {
            Log.remote.error("command poll failed, will retry: \(String(describing: error), privacy: .public)")
        }
    }

    /// Another device claimed the account session: the player closes, silently. The server skips the superseded session's saves.
    @MainActor
    func sessionSuperseded(sessionId: String) {
        if MusicPlayer.shared.holds(sessionId: sessionId) { return MusicPlayer.shared.stop() }
        guard let coordinator = activeCoordinator,
              supersededGate.accept(sessionId, current: coordinator.playback.sessionId) else { return }
        coordinator.onStopRequested?()
    }

    /// A command this target cannot apply while no player beats is answered at once: a beat needs a session.
    func refuse(_ cmd: RemoteCommand, _ reason: String) {
        Log.remote.notice("refusing \(cmd.cmdId, privacy: .public): \(reason, privacy: .public)")
        settle(cmd.cmdId, refused: reason)
        guard let targetId else { return }
        Task { try? await api.post("/api/remote/ack", body: RemoteAck(targetId: targetId, cmdId: cmd.cmdId, refused: reason)) }
    }

    private static let commandLife: Duration = .seconds(10)
    private static let audioKinds: Set<String> = ["album", "book", "podcast"]

    /// Audio `load`s start in the music player.
    @MainActor
    private func loadAudio(_ cmd: RemoteCommand, kind: String) {
        if kind != "album" { return loadSpoken(cmd) }
        guard let mediaId = cmd.mediaId else {
            refuse(cmd, "unsupported_load")
            return
        }
        Task { @MainActor in
            do {
                let all = try await MusicAPI.albumPage(mediaId).queue
                let wanted = cmd.queueItemIds ?? cmd.itemId.map { [$0] } ?? all.map(\.itemId)
                let (tracks, start) = try await Self.queueTracks(wanted, at: cmd.queueIndex ?? 0, known: all)
                settle(cmd.cmdId)
                onOpenMusic?()
                MusicPlayer.shared.resume(tracks, from: start, shuffle: cmd.shuffle ?? false,
                                          repeatMode: cmd.repeatMode.flatMap(RepeatMode.init(rawValue:)) ?? .off,
                                          position: cmd.positionSeconds ?? 0, autoplay: !(cmd.paused ?? false))
            } catch {
                Log.remote.error("audio load failed: \(String(describing: error), privacy: .public)")
                refuse(cmd, "load_failed")
            }
        }
    }

    @MainActor
    private func loadSpoken(_ cmd: RemoteCommand) {
        guard let mediaId = cmd.mediaId, let itemId = cmd.itemId else { return refuse(cmd, "unsupported_load") }
        Task { @MainActor in
            guard let media = try? await SpokenLoader.media(mediaId),
                  let track = SpokenLoader.track(media, itemId: itemId) else { return refuse(cmd, "load_failed") }
            settle(cmd.cmdId)
            onOpenMusic?()
            MusicPlayer.shared.playSpoken(track, startAt: cmd.positionSeconds, autoplay: !(cmd.paused ?? false))
        }
    }

    /// The tracks of `ids` in order, `at` mapped onto them: `known` ones as they are (their album gain
    /// included), the others fetched by id, an unreadable one left out.
    private static func queueTracks(_ ids: [Int], at index: Int, known: [QueueTrack]) async throws -> ([QueueTrack], Int) {
        let missing = Array(Set(ids).subtracting(known.map(\.itemId)))
        let fetched = try await MusicAPI.tracks(ids: missing).map(QueueTrack.init(row:))
        var pool: [Int: QueueTrack] = [:]
        for t in known + fetched where pool[t.itemId] == nil { pool[t.itemId] = t }
        var tracks: [QueueTrack] = []
        var start = 0
        for (i, id) in ids.enumerated() {
            if i == index { start = tracks.count }
            if let t = pool[id] { tracks.append(t) }
        }
        return (tracks, min(start, max(tracks.count - 1, 0)))
    }

    /// `PlayerCoordinator` is `@MainActor`-isolated (it drives `AVPlayer` and
    /// SwiftUI state directly), so applying a command has to hop there too.
    @MainActor
    private func apply(_ cmd: RemoteCommand) {
        if cmd.action == "load" {
            if let kind = cmd.kind, Self.audioKinds.contains(kind) {
                loadAudio(cmd, kind: kind)
                return
            }
            guard let mediaFileId = cmd.mediaFileId, let mediaId = cmd.mediaId else {
                refuse(cmd, "bad_args")
                return
            }
            onLoadRequested?(mediaFileId, mediaId, cmd.episodeId, cmd.positionSeconds, cmd.paused ?? false,
                             cmd.launchTracks)
            // The replaced player beats a last time before the new command counts as answered.
            activeCoordinator?.teardown()
            settle(cmd.cmdId)
            return
        }
        guard let coordinator = activeCoordinator else {
            if MusicPlayer.shared.current != nil { return applyMusic(cmd) }
            refuse(cmd, "no_player")
            return
        }
        coordinator.applyRemoteCommand(cmd)
    }

    /// The commands the music player supports; the others (volume, tracks, quality) are the video player's.
    @MainActor
    private func applyMusic(_ cmd: RemoteCommand) {
        let player = MusicPlayer.shared
        settle(cmd.cmdId)
        switch cmd.action {
        case "play": player.perform(.play)
        case "pause": player.perform(.pause)
        case "playpause": player.togglePlayPause()
        case "stop": player.stop()
        case "seek": if let p = cmd.positionSeconds { player.perform(.seek(p)) }
        case "next": player.perform(.next)
        case "prev": player.previousTrack()
        case "queue":
            guard let ids = cmd.queueItemIds, let index = cmd.queueIndex else { return player.acknowledge() }
            if ids == player.queue.tracks.map(\.itemId) { return player.skip(to: index) }
            Task { @MainActor in
                if let q = try? await Self.queueTracks(ids, at: index, known: player.queue.tracks) {
                    player.replaceQueue(q.0, from: q.1, shuffle: cmd.shuffle ?? player.shuffled)
                } else {
                    player.acknowledge()
                }
            }
        case "enqueue":
            guard let ids = cmd.itemIds, let at = cmd.enqueueAt else { return player.acknowledge() }
            Task { @MainActor in
                let tracks = (try? await Self.queueTracks(ids, at: 0, known: []).0) ?? []
                if at == "next" { player.addNext(tracks) } else { player.addLast(tracks) }
                player.acknowledge()
            }
        case "shuffle": player.setShuffle(cmd.shuffle ?? !player.shuffled); player.acknowledge()
        case "repeat":
            player.setRepeat(cmd.repeatMode.flatMap(RepeatMode.init(rawValue:)) ?? player.repeatMode.next)
            player.acknowledge()
        default:
            Log.remote.notice("the music player ignores \(cmd.action, privacy: .public) (\(cmd.cmdId, privacy: .public))")
            player.acknowledge()
        }
    }
}
