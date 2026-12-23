import ActivityKit
import Capacitor
import AVFoundation
import Network
import UIKit
import UserNotifications

/// Holds the completion handlers iOS hands us when it relaunches the app in the
/// background to finish delivering events for our background `URLSession`s.
///
/// `AppDelegate.application(_:handleEventsForBackgroundURLSession:)` stores one
/// here; the session's `urlSessionDidFinishEvents(forBackgroundURLSession:)`
/// delegate callback invokes and clears it once all queued events have been
/// dispatched. Failing to call it makes the OS consider the app misbehaving and
/// throttles future background transfers. Keyed by the session identifier so a
/// stray handler for another session can't be consumed by ours.
enum BackgroundDownloadCompletion {
    static let sessionIdentifier = "media.fliks.app.download"
    /// A session's cellular access is fixed at creation: Wi-Fi-only transfers have their own.
    static let wifiSessionIdentifier = "media.fliks.app.download.wifi"
    static var handlers: [String: () -> Void] = [:]

    static func finish(_ identifier: String) {
        handlers.removeValue(forKey: identifier)?()
    }
}

/**
 * Capacitor plugin for offline HLS downloads on iOS — the AVFoundation
 * counterpart of the Android `DownloadNotificationPlugin` (ExoPlayer).
 *
 * Downloads run through a single background `AVAssetDownloadURLSession`, so the
 * OS keeps them alive while the app is suspended, the screen is locked, or the
 * app is terminated — no foreground service or idle-timer juggling is needed
 * (that is the iOS-idiomatic equivalent of Android's foreground download
 * service that also blocks device sleep). Each finished download is a local
 * `.movpkg` bundle that `AVURLAsset` plays natively offline.
 *
 * Contract shared with the WebView / Android (see download-notification.service.ts):
 * Transfers are capped at `maxConcurrentDownloads`; the rest wait in `pending`
 * and report as `queued`. An auto-download playlist can enqueue a dozen items
 * in one pass, and a dozen concurrent HLS transfers just thrash the network and
 * the disk without finishing any of them sooner.
 *
 *   methods  startDownload / removeDownload / getDownloads / isDownloaded
 *            / getOfflineUrl / setActivityCopy / getFreeSpace / consumeOpenDownloads / allowMobileData
 *   events   downloadProgress | downloadComplete | downloadFailed
 *            each carrying what `describe` gives
 */
@objc(DownloadNotification)
public class DownloadPlugin: CAPPlugin, CAPBridgedPlugin, AVAssetDownloadDelegate {
    public let identifier = "DownloadNotification"
    public let jsName = "DownloadNotification"
    public let pluginMethods: [CAPPluginMethod] = [
        CAPPluginMethod(name: "startDownload", returnType: CAPPluginReturnPromise),
        CAPPluginMethod(name: "removeDownload", returnType: CAPPluginReturnPromise),
        CAPPluginMethod(name: "getDownloads", returnType: CAPPluginReturnPromise),
        CAPPluginMethod(name: "isDownloaded", returnType: CAPPluginReturnPromise),
        CAPPluginMethod(name: "getOfflineUrl", returnType: CAPPluginReturnPromise),
        CAPPluginMethod(name: "getPartialCopy", returnType: CAPPluginReturnPromise),
        CAPPluginMethod(name: "pauseDownload", returnType: CAPPluginReturnPromise),
        CAPPluginMethod(name: "resumeDownload", returnType: CAPPluginReturnPromise),
        CAPPluginMethod(name: "setActivityCopy", returnType: CAPPluginReturnPromise),
        CAPPluginMethod(name: "setMaxConcurrentDownloads", returnType: CAPPluginReturnPromise),
        CAPPluginMethod(name: "setWifiOnly", returnType: CAPPluginReturnPromise),
        CAPPluginMethod(name: "allowMobileData", returnType: CAPPluginReturnPromise),
        CAPPluginMethod(name: "dismissActivity", returnType: CAPPluginReturnPromise),
        CAPPluginMethod(name: "setServerDown", returnType: CAPPluginReturnPromise),
        CAPPluginMethod(name: "getDownloadSize", returnType: CAPPluginReturnPromise),
        CAPPluginMethod(name: "getFreeSpace", returnType: CAPPluginReturnPromise),
        CAPPluginMethod(name: "consumeOpenDownloads", returnType: CAPPluginReturnPromise),
    ]

    /// Concurrent transfers. HLS aggregate downloads are segment-chatty, so a
    /// wide queue slows every item down instead of finishing any of them. The
    /// WebView pushes the user's setting over `setMaxConcurrentDownloads`; this
    /// is only the value in force until it does.
    private var maxConcurrentDownloads = 3

    /// UserDefaults key under which the id → relative-path map is persisted.
    private static let assetsDefaultsKey = "fliks_offline_assets"
    /// UserDefaults key for the ids whose transfer actually finished.
    private static let completedDefaultsKey = "fliks_offline_completed"
    private static let wifiOnlyDefaultsKey = "fliks_downloads_wifi_only"
    /// The unfinished downloads (see `queue`).
    private static let queueDefaultsKey = "fliks_offline_queue"

    private var cellularSession: AVAssetDownloadURLSession!
    private var wifiSession: AVAssetDownloadURLSession!
    private var wifiOnly: Bool { UserDefaults.standard.bool(forKey: Self.wifiOnlyDefaultsKey) }
    /// taskDescription (our download id) → active aggregate download task.
    private var activeTasks: [String: AVAggregateAssetDownloadTask] = [:]
    /// id → last progress percentage (0–100) seen from the delegate. HLS byte
    /// counts are unreliable for aggregate tasks, so progress is derived from
    /// loaded time-ranges and cached here for `getDownloads`.
    private var progressById: [String: Float] = [:]
    /// Size of the unfinished bundle when last measured, and the whole size it implied.
    private var bytesById: [String: Int] = [:]
    private var totalById: [String: Int] = [:]
    private var runById: [String: (from: Float, at: Date)] = [:]
    private static let estimateAfter: TimeInterval = 15
    private var measuredAt: [String: Date] = [:]
    /// What the device is connected to; nil until the monitor says.
    private var path: NWPath?
    private let pathMonitor = NWPathMonitor()
    /// id → completed asset location, kept RELATIVE to the home directory. The
    /// sandbox container path changes across app launches and updates, so an
    /// absolute path saved today is dangling tomorrow — Apple's documented
    /// rule for downloaded HLS assets is to persist the relative path and
    /// rebuild it against `NSHomeDirectory()` at use time.
    private var relativePathById: [String: String] = [:]
    /// Ids whose transfer finished. A path in `relativePathById` only says
    /// where the bundle WILL land — AVFoundation hands it over up front, and
    /// the partial `.movpkg` exists on disk from the first segment — so the
    /// path alone can't answer "is this downloaded".
    private var completedIds: Set<String> = []
    /// id → notification strings supplied by the WebView (already localized via
    /// ngx-translate so no user-facing text is hardcoded in native).
    private var notifById: [String: NotifCopy] = [:]
    /// Every unfinished download, next to start first: the one persisted owner of what is
    /// queued, held and running. An entry with no task in `activeTasks` or `starting` waits.
    private var queue: [QueuedDownload] = [] { didSet { persistQueue() } }
    /// Ids whose task is being created or whose failure is being probed: they hold a slot
    /// without being in `activeTasks`.
    private var starting: Set<String> = []
    /// Nothing starts until the sessions have said which transfers they still hold.
    private var restoring = true
    /// The download whose bundle the native player holds: not transferred nor deleted meanwhile.
    private var playedId: String?
    private var inFront = true
    /// Nil while the server answers; else the transfers that got bytes since it stopped.
    private var fedWhileDown: Set<String>?
    /// Last read length of an unfinished bundle, and the reads under way.
    private var partialEndById: [String: Double] = [:]
    private var reads: [String: Task<Double?, Never>] = [:]
    /// A bundle removed while played, deleted when the player lets go, or at the next launch.
    private static let discardKey = "fliks_offline_discard"

