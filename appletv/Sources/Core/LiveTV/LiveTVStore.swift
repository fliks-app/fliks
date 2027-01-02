import Foundation

/// What a record button offers for one airing.
enum RecordOffer: Equatable {
    case record
    case cancel(Recording)
    case recorded
    case unavailable

    static func of(_ found: Recording?, libraryOk: Bool) -> RecordOffer {
        guard let found, found.mine else { return libraryOk ? .record : .unavailable }
        return found.state == "scheduled" || found.state == "recording" ? .cancel(found) : .recorded
    }

    var labelKey: String {
        switch self {
        case .record: "liveTv.recordings.record"
        case .cancel: "liveTv.recordings.cancel"
        case .recorded: "liveTv.recordings.recorded"
        case .unavailable: "liveTv.recordings.unavailable"
        }
    }

    var enabled: Bool { self != .recorded && self != .unavailable }
}

/// The recordings tab's sections: conflicts lead the upcoming ones, the latest lead the finished and failed.
struct RecordingGroup: Identifiable, Equatable {
    let id: String
    let items: [Recording]

    static func of(_ items: [Recording]) -> [RecordingGroup] {
        func pick(_ states: String...) -> [Recording] { items.filter { states.contains($0.state) } }
        func conflict(_ r: Recording) -> Int { r.plan?.status == "conflict" ? 0 : 1 }
        return [
            RecordingGroup(id: "in_progress", items: pick("recording", "importing").sorted { $0.startsAt < $1.startsAt }),
            RecordingGroup(id: "upcoming", items: pick("scheduled").sorted {
                (conflict($0), $0.startsAt) < (conflict($1), $1.startsAt)
            }),
            RecordingGroup(id: "finished", items: pick("done").sorted { $0.startsAt > $1.startsAt }),
            RecordingGroup(id: "failed", items: pick("failed").sorted { $0.startsAt > $1.startsAt }),
        ].filter { !$0.items.isEmpty }
    }
}

/// Whether the account has live TV, and the recordings every live TV screen reads.
@MainActor @Observable
final class LiveTvStore {
    static let shared = LiveTvStore()

    private(set) var status: LiveTvStatus?
    private(set) var recordings: [Recording] = []
    private(set) var rules: [RecordingRule] = []
    private(set) var loaded = false
    /// The last read failed: empty lists then say nothing.
    private(set) var failed = false
    private var userId: Int?
    @ObservationIgnored private var seq = 0

    /// A recording took a live session's tuner.
    @ObservationIgnored var onSessionTaken: ((String) -> Void)?

    private init() {}

    private var current: Bool { userId != nil && userId == AuthService.shared.currentUser?.id }

    /// Anything refused (old server, no permission) hides the feature.
    var available: Bool { current && status?.available == true }
    var recordingStatus: RecordingStatus? { current ? status?.recording : nil }
    var canRecord: Bool { recordingStatus != nil }

    func refresh() async {
        let user = AuthService.shared.currentUser?.id
        if user != userId {
            userId = user
            status = nil
            recordings = []
            rules = []
            loaded = false
        }
        guard user != nil else { return }
        do {
            let fresh = try await LiveTvAPI.status()
            if user == userId { status = fresh }
        } catch APIError.transport {
            // Out of reach for a moment: the entry stays.
        } catch {
            if user == userId { status = nil }
        }
    }

    func loadRecordings() async {
        guard canRecord else { return }
        seq += 1
        let mine = seq
        do {
            async let items = LiveTvAPI.recordings()
            async let series = LiveTvAPI.rules()
            let (a, b) = try await (items, series)
            guard mine == seq else { return }
            recordings = a
            rules = b
            failed = false
        } catch {
            guard mine == seq else { return }
            failed = true
        }
        loaded = true
    }

    /// Failed and cancelled ones leave the airing free to record again.
    func recording(channel: Int, startsAt: Date) -> Recording? {
        recordings.first {
            $0.channelId == channel && abs($0.startsAt.timeIntervalSince(startsAt)) < 1
                && $0.state != "failed" && $0.state != "cancelled"
        }
    }

    /// The caller's rule for this show, as far as the client can tell without the server's series key.
    func rule(channel: Int, title: String) -> RecordingRule? {
        rules.first { $0.mine && $0.title == title && ($0.anyChannel || $0.channelId == channel) }
    }

