import XCTest
@testable import FliksTV

final class KaraokeTests: XCTestCase {
    private func doc(_ cueLines: [(agent: String?, cues: [(Int, Int, Double, Bool)])], agents: [String] = []) throws -> StructuredLyrics {
        let lines = cueLines.enumerated().map { i, l in
            let cues = l.cues.map { #"{"start":\#($0.0),"end":\#($0.1),"value":"x","pitch":\#($0.2),"golden":\#($0.3)}"# }.joined(separator: ",")
            let agent = l.agent.map { #""agentId":"\#($0)","# } ?? ""
            return #"{"index":\#(i),\#(agent)"start":\#(l.cues[0].0),"end":\#(l.cues.last!.1),"value":"x","cue":[\#(cues)]}"#
        }.joined(separator: ",")
        let ag = agents.enumerated().map { #"{"id":"\#($1)","role":"\#($0 == 2 ? "bg" : "voice")"}"# }.joined(separator: ",")
        let json = #"{"id":1,"kind":"main","lang":"en","synced":true,"offset":0,"line":[],"agents":[\#(ag)],"cueLine":[\#(lines)]}"#
        return try JSONDecoder().decode(StructuredLyrics.self, from: Data(json.utf8))
    }

    func testTrackStateDecodesAnErrorObject() throws {
        let json = #"{"state":"failed","fileId":1,"stems":{},"lyrics":false,"melody":false,"error":{"code":"lyrics_not_found_in_vocals","matched":12,"min":40}}"#
        let state = try JSONDecoder().decode(KaraokeAPI.TrackState.self, from: Data(json.utf8))
        XCTAssertEqual(state.error?.code, "lyrics_not_found_in_vocals")
        XCTAssertNil(state.error?.message)
    }

    func testRoundRobinOrder() {
        let q = [QueueEntry(id: 1, singerId: 1), QueueEntry(id: 2, singerId: 1), QueueEntry(id: 3, singerId: 2), QueueEntry(id: 4, singerId: 2)]
        XCTAssertEqual(orderQueue(q).map(\.id), [1, 3, 2, 4])
        XCTAssertEqual(orderQueue(q, lastSung: [1: 10, 2: 5]).map(\.id), [3, 1, 4, 2])
    }

    func testLaneNotesFoldThePitchIntoOneOctave() throws {
        let d = try doc([(nil, [(0, 1000, 62, false), (5000, 6000, 70, true)])])
        let notes = d.laneNotes(from: 0, to: 2000)
        XCTAssertEqual(notes.count, 1)
        XCTAssertEqual(notes[0].fold, 2, accuracy: 0.001)
    }
}
