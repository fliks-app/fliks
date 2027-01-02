import SwiftUI

/// The account queue's rows, to play, move or remove: the queue page and the player's panel both show it.
struct WatchQueueList: View {
    /// The title playing, left out of the player's panel.
    var playing: (mediaId: Int, episodeId: Int?)? = nil
    var onPick: (PlaylistItem) -> Void

    /// The row whose remove button holds the focus.
    @FocusState private var removing: Int?
    private let queue = WatchQueueStore.shared

    private var rows: [PlaylistItem] {
        guard let playing else { return queue.rows }
        return queue.rows.filter { !$0.entry.isTitle(playing.mediaId, playing.episodeId) }
    }

    var body: some View {
        let shown = rows.map(\.itemId)
        LazyVStack(spacing: 12) {
            if shown.isEmpty { Text(tr("queue.nothing")).foregroundStyle(.secondary) }
            ForEach(Array(rows.enumerated()), id: \.element.itemId) { index, row in
                HStack(spacing: 20) {
                    Button { onPick(row) } label: { label(row) }
                    // Dimmed rather than disabled at the ends: the focus stays on the pressed button.
                    Button { move(row, by: -1, among: shown) } label: { Image(systemName: "chevron.up") }
                        .opacity(index == 0 ? 0.3 : 1)
                        .accessibilityLabel(tr("provider_list.move_up"))
                    Button { move(row, by: 1, among: shown) } label: { Image(systemName: "chevron.down") }
                        .opacity(index == shown.count - 1 ? 0.3 : 1)
                        .accessibilityLabel(tr("provider_list.move_down"))
                    Button {
                        // The focused button leaves with its row: the remote goes on from the next one.
                        removing = index + 1 < shown.count ? shown[index + 1] : index > 0 ? shown[index - 1] : nil
                        Task { await queue.remove(itemId: row.itemId) }
                    } label: { Image(systemName: "xmark") }
                        .focused($removing, equals: row.itemId)
                        .accessibilityLabel(tr("queue.remove"))
                }
                .buttonStyle(.bordered)
                .focusSection()
            }
        }
    }

    private func move(_ row: PlaylistItem, by delta: Int, among shown: [Int]) {
        Task { await queue.move(itemId: row.itemId, by: delta, shown: shown) }
    }

    private func label(_ row: PlaylistItem) -> some View {
        HStack(spacing: 24) {
            PosterImage(path: row.episode?.stillUrl ?? row.media.fanartUrl ?? row.media.posterUrl, size: .thumb)
                .frame(width: 144, height: 81)
                .clipped()
                .overlay(alignment: .bottom) {
                    if row.progressPercent > 0 { ProgressBar(percent: row.progressPercent).padding(6) }
                }
            VStack(alignment: .leading, spacing: 4) {
                Text(row.media.title).lineLimit(1)
                if let code = row.episodeCode { Text(code).font(.caption).opacity(0.7) }
            }
            Spacer(minLength: 0)
        }
    }
}

/// The queue's tab in the player's info panel.
struct PlayerQueuePanel: View {
    let coordinator: PlayerCoordinator

    var body: some View {
        ScrollView {
            WatchQueueList(playing: coordinator.currentItemIds) { row in Task { await coordinator.play(row) } }
                .padding(.horizontal, 60)
                .padding(.vertical, 24)
        }
    }
}
