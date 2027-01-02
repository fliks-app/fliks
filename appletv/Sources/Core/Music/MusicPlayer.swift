import AVFoundation
import Foundation
import MediaPlayer
import UIKit

/// What a controller (the screen, a Siri Remote key) asks of the player.
enum MusicTransport: Equatable {
    case play, pause, seek(Double), next, previous
}

/// The music player: an AVQueuePlayer holding the playing and the next track for a gapless hand-over,
/// or a second one holding the next track when it fades in, a stream session and file-bound token per track, and beats to the server like the other clients.
@MainActor @Observable final class MusicPlayer {
    static let shared = MusicPlayer()

    private(set) var queue = MusicQueue()
    private(set) var isPlaying = false
    private(set) var isBuffering = false
    private(set) var position: Double = 0
    private(set) var duration: Double = 0
    /// A failure worth a line on screen.
    private(set) var notice: String?
    var replayGain: ReplayGain {
        didSet {
            UserDefaults.standard.set(replayGain.rawValue, forKey: "music.replayGain")
            applyGain()
        }
    }

    /// Seconds the next track fades in over the end of the playing one; 0 is off, 12 the most.
    var crossfade: Double {
        didSet {
            UserDefaults.standard.set(crossfade, forKey: "music.crossfade")
            refusedUid = nil
            armFade()
        }
    }

    /// The karaoke stems carry the sound: the track's own audio stays silent but keeps the clock.
    var stemsActive = false {
        didSet { applyGain(); armFade() }
    }

    /// The playing track's key change in semitones; 0 outside karaoke and on any other track.
    var pitch: Int { current?.uid == pitchedUid ? pitchSemitones : 0 }

    /// The Now Playing page is on screen: a second push is not needed.
    @ObservationIgnored var nowPlayingOpen = false

    // MARK: Spoken audio

    private(set) var chapters: [Chapter] = []
    var speed = SpokenPrefs.speed {
        didSet {
            SpokenPrefs.speed = speed
            if current?.spoken != nil { setRate(Float(speed)); beat() }
        }
    }
    var skipBack = SpokenPrefs.skipBack { didSet { SpokenPrefs.skipBack = skipBack; publishNowPlaying() } }
    var skipForward = SpokenPrefs.skipForward { didSet { SpokenPrefs.skipForward = skipForward; publishNowPlaying() } }
    private(set) var sleep: SleepTimer?
    @ObservationIgnored private var sleepTask: Task<Void, Never>?
    @ObservationIgnored private var sleepUid: UUID?
    /// The stream of the item's timeline that is playing, and where it starts on it.
    @ObservationIgnored private var streamIndex = 0
    @ObservationIgnored private var streamOffset: Double = 0
    @ObservationIgnored private var streamOfItem: [ObjectIdentifier: Int] = [:]
    private var timeline: SpokenTimeline? { current.flatMap { resolved[$0.itemId]?.timeline } }

    var current: QueueTrack? { queue.current }
    var shuffled: Bool { queue.shuffled }
    var repeatMode: RepeatMode { queue.repeatMode }

    /// A party drives the audio: transport keys become intents. Returns true when it took the request.
    @ObservationIgnored var intercept: ((MusicTransport) -> Bool)?
    /// The player moved to another track, or stopped: the party follows it.
    @ObservationIgnored var onTrackChange: ((QueueTrack?) -> Void)?
    /// The playing track ended by itself and nothing follows it.
    @ObservationIgnored var onTrackEnded: ((QueueTrack) -> Void)?

    private struct Resolved {
        var path: String
        var sessionId: String?
        let mediaFileId: Int
        var timeline: SpokenTimeline?
    }

    private enum StreamFailure: Error {
        case notPlayable
        case unavailable
    }

    private struct Info: Decodable {
        typealias Part = SpokenInfo.Part
        let startAtSeconds: Double?
        let durationSeconds: Double?
        let chapters: [Chapter]?
        let sessionId: String
        let mediaFileId: Int
        let playMethod: String
        let playUrl: String
        let parts: [Part]?
    }

    @ObservationIgnored private let api = APIClient.shared
    /// The active player; `standby` holds the next track when it fades in, then the outgoing one.
    @ObservationIgnored private var player = AVQueuePlayer()
    @ObservationIgnored private var standby = AVQueuePlayer()
    @ObservationIgnored private var uidOfItem: [ObjectIdentifier: UUID] = [:]
    @ObservationIgnored private var resolved: [Int: Resolved] = [:]
    @ObservationIgnored private var generation = 0
    @ObservationIgnored private var pitchSemitones = 0
    @ObservationIgnored private var pitchedUid: UUID?
    @ObservationIgnored private var loading = false
    @ObservationIgnored private var ended = false
    @ObservationIgnored private var lastItem: ObjectIdentifier?
    @ObservationIgnored private var recoveredUid: UUID?
    @ObservationIgnored private var positionStamp = Date()
    @ObservationIgnored private var lastBeat = Date.distantPast
    /// Where the track opened by `begin` starts: its first item change keeps it instead of zero.
    @ObservationIgnored private var startPosition: Double = 0
    @ObservationIgnored private var rateIsSpoken = false
    @ObservationIgnored private var artwork: (uid: UUID, art: MPMediaItemArtwork)?
    @ObservationIgnored private var observed: AVQueuePlayer?
    @ObservationIgnored private var timeObserver: Any?
    @ObservationIgnored private var itemObserver: NSKeyValueObservation?
    @ObservationIgnored private var statusObserver: NSKeyValueObservation?
    @ObservationIgnored private var durationObserver: NSKeyValueObservation?
    @ObservationIgnored private var boundary: Any?
    @ObservationIgnored private var fade: Fade?
    @ObservationIgnored private var fadeObserver: Any?
    @ObservationIgnored private var fadeOwner: AVQueuePlayer?
    /// The track whose fade could not start: it plays to its end, shown whole.
    @ObservationIgnored private var refusedUid: UUID?

