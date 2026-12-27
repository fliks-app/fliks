import XCTest
@testable import FliksTV

final class WatchQueueTests: XCTestCase {
    private func series(_ id: Int = 7) throws -> Media {
        let episodes = (1...3).map { #"{"id":\#($0),"episodeNumber":\#($0),"monitored":true,"hasFile":true}"# }
        let files = (1...3).map { #"{"id":\#(100 + $0),"quality":"1080p","relativePath":"e","size":1,"episodeId":\#($0)}"# }
        return try media(id, "series", """
        "seasons":[{"id":1,"seasonNumber":1,"monitored":true,"episodes":[\(episodes.joined(separator: ","))]}],
        "files":[\(files.joined(separator: ","))]
        """)
    }

    private func media(_ id: Int, _ type: String, _ extra: String = #""files":[]"#) throws -> Media {
        let json = #"{"id":\#(id),"title":"t","type":"\#(type)","additionalFanartUrls":[],\#(extra)}"#
        return try JSONDecoder.fliks.decode(Media.self, from: Data(json.utf8))
    }

    private func episode(_ id: Int) -> NextItem { .episode(mediaId: 7, mediaFileId: 100 + id, episodeId: id) }

    private let film = WatchQueueEntry(itemId: 1, mediaId: 20, episodeId: nil)

    func testTheQueueComesBeforeTheNextEpisode() throws {
        let context = SeriesContext(try series(), episodeId: 1)
        XCTAssertEqual(NextItem.after(mediaId: 7, episodeId: 1, queue: [film], series: context, partyDriven: false),
                       .queued(film))
        XCTAssertEqual(NextItem.after(mediaId: 7, episodeId: 1, queue: [], series: context, partyDriven: false),
                       episode(2))
    }

    func testAPartyDecidesAlone() throws {
        let context = SeriesContext(try series(), episodeId: 1)
        XCTAssertNil(NextItem.after(mediaId: 7, episodeId: 1, queue: [film], series: context, partyDriven: true))
    }

    func testTheCurrentTitleAtTheHeadIsPassedOver() {
        let other = WatchQueueEntry(itemId: 2, mediaId: 21, episodeId: nil)
        XCTAssertEqual(NextItem.after(mediaId: 20, episodeId: nil, queue: [film, other], series: nil, partyDriven: false),
                       .queued(other))
        XCTAssertNil(NextItem.after(mediaId: 20, episodeId: nil, queue: [film], series: nil, partyDriven: false))
    }

    func testNothingLeft() throws {
        XCTAssertNil(NextItem.after(mediaId: 7, episodeId: 3, queue: [], series: SeriesContext(try series(), episodeId: 3),
                                    partyDriven: false))
    }

    func testAQueuedTitleSuspendsTheSeries() throws {
        let context = SeriesContext(try series(), episodeId: 1)
        let queuedFilm = SeriesContext.starting(try media(20, "movie"), episodeId: nil, queued: true, from: context)
        XCTAssertEqual(queuedFilm?.next, episode(2))
        // An episode of the same series queued further ahead moves the series to it.
        XCTAssertEqual(SeriesContext.starting(try series(), episodeId: 2, queued: true, from: context)?.next, episode(3))
        // An earlier one leaves it where it was.
        let atTwo = SeriesContext(try series(), episodeId: 2)
        XCTAssertEqual(SeriesContext.starting(try series(), episodeId: 1, queued: true, from: atTwo), atTwo)
        // A title that was not queued replaces the context.
        XCTAssertNil(SeriesContext.starting(try media(20, "movie"), episodeId: nil, queued: false, from: context))
    }

    func testLabels() {
        XCTAssertEqual(NextItem.queued(film).labelKey, "player.play_next")
        XCTAssertEqual(NextItem.queued(WatchQueueEntry(itemId: 1, mediaId: 7, episodeId: 2)).labelKey, "player.next_episode")
        XCTAssertEqual(episode(2).labelKey, "player.next_episode")
    }

    func testPlaylistChangedEvent() {
        XCTAssertEqual(PlaylistChanged.playlistId(in: Data(#"{"type":"playlist.changed","playlistId":4}"#.utf8)), 4)
        XCTAssertNil(PlaylistChanged.playlistId(in: Data(#"{"type":"session.changed","playlistId":4}"#.utf8)))
        XCTAssertNil(PlaylistChanged.playlistId(in: Data("ping".utf8)))
    }

    func testVersionGate() {
        XCTAssertFalse(ServerVersion.supports("7.8.0", since: WatchQueueStore.since))
        XCTAssertTrue(ServerVersion.supports("7.9.0", since: WatchQueueStore.since))
        XCTAssertTrue(ServerVersion.supports("7.8.0-dev", since: WatchQueueStore.since))
        XCTAssertFalse(ServerVersion.supports(nil, since: WatchQueueStore.since))
    }
}
