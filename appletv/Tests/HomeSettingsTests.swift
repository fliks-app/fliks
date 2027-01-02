import XCTest
@testable import FliksTV

@MainActor
final class HomeSettingsTests: XCTestCase {
    private let store = HomeSettingsStore.shared
    private var synced: [HomeSectionPref]?
    private var restore: (() -> Void)?

    override func setUp() async throws {
        let (settings, account) = (store.settings, store.account)
        restore = { [store] in
            store.account = account
            store.settings = settings
        }
        // A fake account: the real one would write to the server the simulator is signed in to.
        synced = nil
        store.account = HomeAccount(layout: { [unowned self] in synced }, save: { [unowned self] in synced = $0 })
        store.setOrder(HomeSettingsStore.defaultOrder)
    }

    override func tearDown() async throws {
        restore?()
    }

    private func prefs(_ keys: String...) -> [HomeSectionPref] {
        keys.map { HomeSectionPref(key: $0.trimmingCharacters(in: ["-"]), visible: !$0.hasPrefix("-")) }
    }

    private func resolved() -> [HomeSectionPref] {
        store.resolve(libraries: [], requestsAllowed: false, partiesSupported: false, queueSupported: true).map(\.pref)
    }

    func testTheQueueZoneIsHiddenUntilTheViewerShowsIt() {
        func queue(_ saved: [HomeSectionPref]) -> Bool? {
            store.setOrder(saved)
            return resolved().first { $0.key == "queue" }?.visible
        }
        XCTAssertEqual(queue(HomeSettingsStore.defaultOrder), false)
        // A layout saved before the zone existed.
        XCTAssertEqual(queue(prefs("continue-watching")), false)
        XCTAssertEqual(queue(prefs("queue")), true)
        XCTAssertEqual(queue(prefs("-queue")), false)
    }

    func testTheSyncedLayoutTakesOverTheLocalOne() {
        store.setOrder(prefs("likes", "playlists"))
        XCTAssertEqual(Array(resolved().map(\.key).prefix(3)), ["hero-carousel", "likes", "playlists"])
        // Unknown keys are ignored, and the carousel stays first wherever it was saved.
        synced = prefs("recently-played", "playlists", "hero-carousel", "likes")
        XCTAssertEqual(Array(resolved().map(\.key).prefix(3)), ["hero-carousel", "playlists", "likes"])
        store.setOrder(prefs("-likes"))
        XCTAssertEqual(synced, prefs("-likes"))
        XCTAssertEqual(store.settings.order, prefs("likes", "playlists"))
    }

    func testSyncOnSendsTheLocalOrderAndOffKeepsTheSharedOne() {
        store.setOrder(prefs("likes", "playlists"))
        store.setSync(true)
        XCTAssertEqual(synced, prefs("likes", "playlists"))
        synced = prefs("playlists", "-likes")
        store.setSync(false)
        XCTAssertNil(synced)
        XCTAssertEqual(store.settings.order, prefs("playlists", "-likes"))
    }

    func testAMoveSkipsHiddenZonesAndStopsAtTheCarousel() {
        let order = prefs("hero-carousel", "likes", "-queue", "playlists")
        XCTAssertEqual(HomeSettingsStore.moving(order, "playlists", by: -1),
                       prefs("hero-carousel", "playlists", "likes", "-queue"))
        XCTAssertEqual(HomeSettingsStore.moving(order, "likes", by: 1),
                       prefs("hero-carousel", "-queue", "playlists", "likes"))
        XCTAssertEqual(HomeSettingsStore.moving(order, "likes", by: -1), order)
        XCTAssertEqual(HomeSettingsStore.moving(order, "playlists", by: 1), order)
        XCTAssertEqual(HomeSettingsStore.moving(order, "hero-carousel", by: 1), order)
        XCTAssertEqual(HomeSettingsStore.showing(order, "queue"),
                       prefs("hero-carousel", "likes", "playlists", "queue"))
    }

    func testAStoredProfileWithoutALayoutStillDecodes() throws {
        let old = try JSONDecoder().decode(StoredProfile.self, from: Data(#"{"id":1,"username":"a"}"#.utf8))
        XCTAssertNil(User(restoring: old).homeLayout)
    }
}