    private struct Fade {
        let track: QueueTrack
        let start: Double
        let length: Double
        var progress = 0.0
    }
    @ObservationIgnored private var noticeTask: Task<Void, Never>?

    private static let beatInterval: TimeInterval = 15

    private init() {
        replayGain = UserDefaults.standard.string(forKey: "music.replayGain").flatMap(ReplayGain.init) ?? .track
        crossfade = min(12, max(0, UserDefaults.standard.double(forKey: "music.crossfade")))
        player.automaticallyWaitsToMinimizeStalling = true
        standby.automaticallyWaitsToMinimizeStalling = true
        bind(player)
        NotificationCenter.default.addObserver(forName: AVPlayerItem.didPlayToEndTimeNotification, object: nil, queue: .main) { [weak self] note in
            guard let item = note.object as? AVPlayerItem else { return }
            Task { @MainActor in self?.itemEnded(item) }
        }
        registerRemoteCommands()
    }

    private func bind(_ p: AVQueuePlayer) {
        disarmFade()
        if let old = observed, let t = timeObserver { old.removeTimeObserver(t) }
        player = p
        observed = p
        timeObserver = p.addPeriodicTimeObserver(forInterval: CMTime(seconds: 0.5, preferredTimescale: 600), queue: .main) { [weak self] _ in
            Task { @MainActor in self?.tick() }
        }
        itemObserver = p.observe(\.currentItem, options: [.new]) { [weak self] _, _ in
            Task { @MainActor in self?.currentItemChanged() }
        }
        statusObserver = p.observe(\.timeControlStatus, options: [.new]) { [weak self] _, _ in
            Task { @MainActor in self?.statusChanged() }
        }
    }

    // MARK: - Controls

    /// Replaces the queue and starts it at `start`.
    func play(_ tracks: [QueueTrack], from start: Int = 0, shuffle: Bool = false) {
        guard !tracks.isEmpty else { return }
        saveSpoken()
        queue.set(tracks, start: start, shuffle: shuffle)
        begin(startAt: 0, autoplay: true)
    }

    /// Starts a transferred session: the queue as its owner played it, at `start` and `position`.
    func resume(_ tracks: [QueueTrack], from start: Int, shuffle: Bool, repeatMode: RepeatMode, position: Double, autoplay: Bool) {
        guard !tracks.isEmpty else { return }
        saveSpoken()
        queue.adopt(tracks, start: start, shuffled: shuffle)
        queue.repeatMode = repeatMode
        begin(startAt: position, autoplay: autoplay)
    }

    func perform(_ transport: MusicTransport) {
        if intercept?(transport) == true { return }
        apply(transport)
    }

    /// The transport without the party's say: what a party applies to this device.
    func apply(_ transport: MusicTransport) {
        switch transport {
        case .play: resume()
        case .pause: player.pause()
        case .seek(let seconds): seek(to: seconds)
        case .next: current?.spoken == nil ? skip(forward: true) : nextChapter()
        case .previous: current?.spoken == nil ? skip(forward: false) : previousChapter()
        }
    }

    /// The current track is loaded and can play at once.
    var itemReady: Bool { !loading && player.currentItem?.status == .readyToPlay }
    /// The position now, between two ticks of `position`.
    func livePosition(at date: Date = Date()) -> Double {
        isPlaying ? position + date.timeIntervalSince(positionStamp) * Double(player.rate) : position
    }

    var currentRate: Float { player.rate }

    /// A small rate change a party uses to close a drift.
    func setRate(_ rate: Float) {
        player.defaultRate = rate
        if player.rate != 0 { player.rate = rate }
        armFade()
    }

    enum PitchOutcome { case shifted, unsupported, failed }

    /// Re-opens the playing track in another key (clamped to +-12) at the same position. Nothing changes
    /// unless it answers `.shifted`; `.unsupported` is the engine lacking `pitch-shift` (503).
    func setPitch(_ semitones: Int) async -> PitchOutcome {
        let n = max(-12, min(12, semitones))
        guard let track = current, !loading else { return .failed }
        guard n != pitch else { return .shifted }
        let position = livePosition()
        let autoplay = isPlaying
        let old = resolved[track.itemId]
        resolved[track.itemId] = nil
        let result = await resolve(itemId: track.itemId, pitch: n, at: position)
        guard case .success = result, track.uid == current?.uid else {
            resolved[track.itemId] = old
            if case .failure(.notPlayable) = result { return .unsupported }
            return .failed
        }
        if let sid = old?.sessionId { end(session: sid) }
        pitchSemitones = n
        pitchedUid = n == 0 ? nil : track.uid
        begin(startAt: position, autoplay: autoplay)
        return .shifted
    }

