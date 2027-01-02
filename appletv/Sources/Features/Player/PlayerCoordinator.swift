import Foundation
import os
import AVFoundation
import AVKit
import SwiftUI
import UIKit

/// Owns the `AVPlayer`, the `PlaybackService` session and everything that needs the live
/// playhead: heartbeat, skip-intro, autoplay of the next item, the preferred subtitle.
@MainActor
@Observable final class PlayerCoordinator {
    let playback = PlaybackService()
    var player: AVPlayer?
    var recoveringHint = false
    var fatalError = false
    /// The data plane refused the stream for the account's limits: the code of its 403 body.
    var limitCode: String?
    /// Why a live channel stopped for good.
    var liveRefusal: String?
    /// The record and channel actions of a live channel.
    var liveActions: [UIMenuElement] = [] { didSet { applyTransportMenus() } }
    weak var playerViewController: AVPlayerViewController?
    /// Called for a remote `stop` command: mirrors the user backing out of the player.
    var onStopRequested: (() -> Void)?
    /// Watch-party hooks: the party decides what happens at the end, and follows transport changes.
    var partyDriven = false
    var onTimeControlChange: (() -> Void)?
    var onTimeJump: ((Double) -> Void)?
    var onItemEnded: (() -> Void)?
    /// Menus the party adds next to the quality picker.
    var partyMenus: [UIMenu] = [] { didSet { applyTransportMenus() } }

    private var mediaFileId = 0
    private var mediaId = 0
    private var episodeId: Int?
    private var media: Media?
    private var series: SeriesContext?
    /// Queue rows left or without a file here: out of the next-item rule for this player.
    private var spentRows = Set<Int>()
    private var advancing = false

    /// Another title picked over this one leaves its queue row: it must not chain back by itself.
    var handover: PlaybackHandover {
        let current = WatchQueueStore.shared.entries.first { $0.isTitle(mediaId, episodeId) }
        return PlaybackHandover(series: series, spentRows: spentRows.union(current.map { [$0.itemId] } ?? []))
    }

    private var tickTimer: Timer?
    private var stalledObserver: NSObjectProtocol?
    private var endObserver: NSObjectProtocol?
    private var statusObservation: NSKeyValueObservation?
    private var selectionObserver: NSObjectProtocol?
    /// Last audio/subtitle selection the app knows of, to tell a viewer's pick in AVKit's menus
    /// from one the app made itself. Tracking starts once the item is ready.
    private var trackingSelection = false
    private var lastAudio: Int?
    private var lastLegible: LegibleChoice?
    private var rateObservation: NSKeyValueObservation?
    /// Cached once per item so remote commands and the heartbeat read the selection synchronously.
    private var audibleGroup: AVMediaSelectionGroup?
    private var legibleGroup: AVMediaSelectionGroup?
    /// The AVKit selection has been set from the pick, so the menu can be read back as the viewer's.
    private var subtitleApplied = false
    private var burnInOutput: AVPlayerItemLegibleOutput?

    private var autoSkippedIntro = false
    private var skipIntroArmed = false
    private var skipIntroDismissed = false
    private var skipIntroShownAt: Double = 0
    private var skipIntroTarget: Double = 0
    private var contextualKey = ""
    private var qualityMenuKey = ""
    private var lastTickTime: Double = -1
    private let skipIntroRevealSeconds: Double = 10

    private var edlPolicy = EdlPolicy(nil)
    /// Commercial ordinals skipped so far; kept across reloads while the commercial count holds.
    private var skippedCommercials = Set<Int>()
    /// Set by an EDL end; the next play restarts from the start, like a natural end.
    private var edlEnded = false
    /// Kept apart from `player.isMuted`, which the EDL gate drives.
    private var userMuted = false
    private var edlBoundaryObserver: Any?
    private var timeJumpObserver: NSObjectProtocol?
    private var edlNoticeTask: Task<Void, Never>?
    var edlNotice: String?
    /// The skip-ad cue follows the skip-intro cue: revealed on entering an unskipped
    /// commercial (or a seek inside it), filled over `skipIntroRevealSeconds`, then retracted.
    var showSkipCommercial = false
    var skipCommercialProgress: Double = 0
    var skipCommercialSecondsLeft = 0
    var skipCommercialOrdinal: Int?
    /// The break whose cue the viewer closed with Menu: it stays hidden until the next break.
    private var dismissedCommercialOrdinal: Int?
    private var skipCommercialShownAt: Double = 0

    /// Custom skip-intro cue: native `contextualActions` can't show progress and retract with the
    /// transport bar.
    var showSkipIntro = false
    var skipIntroProgress: Double = 0
    var skipIntroSecondsLeft = 0

    init() {
        playback.audioLevel = { [weak self] in (Double(self?.player?.volume ?? 1), self?.userMuted ?? false) }
        playback.hasNext = { [weak self] in self?.upNext != nil }
        playback.onReload = { [weak self] url, position in
            Task { @MainActor in self?.reload(url: url, position: position) }
        }
        playback.onRecoveryStart = { [weak self] reason in
            guard let self else { return nil }
            // AVPlayer drops to .paused once the stream errors out, so the intent is read before the reload.
            self.resumeAfterRecovery = self.stallStart != nil || self.player?.timeControlStatus != .paused
            // A lost sid takes no more events: its open rebuffer becomes the recovery wait on the new sid.
            if reason == "session_lost", let start = self.stallStart {
                self.stallStart = nil
                return start.at
            }
            return self.closeStall() ? Date() : nil
        }
        playback.onLimitRefused = { [weak self] code in
            Task { @MainActor in self?.limitCode = code }
        }
        playback.onLiveRefused = { [weak self] message in
            Task { @MainActor in self?.liveRefusal = message }
        }
        playback.onFatalError = { [weak self] in
            Task { @MainActor in self?.fatalError = true }
        }
    }

    /// The media row, asked a second time once: a flaky link must not start a film without its track preferences.
    private static func fetchMedia(_ id: Int) async throws -> Media {
        do {
            return try await APIClient.shared.get("/api/media/\(id)")
        } catch {
            Log.player.notice("media \(id, privacy: .public) fetch failed, retrying once")
            return try await APIClient.shared.get("/api/media/\(id)")
        }
    }

    private static func fetchSubtitles(_ id: Int) async -> [SubtitleFileRow] {
        (try? await APIClient.shared.get("/api/media/\(id)/subtitles")) ?? []
    }

    // MARK: - Load / reload / teardown

