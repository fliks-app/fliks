import XCTest
@testable import FliksTV

final class StreamReloadTests: XCTestCase {
    func testReadsTheSessionOfAStreamReload() {
        let data = Data(#"{"type":"stream.reload","sessionId":"s1"}"#.utf8)
        XCTAssertEqual(StreamReload.sessionId(in: data), "s1")
        XCTAssertNil(StreamReload.sessionId(in: Data(#"{"type":"notification","sessionId":"s1"}"#.utf8)))
    }

    func testNodeUnavailableIsTheCodeOfTheRefusal() {
        let body = Data(#"{"statusCode":503,"message":"x","code":"playback_node_unavailable"}"#.utf8)
        XCTAssertTrue(PlaybackCapacity.isNodeUnavailable(body))
        XCTAssertFalse(PlaybackCapacity.isNodeUnavailable(Data(#"{"code":"other"}"#.utf8)))
    }
}
