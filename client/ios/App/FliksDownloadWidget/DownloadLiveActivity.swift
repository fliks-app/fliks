import ActivityKit
import SwiftUI
import WidgetKit

/// Fliks brand navy, matching the app's launch background.
private let brandBackground = Color(red: 0x1d / 255, green: 0x23 / 255, blue: 0x2a / 255)

private func percentLabel(_ progress: Double) -> String {
    progress.formatted(.percent.precision(.fractionLength(0)))
}

private func iconName(
    _ state: DownloadActivityAttributes.ContentState,
    stale: Bool
) -> String {
    if state.finished { return "checkmark.circle.fill" }
    return stale ? "exclamationmark.circle.fill" : "arrow.down.circle.fill"
}

/// The status line, swapped for the stale copy once the system tells us the
/// content is out of date.
private func detailLabel(
    _ state: DownloadActivityAttributes.ContentState,
    stale: Bool
) -> String {
    stale && !state.finished ? state.stale : state.detail
}

/// The system counts down by itself; past the stale date the estimate is no longer shown.
@ViewBuilder
private func timeLeftLabel(
    _ state: DownloadActivityAttributes.ContentState,
    stale: Bool
) -> some View {
    if !stale, let endsAt = state.endsAt, endsAt > .now, let format = state.timeLeft {
        let parts = format.components(separatedBy: "%s")
        (Text(parts.first ?? "") + Text(timerInterval: Date.now...endsAt, countsDown: true) + Text(parts.count > 1 ? parts[1] : ""))
            .monospacedDigit()
            .multilineTextAlignment(.trailing)
    } else {
        Text(percentLabel(state.progress)).monospacedDigit()
    }
}

/// iOS 17 is the first to run a button on a card.
@ViewBuilder
private func queueButton(_ state: DownloadActivityAttributes.ContentState) -> some View {
    if #available(iOS 17.0, *), !state.finished, let action = state.action {
        let paused = state.paused == true
        Button(intent: DownloadQueueIntent(pause: !paused)) {
            Label(action, systemImage: paused ? "play.fill" : "pause.fill").font(.caption)
        }
        .tint(.white)
    }
}

/// The lock-screen card.
private struct DownloadCardView: View {
    let state: DownloadActivityAttributes.ContentState
    let stale: Bool

    var body: some View {
        VStack(alignment: .leading, spacing: 8) {
            HStack(spacing: 8) {
                Image(systemName: iconName(state, stale: stale))
                    .foregroundStyle(.white)
                Text(state.headline)
                    .font(.headline)
                    .foregroundStyle(.white)
                    .lineLimit(1)
            }
            ProgressView(value: state.progress)
                .tint(.white)
                .opacity(stale ? 0.4 : 1)
            HStack {
                Text(detailLabel(state, stale: stale))
                Spacer()
                timeLeftLabel(state, stale: stale)
            }
            .font(.caption)
            .foregroundStyle(.white.opacity(0.7))
            queueButton(state)
        }
        .padding()
    }
}

/// Live Activity for the offline download queue: a lock-screen card, plus the
/// Dynamic Island presentations on the models that have one.
struct DownloadLiveActivity: Widget {
    var body: some WidgetConfiguration {
        ActivityConfiguration(for: DownloadActivityAttributes.self) { context in
            DownloadCardView(state: context.state, stale: context.isStale)
                .activityBackgroundTint(brandBackground)
                .activitySystemActionForegroundColor(.white)
        } dynamicIsland: { context in
            DynamicIsland {
                DynamicIslandExpandedRegion(.leading) {
                    Image(systemName: iconName(context.state, stale: context.isStale))
                        .foregroundStyle(.white)
                }
                DynamicIslandExpandedRegion(.trailing) {
                    Text(percentLabel(context.state.progress)).monospacedDigit()
                }
                DynamicIslandExpandedRegion(.bottom) {
                    VStack(alignment: .leading, spacing: 4) {
                        Text(context.state.headline).font(.caption).lineLimit(1)
                        ProgressView(value: context.state.progress)
                            .tint(.white)
                            .opacity(context.isStale ? 0.4 : 1)
                        HStack {
                            Text(detailLabel(context.state, stale: context.isStale))
                            Spacer()
                            timeLeftLabel(context.state, stale: context.isStale)
                        }
                        .font(.caption2)
                        .foregroundStyle(.secondary)
                        queueButton(context.state)
                    }
                }
            } compactLeading: {
                // The queue depth is the one thing worth the few points of room
                // here; the headline has nowhere to go.
                if context.state.remaining > 1 && !context.state.finished {
                    Text("\(context.state.remaining)").monospacedDigit()
                } else {
                    Image(systemName: "arrow.down")
                }
            } compactTrailing: {
                Text(percentLabel(context.state.progress)).monospacedDigit()
            } minimal: {
                Image(systemName: iconName(context.state, stale: context.isStale))
            }
        }
    }
}
