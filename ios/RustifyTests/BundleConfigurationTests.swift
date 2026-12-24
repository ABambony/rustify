import XCTest

final class BundleConfigurationTests: XCTestCase {
    func testShippingAppDeclaresPlaybackAndBundlesPrivacyManifest() throws {
        // Hosted unit tests must execute inside the product, not an unrelated runner.
        XCTAssertEqual(Bundle.main.object(forInfoDictionaryKey: "CFBundleDisplayName") as? String, "Rustify")
        XCTAssertEqual(Bundle.main.object(forInfoDictionaryKey: "UIBackgroundModes") as? [String], ["audio"])
        XCTAssertNotNil(Bundle.main.url(forResource: "PrivacyInfo", withExtension: "xcprivacy"))
    }
}
