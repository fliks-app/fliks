import XCTest
@testable import FliksTV

final class StreamReloadTests: XCTestCase {
    func testReadsTheSessionOfAStreamReload() {
        let data = Data(#"{"type":"stream.reload","sessionId":"s1"}"#.utf8)
        XCTAssertEqual(StreamReload.sessionId(in: data), "s1")
        XCTAssertNil(StreamReload.sessionId(in: Data(#"{"type":"notification","sessionId":"s1"}"#.utf8)))
    }

    func testFinalRefusalsAreReadFromTheCode() {
        let body = Data(#"{"statusCode":503,"message":"x","code":"playback_node_unavailable"}"#.utf8)
        XCTAssertEqual(PlaybackCapacity.finalRefusal(body), "playback_node_unavailable")
        XCTAssertEqual(PlaybackCapacity.finalRefusal(Data(#"{"code":"video_conversion_off"}"#.utf8)), "video_conversion_off")
        XCTAssertNil(PlaybackCapacity.finalRefusal(Data(#"{"code":"other"}"#.utf8)))
    }
}