    func togglePlayPause() { perform(isPlaying || isBuffering ? .pause : .play) }

    /// A long item another one replaces keeps its place.
    private func saveSpoken() {
        if current?.spoken != nil, !ended { beat(state: "paused") }
    }

    /// Without chapters these jump like the skip buttons: they never rewind a book to its start.
    func nextChapter() {
        guard let timeline, !timeline.chapters.isEmpty else { return seek(to: position + Double(skipForward)) }
        if let next = timeline.nextChapterStart(at: position) { seek(to: next) }
    }

    func previousChapter() {
        guard let timeline, !timeline.chapters.isEmpty else { return seek(to: position - Double(skipBack)) }
        seek(to: timeline.previousChapterStart(at: position))
    }

    /// An audiobook or an episode, from `startAt` or from where the account stopped.
    func playSpoken(_ track: QueueTrack, startAt: Double? = nil, autoplay: Bool = true) {
        if current?.itemId == track.itemId, !ended, player.currentItem != nil {
            if let startAt { perform(.seek(startAt)) }
            if autoplay, !isPlaying { perform(.play) }
            return
        }
        open(track, startAt: startAt, autoplay: autoplay)
    }

    /// Nil clears it.
    func setSleep(_ timer: SleepTimer?) {
        sleepTask?.cancel()
        sleep = timer
        sleepUid = current?.uid
        guard case .minutes(let minutes) = timer else { return }
        sleepTask = Task {
            try? await Task.sleep(for: .seconds(minutes * 60))
            guard !Task.isCancelled else { return }
            sleep = nil
            apply(.pause)
        }
    }

    func sleepAtChapterEnd() {
        let end = timeline.flatMap { t in t.chapterIndex(at: position).map { t.chapters[$0].endSeconds } } ?? duration
        setSleep(.chapter(end: end))
    }

    /// Starts the track `track` alone, paused or not, at `startAt` (nil: where the server says).
    func open(_ track: QueueTrack, startAt: Double? = 0, autoplay: Bool) {
        saveSpoken()
        queue.set([track])
        begin(startAt: startAt, autoplay: autoplay)
    }

    /// A controller's queue: the playing track goes on when it stays the current one.
    func replaceQueue(_ tracks: [QueueTrack], from start: Int, shuffle: Bool) {
        guard tracks.indices.contains(start) else { return }
        let goesOn = tracks[start].itemId == current?.itemId
        queue.adopt(tracks, start: start, shuffled: shuffle)
        if goesOn { queueChanged() } else { begin(startAt: 0, autoplay: true) }
    }

    func skip(to index: Int) {
        guard queue.play(at: index) != nil else { return }
        begin(startAt: 0, autoplay: true)
    }

    /// A remote "prev" means the previous track, not a restart of this one.
    func previousTrack() {
        if current?.spoken != nil { return previousChapter() }
        if queue.previous() == nil { seek(to: 0) } else { begin(startAt: 0, autoplay: true) }
    }

    func setShuffle(_ on: Bool) {
        guard on != queue.shuffled else { return }
        toggleShuffle()
    }

    func setRepeat(_ mode: RepeatMode) {
        queue.repeatMode = mode
        queueChanged()
    }

    func toggleShuffle() {
        queue.setShuffle(!queue.shuffled)
        queueChanged()
    }

    func cycleRepeat() {
        queue.repeatMode = queue.repeatMode.next
        queueChanged()
    }

    /// A party takes enqueued tracks (`next`: right after the playing one) instead of the local queue.
    var enqueueIntercept: (([QueueTrack], Bool) -> Bool)?

    func addNext(_ tracks: [QueueTrack]) {
        if enqueueIntercept?(tracks, true) == true { return }
        // Nothing follows a book or an episode: the tracks replace it, as on the web.
        if current == nil || current?.spoken != nil { return play(tracks) }
        queue.addNext(tracks)
        queueChanged()
    }

    func addLast(_ tracks: [QueueTrack]) {
        if enqueueIntercept?(tracks, false) == true { return }
        // Nothing follows a book or an episode: the tracks replace it, as on the web.
        if current == nil || current?.spoken != nil { return play(tracks) }
        queue.addLast(tracks)
        queueChanged()
    }

    func remove(at index: Int) {
        let wasCurrent = index == queue.index
        queue.remove(at: index)
        if wasCurrent { queue.current == nil ? stop() : begin(startAt: 0, autoplay: isPlaying) } else { queueChanged() }
    }

    func stop() {
        player.defaultRate = 1
        guard current != nil || !resolved.isEmpty else { return }
        beat(state: "paused")
        generation += 1
        loading = false
        endFade()
        dropLinedUp()
        player.pause()
        player.removeAllItems()
        uidOfItem = [:]
        lastItem = nil
        endSessions(keeping: [])
        queue.clear()
        setSleep(nil)
        chapters = []
        streamIndex = 0
        streamOffset = 0
        position = 0
        duration = 0
        isPlaying = false
        isBuffering = false
        publishNowPlaying()
        onTrackChange?(nil)
        AppAudioSession.release(.music, by: self)
    }

    private func resume() {
        guard current != nil else { return }
        if ended || player.currentItem == nil, !loading {
            // A spoken item that failed to load keeps its place: the server gives it back.
            begin(startAt: current?.spoken != nil && !ended ? nil : 0, autoplay: true)
            return
        }
        activateSession()
        player.play()
    }

