import SwiftUI

/// Bumped when the app returns to the Home root so dynamic zones (continue-
/// watching, recommendations, likes…) refetch and reflect what just changed.
@Observable final class HomeRefresh {
    static let shared = HomeRefresh()
    private init() {}
    var tick = 0
    func bump() { tick += 1 }
}

/// Home: resolves the user's zone layout and renders only the visible zones,
/// in order. Each zone (`HomeRow`) owns its own fetch/loading/empty/error
/// state — nothing here blocks on the others, so a slow or failing zone
/// never blanks the rest of the page. In the edit mode the rows slide right of their controls.
struct HomeView: View {
    var onSelectMedia: (Int) -> Void
    var onSelectEpisode: (_ mediaId: Int, _ episodeId: Int) -> Void
    var onSelectLibrary: (Int) -> Void
    var onSelectPlaylist: (Int) -> Void
    var onOpenQueue: () -> Void
    var onSelectParty: (Int) -> Void
    var onPlay: (_ mediaFileId: Int, _ mediaId: Int, _ episodeId: Int?) -> Void
    var onOpenRail: () -> Void

    @Environment(HomeSettingsStore.self) private var homeSettings
    @Environment(PartyService.self) private var party
    @Environment(HomeRefresh.self) private var refresh
    @Environment(LibraryStore.self) private var libraries
    @Environment(\.accessibilityReduceMotion) private var reduceMotion

    private var sections: [ResolvedHomeSection] { homeSettings.zones(draft) }
    private var hiddenSections: [ResolvedHomeSection] { sections.filter { !$0.visible } }

    /// Width of a row's controls, which the rows slide by.
    static let controlsWidth: CGFloat = 190
    private static let bottomID = "bottom"
    private static let heroKey = HomeSectionType.heroCarousel.rawValue

    @State private var editing = false
    /// A held zone moves in a draft, saved once when dropped.
    @State private var held: String?
    @State private var draft: [HomeSectionPref]?
    @FocusState private var spot: ZoneSpot?
    /// The rows with a focused card.
    @State private var focusedRows: Set<String> = []
    /// The row whose first card is taking the focus back.
    @State private var claimed: String?
    @State private var geometry = PageGeometry()
    @State private var adding = false
    @State private var showOptions = false
    @State private var confirmReset = false

    /// Where things are on screen, read when the page changes height; not state, so scrolling renders nothing.
    private final class PageGeometry {
        var frames: [String: CGRect] = [:]
        var viewport = CGRect.zero
    }

    @State private var featured: ZoneState<FeaturedItem> = .loading

    private var heroVisible: Bool {
        FeaturedItem.supported && sections.contains { $0.type == .heroCarousel && $0.visible }
    }

    /// Holds its place until the picks answer; an empty answer gives the place back.
    private var heroShown: Bool {
        guard heroVisible else { return false }
        if case .loading = featured { return true }
        return !featured.items.isEmpty
    }

    private var partiesShown: Bool { sections.contains { $0.type == .watchParties && $0.visible } }

    /// The empty parties rail's call to action: below every zone, so its arrival moves none of them.
    private var newPartyShown: Bool {
        partiesShown && party.canCreate && party.homePartiesLoaded && party.homeParties.isEmpty
    }

