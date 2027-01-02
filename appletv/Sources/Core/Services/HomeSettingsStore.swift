import Foundation

/// What the "recently added" zones rank by — matches the backend's
/// `RecentlyAddedMode` (recently-added.dto.ts).
enum RecentlyAddedMode: String, Codable {
    case media, file, both
}

/// One entry in the saved zone order: a stable key + visibility.
/// `library-recent:<id>` keys are opt-in per-library "recently added" rows.
struct HomeSectionPref: Codable, Hashable {
    var key: String
    var visible: Bool
}

struct HomeSettings: Codable {
    var order: [HomeSectionPref]
    var recentlyAddedMode: RecentlyAddedMode
}

enum HomeSectionType: String {
    case heroCarousel = "hero-carousel"
    case watchParties = "watch-parties"
    case libraries
    case continueWatching = "continue-watching"
    case queue
    case recommendations
    case likes
    case recentlyAdded = "recently-added"
    case playlists
    case comingSoon = "coming-soon"
    case requestsRecent = "requests-recent"
    case libraryRecent = "library-recent"
}

struct ResolvedHomeSection: Identifiable {
    let key: String
    let type: HomeSectionType
    let visible: Bool
    var libraryId: Int?
    var libraryName: String?
    var id: String { key }
    var pref: HomeSectionPref { HomeSectionPref(key: key, visible: visible) }

    var title: String {
        switch type {
        case .heroCarousel: tr("home_settings.section.hero_carousel")
        case .watchParties: tr("party.rail_title")
        case .libraries: tr("home.libraries")
        case .continueWatching: tr("home.continue_watching")
        case .queue: tr("queue.title")
        case .recommendations: tr("home.recommendations")
        case .likes: tr("home.likes")
        case .recentlyAdded: tr("home.recent_media")
        case .playlists: tr("home.playlists")
        case .comingSoon: tr("home.coming_soon")
        case .requestsRecent: tr("home.requests_recent")
        case .libraryRecent: tr("home.recent_media_in", libraryName ?? "")
        }
    }
}

/// The account's synced layout, null while sync is off. Swapped out by the tests.
struct HomeAccount {
    var layout: () -> [HomeSectionPref]?
    var save: @MainActor ([HomeSectionPref]?) -> Void
}

/// Per-account home layout and "recently added" ranking, kept in UserDefaults; with sync on, the
/// account's order and visibility take over this device's.
@Observable final class HomeSettingsStore {
    static let shared = HomeSettingsStore()

    private static let storageKey = "home.settings"
    private static let libraryRecentPrefix = "library-recent:"
    private static let builtinOrder = [
        "hero-carousel", "watch-parties", "libraries", "continue-watching", "queue",
        "recommendations", "likes", "recently-added", "playlists", "coming-soon",
    ]
    private static let defaultSettings = HomeSettings(
        // The sidebar lists the libraries and opens the queue: their zones show once a layout asks for them.
        order: builtinOrder.map { HomeSectionPref(key: $0, visible: $0 != "libraries" && $0 != "queue") },
        recentlyAddedMode: .file
    )

    var settings: HomeSettings = HomeSettingsStore.defaultSettings {
        didSet { persist() }
    }

    @ObservationIgnored private var loading = false
    @ObservationIgnored var account = HomeAccount(
        layout: { AuthService.shared.currentUser?.homeLayout },
        save: { AuthService.shared.setHomeLayout($0) })

    var synced: Bool { account.layout() != nil }
    /// The account's layout while synced, else this device's own.
    var order: [HomeSectionPref] { account.layout() ?? settings.order }
    static var defaultOrder: [HomeSectionPref] { defaultSettings.order }

    private init() { load() }

    /// Reloads the layout of the account now signed in.
    func rescope() {
        AppSettingsStore.adoptUnscoped(Self.storageKey)
        load()
    }

    private func load() {
        let data = UserDefaults.standard.data(forKey: AppSettingsStore.scoped(Self.storageKey))
        loading = true
        defer { loading = false }
        settings = data.flatMap { try? JSONDecoder().decode(HomeSettings.self, from: $0) } ?? Self.defaultSettings
    }

    @MainActor
    func setOrder(_ order: [HomeSectionPref]) {
        if synced { account.save(order) } else { settings.order = order }
    }

    @MainActor
    func setSync(_ on: Bool) {
        guard on != synced else { return }
        if !on { settings.order = order }
        account.save(on ? settings.order : nil)
    }