    /// The queue's Live Activity — one for the whole batch, not one per item.
    private var activity: Activity<DownloadActivityAttributes>?
    /// Overall percentage last pushed. ActivityKit budgets updates and the
    /// delegate fires far more often than the bar can visibly move, so pushes
    /// are coalesced to whole points.
    private var activityPercent = -1
    /// Copy for the activity, supplied by the WebView (see `setActivityCopy`).
    private var activityCopy: ActivityCopy?

    /// Downloads the running activity covers, and how many have stopped. Reset
    /// once the queue drains, which is also when the activity ends.
    private var batchTotal = 0
    private var batchDone = 0
    private var batchFailed = 0

    /// How long a published state stays believable. Without push updates the
    /// app can't refresh a suspended queue, so past this the card labels itself
    /// out of date instead of presenting a frozen percentage as live.
    private static let activityStaleAfter: TimeInterval = 180

    struct NotifCopy: Codable {
        let title: String
        let progress: String
        let stale: String
        let complete: String
        let failed: String
    }

    struct ActivityCopy {
        var headline: String
        var detail: String
        var stale: String
        var complete: String
        var failed: String
        var paused: String?
        var timeLeft: String?
        var pauseAll: String?
        var resumeAll: String?
    }

    struct QueuedDownload: Codable {
        let id: String
        let url: URL
        let headers: [String: String]
        let notif: NotifCopy?
        /// Tries made so far; a 429 or 503 (server at capacity, or relocating the session to another node) or a 409 `download_restart` requeues the request until `notBefore`.
        var tries = 1
        var notBefore = Date.distantPast
        /// Held by the user; it gives up its slot.
        var paused = false
        /// Where a held download stopped.
        var progress: Float = 0
        /// Optional, so a queue saved by an earlier version still decodes.
        var allowsCellular: Bool?
        /// The server could not be reached: a wait, whatever the system says of the network.
        var unreachable: Bool?
        var pausedByCard: Bool?
        var startedOver: Bool?
        /// The server dropped its session: listed as failed, across launches, until the WebView removes it.
        var sessionLost: Bool?
    }

    private static let capacityTries = 12

    override public func load() {
        Self.current = self
        // Restore the persisted id → relative-path map so completed downloads
        // survive an app restart.
        if let saved = UserDefaults.standard.dictionary(forKey: Self.assetsDefaultsKey) as? [String: String] {
            relativePathById = saved
            // Installs that predate the completed set only ever persisted paths
            // for downloads they reported as done — adopt them as such.
            completedIds = Set(
                UserDefaults.standard.array(forKey: Self.completedDefaultsKey) as? [String]
                    ?? Array(saved.keys)
            )
            for id in completedIds { progressById[id] = 100 }
        }

        if let data = UserDefaults.standard.data(forKey: Self.queueDefaultsKey),
           let saved = try? JSONDecoder().decode([QueuedDownload].self, from: data) {
            queue = saved
            for entry in saved {
                notifById[entry.id] = entry.notif
                progressById[entry.id] = entry.progress
            }
        }

        if let id = UserDefaults.standard.string(forKey: Self.discardKey) {
            UserDefaults.standard.removeObject(forKey: Self.discardKey)
            discardBundle(id: id)
        }
        inFront = UIApplication.shared.applicationState != .background
        // Resumed while still in front: iOS schedules a transfer resumed in the background when it pleases.
        NotificationCenter.default.addObserver(forName: UIApplication.willResignActiveNotification, object: nil, queue: .main) { [weak self] _ in
            guard let self else { return }
            self.inFront = false
            self.activeTasks.keys.forEach(self.settle)
        }
        // A read is only made with the app in front.
        NotificationCenter.default.addObserver(forName: UIApplication.didBecomeActiveNotification, object: nil, queue: .main) { [weak self] _ in
            guard let self else { return }
            self.inFront = true
            self.activeTasks.keys.forEach(self.settle)
            for entry in self.queue where self.partialEndById[entry.id] == nil && Self.isStopped(self.state(entry.id)) {
                _ = self.readEnd(entry.id)
            }
        }

        pathMonitor.pathUpdateHandler = { [weak self] path in
            DispatchQueue.main.async { self?.networkChanged(path) }
        }
        pathMonitor.start(queue: .global(qos: .utility))

        cellularSession = makeSession(BackgroundDownloadCompletion.sessionIdentifier, cellular: true)
        wifiSession = makeSession(BackgroundDownloadCompletion.wifiSessionIdentifier, cellular: false)

        // Re-adopt the transfers the OS kept running. An entry without one is queued, or was
        // lost with the process (a force quit cancels transfers): it starts over.
        allTasks { [weak self] tasks in
            guard let self = self else { return }
            for task in tasks {
                guard let aggTask = task as? AVAggregateAssetDownloadTask,
                      let id = aggTask.taskDescription, self.isHeld(aggTask, id) else { continue }
                self.activeTasks[id] = aggTask
                // One suspended for a player or a read that died with the app goes on.
                self.settle(id)
            }
            NSLog("[Download] restored: tasks \(self.activeTasks.keys.sorted()) queue \(self.queue.map(\.id))")
            self.batchTotal = max(self.batchTotal, self.activeTasks.count, self.queue.count)
            self.restoring = false
            self.pumpQueue()
        }

        reclaimOrphanActivities()
    }

    /// A background session survives app suspension AND termination. It must be recreated with
    /// the SAME identifier on every launch so the OS can hand back what was still running;
    /// `.main` delegate queue keeps our WebView event dispatch on the main thread.
    private func makeSession(_ identifier: String, cellular: Bool) -> AVAssetDownloadURLSession {
        let config = URLSessionConfiguration.background(withIdentifier: identifier)
        config.allowsCellularAccess = cellular
        // The first request for a subtitle rendition waits for the server to extract it.
        config.timeoutIntervalForRequest = 300
        config.isDiscretionary = false          // start now, don't wait for wifi/charging
        config.sessionSendsLaunchEvents = true  // relaunch us to finish delivering events
        return AVAssetDownloadURLSession(
            configuration: config,
            assetDownloadDelegate: self,
            delegateQueue: .main
        )
    }

    private func allTasks(_ completion: @escaping ([URLSessionTask]) -> Void) {
        cellularSession.getAllTasks { [wifiSession] cellular in
            wifiSession!.getAllTasks { completion(cellular + $0) }
        }
    }

    // MARK: - Plugin Methods

    @objc func startDownload(_ call: CAPPluginCall) {
        guard let id = call.getString("id"),
              let hlsUrlStr = call.getString("hlsUrl"),
              let url = URL(string: hlsUrlStr) else {
            call.reject("id and a valid hlsUrl are required")
            return
        }

        // Authenticate segment + child-playlist fetches with the same bearer
        // token Android sends. The download URL already carries `?token=` for
        // the master request, but relative segment URIs derived from it may
        // not, so the header is the reliable channel. `AVURLAssetHTTPHeaderFieldsKey`
        // is applied to the asset's requests by the download task.
        var headers = ["X-Fliks-Client": FliksClient.value]
        if let token = call.getString("token"), !token.isEmpty { headers["Authorization"] = "Bearer \(token)" }

        // Capture the (already localized) notification copy for this download.
        var copy: NotifCopy?
        if let title = call.getString("notifTitle"),
           let complete = call.getString("notifComplete"),
           let failed = call.getString("notifFailed") {
            copy = NotifCopy(
                title: title,
                progress: call.getString("notifProgress") ?? complete,
                stale: call.getString("notifStale") ?? complete,
                complete: complete,
                failed: failed
            )
        }

        DispatchQueue.main.async { [weak self] in
            guard let self = self else { return }
            if let copy { self.notifById[id] = copy }
            // A new start is a new URL: an earlier bundle belongs to another one.
            self.discardBundle(id: id)
            self.queue.append(QueuedDownload(id: id, url: url, headers: headers, notif: copy))
            self.batchTotal += 1
            self.seedActivityCopy(from: id)
            self.startActivityIfNeeded()
            // Surface the state immediately so the UI leaves "transcoding" —
            // queued when it has to wait its turn, downloading when it doesn't.
            let willStart = !self.restoring && self.inFlightCount < self.maxConcurrentDownloads
            self.notifyState(id, self.waitingFor(self.entry(id)) ?? (willStart ? "downloading" : "queued"))
            self.pumpQueue()
        }
        call.resolve()
    }

