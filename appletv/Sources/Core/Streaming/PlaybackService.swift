import AVFoundation
import Foundation

/// One playback session: playback-info -> play URL, ~10s heartbeat (+ instant
/// heartbeat on every play/pause transition), teardown, and lost-session /
/// stall-watchdog recovery. Mirrors client/src/app/features/player/player.ts.
/// Doesn't hold an AVPlayer — PlayerView's coordinator feeds live playhead
/// state via `tick`/`notifyStateChange` and reacts to `onReload`.
/// Where playback begins: `nil` lets the server resume, a value (0 included) overrides it.
func resolveStart(_ intent: Double?, server: Double?) -> Double { intent ?? server ?? 0 }

/// A playhead frozen with data ahead is a wedged player. With none, a server that answers is still working:
/// wait past the engine's 60 s segment wait, as the web's `SERVER_WAIT_TIMEOUT_MS`.
private let wedgedAfter: TimeInterval = 15
func stallTimeout(bufferAhead: Double?) -> TimeInterval { (bufferAhead ?? 0) > 5 ? wedgedAfter : 75 }

@MainActor @Observable final class PlaybackService {
    private let api = APIClient.shared

    private(set) var info: PlaybackInfoResponse?
    /// True while a lost-session / stall reload is in flight.
    private(set) var recovering = false
    /// Position in the source's audio list of the track the session plays: the one
    /// requested at start, then whatever the viewer switched to. Nil when unknown.
    private(set) var audioStreamIndex: Int?
    /// The subtitle the viewer wants: the settings' choice at start, then AVKit's menu.
    private(set) var subtitlePick: SubtitlePick?
    /// The burn-in the live session was negotiated with; a different `subtitlePick` renegotiates.
    private(set) var negotiatedBurnIn: Int?
    /// The item's subtitle rows, replaced by a fresh read when a burn-in is refused.
    private(set) var subtitleRows: [SubtitleFileRow] = []
    /// Set once a text track was picked: later picks (Off included) keep asking for the HLS group.
    private var wantsHlsSubtitles = false
    /// Active rung: the persisted pick at start, then whatever the backend reports for the session.
    private(set) var qualityId = "auto"

    private(set) var mediaFileId = 0
    private var mediaId = 0
    private var episodeId: Int?
    private(set) var sessionId: String?
    /// Set while the session is a live TV channel: it is minted, beaten and released on the live TV routes.
    private(set) var liveChannelId: Int?
    var isLive: Bool { liveChannelId != nil }
    /// A re-open of a live channel was refused: terminal.
    var onLiveRefused: ((String) -> Void)?
    private var liveOpening: Task<URL, Error>?
    private var destroyed = false
    /// Bumped by `start` and `stop`: a request that answers under an older one belongs to a playback that is gone.
    private var generation = 0
    /// One per viewing: survives the sid changes of recover() and quality switches.
    private var playbackId = UUID().uuidString

    private var lastHeartbeatAt = Date.distantPast
    private var lastProgressPos: Double = 0
    private var lastProgressAt = Date()
    /// The freeze the server was already asked about.
    private var askedFor: Date?
    private var recoverAttempts = 0
    // ponytail: no "sustained playback clears the counter" tracking (player.ts's
    // recoverConfirmPending) — a reload that keeps re-stalling just burns through
    // the cap faster. Add if flaky rebuffering trips the cap too eagerly.
    private let maxRecoverAttempts = 3
    /// Playback sustained this long after a recovery makes it clean: a later blip gets fresh attempts.
    private let recoverConfirmSeconds: TimeInterval = 5
    private var recoveredAt: Date?
    private var recoveringGuard = false
    private var failed = false

    /// The item being played, read for the heartbeat's `qoe` block. Set by the coordinator on every (re)load.
    weak var qoeItem: AVPlayerItem?
    private var stallCount = 0
    private var stallMs = 0
    private var recoveryReloads = 0
    private var pendingEvents: [QoeEvent] = []

    struct QoeEvent: Encodable {
        let type: String
        let at: Int
        let position: Double?
        var durationMs: Int?
        var bufferAheadS: Double?
        var bandwidthBps: Double?
        var variantBitrate: Double?
        var message: String?
        var reason: String?

