import XCTest
@testable import FliksTV

private let origin = Date(timeIntervalSince1970: 1_800_000_000)
private func at(_ minutes: Double) -> Date { origin.addingTimeInterval(minutes * 60) }

private func program(_ id: Int, _ from: Double, _ to: Double) -> LiveProgram {
    LiveProgram(id: id, startsAt: at(from), endsAt: at(to), title: "P\(id)", subtitle: nil, description: nil,
                seasonNumber: nil, episodeNumber: nil)
}

private func recording(_ id: Int, state: String, start: Double = 0, mine: Bool = true, plan: String? = nil,
                       stop: Bool = false) -> Recording {
    Recording(id: id, channelId: 1, channelName: "One", title: "T", subtitle: nil, seasonNumber: nil,
              episodeNumber: nil, startsAt: at(start), padBefore: 0, padAfter: 0, state: state, reason: nil,
              mediaId: nil, mediaFileId: nil, plan: plan.map { Recording.Plan(status: $0, with: []) }, mine: mine,
              ruleId: nil, can: Recording.Can(edit: true, stop: stop, delete: true, retry: false))
}

final class LiveTvGuideTests: XCTestCase {
    private let window = GuideWindow(start: origin)

    func testRowClipsFillsHolesAndNeverOverlaps() {
        let cells = GuideCell.row([program(2, 60, 120), program(1, -30, 30), program(3, 110, 400)], in: window)
        XCTAssertEqual(cells.map { $0.program?.id }, [1, nil, 2, 3])
        XCTAssertEqual(cells.first?.start, origin)
        XCTAssertEqual(cells.last?.end, window.end)
        XCTAssertEqual(zip(cells, cells.dropFirst()).filter { $0.end != $1.start }.count, 0)
    }

    func testRowWithoutProgramIsOneHole() {
        XCTAssertEqual(GuideCell.row([program(1, -120, 0)], in: window),
                       [GuideCell(program: nil, start: origin, end: window.end)])
    }

    func testRoundingHoleGoesToTheNextProgram() {
        let cells = GuideCell.row([program(1, 0, 59.5), program(2, 60, 180)], in: window)
        XCTAssertEqual(cells.map { $0.program?.id }, [1, 2])
    }

    func testWindowAlignsOnTheHalfHour() {
        let start = GuideWindow.at(Date(timeIntervalSince1970: 1800 * 10 + 1799)).start
        XCTAssertEqual(start.timeIntervalSince1970, 1800 * 10)
    }

    func testProgressStaysWithinBounds() {
        XCTAssertEqual(program(1, 0, 100).progress(at: at(25)), 25)
        XCTAssertEqual(program(1, 0, 100).progress(at: at(500)), 100)
        XCTAssertEqual(program(1, 0, 100).progress(at: at(-5)), 0)
    }

    @MainActor
    func testShiftFetchesOnlyPastTheLoadedSpan() async {
        var fetches: [Date] = []
        let channel = LiveChannel(id: 1, name: "One", number: 1, logoPath: nil, groupName: nil, favorite: false)
        let model = GuideModel(window: window) { from, _, _, _, _ in
            fetches.append(from)
            return GuidePage(channels: [channel], programs: [:],
                             channelPrograms: ["1": [program(1, 0, 30)]], total: 1)
        }
        await model.reload()
        await model.move(to: window.shifted(GuideWindow.step))
        XCTAssertEqual(fetches.count, 1)
        XCTAssertEqual(model.cells(channel).first?.program, nil)
        await model.move(to: window.shifted(24 * 3600))
        XCTAssertEqual(fetches.count, 2)
    }
}

final class LiveTvRecordingTests: XCTestCase {
    func testGroupsOrderConflictsFirstAndLatestFinishedFirst() {
        let groups = RecordingGroup.of([
            recording(1, state: "scheduled", start: 10),
            recording(2, state: "scheduled", start: 20, plan: "conflict"),
            recording(3, state: "done", start: 1),
            recording(4, state: "done", start: 2),
            recording(5, state: "cancelled"),
        ])
        XCTAssertEqual(groups.map(\.id), ["upcoming", "finished"])
        XCTAssertEqual(groups.map { $0.items.map(\.id) }, [[2, 1], [4, 3]])
    }

    func testOnlyARunningOrFailedRecordingAsksBeforeGoing() {
        XCTAssertTrue(LiveTvStore.asksFirst(recording(1, state: "recording", stop: true)))
        XCTAssertTrue(LiveTvStore.asksFirst(recording(1, state: "failed")))
        XCTAssertFalse(LiveTvStore.asksFirst(recording(1, state: "recording")))
        XCTAssertFalse(LiveTvStore.asksFirst(recording(1, state: "scheduled")))
        XCTAssertFalse(LiveTvStore.asksFirst(recording(1, state: "done")))
    }

    func testOneAiringTakesNoSeriesOption() {
        let options = RecordingOptions(mediaType: "movie", padAfter: 5, anyChannel: true, newOnly: true, keepLast: 3,
                                       deleteWatched: true)
        XCTAssertEqual(options.oneOff, RecordingOptions(mediaType: "movie", padAfter: 5))
    }

    func testRecordOffer() {
        XCTAssertEqual(RecordOffer.of(nil, libraryOk: true), .record)
        XCTAssertEqual(RecordOffer.of(nil, libraryOk: false), .unavailable)
        let planned = recording(1, state: "scheduled")
        XCTAssertEqual(RecordOffer.of(planned, libraryOk: true), .cancel(planned))
        XCTAssertEqual(RecordOffer.of(recording(1, state: "done"), libraryOk: true), .recorded)
        XCTAssertEqual(RecordOffer.of(recording(1, state: "done", mine: false), libraryOk: true), .record)
    }

    func testKeepAllSendsNullAndUnsetOptionsStayOut() throws {
        let sent = try JSONEncoder().encode(RecordingOptions(padBefore: 2, keepAll: true))
        let json = try XCTUnwrap(JSONSerialization.jsonObject(with: sent) as? [String: Any])
        XCTAssertEqual(Set(json.keys), ["padBefore", "keepLast"])
        XCTAssertTrue(json["keepLast"] is NSNull)
    }
}

final class LiveTvSessionTests: XCTestCase {
    func testRefusalReadsOnlyLiveTvCodes() {
        let body = Data(#"{"code":"livetv_source_at_capacity","sourceName":"S","limit":1}"#.utf8)
        XCTAssertEqual(LiveTvRefusal(body: body)?.limit, 1)
        XCTAssertNil(LiveTvRefusal(body: Data(#"{"code":"stream_user_at_capacity"}"#.utf8)))
    }

    /// AVKit finds the channel methods by selector: a signature that drifts would end zapping silently.
    @MainActor
    func testPlayerFindsTheChannelMethods() {
        for name in ["playerViewController:skipToNextChannel:", "playerViewController:skipToPreviousChannel:"] {
            XCTAssertTrue(LiveZapper().responds(to: NSSelectorFromString(name)), name)
        }
    }

    @MainActor
    func testATuneThatOpensForgetsTheLostTuner() async {
        let zapper = LiveZapper()
        zapper.taken = true
        let opened = await zapper.tune(1)
        XCTAssertTrue(opened)
        XCTAssertFalse(zapper.taken)
    }

    func testZappingWraps() {
        XCTAssertEqual(LiveZapper.wrap(-1, 3), 2)
        XCTAssertEqual(LiveZapper.wrap(3, 3), 0)
    }
}
