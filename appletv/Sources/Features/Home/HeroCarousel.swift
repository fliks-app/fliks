import SwiftUI

/// A few featured titles, one at a time, over their fanart drawn as the page backdrop: the tvOS side of the client's
/// `app-hero-carousel`. Auto-advances unless focus is inside, the app is inactive or motion is reduced.
struct HeroCarousel: View {
    let items: [Media]
    /// Library pages: the library's icon and name above the title.
    var library: Library?
    var onPlay: (_ mediaFileId: Int, _ mediaId: Int, _ episodeId: Int?) -> Void
    var onDetails: (Media) -> Void

    private enum Focus: Hashable { case primary, details, add, dot(Int) }

    @State private var index = 0
    @State private var targets: [Int: PlayTarget?] = [:]
    @FocusState private var focus: Focus?
    @Environment(\.accessibilityReduceMotion) private var reduceMotion
    @Environment(\.scenePhase) private var scenePhase
    @Environment(PlaylistPicker.self) private var playlistPicker
    @Environment(WatchedStore.self) private var watched
    @Environment(Backdrop.self) private var backdrop
    @State private var owner = UUID()
    @State private var scroll = 0.0

    /// The web hero's frame (12% of the screen + 412) under its 74 point top, grown for the larger TV text.
    private let height: CGFloat = 688
    /// The web hero's `--hc-inset`: its text sits this far in from the page's content edge (60 here).
    private let heroInset: CGFloat = 40
    private var current: Media? { items.isEmpty ? nil : items[index % items.count] }
    private var running: Bool { !reduceMotion && focus == nil && scenePhase == .active && items.count > 1 }

    var body: some View {
        ZStack(alignment: .bottomLeading) {
            if let m = current {
                VStack(alignment: .leading, spacing: 0) {
                    slide(m)
                        .id(m.id)
                        .transition(reduceMotion ? .opacity : .asymmetric(
                            insertion: .opacity.combined(with: .offset(x: 40)), removal: .opacity))
                    if items.count > 1 { dots.padding(.top, 72) }
                }
                .padding(.leading, 60 + heroInset)
                .padding(.bottom, 48)
            }
        }
        .frame(maxWidth: .infinity, minHeight: height, maxHeight: height, alignment: .bottomLeading)
        .overlay(alignment: .topLeading) {
            if let library {
                HStack(spacing: 10) {
                    Image(systemName: library.symbol).foregroundStyle(library.tint)
                    Text(library.name).foregroundStyle(.primary)
                }
                .font(.system(size: 32, weight: .bold))
                .shadow(color: .black.opacity(0.8), radius: 3, y: 1)
                .padding(.leading, 60 + heroInset)
                .padding(.top, 60)
            }
        }
        .background {
            GeometryReader { geo in
                Color.clear.onChange(of: geo.frame(in: .global).minY, initial: true) { _, y in
                    // Two fifths of the screen past its top, the backdrop has its ambient look back.
                    scroll = min(1, max(0, -y / 432))
                }
            }
        }
        .onAppear(perform: claim)
        .onChange(of: current?.id) { claim() }
        .onDisappear { backdrop.releaseHero(owner) }
        .preference(key: HeroScrollKey.self, value: [owner: scroll])
        .focusSection()
        .task(id: "\(index)-\(running)") {
            guard running else { return }
            try? await Task.sleep(for: .seconds(7))
            guard !Task.isCancelled else { return }
            go(index + 1)
        }
        .task(id: current?.id) { await resolveTarget() }
    }

    private func claim() {
        backdrop.claimHero(owner, url: current?.fanartUrl)
    }

    private func slide(_ m: Media) -> some View {
        VStack(alignment: .leading, spacing: 12) {
            if let logo = m.logoUrl {
                CachedAsyncImage(url: ImageURL.build(logo, size: .medium), contentMode: .fit) {
                    Text(m.title).font(.system(size: 64, weight: .bold))
                }
                .frame(maxWidth: 480, maxHeight: 96, alignment: .leading)
            } else {
                Text(m.title).font(.system(size: 52, weight: .bold)).lineLimit(2)
            }
            facts(m)
            if let overview = m.overview, !overview.isEmpty {
                Text(overview).font(.body).foregroundStyle(.primary.opacity(0.9)).lineLimit(2).frame(maxWidth: 900, alignment: .leading).padding(.top, 4)
            }
            actions(m).padding(.top, 12)
        }
        .shadow(color: .black.opacity(0.55), radius: 2, y: 1)
    }

