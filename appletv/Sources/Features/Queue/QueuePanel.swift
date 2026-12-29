import SwiftUI

/// The account queue's own panel, down the right side of the page it was opened over.
struct QueuePanel: View {
    var onPlay: (_ mediaFileId: Int, _ mediaId: Int, _ episodeId: Int?) -> Void
    var onWatchTogether: (PartyCreateTarget) -> Void

    @State private var resolving = false
    @State private var onScreen = false
    @State private var confirmClear = false
    private let queue = WatchQueueStore.shared
    @Environment(PartyService.self) private var party
    @Environment(\.dismiss) private var dismiss

    var body: some View {
        VStack(alignment: .leading, spacing: 32) {
            Text(tr("queue.title")).font(.title2.bold())
            if !queue.rows.isEmpty { actions }
            ScrollView {
                WatchQueueList { row in Task { await play([row]) } }
                    .padding(20)
            }
        }
        .padding(48)
        .frame(width: 960, alignment: .topLeading)
        .frame(maxHeight: .infinity, alignment: .top)
        .background(.regularMaterial)
        .frame(maxWidth: .infinity, alignment: .trailing)
        .ignoresSafeArea()
        .presentationBackground(.clear)
        .task { await queue.refresh() }
        .onAppear { onScreen = true }
        .onDisappear { onScreen = false }
        // Cleared, or the last row removed: nothing left to show here.
        .onChange(of: queue.isEmpty) { if queue.isEmpty { dismiss() } }
        .confirmationDialog(tr("queue.clear"), isPresented: $confirmClear, titleVisibility: .visible) {
            Button(tr("queue.clear"), role: .destructive) { Task { await queue.clear() } }
            Button(tr("common.cancel"), role: .cancel) {}
        }
    }

    private var actions: some View {
        HStack(spacing: 24) {
            // From the head, watched or not, past the rows without a file.
            Button { Task { await play(queue.rows) } } label: {
                Label(tr("common.play"), systemImage: "play.fill")
            }
            .buttonStyle(.borderedProminent)
            .disabled(resolving)
            if party.canCreate, let playlistId = queue.playlistId {
                IconAction(systemImage: "person.2.fill", label: tr("party.watch_together")) {
                    onWatchTogether(PartyCreateTarget(name: tr("queue.title"), playlistId: playlistId))
                }
            }
            Button(role: .destructive) { confirmClear = true } label: {
                Label(tr("queue.clear"), systemImage: "trash")
            }
            .buttonStyle(.bordered)
        }
        .focusSection()
    }

    /// Plays the first of `candidates` that has a file.
    private func play(_ candidates: [PlaylistItem]) async {
        guard !resolving else { return }
        resolving = true
        defer { resolving = false }
        for item in candidates {
            let found: Int?
            do {
                found = try await queue.fileId(mediaId: item.media.id, episodeId: item.episode?.id)
            } catch {
                // The server cannot be asked: the rows after would fail the same way.
                if onScreen { NotificationToastService.shared.show(tr("player.next_unavailable")) }
                return
            }
            // The viewer may have closed the panel meanwhile.
            guard onScreen else { return }
            if let fileId = found { return onPlay(fileId, item.media.id, item.episode?.id) }
            NotificationToastService.shared.show(tr("player.next_unavailable"))
        }
    }
}
