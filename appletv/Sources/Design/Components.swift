import SwiftUI

/// Remote artwork with a neutral placeholder. Takes a raw (unresolved) API
/// image path — resolving through `ImageURL.build` is this view's job, so
/// every caller gets the right `?size=` hint for free.
struct PosterImage: View {
    let path: String?
    var size: ImageSize = .medium

    var body: some View {
        CachedAsyncImage(url: ImageURL.build(path, size: size)) {
            ZStack {
                Rectangle().fill(Color.white.opacity(0.12))
                Image(systemName: "photo").font(.largeTitle).foregroundStyle(.white.opacity(0.35))
            }
        }
    }
}

/// The one card used across every Home rail: poster/still + title + optional
/// subtitle and resume-progress bar. Focus brightens the title and pushes
/// `backdropPath` (falling back to the poster) into the ambient `Backdrop`.
struct MediaCard: View {
    let imagePath: String?
    let title: String?
    var subtitle: String? = nil
    var portrait: Bool = true
    /// 0-100 resume progress; nil falls back to `WatchedStore`, 0 hides the bar.
    var progressPercent: Double? = nil
    var backdropPath: String? = nil
    /// Set to show the watched badge and offer the card actions.
    var mediaId: Int? = nil
    var episodeId: Int? = nil
    /// With `mediaId`, tells whether a title card can be queued; an episode card needs none.
    var kind: MediaKind? = nil
    /// Set on a card of the queue: its menu removes the row.
    var queueRow: Int? = nil
    /// Released but no file: red cross top-left, like the web card.
    var missing: Bool = false
    /// Short top-left tag (episode number), drawn after the missing mark.
    var cornerLabel: String? = nil
    /// Listings with their own ambient backdrop (search, playlists) leave it alone.
    var pushesBackdrop = true
    var onSelect: () -> Void

    @FocusState private var focused: Bool
    @Environment(Backdrop.self) private var backdrop
    @Environment(WatchedStore.self) private var watched

    private var size: CGSize {
        guard portrait else { return CGSize(width: 360, height: 202) }
        return CGSize(width: 220, height: kind == .podcast ? 220 : 330)
    }

    private var isWatched: Bool {
        guard let mediaId else { return false }
        return watched.isWatched(mediaId: mediaId, episodeId: episodeId)
    }

    private var progress: Double? {
        if let progressPercent { return progressPercent }
        guard let mediaId else { return nil }
        return watched.progress(mediaId: mediaId, episodeId: episodeId)
    }

    /// What VoiceOver adds after the title: the subtitle, the watched state or the resume progress.
    private var accessibilityValue: String {
        var parts: [String] = []
        if let subtitle, !subtitle.isEmpty { parts.append(subtitle) }
        if isWatched {
            parts.append(tr("media_info.watched"))
        } else if let progress, progress > 0 {
            parts.append(trp("qoe.percent", ["value": String(Int(progress.rounded()))]))
        }
        if missing { parts.append(tr("media_card.chip_missing")) }
        return parts.joined(separator: ", ")
    }

