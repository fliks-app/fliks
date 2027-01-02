import XCTest
@testable import FliksTV

final class StallTimeoutTests: XCTestCase {
    func testOnlyAStarvedPlayerWaitsPastTheSegmentWait() {
        XCTAssertEqual(stallTimeout(bufferAhead: 20), 15)
        XCTAssertGreaterThan(stallTimeout(bufferAhead: 1), 60)
        XCTAssertGreaterThan(stallTimeout(bufferAhead: nil), 60)
    }
}
