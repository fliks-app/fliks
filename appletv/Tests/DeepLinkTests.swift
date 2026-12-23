import XCTest
@testable import FliksTV

final class DeepLinkTests: XCTestCase {
    func testLinksSurviveTheirURL() {
        let links: [DeepLink] = [
            .open(mediaId: 4, episodeId: nil), .open(mediaId: 4, episodeId: 9), .album(id: 4),
            .play(mediaId: 4, episodeId: nil, fileId: nil), .play(mediaId: 4, episodeId: 9, fileId: 12),
        ]
        XCTAssertEqual(links.map { DeepLink($0.url) }, links)
        XCTAssertEqual(links[4].url.absoluteString, "fliks://play/4?episode=9&file=12")
    }

    func testForeignURLsAreIgnored() {
        for raw in ["https://open/4", "fliks://settings/4", "fliks://open/abc"] {
            XCTAssertNil(DeepLink(URL(string: raw)!), raw)
        }
    }
}