    // MARK: - Queue

    private var inFlightCount: Int {
        activeTasks.keys.filter { $0 != playedId && !isPaused($0) && waitingFor(entry($0)) == nil }.count + starting.count
    }

    private func entry(_ id: String) -> QueuedDownload? { queue.first { $0.id == id } }

    private func isPaused(_ id: String) -> Bool { entry(id)?.paused == true }

    private func usesCellular(_ entry: QueuedDownload) -> Bool { !wifiOnly || entry.allowsCellular == true }

    /// What the system holds a download for, or nil.
    private func waitingFor(_ entry: QueuedDownload?) -> String? {
        guard let entry, let path else { return nil }
        if path.status != .satisfied { return "waiting_network" }
        return !usesCellular(entry) && path.usesInterfaceType(.cellular) ? "waiting_wifi" : nil
    }

    private func state(_ id: String) -> String {
        let held = entry(id)
        if held?.sessionLost == true { return "failed" }
        if held?.paused == true { return "paused" }
        if let waiting = waitingFor(held) { return waiting }
        if held?.unreachable == true { return "waiting_network" }
        if let fed = fedWhileDown, !fed.contains(id), activeTasks[id] != nil { return "waiting_network" }
        if id == playedId, held != nil { return "queued" }
        return activeTasks[id] != nil || starting.contains(id) ? "downloading" : "queued"
    }

    /// iOS retries a transfer silently when the server stops, so only the app can say it waits.
    @objc func setServerDown(_ call: CAPPluginCall) {
        let down = call.getBool("down") ?? false
        DispatchQueue.main.async { [weak self] in
            defer { call.resolve() }
            guard let self, down != (self.fedWhileDown != nil) else { return }
            self.fedWhileDown = down ? [] : nil
            for id in self.activeTasks.keys { self.notifyState(id, self.state(id)) }
        }
    }

    private func networkChanged(_ path: NWPath) {
        self.path = path
        for entry in queue where !entry.paused && entry.sessionLost != true { notifyState(entry.id, state(entry.id)) }
        pumpQueue()
    }

    /// One download as the WebView reads it, in events and in the list alike.
    private func describe(_ id: String, _ state: String) -> [String: Any] {
        let progress = progressById[id] ?? 0
        var data: [String: Any] = ["id": id, "progress": Int(progress), "state": state]
        if let bytes = bytesById[id] { data["bytesDone"] = bytes }
        if let total = totalById[id] { data["bytesTotal"] = total }
        if entry(id)?.sessionLost == true { data["failure"] = "session_lost" }
        // Zero takes back a length no longer readable.
        data["playableUntilS"] = Self.isStopped(state) ? partialEndById[id] ?? 0 : 0
        return data
    }

    /// Sizes the bundle off the main thread, at most every 5 s: a film is thousands of files.
    private func measure(_ id: String) {
        guard Date().timeIntervalSince(measuredAt[id] ?? .distantPast) >= 5, let url = resolvedAssetURL(id: id) else { return }
        measuredAt[id] = Date()
        // HLS gives no length up front: the total is what the share done at this moment implies.
        let progress = Double(progressById[id] ?? 0)
        DispatchQueue.global(qos: .utility).async { [weak self] in
            let bytes = Self.bundleSize(at: url)
            DispatchQueue.main.async {
                guard let self, self.entry(id) != nil else { return }
                self.bytesById[id] = bytes
                if progress >= 1 { self.totalById[id] = Int(Double(bytes) * 100 / progress) }
            }
        }
    }

    /// When the running transfers should be done, or nil while nothing tells. Averaged over each run of a
    /// transfer, on its progress: the bytes on disk grow in jumps.
    private func estimatedEnd() -> Date? {
        let left = activeTasks.keys.compactMap { id -> Double? in
            guard state(id) == "downloading", let run = runById[id], let progress = progressById[id],
                  progress > run.from else { return nil }
            let seconds = Date().timeIntervalSince(run.at)
            return seconds < Self.estimateAfter ? nil : Double(100 - progress) * seconds / Double(progress - run.from)
        }
        // Nothing for the last seconds: the card would turn stale on them.
        return left.max().flatMap { $0 < 10 ? nil : Date().addingTimeInterval($0) }
    }

    /// A session still lists a task whose completion it has already delivered.
    private func isHeld(_ task: URLSessionTask, _ id: String) -> Bool {
        task.state != .completed || entry(id) != nil
    }

    /// Start as many queued downloads as the concurrency cap allows.
    private func pumpQueue() {
        while !restoring, inFlightCount < maxConcurrentDownloads,
              let next = queue.first(where: {
                  activeTasks[$0.id] == nil && !starting.contains($0.id) && !$0.paused && $0.id != playedId && $0.notBefore <= Date()
                      && $0.sessionLost != true && waitingFor($0) == nil
              }) {
            beginDownload(next)
        }
    }

    /// Create and resume one transfer.
    ///
    /// Loading the media-selection groups needs a round-trip to the master
    /// playlist, and the transfer only becomes the background session's
    /// business once the task is resumed. A background assertion covers that
    /// gap, so backgrounding the app right after tapping Download can't suspend
    /// us in between and lose the download before it starts.
    private func beginDownload(_ request: QueuedDownload) {
        let id = request.id
        starting.insert(id)
        if let index = queue.firstIndex(where: { $0.id == id }) { queue[index].unreachable = nil }
        let cellular = usesCellular(request)

        // An unfinished bundle carries on where it stopped.
        let asset = AVURLAsset(
            url: resolvedAssetURL(id: id) ?? request.url,
            options: [
                "AVURLAssetHTTPHeaderFieldsKey": request.headers,
                // The session holds the transfer to Wi-Fi; this holds the master playlist load.
                AVURLAssetAllowsCellularAccessKey: cellular,
            ]
        )

        var assertion = UIBackgroundTaskIdentifier.invalid
        assertion = UIApplication.shared.beginBackgroundTask(withName: "fliks.download.start") {
            UIApplication.shared.endBackgroundTask(assertion)
            assertion = .invalid
        }
        let release = {
            guard assertion != .invalid else { return }
            UIApplication.shared.endBackgroundTask(assertion)
            assertion = .invalid
        }

        // Download EVERY audio + subtitle rendition, not just the default
        // preferred selection: without this only the default audio is fetched
        // and the .movpkg has no subtitles offline. The renditions land in the
        // same legible / audible selection groups NativePlayerPlugin reads
        // online, so offline subtitles/audio work with no extra wiring.
        // No `AVAssetDownloadTaskMinimumRequiredMediaBitrateKey`: the manifest
        // is already scoped to the chosen quality (startQuality in the URL), so
        // AVFoundation takes the highest variant it exposes.
        Task { @MainActor [weak self] in
            defer { release() }
            guard let self = self else { return }
            let selections: [AVMediaSelection]
            do {
                selections = try await self.allMediaSelections(for: asset)
            } catch {
                guard self.starting.remove(id) != nil else { return }
                self.handleFailure(id: id, error: error as NSError)
                return
            }
            // `removeDownload` drops the id from `starting`; if it is gone
            // the user cancelled while the asset was loading.
            guard self.starting.remove(id) != nil else { return }
            // Paused while loading: the entry waits in the queue.
            if self.isPaused(id) || id == self.playedId { return self.pumpQueue() }
            guard let task = (self.usesCellular(self.entry(id) ?? request) ? self.cellularSession : self.wifiSession).aggregateAssetDownloadTask(
                with: asset,
                mediaSelections: selections,
                assetTitle: id,
                assetArtworkData: nil,
                options: nil
            ) else {
                self.finishTask(id: id, error: NSError(domain: "media.fliks.app.download", code: 0, userInfo: [
                    NSLocalizedDescriptionKey: "failed to create task",
                ]))
                return
            }
            task.taskDescription = id
            self.activeTasks[id] = task
            self.settle(id)
            self.notifyState(id, "downloading")
        }
    }