        /// Nil fields go out as explicit null, like the iOS plugin.
        func encode(to encoder: Encoder) throws {
            var c = encoder.container(keyedBy: QoeKey.self)
            try c.encode(type, forKey: QoeKey("type"))
            try c.encode(at, forKey: QoeKey("at"))
            try c.encode(position, forKey: QoeKey("position"))
            try c.encode(durationMs, forKey: QoeKey("durationMs"))
            try c.encode(bufferAheadS, forKey: QoeKey("bufferAheadS"))
            try c.encode(bandwidthBps, forKey: QoeKey("bandwidthBps"))
            try c.encode(variantBitrate, forKey: QoeKey("variantBitrate"))
            try c.encode(message, forKey: QoeKey("message"))
            try c.encode(reason, forKey: QoeKey("reason"))
        }
    }

    struct QoeKey: CodingKey {
        let stringValue: String
        var intValue: Int? { nil }
        init(_ s: String) { stringValue = s }
        init?(stringValue: String) { self.stringValue = stringValue }
        init?(intValue: Int) { nil }
    }

    /// Fired with a fresh play URL after a lost-session / stall recovery mints
    /// a new sid — the caller reloads the AVPlayerItem at `position`.
    var onReload: ((URL, Double) -> Void)?
    /// Recovery exhausted `maxRecoverAttempts` — terminal, caller shows an error.
    var onFatalError: (() -> Void)?
    /// The data plane answered 403 `above_caps` / `transcode_at_capacity`: terminal, retrying cannot help.
    var onLimitRefused: ((String) -> Void)?
    /// A recovery is starting: returns when its wait began, or nil to start it at the frozen playhead.
    var onRecoveryStart: (@MainActor (_ reason: String) -> Date?)?
    /// The player's level and the viewer's mute, reported so a controller's slider keeps what it set.
    var audioLevel: (@MainActor () -> (volume: Double, muted: Bool))?
    /// Whether something follows: a controller's Next button reads it.
    var hasNext: (@MainActor () -> Bool)?

    // MARK: - Start / stop

    /// `streamInfo` is the source file's own track list: the viewer's audio preferences pick
    /// the master playlist's DEFAULT rendition, and with `subtitleRows` the subtitle to show.
    func start(
        mediaFileId: Int, mediaId: Int, episodeId: Int?, startAt: Double?,
        streamInfo: MediaFileInfo?, subtitleRows: [SubtitleFileRow], launch: LaunchTracks? = nil
    ) async throws -> (url: URL, startAt: Double) {
        self.mediaFileId = mediaFileId
        self.mediaId = mediaId
        self.episodeId = episodeId
        liveChannelId = nil
        reset()
        let settings = AppSettingsStore.shared
        qualityId = settings.playerQualityId
        let audio = streamInfo?.audio ?? []
        audioStreamIndex = TrackSelection.audioIndex(
            in: audio, preferredLanguage: settings.preferredAudioLanguage,
            useDefault: settings.useDefaultAudioStream, remembered: settings.rememberedAudio(for: mediaId)
        )
        self.subtitleRows = subtitleRows
        wantsHlsSubtitles = false
        negotiatedBurnIn = nil
        let rows = subtitleRows.filter { $0.mediaFileId == mediaFileId }
        let text = TrackSelection.subtitleTracks(embedded: streamInfo?.subtitles ?? [], external: rows)
        let bitmap = TrackSelection.bitmapSubtitleTracks(rows)
        let handoff = launch.flatMap { $0.subtitleSent ? $0 : nil }
        if let handoff, handoff.subtitleId == nil {
            subtitlePick = nil
        } else if let id = handoff?.subtitleId, let named = TrackSelection.pick(forId: id, text: text, bitmap: bitmap) {
            subtitlePick = named
        } else {
            subtitlePick = TrackSelection.autoSubtitle(
                mode: settings.subtitleMode, preferredLanguage: settings.preferredSubtitleLanguage,
                audioLanguage: audioStreamIndex.flatMap { TrackSelection.canonicalLanguage(audio[$0].language) },
                text: text, bitmap: bitmap, remembered: settings.rememberedSubtitle(for: mediaId)
            )
        }
        let started = try await requestPlaybackInfo(startAt: startAt, generation: generation)
        lastProgressPos = started.startAt
        lastProgressAt = Date()
        return started
    }