    func load(mediaFileId: Int, mediaId: Int, episodeId: Int?, startAt: Double?, autoplay: Bool = true,
              prerollPaused: Bool = false, launch: LaunchTracks? = nil,
              handover: PlaybackHandover? = nil) async throws {
        prerollOnReady = prerollPaused
        launchTracks = launch
        launchAudioApplied = false
        self.mediaFileId = mediaFileId
        self.mediaId = mediaId
        self.episodeId = episodeId
        // Before the profile is built: the output channel count is only reported under an active session.
        AppAudioSession.acquire(.video, by: self)
        // Independent of each other: media, subtitle rows and the file's stream token go out together.
        async let mediaFetch = Self.fetchMedia(mediaId)
        async let subtitleFetch = Self.fetchSubtitles(mediaId)
        async let tokenFetch = AuthService.shared.ensureStreamToken(mediaFileId: mediaFileId)
        // Without the media the track preferences and next-episode logic would silently drop: fail the load.
        // Every child is awaited before a media failure propagates, so no async let is left unawaited.
        var mediaError: Error?
        do { media = try await mediaFetch } catch { mediaError = error }
        let subtitleRows = await subtitleFetch
        _ = await tokenFetch
        if let mediaError { throw mediaError }
        let queued = WatchQueueStore.shared.entries.contains { $0.isTitle(mediaId, episodeId) }
        series = media.flatMap { SeriesContext.starting($0, episodeId: episodeId, queued: queued, from: handover?.series) }
        spentRows = handover?.spentRows ?? []

        let (url, start) = try await playback.start(
            mediaFileId: mediaFileId, mediaId: mediaId, episodeId: episodeId,
            startAt: startAt, streamInfo: currentFileInfo, subtitleRows: subtitleRows, launch: launchTracks
        )
        let item = Self.makeItem(url: url)
        playback.qoeItem = item
        applyMetadata(to: item)
        let p = AVPlayer(playerItem: item)
        player = p
        let initialSeek = edlStart(start, duration: edlDuration(item))
        attachObservers(to: p, item: item, initialSeek: initialSeek, exact: initialSeek != start)
        armEdl()
        applyPreferredSubtitle(to: item, player: p)
        if autoplay { p.play() } else { p.pause() }
        RemoteControlService.shared.activeCoordinator = self
    }

    /// Opens a live channel, or changes channel in the same player.
    func tune(channelId: Int) async throws {
        AppAudioSession.acquire(.video, by: self)
        fatalError = false
        liveRefusal = nil
        stallStart = nil
        playedOnce = false
        // The channel left stays on screen until the next one answers; its session is already gone.
        player?.pause()
        let url = try await playback.startLive(channelId: channelId)
        let item = Self.makeItem(url: url)
        playback.qoeItem = item
        if let player {
            player.replaceCurrentItem(with: item)
            attachItemObservers(item)
            player.play()
        } else {
            let p = AVPlayer(playerItem: item)
            player = p
            attachObservers(to: p, item: item, initialSeek: nil, exact: false)
            p.play()
        }
    }

    /// Releases the channel's session and empties the player, for a background or a lost tuner.
    func releaseLive() {
        playback.stop()
        player?.replaceCurrentItem(with: nil)
    }

    /// Title, channel and overview of the programme on air, for the transport bar.
    func applyLiveMetadata(title: String, channel: String, overview: String?) {
        var items = [Self.metadataItem(.commonIdentifierTitle, title as NSString),
                     Self.metadataItem(.iTunesMetadataTrackSubTitle, channel as NSString)]
        if let overview, !overview.isEmpty {
            items.append(Self.metadataItem(.commonIdentifierDescription, overview as NSString))
        }
        player?.currentItem?.externalMetadata = items
    }

    /// The live point of the DVR window.
    private var liveEdge: Double? {
        player?.currentItem?.seekableTimeRanges.last.map { CMTimeRangeGetEnd($0.timeRangeValue).seconds }
    }

    private func updateBackToLive(time: Double) {
        // A live player sits a few segments behind the edge by itself.
        let behind = liveEdge.map { $0 - time > 30 } ?? false
        let key = behind ? "liveTv.player.back_to_live" : ""
        guard key != contextualKey else { return }
        contextualKey = key
        playerViewController?.contextualActions = key.isEmpty ? [] : [
            UIAction(title: tr(key)) { [weak self] _ in
                Task { @MainActor in
                    guard let self, let edge = self.liveEdge else { return }
                    _ = await self.player?.seek(to: CMTime(seconds: edge, preferredTimescale: 600))
                    self.player?.play()
                }
            }
        ]
    }

    /// The server re-placed the session (`stream.reload`): reopen it at the playhead.
    func reloadStream(sessionId: String) {
        let position = player?.currentTime().seconds ?? 0
        playback.reloadStream(sessionId: sessionId, position: position.isFinite ? position : 0)
    }

    private func reload(url: URL, position: Double, forcePlay: Bool = false, holdPaused: Bool = false) {
        guard let player else { return }
        let wasPaused = !forcePlay && (resumeAfterRecovery.map { !$0 } ?? (player.timeControlStatus == .paused))
        resumeAfterRecovery = nil
        let item = Self.makeItem(url: url)
        playback.qoeItem = item
        playedOnce = false
        stallStart = nil
        if playback.isLive {
            // A re-opened channel starts at its live point.
            player.replaceCurrentItem(with: item)
            attachItemObservers(item)
        } else {
            applyMetadata(to: item)
            player.replaceCurrentItem(with: item)
            let target = edlStart(position, duration: edlDuration(item))
            place(item, at: target, exact: target != position)
            attachItemObservers(item)
            armEdl()
            applyPreferredSubtitle(to: item, player: player)
        }
        if !wasPaused, !holdPaused { player.play() }
    }

    private static func makeItem(url: URL) -> AVPlayerItem {
        let asset = AVURLAsset(url: url, options: ["AVURLAssetHTTPHeaderFieldsKey": ["X-Fliks-Client": FliksClient.value]])
        if #available(tvOS 18.0, *) { asset.resourceLoader.sendsCommonMediaClientDataAsHTTPHeaders = true }
        return AVPlayerItem(asset: asset)
    }

    /// Rebuffer in flight: set on `.waitingToPlayAtSpecifiedRate` after the first frame, settled on `.playing`.
    private var stallStart: (at: Date, position: Double, variantBitrate: Double?, bufferAheadS: Double?)?
    private var playedOnce = false
    private var resumeAfterRecovery: Bool?
    /// The item posted playbackStalled: AVPlayer gave up waiting and paused itself.
    private var ranDry = false
    /// A seek also waits to buffer: no stall is armed right after a time jump.
    private var lastJumpAt = Date.distantPast

    /// True when a rebuffer was open and has been counted.
    @discardableResult
    private func closeStall() -> Bool {
        guard let start = stallStart else { return false }
        stallStart = nil
        playback.recordStall(position: start.position, durationMs: Int(Date().timeIntervalSince(start.at) * 1000),
                           variantBitrate: start.variantBitrate, bufferAheadS: start.bufferAheadS)
        return true
    }