    /// `key` past its next shown neighbour; the carousel neither moves nor is passed.
    static func moving(_ order: [HomeSectionPref], _ key: String, by delta: Int) -> [HomeSectionPref] {
        let pinned = HomeSectionType.heroCarousel.rawValue
        guard key != pinned, let from = order.firstIndex(where: { $0.key == key }) else { return order }
        let side = delta < 0 ? Array((0..<from).reversed()) : Array((from + 1)..<order.count)
        guard let to = side.first(where: { order[$0].visible }), order[to].key != pinned else { return order }
        var next = order
        next.insert(next.remove(at: from), at: to)
        return next
    }

    /// A zone shown again goes last; the carousel keeps its place at the top.
    static func showing(_ order: [HomeSectionPref], _ key: String) -> [HomeSectionPref] {
        var next = order
        guard let from = next.firstIndex(where: { $0.key == key }) else { return order }
        next[from].visible = true
        if key != HomeSectionType.heroCarousel.rawValue { next.append(next.remove(at: from)) }
        return next
    }

    func setMode(_ mode: RecentlyAddedMode) {
        settings.recentlyAddedMode = mode
    }

    /// Reconcile the saved order with what's actually available now: keep
    /// the saved order for still-present zones, append any missing
    /// built-ins (default visible) in their canonical position, add one
    /// zone per library (default hidden — opt-in), and drop entries for
    /// libraries that no longer exist.
    func resolve(libraries: [Library], requestsAllowed: Bool, partiesSupported: Bool,
                 queueSupported: Bool, order: [HomeSectionPref]? = nil) -> [ResolvedHomeSection] {
        let builtins = Self.builtinOrder.filter {
            (partiesSupported || $0 != "watch-parties") && (queueSupported || $0 != "queue")
        }
        let libName = Dictionary(uniqueKeysWithValues: libraries.map { ($0.id, $0.name) })
        var available = Set(builtins)
        if requestsAllowed { available.insert("requests-recent") }
        for lib in libraries { available.insert("\(Self.libraryRecentPrefix)\(lib.id)") }

        var seen = Set<String>()
        var merged: [HomeSectionPref] = []
        for pref in order ?? self.order where available.contains(pref.key) && !seen.contains(pref.key) {
            merged.append(pref)
            seen.insert(pref.key)
        }
        // Saved layouts predating the parties get them on top, not appended at the bottom.
        if partiesSupported, !seen.contains("watch-parties") {
            merged.insert(HomeSectionPref(key: "watch-parties", visible: true), at: 0)
            seen.insert("watch-parties")
        }
        // The carousel is pinned first, saved layout or not.
        let carousel = merged.firstIndex { $0.key == "hero-carousel" }.map { merged.remove(at: $0) }
        merged.insert(carousel ?? HomeSectionPref(key: "hero-carousel", visible: true), at: 0)
        seen.insert("hero-carousel")
        // A saved layout predating the queue gets it where the default has it.
        if queueSupported, !seen.contains("queue"), let at = merged.firstIndex(where: { $0.key == "continue-watching" }) {
            merged.insert(HomeSectionPref(key: "queue", visible: false), at: at + 1)
            seen.insert("queue")
        }
        for key in builtins where !seen.contains(key) {
            merged.append(HomeSectionPref(key: key, visible: true))
            seen.insert(key)
        }
        // Permission-gated built-in: only offered when the user can use requests.
        // With no saved preference it defaults visible, slotted just above
        // "recently-added"; a saved order (handled above) wins.
        if requestsAllowed && !seen.contains("requests-recent") {
            let pref = HomeSectionPref(key: "requests-recent", visible: true)
            if let at = merged.firstIndex(where: { $0.key == "recently-added" }) {
                merged.insert(pref, at: at)
            } else {
                merged.append(pref)
            }
            seen.insert("requests-recent")
        }
        for lib in libraries {
            let key = "\(Self.libraryRecentPrefix)\(lib.id)"
            if !seen.contains(key) {
                merged.append(HomeSectionPref(key: key, visible: false))
                seen.insert(key)
            }
        }

        return merged.map { describe($0, libName: libName) }
    }

    private func describe(_ pref: HomeSectionPref, libName: [Int: String]) -> ResolvedHomeSection {
        if pref.key.hasPrefix(Self.libraryRecentPrefix) {
            let libraryId = Int(pref.key.dropFirst(Self.libraryRecentPrefix.count))
            return ResolvedHomeSection(key: pref.key, type: .libraryRecent, visible: pref.visible,
                                        libraryId: libraryId, libraryName: libraryId.flatMap { libName[$0] })
        }
        let type = HomeSectionType(rawValue: pref.key) ?? .recentlyAdded
        return ResolvedHomeSection(key: pref.key, type: type, visible: pref.visible)
    }

    private func persist() {
        guard !loading else { return }
        if let data = try? JSONEncoder().encode(settings) {
            UserDefaults.standard.set(data, forKey: AppSettingsStore.scoped(Self.storageKey))
        }
    }
}