    var body: some View {
        ScrollViewReader { proxy in
            page(proxy)
                .onExitCommand(perform: editing ? { back(proxy) } : nil)
                // Focus left the held zone (the rail): it goes back where it was.
                .onChange(of: spot) { old, new in
                    if let held, old == .selector(held), new != old { release(save: false) }
                }
                .sheet(isPresented: $showOptions) { HomeOptionsView() }
                .confirmationDialog(tr("home_settings.add_zone"), isPresented: $adding, titleVisibility: .visible) {
                    ForEach(hiddenSections) { zone in
                        Button(zone.title) { show(zone.key, proxy) }
                    }
                    Button(tr("common.cancel"), role: .cancel) {}
                }
                .confirmationDialog(tr("home_settings.reset_confirm_title"), isPresented: $confirmReset,
                                    titleVisibility: .visible) {
                    Button(tr("home_settings.reset"), role: .destructive) {
                        homeSettings.setOrder(homeSettings.zones(HomeSettingsStore.defaultOrder).map(\.pref))
                    }
                    Button(tr("common.cancel"), role: .cancel) {}
                } message: {
                    Text(tr("home_settings.reset_confirm"))
                }
        }
        .task(id: "\(refresh.tick)-\(heroVisible)") {
            guard heroVisible else { return }
            await revalidateZone("featured", apply: { featured = $0 }) {
                try await APIClient.shared.list("/api/home/featured")
            }
        }
        .task(id: refresh.tick) { await libraries.load() }
        .task(id: refresh.tick) { await WatchQueueStore.shared.refresh() }
        .task { await ServerVersion.shared.refresh() }
        // Fetched here, not in the row: an empty rail renders nothing, so a task on it would never run. The
        // stream is only open inside a party, hence the timer instead of `party.updated`.
        .task(id: "\(refresh.tick)-\(partiesShown)") {
            while partiesShown, !Task.isCancelled {
                await party.refreshHomeParties()
                try? await Task.sleep(for: .seconds(15))
            }
        }
    }

    private func page(_ proxy: ScrollViewProxy) -> some View {
        ScrollView {
            VStack(alignment: .leading, spacing: 0) {
                if heroShown {
                    HeroCarousel(items: featured.items.map(\.media), onPlay: onPlay,
                                 onDetails: { onSelectMedia($0.id) })
                        .environment(\.zonesEditing, editing)
                        .environment(\.zoneClaim, claimed == Self.heroKey)
                        .disabled(editing)
                        .overlay(alignment: .leading) {
                            if editing {
                                HStack(spacing: 20) {
                                    ZoneHideButton { hide(Self.heroKey) }
                                        .focused($spot, equals: .hide(Self.heroKey))
                                        .disabled(held != nil)
                                    ZoneEdge(enabled: spot == .hide(Self.heroKey) && held == nil) { leave(Self.heroKey, proxy) }
                                }
                                .padding(.leading, 80)
                                // Up from the first row finds it through the whole width.
                                .frame(maxWidth: .infinity, alignment: .leading)
                                .focusSection()
                            }
                        }
                }
                VStack(alignment: .leading, spacing: 44) {
                    // Not lazy: the focus and the scroll have to reach a row that is off screen.
                    ForEach(sections.filter { $0.visible && $0.type != .heroCarousel }) { section in
                        row(section, proxy)
                    }
                    Group {
                        if editing { editBar(proxy) } else { closingCards(proxy) }
                    }
                    .onGeometryChange(for: CGRect.self) { $0.frame(in: .global) } action: {
                        geometry.frames[Self.bottomID] = $0
                    }
                    .id(Self.bottomID)
                }
                .padding(.horizontal, 60)
                // An offset, not a padding: the rows slide without being laid out again at each frame.
                .offset(x: editing ? Self.controlsWidth : 0)
                .padding(.vertical, heroShown ? 24 : 48)
            }
        }
        .onGeometryChange(for: CGRect.self) { $0.frame(in: .global) } action: { geometry.viewport = $0 }
        .ignoresSafeArea(edges: heroShown ? .top : [])
    }

    private func closingCards(_ proxy: ScrollViewProxy) -> some View {
        HStack(spacing: 40) {
            if newPartyShown {
                HomeActionCard(symbol: "person.2", title: tr("party.watch_together"),
                               hint: tr("party.rail_empty")) { party.openCreate() }
            }
            HomeActionCard(symbol: "square.grid.2x2", title: tr("home.customize"),
                           hint: tr("home.customize_hint")) { enter(nil, proxy) }
                .focused($spot, equals: .customize)
        }
        // Both cards take the taller one's height.
        .fixedSize(horizontal: false, vertical: true)
        .focusSection()
    }