    /// Every audio + subtitle media selection for the asset, each derived from
    /// the preferred selection with one option chosen in its group, so the
    /// aggregate download bakes all renditions into the .movpkg for offline use.
    private func allMediaSelections(for asset: AVURLAsset) async throws -> [AVMediaSelection] {
        let base = try await asset.load(.preferredMediaSelection)
        var selections: [AVMediaSelection] = []
        for characteristic in [AVMediaCharacteristic.audible, .legible] {
            guard let group = try await asset.loadMediaSelectionGroup(for: characteristic) else { continue }
            for option in group.options {
                guard let mutable = base.mutableCopy() as? AVMutableMediaSelection else { continue }
                mutable.select(option, in: group)
                selections.append(mutable)
            }
        }
        return selections.isEmpty ? [base] : selections
    }

    @objc func removeDownload(_ call: CAPPluginCall) {
        guard let id = call.getString("id") else {
            call.reject("id is required")
            return
        }
        DispatchQueue.main.async { [weak self] in
            self?.remove(id: id)
            call.resolve()
        }
    }

    private func remove(id: String) {
        // Cancel the transfer wherever it currently sits — running, still
        // being created, or waiting its turn.
        let wasTracked = activeTasks[id] != nil
            || starting.contains(id)
            || entry(id) != nil
        activeTasks[id]?.cancel()
        activeTasks.removeValue(forKey: id)
        starting.remove(id)
        queue.removeAll { $0.id == id }
        forgetMeasures(id)
        completedIds.remove(id)
        notifById.removeValue(forKey: id)
        if wasTracked { dropFromBatch() }

        discardBundle(id: id)
        persistAssetState()

        // Drop any lingering completion banner for this download.
        let notifId = "download-\(id)"
        UNUserNotificationCenter.current().removePendingNotificationRequests(withIdentifiers: [notifId])
        UNUserNotificationCenter.current().removeDeliveredNotifications(withIdentifiers: [notifId])

        pumpQueue()
    }

    /// Ask the sessions for their tasks rather than reading `activeTasks`: that map
    /// is repopulated asynchronously in `load()`, and a call landing inside that
    /// window would report a live transfer as gone — the WebView then fails the
    /// download and cancels a perfectly healthy background task.
    @objc func getDownloads(_ call: CAPPluginCall) {
        allTasks { [weak self] tasks in
            guard let self = self else {
                call.resolve(["downloads": "[]"])
                return
            }

            var arr: [[String: Any]] = []
            var live: [String: AVAggregateAssetDownloadTask] = [:]
            for task in tasks where task.state != .canceling {
                guard let aggTask = task as? AVAggregateAssetDownloadTask,
                      let id = aggTask.taskDescription, self.isHeld(aggTask, id) else { continue }
                live[id] = aggTask
                arr.append(self.describe(id, self.state(id)))
            }

            // Entries the sessions have no task for yet, or any more. Reporting them as gone
            // makes the WebView fail a healthy download.
            for entry in self.queue where live[entry.id] == nil {
                arr.append(self.describe(entry.id, self.state(entry.id)))
            }

            // Completed downloads that still exist on disk.
            for id in self.completedIds where live[id] == nil {
                guard self.resolvedAssetURL(id: id) != nil else { continue }
                arr.append(["id": id, "progress": 100, "state": "completed"])
            }

            if let data = try? JSONSerialization.data(withJSONObject: arr),
               let json = String(data: data, encoding: .utf8) {
                call.resolve(["downloads": json])
            } else {
                call.resolve(["downloads": "[]"])
            }
        }
    }

    @objc func getFreeSpace(_ call: CAPPluginCall) {
        let url = URL(fileURLWithPath: NSHomeDirectory())
        let values = try? url.resourceValues(forKeys: [.volumeAvailableCapacityForImportantUsageKey, .volumeTotalCapacityKey])
        call.resolve([
            "freeBytes": Int(values?.volumeAvailableCapacityForImportantUsage ?? 0),
            "totalBytes": values?.volumeTotalCapacity ?? 0,
        ])
    }

    /// A notification tap asked for the downloads page. Held until the WebView asks when it isn't up yet.
    private static var pendingOpenDownloads = false
    private static weak var current: DownloadPlugin?

    static func openDownloads() {
        if let plugin = current, plugin.hasListeners("openDownloads") {
            plugin.notifyListeners("openDownloads", data: [:])
        } else {
            pendingOpenDownloads = true
        }
    }

    @objc func consumeOpenDownloads(_ call: CAPPluginCall) {
        call.resolve(["pending": Self.pendingOpenDownloads])
        Self.pendingOpenDownloads = false
    }

    @objc func isDownloaded(_ call: CAPPluginCall) {
        guard let id = call.getString("id") else {
            call.resolve(["downloaded": false])
            return
        }
        DispatchQueue.main.async { [weak self] in
            call.resolve(["downloaded": self.map { $0.completedIds.contains(id) && $0.resolvedAssetURL(id: id) != nil } ?? false])
        }
    }

    /// Bytes the download occupies on disk. Zero when it isn't there.
    @objc func getDownloadSize(_ call: CAPPluginCall) {
        guard let id = call.getString("id") else {
            call.resolve(["bytes": 0])
            return
        }
        // `relativePathById` is main-thread state; the walk that follows is not
        // something to run there — a film's bundle is thousands of segments.
        DispatchQueue.main.async { [weak self] in
            guard let url = self?.resolvedAssetURL(id: id) else {
                call.resolve(["bytes": 0])
                return
            }
            DispatchQueue.global(qos: .utility).async {
                call.resolve(["bytes": Self.bundleSize(at: url)])
            }
        }
    }

    /// Allocated size of a downloaded asset, walked recursively: a `.movpkg` is
    /// a directory, so asking the file system about it directly reports the
    /// folder entry rather than the media inside it.
    private static func bundleSize(at url: URL) -> Int {
        let keys: Set<URLResourceKey> = [
            .isRegularFileKey, .totalFileAllocatedSizeKey, .fileAllocatedSizeKey,
        ]
        guard let walker = FileManager.default.enumerator(
            at: url, includingPropertiesForKeys: Array(keys)
        ) else { return 0 }

        var total = 0
        for case let file as URL in walker {
            guard let values = try? file.resourceValues(forKeys: keys),
                  values.isRegularFile == true else { continue }
            total += values.totalFileAllocatedSize ?? values.fileAllocatedSize ?? 0
        }
        return total
    }

    /// Return the local `file://` URL for a completed offline asset so the
    /// player can load it directly. Resolved fresh from the relative path on
    /// every call, which is why it survives container-path changes.
    @objc func getOfflineUrl(_ call: CAPPluginCall) {
        guard let id = call.getString("id") else { return call.resolve(["url": NSNull()]) }
        DispatchQueue.main.async { [weak self] in
            let url = self?.resolvedAssetURL(id: id)
            call.resolve(["url": url.map { $0.absoluteString as Any } ?? NSNull()])
        }
    }

