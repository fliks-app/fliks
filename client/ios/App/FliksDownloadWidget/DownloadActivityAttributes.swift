import ActivityKit
import AppIntents
import Foundation

/// The card's button. It runs in the app's process, which sets `handler` at launch.
@available(iOS 17.0, *)
struct DownloadQueueIntent: LiveActivityIntent {
    static var title: LocalizedStringResource = "Pause or resume downloads"
    static var isDiscoverable = false
    static var handler: (@MainActor (_ pause: Bool) -> Void)?

    @Parameter(title: "Pause") var pause: Bool

    init() {}
    init(pause: Bool) { self.pause = pause }

    func perform() async throws -> some IntentResult {
        await Self.handler?(pause)
        return .result()
    }
}

/// Shared by the app and the Live Activity widget — the widget renders the
/// state the `DownloadPlugin` publishes.
///
/// One activity covers the whole download queue rather than one per transfer:
/// an auto-download playlist can enqueue a dozen at once, and a dozen stacked
/// cards is not something the system, or the user, wants to deal with.
///
/// Every user-facing string arrives already translated. ngx-translate is the
/// single source of copy for the app, and a widget extension can't reach it.
struct DownloadActivityAttributes: ActivityAttributes {
    struct ContentState: Codable, Hashable {
        /// 0…1 across every download in the batch, finished ones included.
        var progress: Double
        /// Downloads still to finish. Drives the badge in the compact
        /// presentations, where there is no room for the headline.
        var remaining: Int
        /// Pre-translated: the title when there is one download, a count when
        /// there are several.
        var headline: String
        /// Pre-translated status line — downloading / complete / failed.
        var detail: String
        /// Shown instead of `detail` once the content goes stale. Without push
        /// updates the app can't refresh a suspended — or force-quit — queue, and
        /// a frozen percentage presented as live is worse than admitting the
        /// number is out of date.
        var stale: String
        /// Drives the icon and stops the count badge from lingering; the copy
        /// itself lives in `detail`.
        var finished: Bool
        /// The whole queue is held by the user: the button resumes it.
        var paused: Bool?
        /// Button label; no button without one.
        var action: String?
        /// Estimated end of the running transfers, counted down by the system.
        var endsAt: Date?
        /// Pre-translated, `%s` standing for the countdown.
        var timeLeft: String?
    }
}