    /// Opens a channel, or changes channel: a source capped at one connection needs the old one released first.
    func startLive(channelId: Int) async throws -> URL {
        let previous = isLive ? sessionId : nil
        sessionId = nil
        mediaFileId = 0; mediaId = 0; episodeId = nil; info = nil
        liveChannelId = channelId
        reset()
        let gen = generation
        // One open at a time, so a quick channel flip never holds two tuners.
        let earlier = liveOpening
        let opening = Task {
            _ = await earlier?.result
            if let previous { await LiveTvAPI.release(previous) }
            guard gen == generation else { throw CancellationError() }
            return try await requestLiveSession(generation: gen)
        }
        liveOpening = opening
        let url = try await opening.value
        lastProgressAt = Date()
        return url
    }

    private func reset() {
        generation += 1
        destroyed = false
        failed = false
        recoverAttempts = 0
        recoveringGuard = false
        recovering = false
        playbackId = UUID().uuidString
        stallCount = 0; stallMs = 0; recoveryReloads = 0; pendingEvents = []
    }

    private func requestLiveSession(generation gen: Int) async throws -> URL {
        guard let liveChannelId else { throw CancellationError() }
        let session = try await LiveTvAPI.play(liveChannelId)
        guard gen == generation else {
            await LiveTvAPI.release(session.sessionId)
            throw CancellationError()
        }
        sessionId = session.sessionId
        guard let url = URL(string: ServerStore.shared.resolveUrl(session.url)) else { throw APIError.badURL }
        return url
    }

    private func release(_ sid: String, events: [QoeEvent]) async {
        if isLive { return await LiveTvAPI.release(sid) }
        await postEvents(events, sid: sid)
        try? await api.delete("/api/stream/sessions/\(sid)")
    }

    /// Release the live session server-side. Idempotent — safe even when no
    /// session was ever minted (matches the backend's 204-on-unknown-sid).
    /// `pending` is a final heartbeat the release must follow, so the DELETE cannot overtake it.
    func stop(after pending: Task<Void, Never>? = nil) {
        generation += 1
        destroyed = true
        guard let sid = sessionId else { return }
        sessionId = nil
        let events = takeEvents()
        Task {
            await pending?.value
            await release(sid, events: events)
        }
    }

    // MARK: - Quality

    /// "Auto" + the server's rungs, minus the eco ones when the setting hides them
    /// (web QualityManagerService.buildQualityOptions).
    var qualityOptions: [QualityOption] {
        let auto = QualityOption(id: "auto", label: tr("player.auto"), height: 0, width: nil,
                                 totalBitrateBps: 0, isRemux: false, lowBandwidth: nil)
        let showEco = AppSettingsStore.shared.showEcoQualities
        return [auto] + (info?.qualities ?? []).filter { showEco || $0.lowBandwidth != true }
    }

    /// Re-negotiates at the chosen rung through the recovery path, so position,
    /// audio and subtitle carry over via `onReload`.
    func selectQuality(_ id: String, position: Double) {
        guard !destroyed, !recoveringGuard, id != qualityId else { return }
        qualityId = id
        AppSettingsStore.shared.playerQualityId = id
        recoverAttempts = 0
        Task { await recover(position: position, countAsRecovery: false) }
    }

    /// Records the viewer's pick and renegotiates when its burn-in is not the live session's.
    /// Called on every tick with AVKit's selection, so a pick made during a reload is not lost.
    func selectSubtitle(_ pick: SubtitlePick?, position: Double) {
        let previous = subtitlePick
        subtitlePick = pick
        guard !destroyed, !failed, !recovering,
              TrackSelection.needsRenegotiation(wanted: pick, negotiated: negotiatedBurnIn) else { return }
        if pick?.burnInId != previous?.burnInId { recoverAttempts = 0 }
        Task { await recover(position: position, countAsRecovery: false) }
    }

    private func settleDroppedBurnIn(_ id: Int, generation gen: Int) async {
        let fresh: [SubtitleFileRow]? = try? await api.get("/api/media/\(mediaId)/subtitles")
        guard gen == generation else { return }
        if let fresh { subtitleRows = fresh }
        subtitlePick = TrackSelection.pickAfterDroppedBurnIn(subtitlePick, id: id, fresh: fresh)
    }

    // MARK: - Playback-info + play URL