    private func seek(to seconds: Double) {
        let target = max(0, duration > 0 ? min(seconds, duration) : seconds)
        endFade()
        refusedUid = nil
        if let timeline, timeline.stream(at: target) != streamIndex || player.currentItem == nil && !loading {
            return begin(startAt: target, autoplay: isPlaying || isBuffering)
        }
        player.seek(to: CMTime(seconds: target - streamOffset, preferredTimescale: 1000), toleranceBefore: .zero, toleranceAfter: .zero) { [weak self] _ in
            Task { @MainActor in self?.armFade() }
        }
        position = target
        ended = false
        beat()
        publishNowPlaying()
    }

    /// Previous restarts a track past its first seconds, like the other players.
    private func skip(forward: Bool) {
        if forward {
            guard queue.next(auto: false) != nil else { return stopAtEnd() }
            begin(startAt: 0, autoplay: true)
        } else if position > 3 || queue.previous() == nil {
            seek(to: 0)
        } else {
            begin(startAt: 0, autoplay: true)
        }
    }

    private func stopAtEnd() {
        player.pause()
        seek(to: 0)
    }

    // MARK: - Queue

    /// Replaces the player's items with the current track, then lines up the next one.
    private func begin(startAt: Double?, autoplay: Bool) {
        guard let track = current else { return }
        generation += 1
        let mine = generation
        ended = false
        loading = true
        // An end-of-chapter timer belongs to its item; a duration outlives it.
        if case .chapter = sleep, sleepUid != track.uid { setSleep(nil) }
        lastItem = nil
        endFade()
        dropLinedUp()
        // The resume point an earlier answer carried is stale.
        if startAt == nil, let sid = resolved.removeValue(forKey: track.itemId)?.sessionId { end(session: sid) }
        player.pause()
        player.removeAllItems()
        uidOfItem = [:]
        streamOfItem = [:]
        // A spoken speed never carries over to music.
        if track.spoken != nil || rateIsSpoken { player.defaultRate = track.spoken == nil ? 1 : Float(speed) }
        rateIsSpoken = track.spoken != nil
        if track.spoken == nil { chapters = [] }
        activateSession()
        position = startAt ?? 0
        startPosition = startAt ?? 0
        duration = track.durationSeconds ?? 0
        publishNowPlaying()
        let uid = track.uid
        Task {
            var at = startAt ?? 0
            var stream = 0
            // Without its timeline a spoken item would start over.
            var placed = track.spoken == nil
            if !placed, case .success(let r) = await resolve(itemId: track.itemId, spoken: true), let t = r.timeline {
                at = startAt ?? t.startAt
                stream = t.stream(at: at)
                placed = true
            }
            guard mine == generation, placed, case .success(let item) = await makeItem(queue.index, stream: stream), mine == generation else {
                if mine == generation { loading = false; fail(tr("music.load_failed")) }
                return
            }
            // Queue edits during the await move indices: find the track again by uid.
            guard let index = queue.tracks.firstIndex(where: { $0.uid == uid }) else { loading = false; return }
            queue.play(at: index)
            uidOfItem[ObjectIdentifier(item)] = uid
            streamOfItem[ObjectIdentifier(item)] = stream
            position = at
            startPosition = at
            player.insert(item, after: nil)
            loading = false
            let local = at - (timeline?.offset(stream) ?? 0)
            if local > 0 {
                await player.seek(to: CMTime(seconds: local, preferredTimescale: 1000), toleranceBefore: .zero, toleranceAfter: .zero)
            }
            if autoplay { player.play() }
            currentItemChanged()
        }
    }

    /// A queue edit while playing: the lined-up track is dropped and picked again.
    private func queueChanged() {
        dropLinedUp()
        prefetchNext()
        armFade()
        beat()
    }

    /// The next track: in the queue for a gapless hand-over, on the standby player when it fades in.
    /// During a crossfade the standby player still holds the outgoing track.
    private var linedUp: AVPlayerItem? {
        player.items().dropFirst().first ?? (fade == nil ? standby.currentItem : nil)
    }

    private func dropLinedUp() {
        for item in player.items().dropFirst() { player.remove(item) }
        if fade == nil { standby.removeAllItems() }
    }

    private func nextTrack() -> QueueTrack? {
        if current?.spoken != nil { return nil }
        return queue.repeatMode == .one ? current : queue.peekNext()
    }

    /// The next file of a multi-file book, lined up for a gapless hand-over.
    private func prefetchStream() {
        guard let timeline, linedUp == nil, streamIndex + 1 < timeline.streams.count else { return }
        let mine = generation
        let stream = streamIndex + 1
        Task {
            guard case .success(let item) = await makeItem(queue.index, stream: stream), mine == generation,
                  stream == streamIndex + 1, linedUp == nil, let uid = current?.uid else { return }
            uidOfItem[ObjectIdentifier(item)] = uid
            streamOfItem[ObjectIdentifier(item)] = stream
            player.insert(item, after: player.items().last)
        }
    }

