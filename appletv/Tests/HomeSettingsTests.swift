import XCTest
@testable import FliksTV

final class HomeSettingsTests: XCTestCase {
    private func queueZone(_ saved: [HomeSectionPref]?) -> ResolvedHomeSection? {
        let store = HomeSettingsStore.shared
        let before = store.settings
        defer { store.settings = before }
        if let saved { store.setOrder(saved) } else { store.resetLayout() }
        return store.resolve(libraries: [], requestsAllowed: false, partiesSupported: false, queueSupported: true)
            .first { $0.type == .queue }
    }

    func testTheQueueZoneIsHiddenUntilTheViewerShowsIt() {
        XCTAssertEqual(queueZone(nil)?.visible, false)
        // A layout saved before the zone existed.
        XCTAssertEqual(queueZone([HomeSectionPref(key: "continue-watching", visible: true)])?.visible, false)
        XCTAssertEqual(queueZone([HomeSectionPref(key: "queue", visible: true)])?.visible, true)
        XCTAssertEqual(queueZone([HomeSectionPref(key: "queue", visible: false)])?.visible, false)
    }
}