    private func trackStall(_ player: AVPlayer) {
        let position = player.currentTime().seconds
        switch player.timeControlStatus {
        case .playing:
            playedOnce = true
            ranDry = false
            closeStall()
        case .waitingToPlayAtSpecifiedRate:
            if playedOnce, stallStart == nil, Date().timeIntervalSince(lastJumpAt) > 1,
               player.reasonForWaitingToPlay == .toMinimizeStalls {
                stallStart = (Date(), position, playback.variantBitrate, playback.bufferAhead)
            }
        default:
            // A network error stops AVPlayer instead of waiting: that pause is still the stall.
            if !ranDry { stallStart = nil }
        }
    }

    /// Paused by the viewer. Waiting to play (before the first frame, after a jump) still means to play,
    /// so the watchdog and the heartbeat keep running.
    private var heldPaused: Bool {
        player?.timeControlStatus == .paused && stallStart == nil
    }

    func teardown() {
        closeStall()
        let position = player?.currentTime().seconds ?? 0
        let duration = player?.currentItem?.duration.seconds ?? 0
        let finalSave = playback.notifyStateChange(
            position: position.isFinite ? position : 0, duration: duration.isFinite ? duration : 0, paused: true)
        playback.stop(after: finalSave)
        tickTimer?.invalidate()
        tickTimer = nil
        if let stalledObserver { NotificationCenter.default.removeObserver(stalledObserver) }
        stalledObserver = nil
        if let edlBoundaryObserver, let player { player.removeTimeObserver(edlBoundaryObserver) }
        edlBoundaryObserver = nil
        if let timeJumpObserver { NotificationCenter.default.removeObserver(timeJumpObserver) }
        timeJumpObserver = nil
        edlNoticeTask?.cancel()
        if let endObserver { NotificationCenter.default.removeObserver(endObserver) }
        endObserver = nil
        if let selectionObserver { NotificationCenter.default.removeObserver(selectionObserver) }
        selectionObserver = nil
        statusObservation = nil
        rateObservation = nil
        player?.pause()
        player = nil
        // The panel's view holds this coordinator.
        playerViewController?.customInfoViewControllers = []
        queuePanel = nil
        AppAudioSession.release(.video, by: self)
        if RemoteControlService.shared.activeCoordinator === self { RemoteControlService.shared.activeCoordinator = nil }
    }

    // MARK: - Party accessors

    var currentPosition: Double {
        let t = player?.currentTime().seconds ?? 0
        return t.isFinite ? t : 0
    }
    var itemReady: Bool { player?.currentItem?.status == .readyToPlay }
    /// Held paused by the viewer: a rebuffer that stopped AVPlayer is not.
    var userPaused: Bool { heldPaused }
    var isPlaying: Bool { player?.timeControlStatus != .paused }
    var isBuffering: Bool { player?.timeControlStatus == .waitingToPlayAtSpecifiedRate }
    var currentItemIds: (mediaId: Int, episodeId: Int?) { (mediaId, episodeId) }

    /// Loads the media pipeline without playing, so a paused player shows its first frame.
    func preroll() async {
        guard let player, player.status == .readyToPlay, player.rate == 0 else { return }
        _ = await player.preroll(atRate: 1)
    }

    /// AVKit keeps its spinner over a player that never played: a play and pause in one turn ends it with no frame
    /// advancing, muted against an audio blip.
    private func clearAVKitSpinner() {
        guard let player, player.rate == 0 else { return }
        let muted = player.isMuted
        player.isMuted = true
        player.play()
        player.pause()
        player.isMuted = muted
    }

    /// Opened paused outside a party, which prerolls on its own: preroll once ready and at the start position,
    /// since a seek cancels a preroll.
    private var prerollOnReady = false
    /// A remote handoff's picks: they win over the preferences for this item's first selection.
    private var launchTracks: LaunchTracks?
    /// The handoff's audio pick applies to the first item only: a reload keeps what the viewer chose since.
    private var launchAudioApplied = false
    /// Where an item just opened starts, until it is ready there: a skip on the remote before that would start from 0.
    private var placing: (item: AVPlayerItem, seconds: Double, exact: Bool)? {
        didSet {
            playerViewController?.requiresLinearPlayback = initialSeekPending
            placingPlayPause.isEnabled = initialSeekPending
        }
    }
    var initialSeekPending: Bool { placing != nil }

