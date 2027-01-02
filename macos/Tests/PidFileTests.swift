import XCTest

final class PidFileTests: XCTestCase {
    // Line 5, the socket directory, is empty: the app turns the socket off.
    private let file = PidFile("4242\n/data\n1000\n5433\n\nlocalhost\n  5432001         0\nready   \n")

    func testLinesKeepPostgresNumbering() {
        XCTAssertEqual(file.pid, 4242)
        XCTAssertEqual(file.startTime, 1000)
        XCTAssertEqual(file.status, "ready")
    }

    func testAProcessStartedAfterThePostmasterTookItsPid() {
        XCTAssertTrue(file.names(processStartedAt: 999))
        XCTAssertFalse(file.names(processStartedAt: 1100))
        XCTAssertFalse(PidFile("4242\n").names(processStartedAt: 999))
    }
}
