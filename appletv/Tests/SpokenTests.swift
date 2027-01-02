import XCTest
@testable import FliksTV

@MainActor final class SpokenTests: XCTestCase {
    private func part(_ i: Int) -> SpokenInfo.Part {
        SpokenInfo.Part(playUrl: "/p/\(i)", offsetS: Double(i) * 100, durationS: 100)
    }

    private func timeline(_ method: String = "DirectPlay", parts: Int = 3, chapters: [Chapter] = [],
                          startAt: Double? = nil) -> SpokenTimeline {
        SpokenTimeline(playMethod: method, playUrl: "/hls", parts: (0..<parts).map(part), durationSeconds: nil,
                       chapters: chapters, startAtSeconds: startAt)
    }

    func testResumePicksTheFileThatHoldsTheSavedPoint() {
        let t = timeline(startAt: 150)
        XCTAssertEqual(t.startAt, 150)
        XCTAssertEqual(t.stream(at: t.startAt), 1)
        XCTAssertEqual(t.offset(1), 100)
        XCTAssertEqual(t.stream(at: 200), 2)
        XCTAssertEqual(t.stream(at: 0), 0)
        XCTAssertEqual(timeline().startAt, 0)
    }

    func testATranscodeIsOneStreamOverTheWholeTimeline() {
        let t = timeline("Transcode")
        XCTAssertEqual(t.streams, [.init(path: "/hls", offset: 0)])
        XCTAssertEqual(t.duration, 300)
        XCTAssertEqual(t.stream(at: 250), 0)
    }

    func testFilesWithoutChaptersCountAsOne() {
        XCTAssertEqual(timeline().chapters.map(\.startSeconds), [0, 100, 200])
        XCTAssertEqual(timeline(parts: 1).chapters, [])
        let own = [Chapter(startSeconds: 0, endSeconds: 40, title: "a")]
        XCTAssertEqual(timeline(chapters: own).chapters, own)
    }

    func testChapterJumps() {
        let t = timeline()
        XCTAssertEqual(t.chapterIndex(at: 100), 1)
        XCTAssertEqual(t.nextChapterStart(at: 50), 100)
        XCTAssertNil(t.nextChapterStart(at: 250))
        XCTAssertEqual(t.previousChapterStart(at: 150), 100)
        XCTAssertEqual(t.previousChapterStart(at: 102), 0)
        XCTAssertEqual(t.previousChapterStart(at: 1), 0)
    }

    func testNoBeatOverwritesTheSavedPlaceOnceTheItemIsGone() {
        XCTAssertNil(MusicPlayer.beatPosition(nil, current: 0, spoken: true, loaded: false))
        XCTAssertEqual(MusicPlayer.beatPosition(300, current: 0, spoken: true, loaded: false), 300)
        XCTAssertEqual(MusicPlayer.beatPosition(nil, current: 42, spoken: true, loaded: true), 42)
        XCTAssertEqual(MusicPlayer.beatPosition(nil, current: 0, spoken: false, loaded: false), 0)
    }

    func testOnlyTheLastFileReportsTheEnd() {
        let t = timeline()
        XCTAssertNil(t.endPosition(stream: 0))
        XCTAssertEqual(t.endPosition(stream: 2), 300)
        XCTAssertEqual(timeline("Transcode").endPosition(stream: 0), 300)
    }

    private func media(_ json: String) throws -> SpokenMedia {
        try JSONDecoder.fliks.decode(SpokenMedia.self, from: Data(json.utf8))
    }

    func testABookPlaysTheEditionLastListenedTo() throws {
        let book = try media(#"""
        {"id":7,"title":"B","type":"book","posterUrl":"/c","book":{"authors":[{"id":1,"name":"A"}],
         "series":[{"name":"S","positionLabel":"1","next":{"id":8}}],
         "progress":{"editionId":3,"progression":0.4},"editions":[
          {"id":1,"itemId":10,"family":"text","narrators":[],"hasFile":true},
          {"id":2,"itemId":20,"family":"audio","narrators":[],"hasFile":true},
          {"id":3,"itemId":30,"family":"audio","narrators":[],"hasFile":true}]}}
        """#)
        let track = try XCTUnwrap(SpokenLoader.track(book))
        XCTAssertEqual(track.itemId, 30)
        XCTAssertEqual(track.spoken, .init(podcast: false, nextMediaId: 8))
        XCTAssertEqual(SpokenLoader.track(book, itemId: 20)?.itemId, 20)
        XCTAssertNil(SpokenLoader.track(book, itemId: 10), "a text edition is never played")
    }

    func testAPodcastPlaysTheNewestEpisodeWithAFile() throws {
        let show = try media(#"""
        {"id":5,"title":"P","type":"podcast","podcast":{"episodeCount":2,"episodes":[
          {"itemId":1,"title":"new","hasFile":false,"monitored":true,"positionSeconds":0,"played":false},
          {"itemId":2,"title":"old","hasFile":true,"monitored":true,"positionSeconds":30,"durationSeconds":120,
           "played":false,"publishedAt":"2027-01-01T00:00:00.000Z"}]}}
        """#)
        let track = try XCTUnwrap(SpokenLoader.track(show))
        XCTAssertEqual(track.itemId, 2)
        XCTAssertEqual(track.artists, "P")
        let episodes = try XCTUnwrap(show.podcast?.episodes)
        XCTAssertEqual(episodes[1].percent, 25)
        XCTAssertFalse(episodes[1].isNew(), "a started episode is not new")
        XCTAssertNil(episodes[0].percent)
    }

    func testABookWithNoAudioIsNotPlayable() throws {
        let book = { (formats: String) in
            try JSONDecoder.fliks.decode(Media.self, from: Data(
                #"{"id":1,"title":"B","type":"book","additionalFanartUrls":[],"book":{"formats":\#(formats)}}"#.utf8))
        }
        XCTAssertFalse(try book(#"["text"]"#).isPlayable)
        XCTAssertTrue(try book(#"["text","audio"]"#).isPlayable)
    }
}