    /// `requiresLinearPlayback` also takes Play/Pause away from AVKit until the item is ready.
    @ObservationIgnored private(set) lazy var placingPlayPause: UITapGestureRecognizer = {
        let press = UITapGestureRecognizer(target: self, action: #selector(playPauseWhilePlacing))
        press.allowedPressTypes = [NSNumber(value: UIPress.PressType.playPause.rawValue)]
        press.isEnabled = initialSeekPending
        return press
    }()

    @objc private func playPauseWhilePlacing() {
        guard initialSeekPending, let player else { return }
        prerollOnReady = player.rate != 0
        if prerollOnReady { player.pause() } else { player.play() }
    }

    private func place(_ item: AVPlayerItem, at seconds: Double, exact: Bool) {
        placing = (item, seconds, exact)
        seekToPlace {}
    }

    private func seekToPlace(then landed: @escaping @MainActor () -> Void) {
        guard let placing, let player else { return }
        let tolerance = placing.exact ? CMTime.zero : .positiveInfinity
        player.seek(to: Self.seekTime(placing.seconds), toleranceBefore: tolerance, toleranceAfter: tolerance) { _ in
            Task { @MainActor in landed() }
        }
    }

    /// A seek made before the item is ready completes at once, and a press of the remote can still undo it.
    private func settle(_ item: AVPlayerItem) {
        guard let placing, placing.item === item, let player else { return }
        let done = { [weak self] in
            guard let self, self.placing?.item === item else { return }
            self.placing = nil
            self.prerollIfOpenedPaused()
        }
        // An inexact seek lands on a keyframe, a few seconds off.
        if abs(player.currentTime().seconds - placing.seconds) > 15 { seekToPlace(then: done) } else { done() }
    }

    private func prerollIfOpenedPaused() {
        // Before the item can keep up, a play does not start and AVKit keeps its spinner.
        guard prerollOnReady, !initialSeekPending, player?.currentItem?.isPlaybackLikelyToKeepUp == true else { return }
        prerollOnReady = false
        Task {
            await preroll()
            clearAVKitSpinner()
        }
    }

    func partyPlay() { player?.play() }
    func partyPause() { player?.pause() }
    func partySetRate(_ rate: Float) { if player?.rate != 0 { player?.rate = rate } }
    var currentRate: Float { player?.rate ?? 1 }

    /// Moves to `seconds` exactly and waits for the seek to land.
    func partySeek(to seconds: Double) async {
        guard let player else { return }
        placing?.seconds = seconds
        _ = await player.seek(to: Self.seekTime(seconds), toleranceBefore: .zero, toleranceAfter: .zero)
    }

    // MARK: - Now-playing metadata

    /// Title/subtitle/overview for the transport bar's title view and info panel; artwork follows once fetched.
    private func applyMetadata(to item: AVPlayerItem) {
        guard let media else { return }
        var found: (season: Season, episode: Episode)?
        for season in media.seasons ?? [] {
            if let episode = season.episodes.first(where: { $0.id == episodeId }) {
                found = (season, episode)
                break
            }
        }
        let subtitle = found.map { EpisodeDetailView.episodeLabel(season: $0.season, episode: $0.episode) }
            ?? media.year.map { String($0) }
        var items = [Self.metadataItem(.commonIdentifierTitle, media.title as NSString)]
        if let subtitle { items.append(Self.metadataItem(.iTunesMetadataTrackSubTitle, subtitle as NSString)) }
        if let overview = found?.episode.overview ?? media.overview, !overview.isEmpty {
            items.append(Self.metadataItem(.commonIdentifierDescription, overview as NSString))
        }
        let base = items
        item.externalMetadata = base
        guard let url = ImageURL.build(found?.episode.stillUrl ?? media.posterUrl).flatMap(URL.init(string:)) else { return }
        Task {
            // The image endpoint serves JPEG: hand the cached bytes over, no decode and re-encode.
            guard let (data, _) = try? await URLSession.shared.data(from: url),
                  player?.currentItem === item else { return }
            item.externalMetadata = base + [Self.metadataItem(.commonIdentifierArtwork, data as NSData, dataType: kCMMetadataBaseDataType_JPEG)]
        }
    }

    private static func metadataItem(
        _ id: AVMetadataIdentifier, _ value: NSCopying & NSObjectProtocol, dataType: CFString = kCMMetadataBaseDataType_UTF8
    ) -> AVMetadataItem {
        let item = AVMutableMetadataItem()
        item.identifier = id
        item.value = value
        item.dataType = dataType as String
        item.extendedLanguageTag = "und"
        return item
    }

    // MARK: - What plays next

    private var upNext: NextItem? {
        guard !playback.isLive else { return nil }
        return NextItem.after(mediaId: mediaId, episodeId: episodeId,
                       queue: WatchQueueStore.shared.entries.filter { !spentRows.contains($0.itemId) },
                       series: series, partyDriven: partyDriven)
    }

    /// Why the current title is left.
    private enum Departure {
        /// It played out, or the next one follows by itself.
        case ended
        /// The viewer asked for the next: the title leaves the queue.
        case skipped
        /// The viewer picked a queued row: this one stays queued and unfinished.
        case picked
    }

    /// The queue as a tab of the system info panel, once something else waits in it. A party ignores the queue.
    private func updateQueuePanel() {
        guard !partyDriven, queuePanel == nil, let playerViewController,
              WatchQueueStore.shared.entries.contains(where: { !$0.isTitle(mediaId, episodeId) }) else { return }
        let panel = UIHostingController(rootView: PlayerQueuePanel(coordinator: self))
        panel.title = tr("queue.title")
        panel.preferredContentSize = CGSize(width: 0, height: 420)
        queuePanel = panel
        playerViewController.customInfoViewControllers = [panel]
    }

    private var queuePanel: UIViewController?

    /// A row picked in the panel.
    func play(_ row: PlaylistItem) async {
        guard !advancing, !partyDriven else { return }
        advancing = true
        defer { advancing = false }
        await openQueued(row.entry, leaving: .picked)
    }

    /// False for a row without a file: it is out of the rule for this player.
    @discardableResult
    private func openQueued(_ row: WatchQueueEntry, leaving: Departure) async -> Bool {
        let found: Int?
        do {
            found = try await WatchQueueStore.shared.fileId(mediaId: row.mediaId, episodeId: row.episodeId)
        } catch {
            // A failed request says nothing about the file: the row stays for the next try.
            NotificationToastService.shared.show(tr("player.next_unavailable"))
            return true
        }
        guard let fileId = found else {
            spentRows.insert(row.itemId)
            NotificationToastService.shared.show(tr("player.next_unavailable"))
            return false
        }
        // No start: a queued title resumes where it was left.
        await advance(to: fileId, mediaId: row.mediaId, episodeId: row.episodeId, startAt: nil,
                      queued: true, leaving: leaving)
        return true
    }

    /// Plays `upNext`, past the rows without a file. `skipped`: the viewer asked for it.
    private func playNext(skipped: Bool) async {
        guard !advancing else { return }
        advancing = true
        defer { advancing = false }
        let leaving: Departure = skipped ? .skipped : .ended
        while let next = upNext {
            switch next {
            case let .episode(nextMedia, fileId, nextEpisode):
                guard skipped || AppSettingsStore.shared.autoPlayNext else { return }
                return await advance(to: fileId, mediaId: nextMedia, episodeId: nextEpisode, startAt: 0, queued: false,
                                     leaving: leaving)
            case let .queued(row):
                if await openQueued(row, leaving: leaving) { return }
            }
        }
    }

    private func advance(to fileId: Int, mediaId newMediaId: Int, episodeId newEpisodeId: Int?, startAt: Double?,
                         queued: Bool, leaving: Departure) async {
        guard player != nil else { return }
        let seconds = player?.currentItem?.duration.seconds ?? 0
        let duration = seconds.isFinite ? seconds : 0
        if leaving == .picked || (leaving == .skipped && episodeId == nil) {
            // It keeps its resume position: the server marks it watched only if it got that far.
            playback.stop(after: playback.notifyStateChange(position: currentPosition, duration: duration, paused: true))
        } else if duration > 0 {
            playback.stop(after: playback.markComplete(duration: duration))
        }
        let left = WatchQueueStore.shared.entries.first { $0.isTitle(mediaId, episodeId) }
        if let left {
            spentRows.insert(left.itemId)
            if leaving == .skipped, !partyDriven { Task { await WatchQueueStore.shared.remove(itemId: left.itemId) } }
        }
        if await openItem(mediaFileId: fileId, mediaId: newMediaId, episodeId: newEpisodeId, startAt: startAt,
                          play: true, queued: queued) == .failed {
            Log.player.error("the next title could not start")
            fatalError = true
        }
    }

    enum OpenResult { case started, failed, superseded }

    /// Switches to another file, of another media when a party moves on. `superseded`: the viewer left
    /// or a newer start took over, which is no failure.
    func openItem(mediaFileId: Int, mediaId newMediaId: Int, episodeId: Int?, startAt: Double? = 0,
                  play: Bool, queued: Bool = false) async -> OpenResult {
        playback.stop()
        launchTracks = nil
        self.mediaFileId = mediaFileId
        self.episodeId = episodeId
        autoSkippedIntro = false
        skipIntroArmed = false
        skipIntroDismissed = false
        showSkipIntro = false
        showSkipCommercial = false
        skipCommercialOrdinal = nil
        dismissedCommercialOrdinal = nil
        contextualKey = ""
        playerViewController?.contextualActions = []
        qualityMenuKey = ""
        lastTickTime = -1
        skippedCommercials = []
        audibleGroup = nil
        legibleGroup = nil
        var subtitleRows = playback.subtitleRows
        if newMediaId != mediaId {
            mediaId = newMediaId
            async let mediaFetch = Self.fetchMedia(newMediaId)
            async let subtitleFetch = Self.fetchSubtitles(newMediaId)
            let fetched = try? await mediaFetch
            let subtitles = await subtitleFetch
            // A teardown during the fetch stopped the service: starting it again would mint a session nobody stops.
            guard player != nil else { return .superseded }
            guard let fetched else { return .failed }
            media = fetched
            subtitleRows = subtitles
        }
        series = media.flatMap { SeriesContext.starting($0, episodeId: episodeId, queued: queued, from: series) }
        let started: (url: URL, startAt: Double)
        do {
            started = try await playback.start(
                mediaFileId: mediaFileId, mediaId: newMediaId, episodeId: episodeId,
                startAt: startAt, streamInfo: currentFileInfo, subtitleRows: subtitleRows
            )
        } catch is CancellationError {
            return .superseded
        } catch {
            return .failed
        }
        reload(url: started.url, position: started.startAt, forcePlay: play, holdPaused: !play)
        return .started
    }

    // MARK: - Observers

    private func attachObservers(to player: AVPlayer, item: AVPlayerItem, initialSeek: Double?, exact: Bool) {
        if let initialSeek { place(item, at: initialSeek, exact: exact) }
        // A periodic time observer stops while the picture is frozen; the watchdog and heartbeat must not.
        tickTimer = Timer.scheduledTimer(withTimeInterval: 1, repeats: true) { [weak self] _ in
            Task { @MainActor in
                guard let self, let t = self.player?.currentTime().seconds else { return }
                self.onTick(time: t)
            }
        }
        rateObservation = player.observe(\.timeControlStatus, options: [.new]) { [weak self] player, _ in
            let position = player.currentTime().seconds
            let duration = player.currentItem?.duration.seconds ?? 0
            Task { @MainActor in
                guard let self else { return }
                self.trackStall(player)
                self.onTimeControlChange?()
                if self.edlEnded, self.player?.timeControlStatus != .paused { self.restartAfterEdlEnd() }
                self.playback.notifyStateChange(
                    position: position.isFinite ? position : 0,
                    duration: duration.isFinite ? duration : 0,
                    paused: self.heldPaused,
                    audioTrackIndex: self.currentAudioTrackIndex(),
                    subtitleTrackIndex: self.currentSubtitleTrackIndex(),
                    subtitleId: self.currentSubtitleId()
                )
            }
        }
        attachItemObservers(item)
    }

    private func attachItemObservers(_ item: AVPlayerItem) {
        audibleGroup = nil
        legibleGroup = nil
        trackingSelection = false
        subtitleApplied = false
        burnInOutput = nil
        lastAudio = nil
        lastLegible = nil
        if let selectionObserver { NotificationCenter.default.removeObserver(selectionObserver) }
        selectionObserver = NotificationCenter.default.addObserver(
            forName: AVPlayerItem.mediaSelectionDidChangeNotification, object: item, queue: .main
        ) { [weak self] _ in
            Task { @MainActor in self?.selectionDidChange() }
        }
        Task {
            let group = try? await item.asset.loadMediaSelectionGroup(for: .audible)
            guard player?.currentItem === item else { return }
            audibleGroup = group
            if !launchAudioApplied, let id = launchTracks?.audioId, let group, let option = matchOption(id, in: group) {
                item.select(option, in: group)
                lastAudio = currentAudioTrackIndex()
                launchAudioApplied = true
            }
        }
        if let timeJumpObserver { NotificationCenter.default.removeObserver(timeJumpObserver) }
        timeJumpObserver = NotificationCenter.default.addObserver(
            forName: AVPlayerItem.timeJumpedNotification, object: item, queue: .main
        ) { [weak self] _ in
            Task { @MainActor in
                guard let self else { return }
                self.stallStart = nil
                self.lastJumpAt = Date()
                guard let t = self.player?.currentTime().seconds, t.isFinite else { return }
                self.onTimeJump?(t)
                self.enforceEdl(at: t)
            }
        }
        if let stalledObserver { NotificationCenter.default.removeObserver(stalledObserver) }
        ranDry = false
        stalledObserver = NotificationCenter.default.addObserver(
            forName: AVPlayerItem.playbackStalledNotification, object: item, queue: .main
        ) { [weak self] _ in
            Task { @MainActor in
                guard let self, let player = self.player, self.playedOnce else { return }
                self.ranDry = true
                if self.stallStart == nil {
                    self.stallStart = (Date(), player.currentTime().seconds, self.playback.variantBitrate,
                                       self.playback.bufferAhead)
                }
            }
        }
        if let endObserver { NotificationCenter.default.removeObserver(endObserver) }
        endObserver = NotificationCenter.default.addObserver(
            forName: .AVPlayerItemDidPlayToEndTime, object: item, queue: .main
        ) { [weak self] _ in
            Task { @MainActor in self?.onEnded() }
        }
        statusObservation = item.observe(\.status, options: [.initial, .new]) { [weak self] item, _ in
            if item.status == .readyToPlay { Task { @MainActor in self?.settle(item) } }
            guard item.status == .failed else { return }
            Task { @MainActor in
                let position = self?.player?.currentTime().seconds ?? 0
                self?.playback.handleItemFailed(position: position.isFinite ? position : 0)
            }
        }
    }

    private func onTick(time: Double) {
        guard time.isFinite else { return }
        let durationRaw = player?.currentItem?.duration.seconds ?? 0
        let duration = durationRaw.isFinite ? durationRaw : 0
        playback.tick(position: time, duration: duration, paused: heldPaused, audioTrackIndex: currentAudioTrackIndex(),
                      subtitleTrackIndex: currentSubtitleTrackIndex(), subtitleId: currentSubtitleId())
        recoveringHint = playback.recovering
        if !trackingSelection, player?.currentItem?.status == .readyToPlay {
            trackingSelection = true
            lastAudio = currentAudioTrackIndex()
            lastLegible = currentLegibleChoice()
        }
        prerollIfOpenedPaused()
        selectionDidChange() // backup for a missed notification

        // A jump larger than normal playback advance is a seek — re-arm cues.
        let seeked = lastTickTime >= 0 && abs(time - lastTickTime) > 1.5
        lastTickTime = time

        if playedOnce { applyIntro(time: time, seeked: seeked) }
        updateSkipCommercial(at: time, seeked: seeked)
        if playback.isLive {
            updateBackToLive(time: time)
        } else {
            updateContextualActions(time: time, duration: duration)
            updateQualityMenu()
            updateQueuePanel()
        }
    }

    /// Only once the item has played: until then the clock can read 0, inside an intro the resume is past.
    private func applyIntro(time: Double, seeked: Bool) {
        if let intro = playback.info?.markers?.intro, autoSkipIntro, !autoSkippedIntro,
           time >= intro.startSeconds, time < intro.endSeconds {
            autoSkippedIntro = true
            player?.seek(to: CMTime(seconds: intro.endSeconds, preferredTimescale: 600))
        }
        updateSkipIntro(time: time, seeked: seeked)
    }

    /// A party seeks for everyone: skips stay a button there, never automatic.
    private var autoSkipIntro: Bool { AppSettingsStore.shared.autoSkipIntro && !partyDriven }
    private var autoSkipCommercials: Bool { edlPolicy.autoSkipCommercials && !partyDriven }

    /// Reveals the cue on entering the intro window (or seeking inside it), fills its progress
    /// over `skipIntroRevealSeconds`, then retracts; a seek restarts the timer.
    private func updateSkipIntro(time: Double, seeked: Bool) {
        guard let intro = playback.info?.markers?.intro, !autoSkipIntro,
              time >= intro.startSeconds, time < intro.endSeconds else {
            skipIntroArmed = false
            showSkipIntro = false
            skipIntroDismissed = false
            return
        }
        // After an explicit skip, stay hidden until we leave the window — the
        // skip-seek would otherwise be read as a seek and re-arm the counter.
        if skipIntroDismissed { showSkipIntro = false; return }
        if !skipIntroArmed || seeked {
            skipIntroArmed = true
            skipIntroShownAt = time
            skipIntroTarget = intro.endSeconds
        }
        let elapsed = time - skipIntroShownAt
        showSkipIntro = elapsed < skipIntroRevealSeconds
        skipIntroProgress = min(1, max(0, elapsed / skipIntroRevealSeconds))
        skipIntroSecondsLeft = max(0, Int(ceil(skipIntroRevealSeconds - elapsed)))
    }

    /// Menu on a skip cue closes the cue and leaves the player open.
    func dismissSkipCue() {
        if showSkipCommercial { dismissedCommercialOrdinal = skipCommercialOrdinal } else if showSkipIntro { skipIntroDismissed = true }
        showSkipIntro = false
        showSkipCommercial = false
    }

    func skipIntro() {
        skipIntroDismissed = true
        player?.seek(to: CMTime(seconds: skipIntroTarget, preferredTimescale: 600))
        showSkipIntro = false
        skipIntroArmed = false
    }

    // MARK: - EDL

    private func edlDuration(_ item: AVPlayerItem? = nil) -> Double {
        let d = (item ?? player?.currentItem)?.duration.seconds ?? 0
        if d.isFinite, d > 0 { return d }
        return playback.info?.durationSeconds ?? .infinity
    }

    /// One boundary observer on every skip start and mute edge; replaces any previous one.
    private func armEdl() {
        guard let player else { return }
        if let edlBoundaryObserver { player.removeTimeObserver(edlBoundaryObserver) }
        edlBoundaryObserver = nil
        applyMuteGate()
        let times = Set(edlPolicy.skips.map(\.start) + edlPolicy.muteEdges + edlPolicy.cueEdges).sorted()
        guard !times.isEmpty else { return }
        edlBoundaryObserver = player.addBoundaryTimeObserver(
            forTimes: times.map { NSValue(time: CMTime(seconds: $0, preferredTimescale: 600)) }, queue: .main
        ) { [weak self] in
            Task { @MainActor in
                guard let self, let t = self.player?.currentTime().seconds, t.isFinite else { return }
                self.enforceEdl(at: t + 0.02)
            }
        }
    }

    /// 90 kHz keeps a seek within a frame of the target, so it never lands short of a range end.
    private static func seekTime(_ seconds: Double) -> CMTime {
        CMTime(seconds: seconds, preferredTimescale: 90000)
    }

    /// Rebuilds the policy from the current playback info and returns the position to start
    /// at; a start inside a range moves to its end and shows the notice.
    private func edlStart(_ position: Double, duration: Double) -> Double {
        let before = edlPolicy.commercialCount
        edlPolicy = EdlPolicy(
            playback.info?.edl,
            autoSkipCommercials: AuthService.shared.currentUser?.edlAutoSkipCommercials ?? true)
        if edlPolicy.commercialCount != before { skippedCommercials.removeAll() }
        edlEnded = false
        switch edlPolicy.resolve(position, duration: duration, skipped: &skippedCommercials) {
        case .seek(let to, let action):
            showEdlNotice(action)
            updateSkipCommercial(at: to)
            return to
        case .end:
            showSkipCommercial = false
            Task { @MainActor [weak self] in
                self?.player?.pause()
                self?.edlEnded = true
                self?.onEnded()
            }
            return position
        case .none:
            updateSkipCommercial(at: position)
            return position
        }
    }

    /// Skips or ends at `position` when a range covers it, then re-gates the mute.
    private func enforceEdl(at position: Double) {
        guard let player else { return }
        let resolution: EdlPolicy.Resolution = partyDriven ? .none : edlPolicy.resolve(position, duration: edlDuration(), skipped: &skippedCommercials)
        switch resolution {
        case .seek(let to, let action):
            showEdlNotice(action)
            showSkipCommercial = false
            placing?.seconds = to
            player.seek(to: Self.seekTime(to),
                        toleranceBefore: .zero, toleranceAfter: .zero) { [weak self] _ in
                Task { @MainActor in
                    self?.applyMuteGate()
                    self?.updateSkipCommercial(at: to)
                }
            }
            return
        case .end:
            showSkipCommercial = false
            player.pause()
            edlEnded = true
            onEnded()
        case .none:
            updateSkipCommercial(at: position)
        }
        applyMuteGate()
    }

    private func updateSkipCommercial(at t: Double, seeked: Bool = false) {
        guard !autoSkipCommercials,
              let o = edlPolicy.commercialOrdinal(at: t, skipped: skippedCommercials) else {
            skipCommercialOrdinal = nil
            if showSkipCommercial { showSkipCommercial = false }
            return
        }
        if o != skipCommercialOrdinal || seeked {
            skipCommercialOrdinal = o
            skipCommercialShownAt = t
        }
        if o == dismissedCommercialOrdinal {
            if showSkipCommercial { showSkipCommercial = false }
            return
        }
        let elapsed = t - skipCommercialShownAt
        let show = elapsed < skipIntroRevealSeconds
        if show != showSkipCommercial { showSkipCommercial = show }
        skipCommercialProgress = min(1, max(0, elapsed / skipIntroRevealSeconds))
        skipCommercialSecondsLeft = max(0, Int(ceil(skipIntroRevealSeconds - elapsed)))
    }

    func skipCommercial() {
        guard let player, case let t = player.currentTime().seconds, t.isFinite else { return }
        showSkipCommercial = false
        switch edlPolicy.skipCommercial(at: t, duration: edlDuration(), skipped: &skippedCommercials) {
        case .seek(let to, _):
            player.seek(to: Self.seekTime(to), toleranceBefore: .zero, toleranceAfter: .zero) { [weak self] _ in
                Task { @MainActor in
                    self?.applyMuteGate()
                    self?.updateSkipCommercial(at: to)
                }
            }
        case .end:
            player.pause()
            edlEnded = true
            onEnded()
        case .none:
            break
        }
    }

    private func restartAfterEdlEnd() {
        edlEnded = false
        var to = 0.0
        if case .seek(let t, let action) = edlPolicy.resolve(0, duration: edlDuration(), skipped: &skippedCommercials) {
            showEdlNotice(action)
            to = t
        }
        player?.seek(to: Self.seekTime(to), toleranceBefore: .zero, toleranceAfter: .zero)
    }

    private func applyMuteGate() {
        guard let player else { return }
        let t = player.currentTime().seconds
        player.isMuted = userMuted || (t.isFinite && edlPolicy.isMuted(at: t))
    }

    private func showEdlNotice(_ action: String) {
        edlNotice = tr(action == "commercial" ? "player.edl.skipped_commercial" : "player.edl.skipped_cut")
        edlNoticeTask?.cancel()
        edlNoticeTask = Task {
            try? await Task.sleep(for: .seconds(3))
            if !Task.isCancelled { edlNotice = nil }
        }
    }

    private func onEnded() {
        if partyDriven {
            onItemEnded?()
            return
        }
        // The old picture can end while the next title opens.
        guard !advancing, upNext != nil else { return }
        Task { await playNext(skipped: false) }
    }

    /// The next item as a native contextual action; reassigned only when its label changes,
    /// or tvOS re-presents the button every tick.
    private func updateContextualActions(time: Double, duration: Double) {
        let next = !partyDriven && duration > 0 && duration - time < 30 ? upNext : nil
        let key = next?.labelKey ?? ""
        guard key != contextualKey else { return }
        contextualKey = key
        guard !key.isEmpty else {
            playerViewController?.contextualActions = []
            return
        }
        playerViewController?.contextualActions = [
            UIAction(title: tr(key)) { [weak self] _ in
                Task { @MainActor in await self?.playNext(skipped: true) }
            }
        ]
    }

    /// Quality picker in the transport bar, next to the system audio/subtitle buttons.
    /// Rebuilt only when the rung list or the active rung changes, like `contextualActions`.
    private func updateQualityMenu() {
        guard playerViewController != nil else { return }
        let options = playback.qualityOptions
        let active = playback.qualityId
        let key = options.count > 1 ? active + "|" + options.map(\.id).joined(separator: ",") : ""
        guard key != qualityMenuKey else { return }
        qualityMenuKey = key
        guard !key.isEmpty else {
            qualityMenu = nil
            applyTransportMenus()
            return
        }
        let actions = options.map { option -> UIAction in
            let action = UIAction(title: option.label, state: option.id == active ? .on : .off) { [weak self] _ in
                Task { @MainActor in self?.selectQuality(option.id) }
            }
            if option.lowBandwidth == true { action.subtitle = tr("player.low_bandwidth") }
            return action
        }
        qualityMenu = UIMenu(title: tr("player.quality"), image: UIImage(systemName: "slider.horizontal.3"), children: actions)
        applyTransportMenus()
    }

    private var qualityMenu: UIMenu?

    func applyTransportMenus() {
        var menus: [UIMenuElement] = []
        if let qualityMenu { menus.append(qualityMenu) }
        playerViewController?.transportBarCustomMenuItems = menus + partyMenus + liveActions
    }

    private func selectQuality(_ id: String) {
        guard let player else { return }
        let position = player.currentTime().seconds
        playback.selectQuality(id, position: position.isFinite ? position : 0)
    }

    // MARK: - Subtitle preference

    /// What AVKit's menu shows, to tell the viewer's change from the app's own.
    private enum LegibleChoice: Equatable {
        case off
        case option(Int)
    }

    /// Nil until the item's legible group has loaded.
    private func currentLegibleChoice() -> LegibleChoice? {
        guard legibleGroup != nil else { return nil }
        guard let index = currentSubtitleTrackIndex() else { return .off }
        return .option(index)
    }

    /// Puts the viewer's pick on the new item: its text rendition in the HLS `SUBTITLES` group, else none.
    private func applyPreferredSubtitle(to item: AVPlayerItem, player: AVPlayer) {
        player.appliesMediaSelectionCriteriaAutomatically = false
        Task {
            guard let group = try? await item.asset.loadMediaSelectionGroup(for: .legible),
                  player.currentItem === item else { return }
            legibleGroup = group
            if case .text(let index, _)? = playback.subtitlePick, group.options.indices.contains(index) {
                item.select(group.options[index], in: group)
            } else {
                item.select(nil, in: group)
            }
            lastLegible = currentLegibleChoice()
            subtitleApplied = true
            syncBurnInRendering(item)
        }
    }

    /// The burned-in track stays selected so AVKit's menu checks it, but its WebVTT rendition is not drawn.
    /// Every burn-in flip replaces the item, so the output is never removed.
    private func syncBurnInRendering(_ item: AVPlayerItem) {
        let tracks = legibleGroup.map(subtitleTracks(in:)) ?? []
        let selected = currentSubtitleTrackIndex().flatMap { tracks.indices.contains($0) ? tracks[$0].burnInId : nil }
        let hide = playback.negotiatedBurnIn != nil && selected == playback.negotiatedBurnIn
        guard hide, burnInOutput == nil else { return }
        let output = AVPlayerItemLegibleOutput()
        output.suppressesPlayerRendering = true
        item.add(output)
        burnInOutput = output
    }

    /// The menu's selection is the viewer's pick; a different burn-in renegotiates the session.
    private func syncSubtitlePick() {
        guard subtitleApplied, let group = legibleGroup, let item = player?.currentItem else { return }
        let pick = TrackSelection.menuPick(selected: currentSubtitleTrackIndex(), tracks: subtitleTracks(in: group),
                                           current: playback.subtitlePick)
        let position = player?.currentTime().seconds ?? 0
        playback.selectSubtitle(pick, position: position.isFinite ? position : 0)
        syncBurnInRendering(item)
    }

    /// Remembers a change the app didn't make itself: the viewer's pick in AVKit's menus, or a remote
    /// command. The app's own selections update `lastAudio`/`lastLegible` beforehand, so they never save.
    private func selectionDidChange() {
        guard trackingSelection else { return }
        let audio = currentAudioTrackIndex()
        if let audio, let lastAudio, audio != lastAudio { rememberAudio(audio) }
        if audio != nil { lastAudio = audio }
        let legible = currentLegibleChoice()
        if let legible, let lastLegible, legible != lastLegible { rememberSubtitle(legible) }
        if legible != nil { lastLegible = legible }
        syncSubtitlePick()
    }

    private func rememberAudio(_ index: Int) {
        guard let streams = currentFileInfo?.audio, streams.indices.contains(index) else { return }
        AppSettingsStore.shared.rememberAudio(TrackSelection.rememberedAudioKey(streams[index]), for: mediaId)
    }

    private func rememberSubtitle(_ choice: LegibleChoice) {
        let value: String
        switch choice {
        case .off:
            value = "off"
        case .option(let index):
            guard let group = legibleGroup, case let tracks = subtitleTracks(in: group), tracks.indices.contains(index)
            else { return }
            value = TrackSelection.rememberedSubtitleValue(tracks[index])
        }
        AppSettingsStore.shared.rememberSubtitle(value, for: mediaId)
    }

    private var currentFileInfo: MediaFileInfo? {
        media?.files?.first { $0.id == mediaFileId }?.streamInfo
    }

    /// Metadata of the group's renditions by position. Embedded tracks lead, so a
    /// missing or extra sidecar row only trims the tail.
    private func subtitleTracks(in group: AVMediaSelectionGroup) -> [SubtitleTrack] {
        let tracks = TrackSelection.subtitleTracks(
            embedded: currentFileInfo?.subtitles ?? [],
            external: playback.subtitleRows.filter { $0.mediaFileId == mediaFileId }
        )
        return Array(tracks.prefix(group.options.count))
    }

    // MARK: - Remote control

    private func currentAudioTrackIndex() -> Int? {
        guard let group = audibleGroup, let item = player?.currentItem,
              let selected = item.currentMediaSelection.selectedMediaOption(in: group)
        else { return nil }
        return group.options.firstIndex(of: selected)
    }

    private func currentSubtitleTrackIndex() -> Int? {
        guard let group = legibleGroup, let item = player?.currentItem,
              let selected = item.currentMediaSelection.selectedMediaOption(in: group)
        else { return nil }
        return group.options.firstIndex(of: selected)
    }

    /// Selected subtitle in the controllers' id scheme; nil when off.
    private func currentSubtitleId() -> String? {
        guard let group = legibleGroup, let index = currentSubtitleTrackIndex() else { return nil }
        let tracks = subtitleTracks(in: group)
        return tracks.indices.contains(index) ? tracks[index].id : nil
    }

    /// Applies one polled `remote.command` (absolute semantics, no toggles except `playpause`),
    /// then forces an ack heartbeat so the controller sees `lastCmdId`, for a refused command as for an applied one.
    func applyRemoteCommand(_ cmd: RemoteCommand) {
        guard let player, let item = player.currentItem else {
            RemoteControlService.shared.refuse(cmd, "no_player")
            return
        }
        var refused: String?
        switch cmd.action {
        case "play": player.play()
        case "pause": player.pause()
        case "playpause":
            if player.timeControlStatus == .playing { player.pause() } else { player.play() }
        case "seek":
            guard let seconds = cmd.positionSeconds else {
                Log.remote.notice("seek without positionSeconds (\(cmd.cmdId, privacy: .public)), ignoring")
                refused = "bad_args"
                break
            }
            placing?.seconds = seconds
            player.seek(to: CMTime(seconds: seconds, preferredTimescale: 600))
        case "volume":
            guard let level = cmd.level else {
                Log.remote.notice("volume without level (\(cmd.cmdId, privacy: .public)), ignoring")
                refused = "bad_args"
                break
            }
            player.volume = Float(level)
        case "mute":
            guard let muted = cmd.muted else {
                Log.remote.notice("mute without a muted flag (\(cmd.cmdId, privacy: .public)), ignoring")
                refused = "bad_args"
                break
            }
            userMuted = muted
            applyMuteGate()
        case "stop":
            onStopRequested?()
        case "next":
            guard upNext != nil else {
                Log.remote.notice("next with nothing to play, ignoring")
                refused = "no_next"
                break
            }
            Task { await playNext(skipped: true) }
        case "audio":
            guard let group = audibleGroup, let option = matchOption(cmd.trackId, in: group) else {
                Log.remote.notice("audio track \(cmd.trackId ?? "nil", privacy: .public) not found (\(cmd.cmdId, privacy: .public)), ignoring")
                refused = "no_track"
                break
            }
            item.select(option, in: group)
            selectionDidChange()
        case "subtitle":
            guard let group = legibleGroup else {
                Log.remote.notice("no subtitle group loaded yet, dropping \(cmd.cmdId, privacy: .public)")
                refused = "no_track"
                break
            }
            if let subtitleId = cmd.subtitleId {
                guard let option = matchOption(subtitleId, in: group) else {
                    Log.remote.notice("subtitle track \(subtitleId, privacy: .public) not found (\(cmd.cmdId, privacy: .public)), ignoring")
                    refused = "no_track"
                    break
                }
                item.select(option, in: group)
            } else {
                item.select(nil, in: group) // nil/absent subtitleId means off
            }
            selectionDidChange()
        case "quality":
            guard let id = cmd.qualityId, playback.qualityOptions.contains(where: { $0.id == id }) else {
                Log.remote.notice("quality \(cmd.qualityId ?? "nil", privacy: .public) not offered (\(cmd.cmdId, privacy: .public)), ignoring")
                refused = "no_quality"
                break
            }
            selectQuality(id)
        default:
            Log.remote.notice("unknown action \(cmd.action, privacy: .public) (\(cmd.cmdId, privacy: .public)), ignoring")
            refused = "unsupported_action"
        }
        // A refused command is acked too, with its reason: the controller must not read a refusal as a dead device.
        RemoteControlService.shared.settle(cmd.cmdId, refused: refused)
        let position = player.currentTime().seconds
        let duration = item.duration.seconds
        playback.notifyStateChange(
            position: position.isFinite ? position : 0,
            duration: duration.isFinite ? duration : 0,
            paused: heldPaused,
            audioTrackIndex: currentAudioTrackIndex(),
            subtitleTrackIndex: currentSubtitleTrackIndex(),
            subtitleId: currentSubtitleId()
        )
    }

    /// Matches the controller's own id space first (see `houseIndex`); falls
    /// back to a language tag, then a bare numeric option index.
    private func matchOption(_ id: String?, in group: AVMediaSelectionGroup) -> AVMediaSelectionOption? {
        guard let id else { return nil }
        if let index = houseIndex(for: id, in: group), group.options.indices.contains(index) {
            return group.options[index]
        }
        if let wanted = TrackSelection.canonicalLanguage(id),
           let byTag = group.options.first(where: { TrackSelection.canonicalLanguage($0.extendedLanguageTag) == wanted }) {
            return byTag
        }
        if let index = Int(id), group.options.indices.contains(index) { return group.options[index] }
        return nil
    }

    /// `audio-<i>` is the index into `streamInfo.audio`, the backend's AUDIO rendition
    /// order; a subtitle id is its position in the `subs` group (see `subtitleTracks`).
    private func houseIndex(for id: String, in group: AVMediaSelectionGroup) -> Int? {
        if id.hasPrefix("audio-") { return Int(id.dropFirst("audio-".count)) }
        return subtitleTracks(in: group).firstIndex { $0.id == id }
    }
}