    private func requestPlaybackInfo(startAt: Double?, generation gen: Int) async throws -> (url: URL, startAt: Double) {
        guard let token = await AuthService.shared.ensureStreamToken(mediaFileId: mediaFileId) else {
            throw APIError.badStatus(401)
        }
        var query: [(String, String)] = [("token", token)]
        if let startAt { query.append(("startAt", String(Int(startAt)))) }
        if let audioStreamIndex { query.append(("audioStreamIndex", String(audioStreamIndex))) }
        if qualityId != "auto" { query.append(("startQuality", qualityId)) }
        let sentBurnIn = subtitlePick?.burnInId
        if let sentBurnIn { query.append(("burnInSubtitleId", String(sentBurnIn))) }
        if case .text? = subtitlePick { wantsHlsSubtitles = true }
        let needsHlsSubtitles = wantsHlsSubtitles && AuthService.shared.hasServerFeature("hlsSubtitleRequest")
        let path = withQuery("/api/stream/\(mediaFileId)/playback-info", query)
        let response: PlaybackInfoResponse = try await api.post(
            path,
            body: DeviceProfileBuilder.build(
                needsHlsSubtitles: needsHlsSubtitles,
                supportsMuxedAudioRendition: AuthService.shared.hasServerFeature("muxedAudioRendition")
            ),
            headers: RemoteControlService.shared.deviceHeaders
        )
        // Stopped or restarted while the server answered: its session is nobody's, so release it.
        guard gen == generation else {
            Task { try? await api.delete("/api/stream/sessions/\(response.sessionId)") }
            throw CancellationError()
        }
        info = response
        sessionId = response.sessionId
        negotiatedBurnIn = response.burnInDropped == nil ? sentBurnIn : nil
        if let dropped = response.burnInDropped { await settleDroppedBurnIn(dropped, generation: gen) }
        if let quality = response.quality { qualityId = quality }
        let resolved = resolveStart(startAt, server: response.startAtSeconds)
        return (try buildStreamUrl(response, token: token, startAt: resolved), resolved)
    }

    /// The play URL is built here, not read off `response.playUrl` — every
    /// Fliks client re-derives it (token + live sid + HLS hints), same as
    /// `StreamingApiService.getHlsUrl`/`getStreamUrl` on the web client.
    private func buildStreamUrl(_ response: PlaybackInfoResponse, token: String, startAt: Double) throws -> URL {
        let path: String
        var items = [("token", token), ("sid", response.sessionId)]
        if response.playMethod == "DirectPlay" {
            path = "/api/stream/\(mediaFileId)"
        } else {
            path = "/api/stream/\(mediaFileId)/master.m3u8"
            items.append(("device", "desktop"))
            if qualityId != "auto", !response.playUrl.contains("remux=1") { items.append(("startQuality", qualityId)) }
            if startAt > 0 { items.append(("startAt", String(Int(startAt)))) }
        }
        guard let url = URL(string: ServerStore.shared.resolveUrl(withQuery(path, items))) else {
            throw APIError.badURL
        }
        return url
    }

    private func withQuery(_ path: String, _ items: [(String, String)]) -> String {
        guard !items.isEmpty, var comps = URLComponents(string: path) else { return path }
        comps.queryItems = (comps.queryItems ?? []) + items.map { URLQueryItem(name: $0.0, value: $0.1) }
        return comps.url?.absoluteString ?? path
    }

    // MARK: - Heartbeat (~10s, driven by the coordinator's periodic time observer)

    /// Called ~1x/sec with the live AVPlayer state. Drives the 10s heartbeat
    /// cadence and the stall watchdog off a single tick.
    func tick(position: Double, duration: Double, paused: Bool,
              audioTrackIndex: Int? = nil, subtitleTrackIndex: Int? = nil, subtitleId: String? = nil) {
        guard !destroyed, !recoveringGuard else { return }
        if let audioTrackIndex { audioStreamIndex = audioTrackIndex }
        if !failed { checkStall(position: position, paused: paused) }
        guard Date().timeIntervalSince(lastHeartbeatAt) >= 10 else { return }
        sendHeartbeat(position: position, duration: duration, paused: paused, audioTrackIndex: audioTrackIndex,
                      subtitleTrackIndex: subtitleTrackIndex, subtitleId: subtitleId)
    }

