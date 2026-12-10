import XCTest
@testable import FliksTV

final class TrackSelectionBurnInTests: XCTestCase {
    private func rows(_ json: String) throws -> [SubtitleFileRow] {
        try JSONDecoder().decode([SubtitleFileRow].self, from: Data(json.utf8))
    }

    private func embedded(_ json: String) throws -> [SubtitleStreamInfo] {
        try JSONDecoder().decode([SubtitleStreamInfo].self, from: Data(json.utf8))
    }

    private let stream = #"[{"streamIndex":3,"codec":"ass","language":"eng","forced":false,"hearingImpaired":false}]"#

    func testEmbeddedTextTrackCarriesItsRowWhenTheServerBurnsItIn() throws {
        let list = try rows(#"[{"id":7,"mediaFileId":1,"language":"eng","codec":"ass","streamIndex":3,"burnIn":true}]"#)
        let tracks = TrackSelection.subtitleTracks(embedded: try embedded(stream), external: list)
        XCTAssertEqual(tracks.map(\.burnInId), [7])
    }

    func testTextTrackStaysSoftWithoutTheFlag() throws {
        let list = try rows(#"[{"id":7,"mediaFileId":1,"language":"eng","codec":"ass","streamIndex":3,"burnIn":false}]"#)
        let tracks = TrackSelection.subtitleTracks(embedded: try embedded(stream), external: list)
        XCTAssertEqual(tracks.map(\.burnInId), [nil])
    }

    func testSidecarCarriesItsOwnRowId() throws {
        let list = try rows(#"[{"id":9,"mediaFileId":1,"language":"fra","codec":"ass","relativePath":"a.fr.ass","burnIn":true}]"#)
        let tracks = TrackSelection.subtitleTracks(embedded: [], external: list)
        XCTAssertEqual(tracks.map(\.burnInId), [9])
    }

    func testAutoPickKeepsTheTextIndexAndTheBurnIn() throws {
        let list = try rows(#"[{"id":7,"mediaFileId":1,"language":"eng","codec":"ass","streamIndex":3,"burnIn":true}]"#)
        let text = TrackSelection.subtitleTracks(embedded: try embedded(stream), external: list)
        let pick = TrackSelection.autoSubtitle(mode: "always", preferredLanguage: "en", audioLanguage: nil,
                                               text: text, bitmap: [])
        XCTAssertEqual(pick, .text(0, burnIn: 7))
        XCTAssertEqual(pick?.burnInId, 7)
        let remembered = TrackSelection.autoSubtitle(mode: "off", preferredLanguage: "en", audioLanguage: nil,
                                                     text: text, bitmap: [], remembered: "eng:embedded")
        XCTAssertEqual(remembered, .text(0, burnIn: 7))
    }
}