    private func editBar(_ proxy: ScrollViewProxy) -> some View {
        HStack(spacing: 30) {
            if !hiddenSections.isEmpty {
                Button(tr("home_settings.add_zone"), systemImage: "plus") { adding = true }
                    .focused($spot, equals: .add)
            }
            Button(tr("home_settings.options"), systemImage: "slider.horizontal.3") { showOptions = true }
                .focused($spot, equals: .options)
            Button(tr("home_settings.reset"), systemImage: "arrow.counterclockwise") { confirmReset = true }
            Button(tr("common.done"), systemImage: "checkmark") { leave(nil, proxy) }
        }
        .disabled(held != nil)
        .frame(maxWidth: .infinity, alignment: .leading)
        // Reaches under the rows' controls, or Down from the last one would not find it.
        .padding(.leading, Self.controlsWidth)
        .focusSection()
        .padding(.leading, -Self.controlsWidth)
    }

    private func row(_ section: ResolvedHomeSection, _ proxy: ScrollViewProxy) -> some View {
        let key = section.key
        return HomeRow(
            section: section,
            librariesState: libraries.visibleState,
            onRetryLibraries: { Task { await libraries.load() } },
            onSelectMedia: onSelectMedia,
            onSelectEpisode: onSelectEpisode,
            onSelectLibrary: onSelectLibrary,
            onSelectPlaylist: onSelectPlaylist,
            onOpenQueue: onOpenQueue,
            onSelectParty: onSelectParty,
            onPlay: onPlay,
            featuredIds: heroShown ? Set(featured.items.map(\.id)) : []
        )
        .environment(\.zonesEditing, editing)
        .environment(\.zoneClaim, claimed == key)
        .disabled(editing)
        // A preference, not `.focused` on the row: that one takes the focus away from its cards.
        .onPreferenceChange(ZoneFocus.self) { hasFocus in
            if hasFocus { focusedRows.insert(key) } else { focusedRows.remove(key) }
        }
        .overlay(alignment: .leading) {
            ZoneEdge(enabled: !editing && focusedRows.contains(key)) { enter(key, proxy) }
                .offset(x: -40)
        }
        .overlay(alignment: .leading) {
            if editing { controls(key, proxy).offset(x: -Self.controlsWidth) }
        }
        .onGeometryChange(for: CGRect.self) { $0.frame(in: .global) } action: { geometry.frames[key] = $0 }
        .id(key)
    }

    private func controls(_ key: String, _ proxy: ScrollViewProxy) -> some View {
        HStack(spacing: 0) {
            ZoneEdge(enabled: spot == .hide(key) && held == nil, action: onOpenRail)
            ZoneHideButton { hide(key) }
                .focused($spot, equals: .hide(key))
                .disabled(held != nil)
                .padding(.trailing, 20)
            ZoneSelector(held: held == key) {
                if held == key { release(save: true) } else { pickUp(key) }
            }
            .focused($spot, equals: .selector(key))
            .disabled(held != nil && held != key)
            .onMoveCommand(perform: held == key ? { move($0, proxy) } : nil)
            ZoneEdge(enabled: spot == .selector(key) && held == nil) { leave(key, proxy) }
        }
        // Up from a button of the bottom bar finds them through the whole width.
        .frame(maxWidth: .infinity, alignment: .leading)
        .focusSection()
    }

    private var animation: Animation? { reduceMotion ? nil : .easeOut(duration: 0.25) }

    /// Runs `change`, which adds or removes rows above, leaving `id` where it is on screen.
    private func keeping(_ id: String, _ proxy: ScrollViewProxy, _ change: () -> Void) {
        let frame = geometry.frames[id] ?? .zero
        let room = geometry.viewport.height - frame.height
        withAnimation(animation) {
            change()
            if room > 0 {
                proxy.scrollTo(id, anchor: UnitPoint(x: 0, y: (frame.minY - geometry.viewport.minY) / room))
            }
        }
    }