    /// Force an immediate heartbeat on a play/pause transition (or an applied
    /// remote command) so the backend's LiveSession state doesn't wait for the next 10s tick.
    @discardableResult
    func notifyStateChange(position: Double, duration: Double, paused: Bool,
                           audioTrackIndex: Int? = nil, subtitleTrackIndex: Int? = nil, subtitleId: String? = nil) -> Task<Void, Never>? {
        guard !destroyed else { return nil }
        if let audioTrackIndex { audioStreamIndex = audioTrackIndex }
        return sendHeartbeat(position: position, duration: duration, paused: paused, audioTrackIndex: audioTrackIndex,
                             subtitleTrackIndex: subtitleTrackIndex, subtitleId: subtitleId)
    }

    /// Explicit completion heartbeat before a manual "next episode" skip — the
    /// natural end-of-file path already crosses the backend's completion
    /// threshold via the regular tick.
    @discardableResult
    func markComplete(duration: Double) -> Task<Void, Never>? {
        guard duration > 0 else { return nil }
        return sendHeartbeat(position: duration, duration: duration, paused: true)
    }

    @discardableResult
    private func sendHeartbeat(position: Double, duration: Double, paused: Bool,
                               audioTrackIndex: Int? = nil, subtitleTrackIndex: Int? = nil,
                               subtitleId: String? = nil) -> Task<Void, Never>? {
        guard let sid = sessionId else { return nil }
        lastHeartbeatAt = Date()
        if isLive { return sendLiveHeartbeat(sid: sid, paused: paused) }
        /// Encodes nil as JSON null: synthesized Encodable omits it, which the backend reads as "unchanged".
        struct Nullable: Encodable {
            let value: String?
            func encode(to encoder: Encoder) throws {
                var container = encoder.singleValueContainer()
                try container.encode(value)
            }
        }
        struct Rung: Encodable {
            let id: String
            let label: String
            let lowBandwidth: Bool?
        }
        struct Body: Encodable {
            let positionSeconds: Double
            let durationSeconds: Double
            let mediaFileId: Int
            let episodeId: Int?
            let sessionId: String
            let state: String
            let audioTrackIndex: Int?
            let subtitleTrackIndex: Int?
            let subtitleId: Nullable
            let lastCmdId: String?
            let lastCmdRefused: String?
            let volume: Double?
            let muted: Bool?
            let supportsVolume: Bool
            let hasNext: Bool
            let quality: String
            let qualities: [Rung]
            // Links a polled remote target to this live session; nil until registered.
            let targetId: String?
            let qoe: Qoe
        }
        struct Response: Decodable { let sessionLost: Bool?; let superseded: Bool? }
        let level = audioLevel?()
        let body = Body(
            positionSeconds: position, durationSeconds: duration, mediaFileId: mediaFileId,
            episodeId: episodeId, sessionId: sid, state: paused ? "paused" : "playing",
            audioTrackIndex: audioTrackIndex, subtitleTrackIndex: subtitleTrackIndex,
            subtitleId: Nullable(value: subtitleId), lastCmdId: RemoteControlService.shared.lastAppliedCmdId,
            lastCmdRefused: RemoteControlService.shared.lastCmdRefused,
            volume: level?.volume, muted: level?.muted, supportsVolume: true,
            hasNext: hasNext?() ?? false,
            quality: qualityId,
            qualities: qualityOptions.map { Rung(id: $0.id, label: $0.label, lowBandwidth: $0.lowBandwidth) },
            targetId: RemoteControlService.shared.targetId,
            qoe: qoeSample()
        )
        let events = takeEvents()
        // The media the body is about: another may be playing by the time it is sent.
        let mediaId = self.mediaId
        return Task {
            await postEvents(events, sid: sid)
            guard let res: Response = try? await api.put("/api/playback/media/\(mediaId)/state", body: body) else { return }
            if res.superseded == true { await RemoteControlService.shared.sessionSuperseded(sessionId: sid) }
            // A late answer about a session already left says nothing about the one playing now.
            else if res.sessionLost == true, sid == sessionId { await recover(position: position, reason: "session_lost") }
        }
    }

    /// A live heartbeat carries the QoE sample only; a 404 is a session the server forgot.
    private func sendLiveHeartbeat(sid: String, paused: Bool) -> Task<Void, Never> {
        struct Body: Encodable { let state: String; let qoe: Qoe }
        struct Response: Decodable {}
        let body = Body(state: paused ? "paused" : "playing", qoe: qoeSample())
        return Task {
            do {
                let _: Response = try await api.put("/api/livetv/sessions/\(sid)/state", body: body)
            } catch APIError.badStatus(404, _) {
                if sid == sessionId { await recover(position: 0, reason: "session_lost") }
            } catch {}
        }
    }

