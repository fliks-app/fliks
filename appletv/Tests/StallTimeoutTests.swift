import XCTest
@testable import FliksTV

final class StallTimeoutTests: XCTestCase {
    func testOnlyAStarvedPlayerWaitsPastTheSegmentWait() {
        XCTAssertEqual(stallTimeout(bufferAhead: 20), 15)
        XCTAssertGreaterThan(stallTimeout(bufferAhead: 1), 60)
        XCTAssertGreaterThan(stallTimeout(bufferAhead: nil), 60)
    }

    func testAGatewayOrAStartingServerIsNoAnswer() {
        let starting = Data(#"{"message":"errors.starting"}"#.utf8)
        XCTAssertTrue(isUnreachable(status: 502, body: Data()))
        XCTAssertTrue(isUnreachable(status: 503, body: starting))
        XCTAssertFalse(isUnreachable(status: 503, body: Data()))
        XCTAssertFalse(isUnreachable(status: 200, body: Data()))
    }
}
