import XCTest
@testable import FliksTV

final class KaraokeRelayTests: XCTestCase {
    func testSocketUrlIsTheDisplayRoleWithATicket() {
        let https = KaraokeRelay.url("https://tv.example/api/parties/3/karaoke/ws", ticket: "abc")
        XCTAssertEqual(https?.absoluteString, "wss://tv.example/api/parties/3/karaoke/ws?role=display&ticket=abc")
        XCTAssertEqual(KaraokeRelay.url("http://10.0.0.2:3000/api/parties/3/karaoke/ws", ticket: "t")?.scheme, "ws")
        XCTAssertNil(KaraokeRelay.url("", ticket: "t"))
    }

    func testCdgScreenDrawsATileInThePaletteColour() {
        var packets = Data()
        func packet(_ command: UInt8, _ body: [UInt8]) {
            packets.append(contentsOf: [9, command, 0, 0] + body + [UInt8](repeating: 0, count: 16 - body.count) + [0, 0, 0, 0])
        }
        packet(30, [0x00, 0x00, 0x3c, 0x00])
        packet(1, [0])
        packet(6, [0, 1, 0, 0] + [UInt8](repeating: 0x3f, count: 12))
        var screen = CdgScreen(packets)
        screen.seek(ms: 1000)
        let rgba = screen.rgba()
        func pixel(_ x: Int, _ y: Int) -> [UInt8] { Array(rgba[(y * CdgScreen.width + x) * 4..<(y * CdgScreen.width + x) * 4 + 4]) }
        XCTAssertEqual(pixel(0, 0), [255, 0, 0, 255])
        XCTAssertEqual(pixel(5, 11), [255, 0, 0, 255])
        XCTAssertEqual(pixel(6, 0), [0, 0, 0, 255])
        XCTAssertEqual(pixel(0, 12), [0, 0, 0, 255])
    }
}
