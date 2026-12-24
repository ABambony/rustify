import XCTest

final class LaunchUITests: XCTestCase {
    override func setUpWithError() throws {
        continueAfterFailure = false
    }

    private func launch() -> XCUIApplication {
        let app = XCUIApplication()
        // Do not clear a real library. The suite never adds, plays, or deletes media.
        app.launchArguments += ["-AppleLanguages", "(en)", "-AppleLocale", "en_US"]
        app.launch()
        return app
    }

    func testLibraryLaunchesAndSearchAcceptsInput() throws {
        let app = launch()
        XCTAssertEqual(app.state, .runningForeground)
        let importAudio = app.buttons["library.import"].firstMatch
        XCTAssertTrue(importAudio.waitForExistence(timeout: 15), "Missing the visible import control")
        let search = app.textFields["library.search"].firstMatch
        XCTAssertTrue(search.waitForExistence(timeout: 10), "Missing the library search field")
        search.tap()
        search.typeText("instrumental")
        XCTAssertEqual(search.value as? String, "instrumental")
        let capture = XCTAttachment(screenshot: app.screenshot())
        capture.name = "Rustify library on iPhone"
        capture.lifetime = .keepAlways
        add(capture)
    }

    func testFilesPickerCanBeCancelledWithoutImporting() throws {
        let app = launch()
        let importAudio = app.buttons["library.import"].firstMatch
        XCTAssertTrue(importAudio.waitForExistence(timeout: 15))
        importAudio.tap()
        // UIDocumentPicker runs in our view hierarchy via the Files extension.
        let cancel = app.buttons.matching(NSPredicate(format: "label IN[c] {'Cancel', 'Close'} OR identifier ==[c] 'Cancel'")).firstMatch
        XCTAssertTrue(cancel.waitForExistence(timeout: 15), "Files picker did not present a Cancel button")
        cancel.tap()
        XCTAssertTrue(importAudio.waitForExistence(timeout: 10))
        XCTAssertTrue(importAudio.isHittable)
    }
}