    /// The web's meta row: the rating in the warning colour with its star, year, runtime, two genres and the kind's badge.
    private func facts(_ m: Media) -> some View {
        var parts: [String] = []
        if let year = m.year { parts.append(String(year)) }
        if let runtime = m.runtime, runtime > 0 { parts.append(tr("media_detail.runtime_minutes", runtime)) }
        if let genres = m.genres, !genres.isEmpty { parts.append(genres.prefix(2).joined(separator: ", ")) }
        return HStack(spacing: 16) {
            if let rating = m.rating, rating > 0 {
                HStack(spacing: 6) {
                    Image(systemName: "star.fill").font(.system(size: 22))
                    Text(String(format: "%.1f", rating)).fontWeight(.semibold)
                }
                .foregroundStyle(Color.fliks("warning"))
            }
            ForEach(parts, id: \.self) { Text($0).foregroundStyle(.secondary) }
            if let key = m.type.requestLabelKey {
                Text(tr(key))
                    .padding(.horizontal, 14).padding(.vertical, 2)
                    .background(.white.opacity(0.1), in: RoundedRectangle(cornerRadius: 8))
            }
        }
        .font(.callout)
    }

    /// A series swaps Details for Play once its episode is known; focus stays on the same button.
    private func actions(_ m: Media) -> some View {
        let target = targets[m.id] ?? nil
        let play = target != nil || !m.type.hasChildren
        return HStack(spacing: 24) {
            Button {
                if let target { onPlay(target.mediaFileId, m.id, target.episodeId) } else { onDetails(m) }
            } label: {
                if play {
                    Label(playLabel(target), systemImage: "play.fill")
                } else {
                    Label(tr("hero_carousel.details"), systemImage: "info.circle")
                }
            }
            .buttonStyle(.borderedProminent)
            .focused($focus, equals: .primary)
            if play {
                Button(tr("hero_carousel.details")) { onDetails(m) }
                    .buttonStyle(.bordered)
                    .focused($focus, equals: .details)
            }
            IconAction(systemImage: "text.badge.plus", label: tr("playlists.add_to_playlist_title")) {
                playlistPicker.open(mediaId: m.id)
            }
            .focused($focus, equals: .add)
        }
        .fixedSize()
        .defaultFocus($focus, .primary)
    }

    private func playLabel(_ target: PlayTarget?) -> String {
        guard let code = target?.code else { return tr("hero_carousel.play") }
        return trp(target?.resume == true ? "hero_carousel.resume_episode" : "hero_carousel.play_episode", ["code": code])
    }

    /// Entering the dots lands on the slide shown; focusing a dot shows its slide. The current dot is three
    /// wide as on the web; the gap leaves the focus ring clear of the next dot.
    private var dots: some View {
        HStack(spacing: 18) {
            ForEach(items.indices, id: \.self) { i in
                Button { go(i) } label: {
                    Capsule()
                        .fill(.white.opacity(i == index ? 1 : 0.4))
                        .frame(width: i == index ? 42 : 14, height: 14)
                        .padding(.vertical, 10)
                }
                .buttonStyle(DotStyle(focused: focus == .dot(i)))
                .focused($focus, equals: .dot(i))
                .accessibilityLabel(trp("hero_carousel.go_to", ["n": String(i + 1)]))
            }
        }
        .focusSection()
        .defaultFocus($focus, .dot(index), priority: .userInitiated)
        .onChange(of: focus) { _, f in if case let .dot(i) = f { go(i) } }
    }

    private func go(_ i: Int) {
        guard !items.isEmpty else { return }
        let next = ((i % items.count) + items.count) % items.count
        guard next != index else { return }
        withAnimation(.easeInOut(duration: 0.45)) { index = next }
    }

    /// Movies need their file id, series their next episode: both come with the full title.
    private func resolveTarget() async {
        guard let m = current, targets[m.id] == nil else { return }
        guard let media: Media = try? await APIClient.shared.get("/api/media/\(m.id)") else { return }
        let resume: MediaResumeInfo?? = try? await APIClient.shared.get("/api/playback/media/\(m.id)")
        if m.type.hasChildren { await watched.loadSeries(m.id) }
        let target = PlayTarget.of(media, resume: resume ?? nil, watchedEpisodes: watched.watchedEpisodes[m.id] ?? [])
        targets[m.id] = .some(target)
    }
}

private struct DotStyle: ButtonStyle {
    let focused: Bool
    func makeBody(configuration: Configuration) -> some View {
        configuration.label
            // Drawn past the dot's own width, so the ring needs no space between the dots.
            .overlay(Capsule().strokeBorder(.white, lineWidth: focused ? 3 : 0).padding(.horizontal, -5).padding(.vertical, 5))
            .animation(.easeOut(duration: 0.15), value: focused)
    }
}