    @objc func pauseDownload(_ call: CAPPluginCall) {
        guard let id = call.getString("id") else { return call.resolve() }
        DispatchQueue.main.async { [weak self] in
            defer { call.resolve() }
            self?.pause(id)
        }
    }

    @objc func resumeDownload(_ call: CAPPluginCall) {
        guard let id = call.getString("id") else { return call.resolve() }
        DispatchQueue.main.async { [weak self] in
            defer { call.resolve() }
            self?.resume(id)
        }
    }

    private func pause(_ id: String) {
        guard activeTasks[id] != nil || entry(id) != nil else { return }
        setPaused(id, true)
        settle(id)
        notifyState(id, "paused")
        pumpQueue()
        pushActivityState(force: true)
    }

    private func resume(_ id: String) {
        setPaused(id, false)
        if activeTasks[id] != nil {
            settle(id)
            notifyState(id, state(id))
        } else if let index = queue.firstIndex(where: { $0.id == id }) {
            // Asked for now: a retry delay no longer holds it.
            queue[index].notBefore = .distantPast
            notifyState(id, state(id))
            pumpQueue()
        }
        pushActivityState(force: true)
    }

    /// The card's button. A process launched for it has no bridge yet: build one, which loads the queue.
    @MainActor static func cardAction(pause: Bool) {
        if current == nil { _ = CarPlayHost.plugin() }
        current?.holdQueue(pause)
    }

    /// Resuming starts again what the card paused, or everything when the pause came from the app.
    private func holdQueue(_ hold: Bool) {
        if hold {
            // All marked before any settles: pausing one by one would start the next one still waiting.
            let ids = queue.filter { !$0.paused && $0.sessionLost != true }.map(\.id)
            for id in ids {
                setPaused(id, true)
                if let index = queue.firstIndex(where: { $0.id == id }) { queue[index].pausedByCard = true }
            }
            for id in ids {
                settle(id)
                notifyState(id, "paused")
            }
            pushActivityState(force: true)
        } else {
            let byCard = queue.filter { $0.pausedByCard == true }
            for id in (byCard.isEmpty ? queue.filter(\.paused) : byCard).map(\.id) { resume(id) }
        }
    }

    /// Runs the task unless the user, the player or a read holds it. `suspend()` counts: only a change is sent.
    /// The player holds while the bundle is open; a read only in front, where it can still let go.
    private func settle(_ id: String) {
        guard let task = activeTasks[id] else { return }
        let held = isPaused(id) || id == playedId || (inFront && reads[id] != nil)
        if held, task.state == .running { task.suspend() }
        if !held, task.state == .suspended { task.resume() }
    }

    private func setPaused(_ id: String, _ paused: Bool) {
        guard let index = queue.firstIndex(where: { $0.id == id }) else { return }
        queue[index].paused = paused
        queue[index].pausedByCard = nil
        queue[index].progress = progressById[id] ?? 0
    }

    private func notifyState(_ id: String, _ state: String) {
        notifyListeners("downloadProgress", data: describe(id, state))
        if Self.isStopped(state) {
            runById[id] = nil
            _ = readEnd(id)
        }
    }

    // MARK: - Partial copy

    /// Only a stopped transfer's bundle is read from disk: a running one streams from the server.
    private static func isStopped(_ state: String) -> Bool {
        state == "paused" || state == "waiting_network" || state == "waiting_wifi"
    }

    /// Reads the bundle's length and reports it, unless the player holds it: a second item on a played track streams.
    private func readEnd(_ id: String) -> Task<Double?, Never> {
        if let running = reads[id] { return running }
        let read = Task { @MainActor [weak self] () -> Double? in
            guard let self else { return nil }
            defer {
                self.reads[id] = nil
                self.settle(id)
            }
            // A bundle is read from disk only while its task is suspended, or when nothing answers.
            self.settle(id)
            guard id != self.playedId, UIApplication.shared.applicationState != .background,
                  let url = self.resolvedAssetURL(id: id) else { return self.partialEndById[id] }
            let end = await Self.diskEnd(of: url)
            // Opened, running again or removed while being read.
            guard id != self.playedId, self.entry(id) != nil, Self.isStopped(self.state(id)) else { return self.partialEndById[id] }
            self.partialEndById[id] = end
            self.notifyListeners("downloadProgress", data: self.describe(id, self.state(id)), retainUntilConsumed: true)
            return end
        }
        reads[id] = read
        return read
    }

    /// Where the shortest audio track stops, as one muted item per track reads it; nil when nothing plays.
    private static func diskEnd(of url: URL) async -> Double? {
        let count = (try? await AVURLAsset(url: url).loadMediaSelectionGroup(for: .audible))?.options.count ?? 0
        var shortest: Double?
        for index in 0..<max(count, 1) {
            let asset = AVURLAsset(url: url)
            let item = AVPlayerItem(asset: asset)
            if count > 0, let group = try? await asset.loadMediaSelectionGroup(for: .audible) {
                item.select(group.options[index], in: group)
            }
            let player = AVPlayer(playerItem: item)
            player.isMuted = true
            defer { player.replaceCurrentItem(with: nil) }
            var end = 0.0, stable = 0
            for _ in 0..<150 where stable < 3 {
                try? await Task.sleep(nanoseconds: 100_000_000)
                guard item.status == .readyToPlay else { continue }
                let now = item.loadedTimeRanges.map(\.timeRangeValue).filter { $0.start.seconds < 1 }.map(\.end.seconds).max() ?? 0
                stable = now > 0 && now == end ? stable + 1 : 0
                end = now
            }
            // Within 2 s of the disk's end the player asks the server for the next segment.
            guard stable >= 3, end > 2 else { return nil }
            shortest = min(shortest ?? end - 2, end - 2)
        }
        return shortest
    }

    /// The copy of a stopped transfer: its file and how far it plays; nothing when it must stream.
    @objc func getPartialCopy(_ call: CAPPluginCall) {
        guard let id = call.getString("id") else { return call.resolve() }
        Task { @MainActor [weak self] in
            guard let self, self.entry(id) != nil, Self.isStopped(self.state(id)) else { return call.resolve() }
            let end: Double?
            if let known = self.partialEndById[id] { end = known } else { end = await self.readEnd(id).value }
            guard let end, let url = self.resolvedAssetURL(id: id) else { return call.resolve() }
            call.resolve(["url": url.absoluteString, "playableUntilS": end])
        }
    }

    /// The native player loads `url`, or nothing: a bundle it holds keeps its transfer suspended.
    /// Returns where the item must end, for an unfinished copy.
    @discardableResult
    static func playing(_ url: URL?) -> Double? { current?.play(url) }

    private func play(_ url: URL?) -> Double? {
        let id = url.flatMap { url in
            url.isFileURL ? relativePathById.keys.first { resolvedAssetURL(id: $0)?.standardizedFileURL == url.standardizedFileURL } : nil
        }
        if id != playedId {
            releasePlayed()
            playedId = id
            if let id, entry(id) != nil {
                settle(id)
                notifyState(id, state(id))
                pumpQueue()
            }
        }
        guard let id, !completedIds.contains(id) else { return nil }
        return partialEndById[id]
    }

    private func releasePlayed() {
        guard let id = playedId else { return }
        playedId = nil
        if UserDefaults.standard.string(forKey: Self.discardKey) == id {
            UserDefaults.standard.removeObject(forKey: Self.discardKey)
            discardBundle(id: id)
        } else {
            settle(id)
        }
        if entry(id) != nil { notifyState(id, state(id)) }
        pumpQueue()
    }