    // MARK: - QoE

    struct Qoe: Encodable {
        let playbackId: String
        let cmcd: Bool
        let droppedFrames: Int?
        let decodedFrames: Int?
        let bandwidthBps: Double?
        let bufferAheadS: Double?
        let variantBitrate: Double?
        let width: Int?
        let height: Int?
        let videoCodec: String?
        let decoderName: String?
        let stallCount: Int
        let stallMs: Int
        let recoveryReloads: Int

        func encode(to encoder: Encoder) throws {
            var c = encoder.container(keyedBy: QoeKey.self)
            try c.encode("avplayer", forKey: QoeKey("engine"))
            try c.encode(playbackId, forKey: QoeKey("playbackId"))
            try c.encode(cmcd, forKey: QoeKey("cmcd"))
            try c.encode(droppedFrames, forKey: QoeKey("droppedFrames"))
            try c.encode(decodedFrames, forKey: QoeKey("decodedFrames"))
            try c.encode(bandwidthBps, forKey: QoeKey("bandwidthBps"))
            try c.encode(bufferAheadS, forKey: QoeKey("bufferAheadS"))
            try c.encode(variantBitrate, forKey: QoeKey("variantBitrate"))
            try c.encode(width, forKey: QoeKey("width"))
            try c.encode(height, forKey: QoeKey("height"))
            try c.encode(videoCodec, forKey: QoeKey("videoCodec"))
            try c.encode(decoderName, forKey: QoeKey("decoderName"))
            try c.encode(Bool?.none, forKey: QoeKey("hwDecoder"))
            try c.encode(stallCount, forKey: QoeKey("stallCount"))
            try c.encode(stallMs, forKey: QoeKey("stallMs"))
            try c.encode(recoveryReloads, forKey: QoeKey("recoveryReloads"))
        }
    }

    private var bandwidth: Double? {
        qoeItem?.accessLog()?.events.last.flatMap { $0.observedBitrate > 0 ? $0.observedBitrate : nil }
    }

    /// Rung in play, from the access log.
    var variantBitrate: Double? {
        qoeItem?.accessLog()?.events.last.flatMap { $0.indicatedBitrate > 0 ? $0.indicatedBitrate : nil }
    }

    /// Seconds buffered ahead of the playhead.
    var bufferAhead: Double? {
        guard let item = qoeItem else { return nil }
        let now = item.currentTime()
        return item.loadedTimeRanges.map(\.timeRangeValue).first { $0.containsTime(now) }
            .map { max(CMTimeGetSeconds($0.end) - now.seconds, 0) }
    }

    /// Frame rate and codec of the enabled video track; HLS exposes the live rate only on the item track.
    private func videoTrackInfo() -> (fps: Double?, codec: String?) {
        guard let track = qoeItem?.tracks.first(where: { $0.isEnabled && $0.assetTrack?.mediaType == .video }) else {
            return (nil, nil)
        }
        let live = Double(track.currentVideoFrameRate)
        let nominal = Double(track.assetTrack?.nominalFrameRate ?? 0)
        let fps = live > 0 ? live : (nominal > 0 ? nominal : nil)
        var codec: String?
        if let fd = track.assetTrack?.formatDescriptions.first {
            let code = CMFormatDescriptionGetMediaSubType(fd as! CMFormatDescription)
            let chars = (0..<4).map { UInt8((code >> UInt32(24 - 8 * $0)) & 0xff) }
            codec = String(bytes: chars, encoding: .ascii)
        }
        return (fps, codec)
    }

    private var decodedEstimate = DecodedEstimate()

    private func qoeSample() -> Qoe {
        let events = qoeItem?.accessLog()?.events ?? []
        let size = qoeItem?.presentationSize ?? .zero
        var cmcd = false
        if #available(tvOS 18.0, *) { cmcd = true }
        let video = videoTrackInfo()
        // AVPlayer has no decoded-frame counter: estimated from watched time and frame rate.
        let watched = events.map(\.durationWatched).filter { $0 > 0 }.reduce(0, +)
        return Qoe(
            playbackId: playbackId, cmcd: cmcd,
            droppedFrames: events.isEmpty ? nil : events.map(\.numberOfDroppedVideoFrames).filter { $0 >= 0 }.reduce(0, +),
            decodedFrames: decodedEstimate.update(item: qoeItem, watched: watched, fps: video.fps), bandwidthBps: bandwidth, bufferAheadS: bufferAhead,
            variantBitrate: variantBitrate,
            width: size.width > 0 ? Int(size.width) : nil, height: size.height > 0 ? Int(size.height) : nil,
            videoCodec: video.codec, decoderName: nil,
            stallCount: stallCount, stallMs: stallMs, recoveryReloads: recoveryReloads
        )
    }