    private func prefetchNext() {
        if current?.spoken != nil { return prefetchStream() }
        guard fade == nil, linedUp == nil, let next = nextTrack(),
              let index = queue.tracks.firstIndex(of: next) else { return }
        let mine = generation
        let uid = current?.uid
        let nextUid = next.uid
        Task {
            guard case .success(let item) = await makeItem(index), mine == generation, uid == current?.uid,
                  nextTrack()?.uid == nextUid, fade == nil, linedUp == nil else { return }
            uidOfItem[ObjectIdentifier(item)] = nextUid
            if plannedFade() != nil {
                standby.insert(item, after: nil)
            } else {
                player.insert(item, after: player.items().last)
            }
        }
    }

    private func makeItem(_ i: Int, stream: Int = 0) async -> Result<AVPlayerItem, StreamFailure> {
        guard queue.tracks.indices.contains(i) else { return .failure(.unavailable) }
        let track = queue.tracks[i]
        switch await resolve(itemId: track.itemId, pitch: track.uid == pitchedUid ? pitchSemitones : 0, spoken: track.spoken != nil) {
        case .failure(let failure):
            return .failure(failure)
        case .success(var r):
            if let t = r.timeline, t.streams.indices.contains(stream) { r.path = t.streams[stream].path.withoutQuery }
            guard let url = await streamUrl(r) else { return .failure(.unavailable) }
            let item = AVPlayerItem(asset: AVURLAsset(url: url, options: ["AVURLAssetHTTPHeaderFieldsKey": ["X-Fliks-Client": FliksClient.value]]))
            item.audioTimePitchAlgorithm = .timeDomain
            return .success(item)
        }
    }

    // MARK: - Streams

    /// DirectPlay streams the file; any other decision (a key change included) plays the item's HLS timeline.
    private func resolve(itemId: Int, pitch: Int = 0, at startAt: Double = 0, spoken: Bool = false) async -> Result<Resolved, StreamFailure> {
        if let known = resolved[itemId] { return .success(known) }
        do {
            // No `startAt` for a spoken item: the answer carries where the account stopped.
            let query = spoken ? "" : pitch == 0 ? "?startAt=0" : "?startAt=\(startAt)&pitchSemitones=\(pitch)"
            let info: Info = try await api.post("/api/items/\(itemId)/playback-info\(query)", body: DeviceProfileBuilder.build(), headers: RemoteControlService.shared.deviceHeaders)
            let path = Self.streamPath(playMethod: info.playMethod, pitched: pitch != 0, partUrl: info.parts?.first?.playUrl, playUrl: info.playUrl)
            let timeline = spoken ? SpokenTimeline(playMethod: info.playMethod, playUrl: info.playUrl, parts: info.parts ?? [],
                                                   durationSeconds: info.durationSeconds, chapters: info.chapters ?? [],
                                                   startAtSeconds: info.startAtSeconds) : nil
            let r = Resolved(path: path.withoutQuery, sessionId: info.sessionId, mediaFileId: info.mediaFileId, timeline: timeline)
            resolved[itemId] = r
            return .success(r)
        } catch APIError.badStatus(503, _) where pitch != 0 {
            return .failure(.notPlayable)
        } catch {
            return .failure(.unavailable)
        }
    }

    /// The file's byte-range URL for a DirectPlay answer, the item's HLS URL for any other decision.
    nonisolated static func streamPath(playMethod: String, pitched: Bool, partUrl: String?, playUrl: String) -> String {
        playMethod == "DirectPlay" && !pitched ? partUrl ?? playUrl : playUrl
    }

    /// The stream URL, bound to its file by a stream token reused while it has 30 min of life left.
    private func streamUrl(_ r: Resolved) async -> URL? {
        let token = await AuthService.shared.ensureStreamToken(mediaFileId: r.mediaFileId)
        guard token != nil else { return nil }
        var comps = URLComponents(string: ServerStore.shared.resolveUrl(r.path))
        comps?.queryItems = [URLQueryItem(name: "token", value: token)]
            + (r.sessionId.map { [URLQueryItem(name: "sid", value: $0)] } ?? [])
        return comps?.url
    }

    /// Ends the sessions of tracks that are neither playing nor lined up.
    private func endSessions(keeping keep: [Int]) {
        for (id, r) in resolved where !keep.contains(id) {
            resolved[id] = nil
            if let sid = r.sessionId { end(session: sid) }
        }
    }

    private func end(session sid: String) {
        guard let encoded = sid.addingPercentEncoding(withAllowedCharacters: .urlPathAllowed) else { return }
        let bearer = APIClient.bearerHeader
        Task { try? await api.delete("/api/stream/sessions/\(encoded)", headers: bearer) }
    }

    // MARK: - Player events

    private func tick() {
        guard let item = player.currentItem else { return }
        if player.timeControlStatus == .playing { position = max(player.currentTime().seconds, 0) + streamOffset; positionStamp = Date() }
        if case .chapter(let end) = sleep, position >= end - 0.25 { sleep = nil; apply(.pause) }
        let d = item.duration.seconds
        if current?.spoken == nil, d.isFinite, d > 0, abs(d - duration) > 0.5 { duration = d; publishNowPlaying() }
        if isPlaying, Date().timeIntervalSince(lastBeat) >= Self.beatInterval { beat() }
    }

    private func statusChanged() {
        let status = player.timeControlStatus
        isPlaying = status == .playing
        isBuffering = status == .waitingToPlayAtSpecifiedRate && player.currentItem != nil
        if status == .playing { recoveredUid = nil }
        if status == .paused { endFade() }
        if current != nil, !loading { beat() }
        publishNowPlaying()
    }