    /// Lets one download use mobile data despite Wi-Fi only.
    @objc func allowMobileData(_ call: CAPPluginCall) {
        guard let id = call.getString("id") else { return call.resolve() }
        DispatchQueue.main.async { [weak self] in
            defer { call.resolve() }
            guard let self, let index = self.queue.firstIndex(where: { $0.id == id }) else { return }
            let onWifiSession = !self.usesCellular(self.queue[index])
            self.queue[index].allowsCellular = true
            // A task on the Wi-Fi session is handed to a new one.
            if onWifiSession { self.activeTasks[id]?.cancel() }
            self.pumpQueue()
        }
    }

    /// Cap concurrent transfers. Raising it starts queued downloads at once;
    /// lowering it lets the extra ones finish rather than cancelling work
    /// already paid for, and the queue narrows as they drain.
    @objc func setMaxConcurrentDownloads(_ call: CAPPluginCall) {
        let requested = call.getInt("max") ?? maxConcurrentDownloads
        DispatchQueue.main.async { [weak self] in
            guard let self = self else { return }
            self.maxConcurrentDownloads = max(1, min(5, requested))
            self.pumpQueue()
        }
        call.resolve()
    }

    /// A task stays on the session it was created on, so a change restarts the running ones.
    @objc func setWifiOnly(_ call: CAPPluginCall) {
        let enabled = call.getBool("enabled") ?? false
        DispatchQueue.main.async { [weak self] in
            defer { call.resolve() }
            // The WebView repeats the setting at every launch.
            guard let self, enabled != self.wifiOnly else { return }
            UserDefaults.standard.set(enabled, forKey: Self.wifiOnlyDefaultsKey)
            for (id, task) in self.activeTasks where self.entry(id) != nil { task.cancel() }
            self.pumpQueue()
        }
    }

    /// Retire the queue's Live Activity, whatever state this process thinks it
    /// is in. The WebView calls it once nothing is downloading any more — after
    /// a force-quit that is the only reliable moment, since no code runs at
    /// termination and `Activity.activities` can still be empty when the plugin
    /// loads.
    @objc func dismissActivity(_ call: CAPPluginCall) {
        DispatchQueue.main.async { [weak self] in
            self?.retireAllActivities()
        }
        call.resolve()
    }

    /// Copy for the queue's Live Activity. The WebView owns it: it holds the
    /// translations and knows whether to name a title or count the batch.
    @objc func setActivityCopy(_ call: CAPPluginCall) {
        guard let headline = call.getString("headline"),
              let detail = call.getString("detail") else {
            call.resolve()
            return
        }
        DispatchQueue.main.async { [weak self] in
            guard let self = self else { return }
            self.activityCopy = ActivityCopy(
                headline: headline,
                detail: detail,
                stale: call.getString("stale") ?? self.activityCopy?.stale ?? detail,
                complete: call.getString("complete") ?? self.activityCopy?.complete ?? "",
                failed: call.getString("failed") ?? self.activityCopy?.failed ?? "",
                paused: call.getString("paused"),
                timeLeft: call.getString("timeLeft"),
                pauseAll: call.getString("pauseAll"),
                resumeAll: call.getString("resumeAll")
            )
            self.pushActivityState(force: true)
        }
        call.resolve()
    }

    // MARK: - AVAssetDownloadDelegate

    /// The bundle's final location, delivered before completion. Store it
    /// RELATIVE to the home directory (see `relativePathById`).
    public func urlSession(
        _ session: URLSession,
        aggregateAssetDownloadTask: AVAggregateAssetDownloadTask,
        willDownloadTo location: URL
    ) {
        guard let id = aggregateAssetDownloadTask.taskDescription else { return }
        // A new bundle is named relative to home, a carried-on one by another spelling of the whole path.
        let container = (NSHomeDirectory() as NSString).lastPathComponent + "/"
        let path = location.relativePath
        relativePathById[id] = path.range(of: container).map { String(path[$0.upperBound...]) } ?? path
        persistAssetState()
    }

    /// Progress callback — driven by loaded time-ranges, the reliable measure
    /// for HLS aggregate downloads.
    public func urlSession(
        _ session: URLSession,
        aggregateAssetDownloadTask: AVAggregateAssetDownloadTask,
        didLoad timeRange: CMTimeRange,
        totalTimeRangesLoaded: [NSValue],
        timeRangeExpectedToLoad: CMTimeRange,
        for mediaSelection: AVMediaSelection
    ) {
        guard let id = aggregateAssetDownloadTask.taskDescription else { return }
        var loadedDuration: Double = 0
        for val in totalTimeRangesLoaded {
            loadedDuration += CMTimeGetSeconds(val.timeRangeValue.duration)
        }
        let expected = CMTimeGetSeconds(timeRangeExpectedToLoad.duration)
        let progress = expected > 0 ? Float(loadedDuration / expected) * 100 : 0
        // New bytes: this one's server answers, whatever the app last said.
        if progress > progressById[id] ?? 0 { fedWhileDown?.insert(id) }
        // A carried-on transfer counts its ranges again from zero; what is on disk stays.
        progressById[id] = max(progress, progressById[id] ?? 0)
        if runById[id] == nil { runById[id] = (progressById[id] ?? 0, Date()) }
        measure(id)

        pushActivityState()
        notifyState(id, state(id))
    }

    /// Task completion (success or failure).
    public func urlSession(_ session: URLSession, task: URLSessionTask, didCompleteWithError error: Error?) {
        guard let id = task.taskDescription else { return }
        let failure = error as NSError?
        if failure?.code == NSURLErrorCancelled {
            // `remove` lets go of a task before cancelling it: one still held here moves to a new
            // task, only now that this one has let go of the bundle.
            if activeTasks[id] === task { requeue(id: id) }
            return
        }
        activeTasks.removeValue(forKey: id)
        if let failure {
            handleFailure(id: id, error: failure)
        } else {
            finishTask(id: id, error: nil)
        }
    }

    private func handleFailure(id: String, error: NSError) {
        // No usable or reachable network (or Wi-Fi only on cellular) is a wait, not a failure.
        if entry(id) != nil, Self.isUnreachable(error) { return wait(id: id) }
        if Self.isDiskFull(error) { return finishTask(id: id, error: error, failure: "no_space") }
        guard let again = entry(id) else { return finishTask(id: id, error: error) }
        // An aggregate task carries no response: probe the URL that failed.
        let named = error.userInfo[NSURLErrorFailingURLErrorKey] as? URL
        let failed = named.flatMap { $0.isFileURL ? nil : $0 } ?? again.url
        var probe = URLRequest(url: failed)
        probe.allHTTPHeaderFields = again.headers
        probe.setValue("bytes=0-0", forHTTPHeaderField: "Range")
        starting.insert(id)
        URLSession.shared.dataTask(with: probe) { [weak self] data, response, _ in
            DispatchQueue.main.async {
                // Removed while probing.
                guard let self = self, self.starting.remove(id) != nil else { return }
                let http = response as? HTTPURLResponse
                let status = http?.statusCode ?? 0
                // The path only: the query carries the token.
                NSLog("[Download] task \(id) probe \(failed.path) -> \(status)")
                // Nothing answered the probe either: not a verdict on the download.
                if http == nil { return self.wait(id: id) }
                let body = Self.errorCode(data)
                let restart = status == 409 && body == "download_restart"
                if restart { self.discardBundle(id: id) }
                if status == 429 || status == 503 || restart, again.tries < Self.capacityTries {
                    let after = Double(http?.value(forHTTPHeaderField: "Retry-After") ?? "") ?? 0
                    return self.requeue(id: id, after: restart ? 0.1 : (after > 0 ? after : 5), tries: 1)
                }
                // Still full, relocating or restarting: a wait.
                if [429, 502, 503, 504].contains(status) { return self.wait(id: id) }
                if status == 410 && body == "session_expired" { return self.loseSession(id: id) }
                // A bundle that cannot be carried on starts over, once.
                if status < 400, again.startedOver != true, self.resolvedAssetURL(id: id) != nil,
                   let index = self.queue.firstIndex(where: { $0.id == id }) {
                    self.queue[index].startedOver = true
                    self.discardBundle(id: id)
                    return self.requeue(id: id)
                }
                Self.logRefusedRenditions(id: id, master: again.url, headers: again.headers)
                let failure = status == 401 || status == 403 ? "refused"
                    : status == 404 || status == 410 ? "file_gone"
                    : status == 409 && body == "download_quota_reached" ? "quota"
                    : "unknown"
                self.finishTask(id: id, error: error, failure: failure)
            }
        }.resume()
    }