    var body: some View {
        VStack(alignment: .leading, spacing: 10) {
            Button(action: onSelect) {
                ZStack(alignment: .bottom) {
                    PosterImage(path: imagePath)
                        .frame(width: size.width, height: size.height)
                        .clipped()
                    if let progress, progress > 0 {
                        ProgressBar(percent: progress).padding(8)
                    }
                }
                .overlay(alignment: .topTrailing) { if isWatched { WatchedBadge() } }
                .overlay(alignment: .topLeading) {
                    HStack(spacing: 0) {
                        if missing { MissingBadge() }
                        if let cornerLabel { CornerLabel(text: cornerLabel) }
                    }
                }
            }
            .buttonStyle(.card)
            // A book or a show has no watched state of its own to toggle.
            .cardActions(mediaId: kind?.isSpoken == true ? nil : mediaId, episodeId: episodeId, queueRow: queueRow,
                         queueable: !missing && (episodeId != nil || kind?.isQueueable == true))
            .focused($focused)
            .zoneFocusable()
            .accessibilityLabel(title ?? "")
            .accessibilityValue(accessibilityValue)

            if let title, !title.isEmpty {
                VStack(alignment: .leading, spacing: 2) {
                    Text(title)
                        .font(.callout)
                        .lineLimit(1)
                        .foregroundStyle(focused ? .primary : .secondary)
                    if let subtitle, !subtitle.isEmpty {
                        Text(subtitle)
                            .font(.caption)
                            .foregroundStyle(.secondary)
                            .lineLimit(1)
                    }
                }
                // Follows the focused artwork down as it scales up, like the system cards.
                .offset(y: focused ? 16 : 0)
                .animation(.easeOut(duration: 0.15), value: focused)
            }
        }
        .frame(width: size.width, alignment: .leading)
        .onChange(of: focused) { _, now in
            guard now else { return }
            SoundManager.play()
            // A card with no artwork (a playlist with no posters, a request
            // without a poster) keeps the current backdrop rather than
            // flashing the bare black root.
            if pushesBackdrop { backdrop.follow(backdropPath ?? imagePath) }
        }
    }
}

/// Whether a card of the row has the focus.
struct ZoneFocus: PreferenceKey {
    static let defaultValue = false
    static func reduce(value: inout Bool, nextValue: () -> Bool) { value = value || nextValue() }
}

/// Set on a Home row, narrowed by its rail to the first card: that card takes the focus.
extension EnvironmentValues {
    @Entry var zoneClaim = false
}

private struct ZoneFocusable: ViewModifier {
    @Environment(\.zoneClaim) private var claim
    @FocusState private var focused: Bool

    func body(content: Content) -> some View {
        content.focused($focused).preference(key: ZoneFocus.self, value: focused)
            .onChange(of: claim) { if $1 { focused = true } }
    }
}

extension View {
    func zoneFocusable() -> some View { modifier(ZoneFocusable()) }
}

/// A card with nothing to open (a cast member, a request not in the library): a focus stop without an action,
/// which is what lets the remote scroll the rail.
struct CastCard: View {
    let imagePath: String?
    let name: String
    let character: String
    @FocusState private var focused: Bool

    var body: some View {
        VStack(alignment: .leading, spacing: 10) {
            PosterImage(path: imagePath)
                .frame(width: 220, height: 330)
                .clipped()
                .clipShape(RoundedRectangle(cornerRadius: 12))
                .scaleEffect(focused ? 1.06 : 1)
            Text(name)
                .font(.callout)
                .lineLimit(1)
                .foregroundStyle(focused ? .primary : .secondary)
            Text(character).font(.caption).foregroundStyle(.secondary).lineLimit(1)
        }
        .frame(width: 220, alignment: .leading)
        .focusable()
        .focused($focused)
        .zoneFocusable()
        .animation(.easeOut(duration: 0.15), value: focused)
        .accessibilityElement(children: .ignore)
        .accessibilityLabel(name)
        .accessibilityValue(character)
    }
}

/// Resume bar drawn over card artwork — its own track, since the system
/// `ProgressView` washes out over a bright still.
struct ProgressBar: View {
    /// 0-100.
    let percent: Double
    var fill: Color = .white

    var body: some View {
        GeometryReader { geo in
            ZStack(alignment: .leading) {
                Capsule().fill(.black.opacity(0.55))
                Capsule().fill(fill)
                    .frame(width: geo.size.width * min(max(percent, 0), 100) / 100)
            }
        }
        .frame(height: 6)
    }
}

/// Watched marker drawn over card artwork.
struct WatchedBadge: View {
    var body: some View {
        Image(systemName: "checkmark.circle.fill")
            .font(.system(size: 34))
            .symbolRenderingMode(.palette)
            .foregroundStyle(.white, .green)
            .padding(8)
    }
}