    /// The item the player moved on to becomes the current track and the next one is lined up.
    private func currentItemChanged() {
        guard let item = player.currentItem else {
            // The fade did not run (paused at its start, a stall): the lined-up track follows without one.
            if fade == nil, standby.currentItem != nil { return promoteStandby() }
            if current != nil, !loading, !ended {
                // The next file was not lined up in time.
                if let timeline, streamIndex + 1 < timeline.streams.count {
                    return begin(startAt: timeline.offset(streamIndex + 1), autoplay: true)
                }
                ended = true
                isPlaying = false
                position = 0
                publishNowPlaying()
                if let last = current { onTrackEnded?(last); playNextVolume(after: last) }
            }
            return
        }
        let id = ObjectIdentifier(item)
        guard id != lastItem, let uid = uidOfItem[id] else { return }
        lastItem = id
        durationObserver = item.observe(\.duration, options: [.initial, .new]) { [weak self] _, _ in
            Task { @MainActor in self?.armFade() }
        }
        itemStatusObserver = item.observe(\.status, options: [.new]) { [weak self] item, _ in
            guard item.status == .failed else { return }
            Task { @MainActor in self?.recover(item) }
        }
        if let i = queue.tracks.firstIndex(where: { $0.uid == uid }) { queue.play(at: i) }
        streamIndex = streamOfItem[id] ?? 0
        streamOffset = timeline?.offset(streamIndex) ?? 0
        let live = Set((player.items() + standby.items()).map(ObjectIdentifier.init))
        uidOfItem = uidOfItem.filter { live.contains($0.key) }
        position = startPosition > 0 ? startPosition : streamOffset
        startPosition = 0
        duration = timeline?.duration ?? current?.durationSeconds ?? 0
        if let timeline { chapters = timeline.chapters }
        applyGain()
        prefetchNext()
        endSessions(keeping: keptSessions())
        beat()
        publishNowPlaying()
        onTrackChange?(current)
    }

    @ObservationIgnored private var itemStatusObserver: NSKeyValueObservation?

    private func playNextVolume(after track: QueueTrack) {
        guard let next = track.spoken?.nextMediaId else { return }
        let mine = generation
        Task {
            guard let media = try? await SpokenLoader.media(next), let volume = SpokenLoader.track(media),
                  mine == generation else { return }
            open(volume, startAt: nil, autoplay: true)
        }
    }

    /// The playing track, the lined-up one and, mid-crossfade, the outgoing one.
    private func keptSessions() -> [Int] { [current?.itemId, nextTrack()?.itemId, fade?.track.itemId].compactMap { $0 } }

    // MARK: - Crossfade

    private func disarmFade() {
        if let b = boundary { observed?.removeTimeObserver(b) }
        boundary = nil
    }

    /// The fade into the lined-up track: nil when none will happen, 0 while the duration is unknown.
    private func plannedFade() -> Double? {
        guard crossfade > 0, current?.spoken == nil, player.defaultRate == 1, refusedUid != current?.uid, !stemsActive, intercept == nil,
              queue.repeatMode != .one, let next = queue.peekNext(), let item = player.currentItem else { return nil }
        let d = item.duration.seconds
        guard d.isFinite, d > 0 else { return 0 }
        var n = min(crossfade, 12, d / 2)
        if let nd = next.durationSeconds, nd > 0 { n = min(n, nd / 2) }
        // Entered past the fade start (seek, transfer): the track plays to its end.
        if d - player.currentTime().seconds <= n - 1.5 { return nil }
        return n
    }

    /// Re-run whenever a planned-fade input changes: it also refreshes the Now Playing duration.
    private func armFade() {
        disarmFade()
        defer { publishNowPlaying() }
        let plan = plannedFade()
        if let next = linedUp, (next === standby.currentItem) != (plan != nil) {
            dropLinedUp()
            prefetchNext()
        }
        guard let n = plan, n > 0, let d = player.currentItem?.duration.seconds else { return }
        let at = NSValue(time: CMTime(seconds: d - n, preferredTimescale: 600))
        boundary = player.addBoundaryTimeObserver(forTimes: [at], queue: .main) { [weak self] in
            Task { @MainActor in self?.startFade() }
        }
    }

    /// The standby player, already holding the next track, takes over; the old player fades out.
    /// A fade that cannot start hands the next track back to the queue.
    private func startFade() {
        guard fade == nil, let length = plannedFade(), length > 0, let track = current else { return }
        guard !loading, player.timeControlStatus == .playing, standby.currentItem?.status == .readyToPlay else {
            refusedUid = track.uid
            armFade()
            return
        }
        fade = Fade(track: track, start: player.currentTime().seconds, length: length)
        promoteStandby()
        fadeOwner = standby
        fadeObserver = standby.addPeriodicTimeObserver(forInterval: CMTime(seconds: 0.05, preferredTimescale: 600), queue: .main) { [weak self] _ in
            Task { @MainActor in self?.fadeStep() }
        }
    }

    private func promoteStandby() {
        let incoming = standby
        standby = player
        incoming.defaultRate = standby.defaultRate
        bind(incoming)
        currentItemChanged()
        incoming.playImmediately(atRate: incoming.defaultRate)
    }