    /// On the up/down button of `key`, or on the bar replacing the closing cards.
    private func enter(_ key: String?, _ proxy: ScrollViewProxy) {
        keeping(key ?? Self.bottomID, proxy) { editing = true }
        Task {
            // The controls have to be on screen before one can take the focus. The bar waits for the end of the
            // animation: the focus then scrolls to it at its final place.
            try? await Task.sleep(for: .milliseconds(key == nil ? 300 : 50))
            spot = key.map(ZoneSpot.selector) ?? (hiddenSections.isEmpty ? .options : .add)
        }
    }

    /// On the first card of `key`, or on the card that opens the mode.
    private func leave(_ key: String?, _ proxy: ScrollViewProxy) {
        release(save: false)
        keeping(key ?? Self.bottomID, proxy) { editing = false }
        Task {
            try? await Task.sleep(for: .milliseconds(50))
            guard let key else { spot = .customize; return }
            await claim(key)
        }
    }

    /// The first card of `key`; a zone with no card leaves the focus to the next one, else the one before.
    private func claim(_ key: String) async {
        let keys = sections.filter(\.visible).map(\.key)
        let at = keys.firstIndex(of: key) ?? 0
        for candidate in Array(keys[at...]) + keys[..<at].reversed() {
            claimed = candidate
            try? await Task.sleep(for: .milliseconds(60))
            if candidate == Self.heroKey || !focusedRows.isEmpty { break }
        }
        claimed = nil
    }

    private func back(_ proxy: ScrollViewProxy) {
        if held != nil { release(save: false); return }
        switch spot {
        case let .selector(key), let .hide(key): leave(key, proxy)
        default: leave(nil, proxy)
        }
    }

    private func pickUp(_ key: String) {
        draft = homeSettings.zones().map(\.pref)
        held = key
    }

    private func release(save: Bool) {
        if save, let draft, draft != homeSettings.zones().map(\.pref) { homeSettings.setOrder(draft) }
        draft = nil
        held = nil
    }

    private func move(_ direction: MoveCommandDirection, _ proxy: ScrollViewProxy) {
        guard let held, let draft, direction == .up || direction == .down else { return }
        withAnimation(animation) {
            self.draft = HomeSettingsStore.moving(draft, held, by: direction == .up ? -1 : 1)
            proxy.scrollTo(held, anchor: .center)
        }
    }

    private func hide(_ key: String) {
        var order = homeSettings.zones().map(\.pref)
        let shown = order.filter(\.visible).map(\.key)
        guard let index = order.firstIndex(where: { $0.key == key }), let at = shown.firstIndex(of: key) else { return }
        order[index].visible = false
        // The focus moves to the zone taking its place.
        let next = at + 1 < shown.count ? shown[at + 1] : at > 0 ? shown[at - 1] : nil
        homeSettings.setOrder(order)
        spot = next.map { $0 == Self.heroKey ? .hide($0) : .selector($0) } ?? .add
    }

    private func show(_ key: String, _ proxy: ScrollViewProxy) {
        homeSettings.setOrder(HomeSettingsStore.showing(homeSettings.zones().map(\.pref), key))
        Task {
            // Focus comes back once the dialog is gone.
            try? await Task.sleep(for: .milliseconds(600))
            proxy.scrollTo(key, anchor: .center)
            spot = key == Self.heroKey ? .hide(key) : .selector(key)
        }
    }
}

/// A closing card of the Home, like the web client's "Customize the home" box.
private struct HomeActionCard: View {
    let symbol: String
    let title: String
    let hint: String
    var action: () -> Void

    var body: some View {
        Button(action: action) {
            VStack(alignment: .leading, spacing: 10) {
                Image(systemName: symbol).font(.title2).foregroundStyle(.secondary)
                Spacer(minLength: 0)
                Text(title).font(.headline)
                Text(hint).font(.callout).foregroundStyle(.secondary).lineLimit(2).fixedSize(horizontal: false, vertical: true)
            }
            .padding(40)
            .frame(width: 760, alignment: .topLeading)
            .frame(maxHeight: .infinity, alignment: .topLeading)
            .background(Color.white.opacity(0.08))
        }
        .buttonStyle(.card)
    }
}
