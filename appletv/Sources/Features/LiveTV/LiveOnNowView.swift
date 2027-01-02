import SwiftUI

/// Every channel with what it airs now: favourites first, then by group.
struct LiveOnNowView: View {
    var onWatch: (Int) -> Void
    var onDetails: (LiveChannel, LiveProgram) -> Void

    @State private var entries: [OnNowEntry] = []
    @State private var total = 0
    @State private var pages = 1
    @State private var group: String?
    @State private var groups: [String] = []
    @State private var loading = true
    @State private var failed = false
    @State private var loadingMore = false
    @State private var generation = 0
    /// The group the entries were read for; coming back from the player keeps them, and the focus with them.
    @State private var shown: String??
    private let store = LiveTvStore.shared

    private struct Section: Identifiable {
        let id: String
        let title: String
        let entries: [OnNowEntry]
    }

    private var sections: [Section] {
        let favorites = entries.filter(\.channel.favorite)
        let rest = Dictionary(grouping: entries.filter { !$0.channel.favorite }) {
            LiveChannel.groupLabel($0.channel.groupName)
        }
        let named = rest.keys.sorted().map { Section(id: $0, title: $0, entries: rest[$0] ?? []) }
        return favorites.isEmpty ? named
            : [Section(id: "*", title: tr("liveTv.favorites"), entries: favorites)] + named
    }

    var body: some View {
        ScrollView {
            LazyVStack(alignment: .leading, spacing: 36) {
                if !groups.isEmpty {
                    Picker(tr("liveTv.guide.filter_group"), selection: $group) {
                        Text(tr("liveTv.guide.all_groups")).tag(String?.none)
                        ForEach(groups, id: \.self) { Text(LiveChannel.groupLabel($0)).tag(String?.some($0)) }
                    }
                    .pickerStyle(.menu)
                }
                if failed {
                    Text(tr("liveTv.guide.load_error"))
                    Button(tr("common.retry")) { Task { await reload() } }
                } else if loading {
                    ProgressView().frame(maxWidth: .infinity)
                } else if entries.isEmpty {
                    Text(tr("liveTv.empty_no_channels")).foregroundStyle(.secondary)
                }
                ForEach(sections) { section in
                    Text(section.title).font(.title3.bold())
                    LazyVGrid(columns: Array(repeating: GridItem(.flexible(), spacing: 30, alignment: .top), count: 4),
                              spacing: 30) {
                        ForEach(section.entries) { card($0) }
                    }
                }
            }
            .padding(.vertical, 20)
            .padding(.horizontal, 20)
        }
        .padding(.horizontal, -20)
        .task(id: group) {
            if groups.isEmpty { groups = (try? await LiveTvAPI.groups()) ?? [] }
            if shown != .some(group) {
                shown = .some(group)
                pages = 1
                await reload()
            } else {
                await reload(quietly: true)
            }
            // A programme that ended hands its card to the next one.
            while !Task.isCancelled {
                try? await Task.sleep(for: .seconds(60))
                if entries.contains(where: { $0.now.map { $0.endsAt <= Date() } ?? false }) { await reload(quietly: true) }
            }
        }
    }

    private func card(_ entry: OnNowEntry) -> some View {
        Button { onWatch(entry.channel.id) } label: {
            VStack(alignment: .leading, spacing: 12) {
                HStack(spacing: 12) {
                    LiveLogo(channel: entry.channel).frame(width: 72, height: 42)
                    Text([entry.channel.number.map(String.init), entry.channel.name].compactMap { $0 }.joined(separator: " "))
                        .font(.callout.weight(.semibold)).lineLimit(1)
                    Spacer(minLength: 0)
                    if let now = entry.now, store.recording(channel: entry.channel.id, startsAt: now.startsAt) != nil {
                        Image(systemName: "record.circle.fill").foregroundStyle(Color.fliks("error"))
                    }
                }
                Text(entry.now?.title ?? tr("liveTv.guide.no_program")).font(.callout).lineLimit(1)
                ProgressBar(percent: entry.now?.progress() ?? 0).opacity(entry.now == nil ? 0 : 1)
                Text(entry.next.map { "\(tr("liveTv.on_now.next_label")) \($0.title)" } ?? " ")
                    .font(.caption).foregroundStyle(.secondary).lineLimit(1)
            }
            .padding(20)
            .frame(maxWidth: .infinity, alignment: .leading)
        }
        .buttonStyle(.card)
        .contextMenu { actions(entry) }
        .onAppear { if entry.id == entries.last?.id { Task { await more() } } }
    }

    @ViewBuilder
    private func actions(_ entry: OnNowEntry) -> some View {
        if let now = entry.now {
            Button { onDetails(entry.channel, now) } label: { Label(tr("liveTv.program_info"), systemImage: "info.circle") }
            if store.canRecord {
                let offer = store.offer(entry.channel, startsAt: now.startsAt)
                if offer.enabled {
                    Button {
                        Task {
                            if case .cancel(let recording) = offer {
                                await store.change { try await LiveTvAPI.delete(recording.id) }
                            } else {
                                await store.record(entry.channel.id, startsAt: now.startsAt)
                            }
                        }
                    } label: { Label(tr(offer.labelKey), systemImage: "record.circle") }
                }
            }
        }
        Button {
            Task { await toggleFavorite(entry.channel) }
        } label: {
            Label(tr("liveTv.toggle_favorite"), systemImage: entry.channel.favorite ? "star.fill" : "star")
        }
    }

    private func toggleFavorite(_ channel: LiveChannel) async {
        do {
            try await LiveTvAPI.setFavorite(channel.id, !channel.favorite)
        } catch {
            NotificationToastService.shared.show(tr("error.generic"))
            return
        }
        if let index = entries.firstIndex(where: { $0.id == channel.id }) {
            entries[index].channel.favorite = !channel.favorite
        }
    }

    private func reload(quietly: Bool = false) async {
        generation += 1
        let mine = generation
        if !quietly { loading = true; entries = [] }
        failed = false
        var found: [OnNowEntry] = []
        var count = 0
        do {
            for page in 1...pages {
                let reply = try await LiveTvAPI.onNow(page: page, group: group)
                guard mine == generation else { return }
                found += reply.entries
                count = reply.total
            }
            entries = found
            total = count
        } catch {
            guard mine == generation else { return }
            failed = !quietly
        }
        loading = false
    }

    private func more() async {
        guard !loadingMore, entries.count < total else { return }
        loadingMore = true
        defer { loadingMore = false }
        let mine = generation
        guard let reply = try? await LiveTvAPI.onNow(page: pages + 1, group: group), mine == generation else { return }
        pages += 1
        total = reply.total
        let known = Set(entries.map(\.id))
        entries += reply.entries.filter { !known.contains($0.id) }
    }
}