    private func loseSession(id: String) {
        guard let index = queue.firstIndex(where: { $0.id == id }) else { return }
        queue[index].sessionLost = true
        queue[index].progress = progressById[id] ?? 0
        notifyListeners("downloadFailed", data: describe(id, "failed"), retainUntilConsumed: true)
        pumpQueue()
    }

    /// Held until the server answers again; what was fetched stays.
    private func wait(id: String) {
        if let index = queue.firstIndex(where: { $0.id == id }) { queue[index].unreachable = true }
        requeue(id: id, after: 30)
    }

    /// The error of an aggregate task names no URL: log which playlist of the master is refused.
    private static func logRefusedRenditions(id: String, master: URL, headers: [String: String]) {
        var request = URLRequest(url: master)
        request.allHTTPHeaderFields = headers
        URLSession.shared.dataTask(with: request) { data, _, _ in
            guard let text = data.flatMap({ String(data: $0, encoding: .utf8) }) else { return }
            for line in text.split(separator: "\n") {
                let uri = line.hasPrefix("#")
                    ? line.components(separatedBy: "URI=\"").dropFirst().first?.components(separatedBy: "\"").first
                    : String(line)
                guard let uri, let url = URL(string: uri, relativeTo: master) else { continue }
                var child = URLRequest(url: url)
                child.allHTTPHeaderFields = headers
                URLSession.shared.dataTask(with: child) { _, response, _ in
                    guard let http = response as? HTTPURLResponse, http.statusCode >= 400 else { return }
                    NSLog("[Download] task \(id) refused \(url.path) -> \(http.statusCode)")
                }.resume()
            }
        }.resume()
    }

    private static func isUnreachable(_ error: NSError) -> Bool {
        let codes = [
            NSURLErrorNotConnectedToInternet, NSURLErrorNetworkConnectionLost,
            NSURLErrorDataNotAllowed, NSURLErrorInternationalRoamingOff,
            NSURLErrorTimedOut, NSURLErrorCannotConnectToHost,
            NSURLErrorCannotFindHost, NSURLErrorDNSLookupFailed,
        ]
        return causes(error).contains { $0.domain == NSURLErrorDomain && codes.contains($0.code) }
    }

    private static func isDiskFull(_ error: NSError) -> Bool {
        causes(error).contains {
            ($0.domain == NSPOSIXErrorDomain && $0.code == Int(ENOSPC))
                || ($0.domain == NSCocoaErrorDomain && $0.code == NSFileWriteOutOfSpaceError)
                || ($0.domain == AVFoundationErrorDomain && $0.code == AVError.Code.diskFull.rawValue)
        }
    }

    private static func causes(_ error: NSError) -> [NSError] {
        [error, error.userInfo[NSUnderlyingErrorKey] as? NSError].compactMap { $0 }
    }

    private static func errorCode(_ body: Data?) -> String? {
        guard let body = body, let json = try? JSONSerialization.jsonObject(with: body) as? [String: Any] else { return nil }
        return json["code"] as? String
    }

    /// Let go of the task and put its entry back at the head of the queue; its bundle is carried on.
    private func requeue(id: String, after wait: TimeInterval = 0, tries: Int = 0) {
        activeTasks.removeValue(forKey: id)
        guard let index = queue.firstIndex(where: { $0.id == id }) else { return }
        var again = queue.remove(at: index)
        again.progress = progressById[id] ?? 0
        again.tries += tries
        again.notBefore = Date().addingTimeInterval(wait)
        queue.insert(again, at: 0)
        notifyState(id, state(id))
        DispatchQueue.main.asyncAfter(deadline: .now() + wait) { [weak self] in self?.pumpQueue() }
    }

    private func forgetMeasures(_ id: String) {
        progressById.removeValue(forKey: id)
        partialEndById.removeValue(forKey: id)
        bytesById.removeValue(forKey: id)
        runById.removeValue(forKey: id)
        totalById.removeValue(forKey: id)
        measuredAt.removeValue(forKey: id)
    }

    private func discardBundle(id: String) {
        guard relativePathById[id] != nil else { return }
        if id == playedId { return UserDefaults.standard.set(id, forKey: Self.discardKey) }
        forgetMeasures(id)
        if let bundle = resolvedAssetURL(id: id) { try? FileManager.default.removeItem(at: bundle) }
        relativePathById.removeValue(forKey: id)
        persistAssetState()
    }

    private func finishTask(id: String, error: NSError?, failure: String = "unknown") {
        queue.removeAll { $0.id == id }
        starting.remove(id)

        if let error {
            forgetMeasures(id)
            // Nothing may report the partial bundle as ready or play it.
            completedIds.remove(id)
            discardBundle(id: id)
            persistAssetState()
            let cause = (error.userInfo[NSUnderlyingErrorKey] as? NSError).map { " <- [\($0.domain) \($0.code)]" } ?? ""
            NSLog("[Download] task \(id) failed: [\(error.domain) \(error.code)] \(error.localizedDescription)\(cause)")
            // Retained: a failure in the background reaches the WebView once it listens.
            notifyListeners("downloadFailed", data: ["id": id, "progress": 0, "state": "failed", "failure": failure],
                            retainUntilConsumed: true)
            postNotification(id: id, success: false)
            batchFailed += 1
        } else {
            progressById[id] = 100
            completedIds.insert(id)
            persistAssetState()
            notifyListeners("downloadComplete", data: [
                "id": id,
                "progress": 100,
                "state": "completed",
                "localUrl": resolvedAssetURL(id: id)?.absoluteString ?? "",
            ])
            postNotification(id: id, success: true)
        }
        finishBatchItem()
        pumpQueue()
    }

    /// All queued background events for the session have been delivered — tell
    /// the OS we're done so it can suspend us again (and doesn't throttle us).
    public func urlSessionDidFinishEvents(forBackgroundURLSession session: URLSession) {
        guard let identifier = session.configuration.identifier else { return }
        DispatchQueue.main.async {
            BackgroundDownloadCompletion.finish(identifier)
        }
    }

    // MARK: - Live Activity

    /// Deal with a Live Activity left over from a previous run.
    ///
    /// The system owns a running activity, not us: it outlives the process, and
    /// nothing runs at force-quit to retire it (`applicationWillTerminate` is
    /// not called when the app is swiped away). So the card can still be on the
    /// Lock Screen at launch, and without this the next download would publish a
    /// second one beside it.
    ///
    /// A transfer the session still holds means the card is legitimate and gets
    /// adopted, batch counters included. Otherwise the queue it described is
    /// gone — force-quit cancels background transfers — and it is retired.
    private func reclaimOrphanActivities() {
        let orphans = Activity<DownloadActivityAttributes>.activities
        guard !orphans.isEmpty else { return }

        allTasks { [weak self] tasks in
            guard let self = self else { return }
            let liveIds = tasks.compactMap { ($0 as? AVAggregateAssetDownloadTask)?.taskDescription }
            guard !liveIds.isEmpty, let adopted = orphans.first else {
                for activity in orphans {
                    Task { await activity.end(nil, dismissalPolicy: .immediate) }
                }
                return
            }
            // Keep one, retire any extras, and let the running state carry it
            // until the WebView pushes fresh copy.
            self.activity = adopted
            // Re-seed the batch from what survived, or the first push would
            // report 0% and the first completion would retire the card.
            self.batchTotal = max(self.batchTotal, liveIds.count)
            self.activityCopy = ActivityCopy(
                headline: adopted.content.state.headline,
                detail: adopted.content.state.detail,
                stale: adopted.content.state.stale,
                complete: adopted.content.state.detail,
                failed: adopted.content.state.detail
            )
            self.activityPercent = -1
            for extra in orphans.dropFirst() {
                Task { await extra.end(nil, dismissalPolicy: .immediate) }
            }
        }
    }