/// Missing-files marker (released, no file) drawn over card artwork.
struct MissingBadge: View {
    var body: some View {
        Image(systemName: "xmark.circle.fill")
            .font(.system(size: 34))
            .symbolRenderingMode(.palette)
            .foregroundStyle(.white, .red)
            .padding(8)
            .accessibilityLabel(tr("media_card.chip_missing"))
    }
}

/// Small dark tag over card artwork (episode number).
struct CornerLabel: View {
    let text: String

    var body: some View {
        Text(text)
            .font(.system(size: 22, weight: .semibold, design: .monospaced))
            .foregroundStyle(.white)
            .padding(.horizontal, 12)
            .padding(.vertical, 4)
            .background(Capsule().fill(.black.opacity(0.7)))
            .padding(8)
    }
}

/// Long-press actions shared by every card: watched toggle, queue, add to playlist.
private struct CardActions: ViewModifier {
    let mediaId: Int?
    let episodeId: Int?
    let queueRow: Int?
    let queueable: Bool
    @Environment(WatchedStore.self) private var watched
    @Environment(PlaylistPicker.self) private var picker

    @ViewBuilder
    func body(content: Content) -> some View {
        if let mediaId {
            content.contextMenu {
                Button {
                    Task { await watched.toggle(mediaId: mediaId, episodeId: episodeId) }
                } label: {
                    let isWatched = watched.isWatched(mediaId: mediaId, episodeId: episodeId)
                    Label(isWatched ? tr("media_card.mark_unwatched") : tr("media_card.mark_watched"),
                          systemImage: isWatched ? "eye.slash" : "checkmark.circle")
                }
                if let queueRow {
                    Button(role: .destructive) {
                        Task { await WatchQueueStore.shared.remove(itemId: queueRow) }
                    } label: {
                        Label(tr("queue.remove"), systemImage: "minus.circle")
                    }
                } else if queueable, WatchQueueStore.shared.offered {
                    Button {
                        Task { await WatchQueueStore.shared.add(mediaId: mediaId, episodeId: episodeId) }
                    } label: {
                        Label(tr("queue.add"), systemImage: QueueButton.symbol)
                    }
                }
                Button {
                    picker.open(mediaId: mediaId, episodeId: episodeId)
                } label: {
                    Label(tr("playlists.add_to_playlist_title"), systemImage: "text.badge.plus")
                }
            }
        } else {
            content
        }
    }
}

extension View {
    func cardActions(mediaId: Int?, episodeId: Int? = nil, queueRow: Int? = nil, queueable: Bool = false) -> some View {
        modifier(CardActions(mediaId: mediaId, episodeId: episodeId, queueRow: queueRow, queueable: queueable))
    }
}

/// "Add to queue" of a title, episode or hero page; absent on a server without the queue.
struct QueueButton: View {
    static let symbol = "text.line.last.and.arrowtriangle.forward"
    let mediaId: Int
    var episodeId: Int? = nil

    var body: some View {
        if WatchQueueStore.shared.offered {
            IconAction(systemImage: Self.symbol, label: tr("queue.add")) {
                Task { await WatchQueueStore.shared.add(mediaId: mediaId, episodeId: episodeId) }
            }
        }
    }
}

/// Horizontal rail of cards. Generic over the item type and its card
/// presentation so every zone can reuse this one scroller.
struct Rail<Item: Identifiable, Card: View>: View {
    let title: String?
    let items: [Item]
    /// Makes the title a button, to the page the rail is a part of.
    var onTitle: (() -> Void)?
    let card: (Item) -> Card

    init(title: String?, items: [Item], onTitle: (() -> Void)? = nil, @ViewBuilder card: @escaping (Item) -> Card) {
        self.title = title
        self.items = items
        self.onTitle = onTitle
        self.card = card
    }

    @Environment(\.zoneClaim) private var claim