    private func fadeStep() {
        guard let f = fade else { return }
        let progress = standby.currentItem == nil ? 1 : min(1, max(0, (standby.currentTime().seconds - f.start) / f.length))
        fade?.progress = progress
        applyGain()
        if progress >= 1 { endFade() }
    }

    /// The outgoing player stops and the incoming one goes to full level.
    private func endFade() {
        if let o = fadeObserver { fadeOwner?.removeTimeObserver(o) }
        fadeObserver = nil
        fadeOwner = nil
        guard fade != nil else { return }
        fade = nil
        standby.pause()
        standby.removeAllItems()
        applyGain()
        endSessions(keeping: keptSessions())
        prefetchNext()
    }

    /// A track that ran to its end reports its last position, which the finish rule counts as a play.
    private func itemEnded(_ item: AVPlayerItem) {
        if fade != nil, item !== player.currentItem { endFade() }
        guard let uid = uidOfItem[ObjectIdentifier(item)], let track = queue.tracks.first(where: { $0.uid == uid }) else { return }
        var d = item.duration.seconds
        if let timeline = resolved[track.itemId]?.timeline {
            // Only the last file ends the book.
            guard let end = timeline.endPosition(stream: streamOfItem[ObjectIdentifier(item)] ?? 0) else { return }
            d = end
        }
        beat(track, position: d.isFinite && d > 0 ? d : (track.durationSeconds ?? position), state: "paused")
    }

    /// The current item failed to load (a stream URL outlived its token while paused): rebuilt once at the same spot.
    private func recover(_ item: AVPlayerItem) {
        guard item === player.currentItem, let track = current, recoveredUid != track.uid else {
            fail(tr("music.load_failed"))
            return
        }
        recoveredUid = track.uid
        if let r = resolved.removeValue(forKey: track.itemId) {
            if let sid = r.sessionId { end(session: sid) }
            AuthService.shared.discardStreamToken(mediaFileId: r.mediaFileId)
        }
        begin(startAt: max(player.currentTime().seconds, 0) + streamOffset, autoplay: player.timeControlStatus != .paused)
    }

    private func fail(_ text: String) {
        notice = text
        noticeTask?.cancel()
        noticeTask = Task {
            try? await Task.sleep(for: .seconds(5))
            if !Task.isCancelled { notice = nil }
        }
    }

    // MARK: - Beats

    private struct Beat: Encodable {
        let positionSeconds: Double
        let durationSeconds: Double
        let mediaFileId: Int
        let itemId: Int
        let sessionId: String?
        let state: String
        let playbackRate: Double
        let targetId: String?
        let lastCmdId: String?
        let lastCmdRefused: String?
        /// The TV's own remote sets the volume: the music player takes no volume command.
        let supportsVolume = false
        let queue: QueueBeat?
    }

    /// `queue` of a beat (`heartbeat.md` rule 25): the play order, at most 500 ids around the current track.
    private struct QueueBeat: Encodable, Equatable {
        let itemIds: [Int]
        let index: Int
        let shuffle: Bool
        let `repeat`: String
    }

    /// What the last beat carried: the queue goes out on a session's first beat and when it changes.
    @ObservationIgnored private var queueSent: (sid: String?, queue: QueueBeat)?

    private func queueToSend(sid: String?) -> QueueBeat? {
        let ids = queue.tracks.map(\.itemId)
        guard current?.spoken == nil, !ids.isEmpty, queue.index >= 0 else { return nil }
        let start = max(0, min(queue.index - 250, ids.count - 500))
        let q = QueueBeat(itemIds: Array(ids[start..<min(start + 500, ids.count)]), index: queue.index - start,
                          shuffle: queue.shuffled, repeat: queue.repeatMode.rawValue)
        if let sent = queueSent, sent.sid == sid, sent.queue == q { return nil }
        queueSent = (sid, q)
        return q
    }

    private struct BeatAnswer: Decodable { let sessionLost: Bool?; let superseded: Bool? }

    /// Whether `sessionId` is one of this player's stream sessions: another device claiming it stops the music.
    func holds(sessionId: String) -> Bool { resolved.values.contains { $0.sessionId == sessionId } }

    /// A beat now for a remote command that changes no playback state, so its ack beats the controller's
    /// timeout instead of waiting for the periodic beat.
    func acknowledge() { beat() }

    /// Nil sends nothing: with no player item, a spoken item's 0 would clear its saved or finished place.
    nonisolated static func beatPosition(_ explicit: Double?, current: Double, spoken: Bool, loaded: Bool) -> Double? {
        explicit ?? (spoken && !loaded ? nil : current)
    }

    /// One state beat for `track` (the current one by default): the server derives plays and history.
    private func beat(_ track: QueueTrack? = nil, position at: Double? = nil, state: String? = nil) {
        guard let track = track ?? current, let r = resolved[track.itemId],
              let seconds = Self.beatPosition(at, current: position, spoken: track.spoken != nil, loaded: player.currentItem != nil)
        else { return }
        lastBeat = Date()
        let body = Beat(positionSeconds: seconds, durationSeconds: duration > 0 ? duration : (track.durationSeconds ?? 0),
                        mediaFileId: r.mediaFileId, itemId: track.itemId, sessionId: r.sessionId,
                        state: state ?? (isPlaying ? "playing" : "paused"),
                        playbackRate: track.spoken == nil ? 1 : speed,
                        targetId: RemoteControlService.shared.targetId,
                        lastCmdId: RemoteControlService.shared.lastAppliedCmdId,
                        lastCmdRefused: RemoteControlService.shared.lastCmdRefused,
                        queue: queueToSend(sid: r.sessionId))
        let bearer = APIClient.bearerHeader
        Task {
            let answer: BeatAnswer? = try? await api.put("/api/playback/media/\(track.mediaId)/state", body: body, headers: bearer)
            if answer?.superseded == true, let sid = r.sessionId, holds(sessionId: sid) { return stop() }
            if answer?.sessionLost == true { resolved[track.itemId]?.sessionId = nil; queueSent = nil }
        }
    }

