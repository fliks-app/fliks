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

    @MainActor
    func testTheLookupAsksTwiceExceptOnA404() async throws {
        var asked = 0
        func run(_ errors: [APIError]) async -> Result<Int?, Error> {
            asked = 0
            do {
                return .success(try await WatchQueueStore.askingTwice {
                    asked += 1
                    if asked <= errors.count { throw errors[asked - 1] }
                    return 9
                })
            } catch { return .failure(error) }
        }
        let down = APIError.transport("down")
        var found = await run([down])
        XCTAssertEqual(try found.get(), 9)
        found = await run([down, down])
        XCTAssertThrowsError(try found.get())
        XCTAssertEqual(asked, 2)
        found = await run([.badStatus(404)])
        XCTAssertNil(try found.get())
        XCTAssertEqual(asked, 1)
        found = await run([down, .badStatus(404)])
        XCTAssertNil(try found.get())
    }

    func testMovingARowKeepsTheHiddenOnesInPlace() {
        // 2 plays: it is not shown, and 3 moving up jumps over it.
        XCTAssertEqual(WatchQueueStore.moved([1, 2, 3], 3, by: -1, among: [1, 3]), [3, 2, 1])
        XCTAssertEqual(WatchQueueStore.moved([1, 2, 3], 1, by: 1, among: [1, 2, 3]), [2, 1, 3])
        XCTAssertNil(WatchQueueStore.moved([1, 2, 3], 1, by: -1, among: [1, 2, 3]))
        XCTAssertNil(WatchQueueStore.moved([1, 2, 3], 3, by: 1, among: [1, 3]))
    }

    private func queued(_ ids: Int...) throws -> [PlaylistItem] {
        try ids.map { id in
            let media = #"{"id":\#(id),"title":"t","type":"movie","additionalFanartUrls":[],"files":[]}"#
            let json = #"{"itemId":\#(id),"media":\#(media),"progressPercent":0,"watched":false}"#
            return try JSONDecoder.fliks.decode(PlaylistItem.self, from: Data(json.utf8))
        }
    }

    @MainActor
    func testARefusedMoveGoesBackToTheServersOrder() async throws {
        // A signed-in simulator would reread its real queue after the failure.
        try XCTSkipIf(AuthService.shared.currentUser != nil)
        let store = WatchQueueStore()
        var pending: [CheckedContinuation<Void, Error>] = []
        let send: (Int, [Int]) async throws -> Void = { _, _ in
            try await withCheckedThrowingContinuation { pending.append($0) }
        }
        func move(_ shown: [Int]) async -> Task<Void, Never> {
            let sent = pending.count
            let task = Task { await store.move(itemId: 1, by: 1, shown: shown, send: send) }
            while pending.count == sent { await Task.yield() }
            return task
        }
        store.adopt(try queued(1, 2, 3), of: 9)

        let first = await move([1, 2, 3])
        let second = await move([2, 1, 3])
        pending.forEach { $0.resume(throwing: APIError.transport("down")) }
        await first.value
        await second.value
        XCTAssertEqual(store.rows.map(\.itemId), [1, 2, 3])

        let late = await move([1, 2, 3])
        store.reset()
        pending.last?.resume(throwing: APIError.transport("down"))
        await late.value
        XCTAssertEqual(store.rows.map(\.itemId), [])
    }

    @MainActor
    func testAListReadDuringAWriteIsNotTaken() async throws {
        // A signed-in simulator would reread its real queue after the write.
        try XCTSkipIf(AuthService.shared.currentUser != nil)
        let store = WatchQueueStore()
        var pending: CheckedContinuation<Void, Never>?
        store.adopt(try queued(1, 2), of: 9)
        let write = Task {
            await store.move(itemId: 1, by: 1, shown: [1, 2], send: { _, _ in
                await withCheckedContinuation { pending = $0 }
            })
        }
        while pending == nil { await Task.yield() }
        store.adopt(try queued(1, 2), of: 9)
        XCTAssertEqual(store.rows.map(\.itemId), [2, 1])
        pending?.resume()
        await write.value
        store.adopt(try queued(1), of: 9)
        XCTAssertEqual(store.rows.map(\.itemId), [1])
    }

    @MainActor
    func testAQueueClearedElsewhereIsOpenedAgain() async throws {
        var posted: [Int] = []
        func add(to id: Int?, failing status: Int? = nil) async throws {
            posted = []
            try await WatchQueueStore.posting(to: id, open: { 9 }, post: {
                posted.append($0)
                if let status, $0 == id { throw APIError.badStatus(status) }
            })
        }
        try await add(to: 4, failing: 404)
        XCTAssertEqual(posted, [4, 9])
        try await add(to: nil)
        XCTAssertEqual(posted, [9])
        do {
            try await add(to: 4, failing: 500)
            XCTFail("a 500 is not retried")
        } catch {}
        XCTAssertEqual(posted, [4])
    }

    func testVersionGate() {
        XCTAssertFalse(ServerVersion.supports("7.8.0", since: WatchQueueStore.since))
        XCTAssertTrue(ServerVersion.supports("7.9.0", since: WatchQueueStore.since))
        XCTAssertTrue(ServerVersion.supports("7.8.0-dev", since: WatchQueueStore.since))
        XCTAssertFalse(ServerVersion.supports(nil, since: WatchQueueStore.since))
    }
}