    var body: some View {
        VStack(alignment: .leading, spacing: 18) {
            if let title, !title.isEmpty {
                if let onTitle {
                    Button(action: onTitle) {
                        HStack(spacing: 10) { Text(title); Image(systemName: "chevron.right") }.font(.headline)
                    }
                } else {
                    Text(title).font(.title2.bold())
                }
            }
            ScrollView(.horizontal, showsIndicators: false) {
                // Top-aligned: a card without a subtitle line (a movie next to an
                // episode) would otherwise sit half a line lower than its neighbours.
                LazyHStack(alignment: .top, spacing: 30) {
                    ForEach(items) { item in card(item).environment(\.zoneClaim, claim && item.id == items.first?.id) }
                }
                .padding(.vertical, 16)
            }
            .scrollClipDisabled()
        }
        .focusSection()
    }
}

/// Fixed-column grid of cards (library browsing, search — P4+). Same
/// generic shape as `Rail`.
struct ContentGrid<Item: Identifiable, Card: View>: View {
    let title: String?
    let items: [Item]
    var columns: Int = 6
    var onReachEnd: (() -> Void)?
    let card: (Item) -> Card

    init(title: String?, items: [Item], columns: Int = 6, onReachEnd: (() -> Void)? = nil,
         @ViewBuilder card: @escaping (Item) -> Card) {
        self.title = title
        self.items = items
        self.columns = columns
        self.onReachEnd = onReachEnd
        self.card = card
    }

    private var gridColumns: [GridItem] {
        Array(repeating: GridItem(.flexible(), spacing: 30, alignment: .topLeading), count: columns)
    }

    var body: some View {
        VStack(alignment: .leading, spacing: 18) {
            if let title, !title.isEmpty { Text(title).font(.title2.bold()) }
            LazyVGrid(columns: gridColumns, spacing: 30) {
                ForEach(Array(items.enumerated()), id: \.element.id) { idx, item in
                    card(item)
                        .onAppear { if idx >= items.count - columns { onReachEnd?() } }
                }
            }
        }
        .focusSection()
    }
}

// MARK: - Skeletons

struct SkeletonBox: View {
    var cornerRadius: CGFloat = 12
    var body: some View {
        RoundedRectangle(cornerRadius: cornerRadius).fill(Color.white.opacity(0.06))
    }
}

struct SkeletonRail: View {
    let title: String?
    var portrait: Bool = true
    private var size: CGSize { portrait ? .init(width: 220, height: 330) : .init(width: 360, height: 202) }

    var body: some View {
        VStack(alignment: .leading, spacing: 18) {
            if let title, !title.isEmpty { Text(title).font(.title2.bold()) }
            HStack(spacing: 30) {
                ForEach(0..<5, id: \.self) { _ in
                    SkeletonBox().frame(width: size.width, height: size.height)
                }
            }
        }
    }
}

/// A secondary action as a round icon button, as in the Apple TV app: only the primary actions carry a label,
/// so an action row never squeezes its labels onto two lines.
struct IconAction: View {
    let systemImage: String
    let label: String
    var tint: Color?
    let action: () -> Void

    var body: some View {
        Button(action: action) {
            Image(systemName: systemImage).foregroundStyle(tint.map(AnyShapeStyle.init) ?? AnyShapeStyle(.primary))
        }
        .buttonStyle(.bordered)
        .buttonBorderShape(.circle)
        .accessibilityLabel(label)
    }
}

extension View {
    /// The native bordered button; a selected one keeps the app-colour fill once focus moves on.
    @ViewBuilder func selectableButtonStyle(_ selected: Bool) -> some View {
        if selected { buttonStyle(.borderedProminent).tint(Color.fliks(nil)) } else { buttonStyle(.bordered) }
    }
}

/// No system focus decoration (no scale, no highlight card): the tile draws its own focus ring.
struct RingTileStyle: ButtonStyle {
    func makeBody(configuration: Configuration) -> some View {
        configuration.label.opacity(configuration.isPressed ? 0.85 : 1)
    }
}