    /// A rebuffer that ended where it began (the coordinator drops seeks).
    /// `variantBitrate` and `bufferAheadS` are what the player had when the rebuffer began.
    func recordStall(position: Double, durationMs: Int, variantBitrate: Double?, bufferAheadS: Double?) {
        guard !recovering else { return }
        stallCount += 1
        stallMs += durationMs
        pendingEvents.append(QoeEvent(type: "stall", at: Int(Date().timeIntervalSince1970 * 1000), position: position,
                                      durationMs: durationMs, bufferAheadS: bufferAheadS, bandwidthBps: bandwidth,
                                      variantBitrate: variantBitrate))
    }

    private func recordEvent(_ type: String, position: Double, message: String? = nil, reason: String? = nil, durationMs: Int? = nil) {
        pendingEvents.append(QoeEvent(type: type, at: Int(Date().timeIntervalSince1970 * 1000), position: position,
                                      durationMs: durationMs, bufferAheadS: bufferAhead, bandwidthBps: bandwidth,
                                      message: message, reason: reason))
    }

    private func takeEvents() -> [QoeEvent] {
        defer { pendingEvents = [] }
        return pendingEvents
    }

    private func postEvents(_ events: [QoeEvent], sid: String) async {
        guard !isLive else { return }
        // sentAt lets the server correct this device's clock offset.
        struct Body: Encodable { let playbackId: String; let events: [QoeEvent]; let sentAt: Int }
        guard !events.isEmpty else { return }
        let sentAt = Int(Date().timeIntervalSince1970 * 1000)
        try? await api.post("/api/playback/sessions/\(sid)/events", body: Body(playbackId: playbackId, events: events, sentAt: sentAt))
    }

    private func flushNow() {
        guard let sid = sessionId else { return }
        let events = takeEvents()
        Task { await postEvents(events, sid: sid) }
    }

    // MARK: - Stall watchdog + recovery

    private func checkStall(position: Double, paused: Bool) {
        let moved = abs(position - lastProgressPos)
        if paused || moved > 0.25 {
            if !paused, let at = recoveredAt, Date().timeIntervalSince(at) >= recoverConfirmSeconds {
                recoveredAt = nil
                recoverAttempts = 0
            }
            lastProgressPos = position
            lastProgressAt = Date()
            return
        }
        let frozenFor = Date().timeIntervalSince(lastProgressAt)
        if frozenFor >= stallTimeout(bufferAhead: bufferAhead) {
            recoverStall(position: position)
        } else if frozenFor >= wedgedAfter, askedFor != lastProgressAt {
            recoverIfServerSilent(position: position, frozenSince: lastProgressAt)
        }
    }

    private func recoverStall(position: Double) {
        let frozenSince = lastProgressAt
        lastProgressAt = Date()
        Task { await recover(position: position, reason: "stall", frozenSince: frozenSince) }
    }

    private func recoverIfServerSilent(position: Double, frozenSince: Date) {
        askedFor = frozenSince
        Task {
            guard !(await api.serverAnswers()), lastProgressAt == frozenSince, !destroyed, !failed else { return }
            recoverStall(position: position)
        }
    }

    /// Called when the AVPlayerItem itself reports a hard failure (unsupported
    /// codec, manifest error AVPlayer's own HLS retry gave up on) — routes
    /// through the same one-fresh-sid-then-give-up recovery as a stall.
    func handleItemFailed(position: Double) {
        guard !destroyed, !failed else { return }
        recordEvent("error", position: position, message: qoeItem?.error?.localizedDescription)
        flushNow()
        let refused = qoeItem?.errorLog()?.events.last { $0.errorStatusCode == 403 || $0.errorStatusCode == -12660 || $0.errorComment?.contains("403") == true }?.uri.flatMap(URL.init(string:))
        Task {
            if let refused, let code = await Self.limitRefusal(of: refused) {
                failed = true
                onLimitRefused?(code)
                return
            }
            await recover(position: position)
        }
    }

