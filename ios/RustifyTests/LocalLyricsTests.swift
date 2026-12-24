import Foundation
import XCTest
@testable import RustifyIOS

final class LocalLyricsTests: XCTestCase {
    func testTimedTextSortsOccurrencesHonorsOffsetAndGroupsTranslations() throws {
        let fixture = "[ar:Test]\n[offset:+250]\n[00:02.500][00:01.00]marker X\n[00:01.00]marker Y\n[00:03.00]marker Z"
        let doc = try LocalLyricsDocument.parse(Data(fixture.utf8), isLRC: true)
        XCTAssertTrue(doc.timed)
        XCTAssertEqual(doc.lines.map(\.text), ["marker X", "marker Y", "marker X", "marker Z"])
        XCTAssertEqual(doc.lines.compactMap(\.time), [0.75, 0.75, 2.25, 2.75])
        XCTAssertEqual(doc.lines.map(\.id), [0, 1, 2, 3])
        XCTAssertNil(doc.activeIndex(at: 0.749))
        XCTAssertEqual(doc.activeIndex(at: 0.75), 0)
        XCTAssertEqual(doc.activeIndex(at: 2.7), 2)
        XCTAssertEqual(doc.activeIndex(at: 4), 3)
        XCTAssertNil(doc.activeIndex(at: .nan))
    }

    func testPlainUnicodeTextRetainsBracketsAndNeverHighlights() throws {
        let text = "[Heading]\r\nСтрока теста\n\n[00:01.0] number"
        let doc = try LocalLyricsDocument.parse(XCTUnwrap(text.data(using: .utf16)), isLRC: false)
        XCTAssertFalse(doc.timed)
        XCTAssertEqual(doc.lines.map(\.text), ["[Heading]", "Строка теста", "[00:01.0] number"])
        XCTAssertTrue(doc.lines.allSatisfy { $0.time == nil })
        XCTAssertNil(doc.activeIndex(at: 2))
    }

    func testMalformedEncodingAndMetadataOnlyFail() {
        XCTAssertThrowsError(try LocalLyricsDocument.parse(Data([0xff, 0xf1, 0xfe]), isLRC: false))
        XCTAssertThrowsError(try LocalLyricsDocument.parse(Data("[ar:Test]\n[offset:100]".utf8), isLRC: true))
        XCTAssertThrowsError(try LocalLyricsDocument.parse(Data(), isLRC: false))
    }

    func testBoundedInputAndExpandedTimestampCount() {
        XCTAssertThrowsError(try LocalLyricsDocument.parse(Data(repeating: 0x41, count: 256 * 1024 + 1), isLRC: false))
        XCTAssertThrowsError(try LocalLyricsDocument.parse(Data(repeating: 0x41, count: 8193), isLRC: false))
        XCTAssertThrowsError(try LocalLyricsDocument.parse(Data(String(repeating: "x\n", count: 4097).utf8), isLRC: false))
        let many = String(repeating: String(repeating: "[00:01]", count: 80) + "test\n", count: 60)
        XCTAssertThrowsError(try LocalLyricsDocument.parse(Data(many.utf8), isLRC: true))
    }

    func testScrubberBoundsAndHourRollover() {
        XCTAssertEqual(safeTime(.infinity, duration: 60), 0)
        XCTAssertEqual(safeTime(3, duration: .nan), 0)
        XCTAssertEqual(safeTime(-4, duration: 8), 0)
        XCTAssertEqual(safeTime(9, duration: 8), 8)
        XCTAssertEqual(listeningTime(3599.8), "59:59")
        XCTAssertEqual(listeningTime(3601), "1:00:01")
    }
}
