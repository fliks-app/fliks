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

    private let mixedRows = #"""
    [{"id":5,"mediaFileId":1,"language":"eng","codec":"hdmv_pgs_subtitle","streamIndex":1,"burnIn":true},
     {"id":7,"mediaFileId":1,"language":"eng","codec":"ass","streamIndex":3,"burnIn":true},
     {"id":9,"mediaFileId":1,"language":"fra","codec":"ass","relativePath":"a.fr.ass","streamIndex":3,"burnIn":false}]
    """#
    private let mixedStreams = #"""
    [{"streamIndex":1,"codec":"hdmv_pgs_subtitle","language":"eng","forced":false,"hearingImpaired":false},
     {"streamIndex":3,"codec":"ass","language":"eng","forced":false,"hearingImpaired":false}]
    """#

    func testLaunchPickNamesTextAndBitmapTracks() throws {
        let list = try rows(mixedRows)
        let text = TrackSelection.subtitleTracks(embedded: try embedded(mixedStreams), external: list)
        let bitmap = TrackSelection.bitmapSubtitleTracks(list)
        XCTAssertEqual(text.map(\.id), ["emb-3", "ext-9"])
        XCTAssertEqual(TrackSelection.pick(forId: "emb-3", text: text, bitmap: bitmap), .text(0, burnIn: 7))
        XCTAssertEqual(TrackSelection.pick(forId: "ext-9", text: text, bitmap: bitmap), .text(1, burnIn: nil))
        XCTAssertEqual(TrackSelection.pick(forId: "emb-1", text: text, bitmap: bitmap), .burnIn(5))
        XCTAssertNil(TrackSelection.pick(forId: "emb-9", text: text, bitmap: bitmap))
    }

    func testSidecarRowWithAStreamIndexDoesNotFlagTheEmbeddedTrack() throws {
        let list = try rows(#"[{"id":9,"mediaFileId":1,"language":"fra","codec":"ass","relativePath":"a.ass","streamIndex":3,"burnIn":true}]"#)
        let tracks = TrackSelection.subtitleTracks(embedded: try embedded(stream), external: list)
        XCTAssertEqual(tracks.map(\.burnInId), [nil, 9])
    }

    func testMenuPickFollowsTheSelection() throws {
        let list = try rows(mixedRows)
        let text = TrackSelection.subtitleTracks(embedded: try embedded(mixedStreams), external: list)
        XCTAssertEqual(TrackSelection.menuPick(selected: 0, tracks: text, current: nil), .text(0, burnIn: 7))
        XCTAssertEqual(TrackSelection.menuPick(selected: 1, tracks: text, current: .text(0, burnIn: 7)), .text(1, burnIn: nil))
        XCTAssertNil(TrackSelection.menuPick(selected: nil, tracks: text, current: .text(0, burnIn: 7)))
        XCTAssertEqual(TrackSelection.menuPick(selected: nil, tracks: text, current: .burnIn(5)), .burnIn(5))
        XCTAssertEqual(TrackSelection.menuPick(selected: 4, tracks: text, current: nil), .text(4, burnIn: nil))
    }

    func testRenegotiatesOnlyWhenTheBurnInFlips() {
        XCTAssertFalse(TrackSelection.needsRenegotiation(wanted: nil, negotiated: nil))
        XCTAssertFalse(TrackSelection.needsRenegotiation(wanted: .text(2, burnIn: nil), negotiated: nil))
        XCTAssertFalse(TrackSelection.needsRenegotiation(wanted: .text(0, burnIn: 7), negotiated: 7))
        XCTAssertTrue(TrackSelection.needsRenegotiation(wanted: .text(0, burnIn: 7), negotiated: nil))
        XCTAssertTrue(TrackSelection.needsRenegotiation(wanted: nil, negotiated: 7))
        XCTAssertTrue(TrackSelection.needsRenegotiation(wanted: .text(1, burnIn: 9), negotiated: 7))
    }

    func testDroppedBurnInRule() throws {
        let soft = try rows(#"[{"id":7,"mediaFileId":1,"language":"eng","burnIn":false}]"#)
        let claims = try rows(#"[{"id":7,"mediaFileId":1,"language":"eng","burnIn":true}]"#)
        let pick = SubtitlePick.text(0, burnIn: 7)
        XCTAssertEqual(TrackSelection.pickAfterDroppedBurnIn(pick, id: 7, fresh: soft), .text(0, burnIn: nil))
        XCTAssertNil(TrackSelection.pickAfterDroppedBurnIn(pick, id: 7, fresh: claims))
        XCTAssertNil(TrackSelection.pickAfterDroppedBurnIn(pick, id: 7, fresh: []))
        XCTAssertNil(TrackSelection.pickAfterDroppedBurnIn(pick, id: 7, fresh: nil))
        XCTAssertNil(TrackSelection.pickAfterDroppedBurnIn(.burnIn(7), id: 7, fresh: soft))
        XCTAssertEqual(TrackSelection.pickAfterDroppedBurnIn(.text(1, burnIn: 9), id: 7, fresh: soft), .text(1, burnIn: 9))
    }
}