    /// Fall back to the first download's banner copy so the card is right from
    /// the first frame. The WebView replaces it via `setActivityCopy` as soon as
    /// it has recomputed the batch, which is the only place that knows whether
    /// to name a title or count the queue.
    private func seedActivityCopy(from id: String) {
        guard activityCopy == nil, let copy = notifById[id] else { return }
        activityCopy = ActivityCopy(
            headline: copy.title,
            detail: copy.progress,
            stale: copy.stale,
            complete: copy.complete,
            failed: copy.failed
        )
    }

    /// Publish the queue's Live Activity — a lock-screen card and, on the models
    /// that have one, the Dynamic Island. Silently skipped when the user has
    /// Live Activities turned off, which is the documented failure mode.
    private func startActivityIfNeeded() {
        guard activity == nil,
              ActivityAuthorizationInfo().areActivitiesEnabled,
              let copy = activityCopy else { return }
        do {
            let state = currentState(with: copy)
            activity = try Activity.request(
                attributes: DownloadActivityAttributes(),
                content: .init(state: state, staleDate: nextStaleDate(state))
            )
            activityPercent = 0
        } catch {
            NSLog("[Download] Live Activity refused: \(error.localizedDescription)")
        }
    }

    /// End every activity this app owns, adopted or not, and reset the batch.
    /// Sweeping the system's list rather than just `activity` is what clears a
    /// card left behind by a previous run that this process never adopted.
    private func retireAllActivities() {
        activity = nil
        activityCopy = nil
        activityPercent = -1
        batchTotal = 0
        batchDone = 0
        batchFailed = 0
        for orphan in Activity<DownloadActivityAttributes>.activities {
            Task { await orphan.end(nil, dismissalPolicy: .immediate) }
        }
    }

    /// A held queue stays true; an estimate is not shown past its own end.
    private func nextStaleDate(_ state: DownloadActivityAttributes.ContentState) -> Date? {
        if state.paused == true { return nil }
        let fresh = Date().addingTimeInterval(Self.activityStaleAfter)
        return state.endsAt.map { min($0, fresh) } ?? fresh
    }

    /// Progress across the whole batch, finished items counted as complete.
    private func overallProgress() -> Double {
        guard batchTotal > 0 else { return 0 }
        let live = activeTasks.keys.reduce(0.0) { $0 + Double(progressById[$1] ?? 0) }
        return min(1, (Double(batchDone) * 100 + live) / (Double(batchTotal) * 100))
    }

    private func currentState(
        with copy: ActivityCopy
    ) -> DownloadActivityAttributes.ContentState {
        let held = isQueueHeld()
        return .init(
            progress: overallProgress(),
            remaining: max(0, batchTotal - batchDone),
            headline: copy.headline,
            detail: held ? copy.paused ?? copy.detail : copy.detail,
            stale: copy.stale,
            finished: false,
            paused: held,
            action: held ? copy.resumeAll : copy.pauseAll,
            endsAt: estimatedEnd(),
            timeLeft: copy.timeLeft
        )
    }

    private func isQueueHeld() -> Bool {
        !queue.isEmpty && queue.allSatisfy { $0.paused || $0.sessionLost == true }
    }

    /// Push the batch's state, coalesced to whole percentage points unless the
    /// caller changed something else (`force`).
    private func pushActivityState(force: Bool = false) {
        guard let activity, let copy = activityCopy else { return }
        let percent = Int(overallProgress() * 100)
        guard force || percent != activityPercent else { return }
        activityPercent = percent
        let state = currentState(with: copy)
        Task { await activity.update(.init(state: state, staleDate: nextStaleDate(state))) }
    }

    /// One download stopped, for any reason. When that empties the queue the
    /// activity reports the outcome and retires.
    private func finishBatchItem() {
        batchDone += 1
        settleBatch()
    }

    /// A download left the batch entirely (the user deleted it), so it should
    /// not count towards the total either.
    private func dropFromBatch() {
        batchTotal = max(0, batchTotal - 1)
        settleBatch()
    }

    private func settleBatch() {
        guard activeTasks.isEmpty, queue.isEmpty else {
            pushActivityState(force: true)
            return
        }
        let finished = batchTotal > 0 && batchDone > 0
        endActivity(outcome: finished ? (batchFailed > 0 ? .failed : .complete) : .abandoned)
        batchTotal = 0
        batchDone = 0
        batchFailed = 0
    }

    private enum BatchOutcome { case complete, failed, abandoned }

    /// Show the outcome briefly, then let the system retire the card. Nothing
    /// finished (the user cleared the queue) retires it at once instead.
    private func endActivity(outcome: BatchOutcome) {
        let current = activity
        let copy = activityCopy
        activity = nil
        activityCopy = nil
        activityPercent = -1
        // No outcome worth showing, or nothing of ours to show it on — sweep
        // instead of returning, or a card this process never adopted survives.
        guard outcome != .abandoned, let current, let copy else {
            retireAllActivities()
            return
        }
        // Anything else on screen predates this batch and has no outcome due.
        for stray in Activity<DownloadActivityAttributes>.activities where stray.id != current.id {
            Task { await stray.end(nil, dismissalPolicy: .immediate) }
        }
        let state = DownloadActivityAttributes.ContentState(
            progress: outcome == .complete ? 1 : overallProgress(),
            remaining: 0,
            headline: copy.headline,
            detail: outcome == .complete ? copy.complete : copy.failed,
            stale: copy.stale,
            finished: true
        )
        Task {
            await current.end(
                .init(state: state, staleDate: nil),
                dismissalPolicy: .after(.now + 5)
            )
        }
    }

    // MARK: - Notifications

    /// Post the (pre-localized) completion or failure banner for a download.
    private func postNotification(id: String, success: Bool) {
        guard let copy = notifById[id] else { return }
        let content = UNMutableNotificationContent()
        content.title = copy.title
        content.body = success ? copy.complete : copy.failed
        content.sound = .default
        content.userInfo = ["openDownloads": true]
        let request = UNNotificationRequest(
            identifier: "download-\(id)",
            content: content,
            trigger: nil // deliver immediately
        )
        UNUserNotificationCenter.current().add(request) { _ in }
        notifById.removeValue(forKey: id)
    }

    // MARK: - Persistence

    private func persistAssetState() {
        UserDefaults.standard.set(relativePathById, forKey: Self.assetsDefaultsKey)
        UserDefaults.standard.set(Array(completedIds), forKey: Self.completedDefaultsKey)
    }

    private func persistQueue() {
        UserDefaults.standard.set(try? JSONEncoder().encode(queue), forKey: Self.queueDefaultsKey)
    }

    /// Rebuild the absolute asset URL from the stored relative path and confirm
    /// the bundle still exists on disk. Returns nil if unknown or deleted.
    private func resolvedAssetURL(id: String) -> URL? {
        guard let relativePath = relativePathById[id] else { return nil }
        let baseURL = URL(fileURLWithPath: NSHomeDirectory())
        let url = baseURL.appendingPathComponent(relativePath)
        return FileManager.default.fileExists(atPath: url.path) ? url : nil
    }

    /// Local `file://` URL for an offline asset (used by NativePlayerPlugin for
    /// offline playback). Exposed for parity with the Android accessor.
    func getAssetUrl(id: String) -> URL? {
        return resolvedAssetURL(id: id)
    }
}