    // MARK: - Gain and audio session

    private func applyGain() {
        guard let track = current else { return }
        func level(_ t: QueueTrack) -> Float { stemsActive ? 0 : ReplayGain.volume(replayGain, t, oneAlbum: queue.singleAlbum) }
        // Linear ramps on the final factor: the two gains sum to 1.
        player.volume = level(track) * Float(fade?.progress ?? 1)
        if let f = fade { standby.volume = level(f.track) * Float(1 - f.progress) }
    }

    private func activateSession() { AppAudioSession.acquire(.music, by: self) }

    // MARK: - Now Playing and Siri Remote

    private func publishNowPlaying() {
        let center = MPNowPlayingInfoCenter.default()
        let commands = MPRemoteCommandCenter.shared()
        let has = current != nil
        for c in [commands.playCommand, commands.pauseCommand, commands.togglePlayPauseCommand,
                  commands.nextTrackCommand, commands.previousTrackCommand, commands.changePlaybackPositionCommand] {
            c.isEnabled = has
        }
        let spoken = current?.spoken != nil
        commands.skipBackwardCommand.preferredIntervals = [NSNumber(value: skipBack)]
        commands.skipForwardCommand.preferredIntervals = [NSNumber(value: skipForward)]
        commands.skipBackwardCommand.isEnabled = spoken
        commands.skipForwardCommand.isEnabled = spoken
        guard let t = current else {
            center.nowPlayingInfo = nil
            center.playbackState = .stopped
            return
        }
        // The track ends where the next one fades in.
        let shown = duration > 0 ? max(0, duration - (plannedFade() ?? 0)) : duration
        var info: [String: Any] = [
            MPMediaItemPropertyTitle: t.title,
            MPMediaItemPropertyArtist: t.artists,
            MPMediaItemPropertyAlbumTitle: t.albumTitle,
            MPMediaItemPropertyPlaybackDuration: shown,
            MPNowPlayingInfoPropertyElapsedPlaybackTime: duration > 0 ? min(position, shown) : position,
            MPNowPlayingInfoPropertyPlaybackRate: isPlaying ? (t.spoken == nil ? 1.0 : speed) : 0.0,
            MPNowPlayingInfoPropertyMediaType: MPNowPlayingInfoMediaType.audio.rawValue,
        ]
        if let art = artwork, art.uid == t.uid { info[MPMediaItemPropertyArtwork] = art.art }
        center.nowPlayingInfo = info
        center.playbackState = isPlaying ? .playing : .paused
        if artwork?.uid != t.uid { loadArtwork(for: t) }
    }

    private func loadArtwork(for t: QueueTrack) {
        guard let str = ImageURL.build(t.coverUrl, size: .medium), let url = URL(string: str) else { return }
        Task {
            guard let image = await ImageCache.load(url), current?.uid == t.uid else { return }
            artwork = (t.uid, MPMediaItemArtwork(boundsSize: image.size) { _ in image })
            publishNowPlaying()
        }
    }

    private func registerRemoteCommands() {
        let c = MPRemoteCommandCenter.shared()
        func bind(_ command: MPRemoteCommand, _ transport: MusicTransport) {
            command.addTarget { [weak self] _ in
                Task { @MainActor in self?.perform(transport) }
                return .success
            }
        }
        bind(c.playCommand, .play)
        bind(c.pauseCommand, .pause)
        bind(c.nextTrackCommand, .next)
        bind(c.previousTrackCommand, .previous)
        c.skipBackwardCommand.addTarget { [weak self] _ in
            Task { @MainActor in if let self { self.perform(.seek(self.position - Double(self.skipBack))) } }
            return .success
        }
        c.skipForwardCommand.addTarget { [weak self] _ in
            Task { @MainActor in if let self { self.perform(.seek(self.position + Double(self.skipForward))) } }
            return .success
        }
        c.togglePlayPauseCommand.addTarget { [weak self] _ in
            Task { @MainActor in self?.togglePlayPause() }
            return .success
        }
        c.changePlaybackPositionCommand.addTarget { [weak self] event in
            guard let event = event as? MPChangePlaybackPositionCommandEvent else { return .commandFailed }
            Task { @MainActor in self?.perform(.seek(event.positionTime)) }
            return .success
        }
        for command in [c.playCommand, c.pauseCommand, c.togglePlayPauseCommand, c.nextTrackCommand,
                        c.previousTrackCommand, c.changePlaybackPositionCommand, c.skipBackwardCommand, c.skipForwardCommand] {
            command.isEnabled = false
        }
    }
}

private extension String {
    /// A stream URL's own query is replaced by the token's.
    var withoutQuery: String { firstIndex(of: "?").map { String(self[..<$0]) } ?? self }
}