    /// AVPlayer drops the body of a failed segment: ask the same URL again to read the refusal code.
    private static func limitRefusal(of url: URL) async -> String? {
        var req = URLRequest(url: url)
        req.setValue(FliksClient.value, forHTTPHeaderField: "X-Fliks-Client")
        req.setValue("bytes=0-0", forHTTPHeaderField: "Range")
        guard let (data, response) = try? await URLSession.shared.data(for: req),
              (response as? HTTPURLResponse)?.statusCode == 403 else { return nil }
        return PlaybackCapacity.dataPlaneCode(data)
    }

    /// The carried sid is unknown to the backend (restart/GC) or the playhead
    /// wedged. Mint a fresh LiveSession and hand the caller a URL to reload at
    /// `position`. Retries with backoff, gives up after `maxRecoverAttempts`.
    /// The wait counts as a stall on the new sid, from `frozenSince` when no rebuffer was open
    /// (that one is already counted on the old sid), else from the start of the recovery.
    private func recover(
        position: Double, countAsRecovery: Bool = true, reason: String = "other",
        frozenSince: Date? = nil, waitStart: Date? = nil
    ) async {
        guard !destroyed, !failed, !recoveringGuard else { return }
        if recoverAttempts >= maxRecoverAttempts {
            giveUp(position: position)
            return
        }
        let gen = generation
        let waitStart = waitStart ?? (countAsRecovery ? onRecoveryStart?(reason) : nil) ?? frozenSince ?? Date()
        recoveringGuard = true
        recovering = true
        recoverAttempts += 1
        if let sid = sessionId { await release(sid, events: takeEvents()) }
        guard gen == generation else { return }
        do {
            let url = isLive ? try await requestLiveSession(generation: gen)
                : try await requestPlaybackInfo(startAt: position, generation: gen).url
            lastProgressPos = position
            lastProgressAt = Date()
            recovering = false
            recoveringGuard = false
            recoveredAt = Date()
            // Counters are per session id: the new sid starts from zero.
            stallCount = 0; stallMs = 0; recoveryReloads = 0
            if countAsRecovery {
                let waitMs = Int(Date().timeIntervalSince(waitStart) * 1000)
                recoveryReloads = 1
                if waitMs >= 250 { stallCount = 1; stallMs = waitMs }
                recordEvent("recovery", position: position, reason: reason, durationMs: waitMs)
            }
            onReload?(url, position)
        } catch {
            // A newer playback owns the guard now.
            guard gen == generation else { return }
            recoveringGuard = false
            if case APIError.refused(let code) = error {
                recovering = false
                failed = true
                onLimitRefused?(code)
            } else if case APIError.liveTv = error {
                recovering = false
                failed = true
                onLiveRefused?(LiveTvRefusal.playMessage(error))
            } else if recoverAttempts >= maxRecoverAttempts {
                giveUp(position: position)
            } else {
                let backoffSeconds = 2 * recoverAttempts // 2s, 4s
                try? await Task.sleep(for: .seconds(backoffSeconds))
                guard gen == generation else { return }
                await recover(
                    position: position, countAsRecovery: countAsRecovery, reason: reason,
                    frozenSince: frozenSince, waitStart: waitStart
                )
            }
        }
    }

    /// The server moved or lost the session under its player (`stream.reload`): reopen at `position`.
    func reloadStream(sessionId sid: String, position: Double) {
        guard sid == sessionId else { return }
        Task { await recover(position: position, reason: "stream_reload") }
    }

    /// Terminal: one error for the admin; no later watchdog or item failure reopens a recovery.
    private func giveUp(position: Double) {
        recovering = false
        recordEvent("error", position: position, message: "recovery exhausted")
        flushNow()
        failed = true
        onFatalError?()
    }
}

/// Running decoded-frame estimate: each sample adds the newly watched seconds at the current rate,
/// so a frame-rate change never rescales the history. Restarts with a new AVPlayerItem.
struct DecodedEstimate {
    private var item: ObjectIdentifier?
    private var watched = 0.0
    private var decoded = 0.0

    mutating func update(item new: AVPlayerItem?, watched total: Double, fps: Double?) -> Int? {
        let id = new.map(ObjectIdentifier.init)
        if id != item { self = DecodedEstimate(item: id) }
        decoded += max(total - watched, 0) * (fps ?? 0)
        watched = total
        return decoded > 0 ? Int(decoded.rounded()) : nil
    }
}