    /// `ok` when the library a recording of this channel lands in takes it; without a kind, either of the two will do.
    func libraryState(_ channel: LiveChannel, kind: String? = nil) -> String {
        guard let status = recordingStatus else { return "unset" }
        if channel.restricted == true { return status.restricted }
        if let kind { return kind == "movie" ? status.movie : status.series }
        let states = [status.series, status.movie]
        return states.contains("ok") ? "ok" : states.contains("unset") ? "unset" : "no_access"
    }

    func offer(_ channel: LiveChannel, startsAt: Date) -> RecordOffer {
        RecordOffer.of(recording(channel: channel.id, startsAt: startsAt), libraryOk: libraryState(channel) == "ok")
    }

    // MARK: - Actions

    func record(_ channelId: Int, startsAt: Date, options: RecordingOptions = RecordingOptions()) async {
        await refusable { [try await LiveTvAPI.record(channelId, startsAt: startsAt, options: options)] }
    }

    func recordSeries(_ channelId: Int, startsAt: Date, options: RecordingOptions = RecordingOptions()) async {
        if await refusable({ try await LiveTvAPI.createRule(channelId, startsAt: startsAt, options: options).upcoming }) {
            NotificationToastService.shared.show(tr("liveTv.recordings.series_set"))
        }
    }

    /// True when every new recording has a tuner.
    @discardableResult
    private func refusable(_ call: () async throws -> [Recording]) async -> Bool {
        var added: [Recording] = []
        do {
            added = try await call()
        } catch {
            NotificationToastService.shared.show(tr(Self.refusalKey(error)))
            await loadRecordings()
            return false
        }
        await loadRecordings()
        // A new one can also take the tuner from a later one already planned.
        let ids = Set(added.map(\.id))
        let conflict = (added + recordings).contains { r in
            r.plan?.status == "conflict" && ([r.id] + (r.plan?.with.map(\.id) ?? [])).contains(where: ids.contains)
        }
        if conflict { NotificationToastService.shared.show(tr("liveTv.recordings.conflict")) }
        return !conflict
    }

    static func refusalKey(_ error: Error) -> String {
        guard case APIError.liveTv(let refusal) = error else { return "liveTv.recordings.error_record" }
        switch refusal.code {
        case "livetv_recording_no_library", "livetv_recording_restricted": return "liveTv.recordings.error_no_library"
        case "livetv_recording_no_access": return "liveTv.recordings.error_no_access"
        default: return "liveTv.recordings.error_record"
        }
    }

    /// What was recorded of a running or failed one goes with it, so those ask first.
    nonisolated static func asksFirst(_ recording: Recording) -> Bool {
        recording.state == "recording" && recording.can.stop || recording.state == "failed"
    }

    /// Deleting a rule cancels what it is recording right now.
    nonisolated static func asksFirst(_ rule: RecordingRule) -> Bool {
        rule.upcoming.contains { $0.state == "recording" }
    }

    /// Cancels or removes. False when the user backed out.
    @discardableResult
    func cancel(_ recording: Recording) async -> Bool {
        // A button may still hold the recording as it was before it started.
        let now = recordings.first { $0.id == recording.id } ?? recording
        if Self.asksFirst(now), !(await LiveConfirm.delete(now.title)) { return false }
        await change { try await LiveTvAPI.delete(now.id) }
        return true
    }

    @discardableResult
    func deleteRule(_ rule: RecordingRule) async -> Bool {
        let now = rules.first { $0.id == rule.id } ?? rule
        if Self.asksFirst(now), !(await LiveConfirm.delete(now.title)) { return false }
        await change { try await LiveTvAPI.deleteRule(now.id) }
        return true
    }

    /// Runs one change, then reads the lists again whatever it answered.
    @discardableResult
    func change(_ call: () async throws -> Void) async -> Bool {
        var ok = true
        do { try await call() } catch {
            ok = false
            NotificationToastService.shared.show(tr("error.generic"))
        }
        await loadRecordings()
        return ok
    }

    // MARK: - Events

    /// The `livetv.*` events of the notification stream.
    func handle(_ data: Data) {
        struct Event: Decodable { let type: String; let sessionId: String?; let reason: String? }
        guard let event = try? JSONDecoder().decode(Event.self, from: data) else { return }
        if event.type == "livetv.recordings.changed" {
            Task { await loadRecordings() }
        } else if event.type == "livetv.session.ended", event.reason == "recording", let sid = event.sessionId {
            onSessionTaken?(sid)
        }
    }
}
