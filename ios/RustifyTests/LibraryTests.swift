import Foundation
import XCTest
@testable import RustifyIOS

final class LibraryTests: XCTestCase {
    private func workspace() throws -> URL {
        let root = FileManager.default.temporaryDirectory.appendingPathComponent("RustifyLibraryTest-" + UUID().uuidString, isDirectory: true)
        try FileManager.default.createDirectory(at: root, withIntermediateDirectories: true)
        addTeardownBlock {
            if FileManager.default.fileExists(atPath: root.path) { try FileManager.default.removeItem(at: root) }
        }
        return root
    }

    // Silent PCM for file I/O tests only; no third-party recordings.
    private func wave(frames: Int = 800) -> Data {
        var data = Data()
        func tag(_ s: String) { data.append(contentsOf: s.utf8) }
        func u16(_ x: UInt16) {
            var le = x.littleEndian; withUnsafeBytes(of: &le) { data.append(contentsOf: $0) }
        }
        func u32(_ x: UInt32) {
            var le = x.littleEndian; withUnsafeBytes(of: &le) { data.append(contentsOf: $0) }
        }
        let bytes = frames * 2
        tag("RIFF"); u32(UInt32(36 + bytes)); tag("WAVE"); tag("fmt "); u32(16)
        u16(1); u16(1); u32(8000); u32(16000); u16(2); u16(16)
        tag("data"); u32(UInt32(bytes)); data.append(Data(repeating: 0, count: bytes))
        return data
    }

    private func source(_ name: String, in root: URL, data: Data) throws -> URL {
        let dir = root.appendingPathComponent(UUID().uuidString, isDirectory: true)
        try FileManager.default.createDirectory(at: dir, withIntermediateDirectories: true)
        let url = dir.appendingPathComponent(name)
        try data.write(to: url)
        return url
    }

    func testImportCopiesReadsFallbackMetadataAndPersists() async throws {
        let root = try workspace(), data = wave()
        let original = try source("Test Artist - Test Title.wav", in: root, data: data)
        let container = root.appendingPathComponent("Library", isDirectory: true)
        let store = LocalLibraryStore(rootDirectory: container)
        let empty = try await store.load()
        XCTAssertTrue(empty.isEmpty)
        let result = try await store.importFiles([original])
        XCTAssertEqual(result.addedCount, 1)
        XCTAssertEqual(result.duplicateCount, 0)
        XCTAssertTrue(result.failures.isEmpty, result.failures.map(\.reason).joined(separator: "; "))
        let track = try XCTUnwrap(result.tracks.first)
        XCTAssertEqual(track.title, "Test Title")
        XCTAssertEqual(track.artist, "Test Artist")
        XCTAssertEqual(try XCTUnwrap(track.duration), 0.1, accuracy: 0.005)
        XCTAssertNotEqual(track.fileURL, original)
        XCTAssertEqual(try Data(contentsOf: track.fileURL), data)
        try FileManager.default.removeItem(at: original)
        let reloaded = try await LocalLibraryStore(rootDirectory: container).load()
        XCTAssertEqual(reloaded.map(\.id), [track.id])
        let loaded = try XCTUnwrap(reloaded.first)
        XCTAssertEqual(try Data(contentsOf: loaded.fileURL), data)
    }

    func testDuplicateByBytesNotFilenameAndStableAfterMovingContainer() async throws {
        let root = try workspace(), storeA = root.appendingPathComponent("Old"), storeB = root.appendingPathComponent("New")
        let a = try source("same.wav", in: root, data: wave(frames: 500))
        let b = try source("renamed.wav", in: root, data: wave(frames: 500))
        let c = try source("same.wav", in: root, data: wave(frames: 800))
        let store = LocalLibraryStore(rootDirectory: storeA)
        let result = try await store.importFiles([a, b, c])
        XCTAssertTrue(result.failures.isEmpty)
        XCTAssertEqual(result.addedCount, 2)
        XCTAssertEqual(result.duplicateCount, 1)
        XCTAssertEqual(Set(result.tracks.map(\.id)).count, 2)
        let raw = try String(contentsOf: storeA.appendingPathComponent(LocalLibraryStore.manifestFilename), encoding: .utf8)
        XCTAssertFalse(raw.contains(storeA.path)); XCTAssertFalse(raw.contains(a.path)); XCTAssertFalse(raw.contains("fileURL"))
        try FileManager.default.moveItem(at: storeA, to: storeB)
        let moved = try await LocalLibraryStore(rootDirectory: storeB).load()
        XCTAssertEqual(moved.map(\.id), result.tracks.map(\.id))
        XCTAssertTrue(moved.allSatisfy {
            $0.fileURL.path.hasPrefix(storeB.path + "/") && FileManager.default.fileExists(atPath: $0.fileURL.path)
        })
    }

    func testInvalidAndUnsupportedDoNotBlockGoodImportOrLeaveStaging() async throws {
        let root = try workspace(), container = root.appendingPathComponent("Store")
        let store = LocalLibraryStore(rootDirectory: container)
        let bad = try source("bad.wav", in: root, data: Data("not audio".utf8))
        let empty = try source("empty.mp3", in: root, data: Data())
        let unsupported = try source("document.txt", in: root, data: Data("no audio".utf8))
        let valid = try source("valid.wav", in: root, data: wave())
        // A URL value only; the store rejects its scheme before any I/O.
        let notLocal = try XCTUnwrap(URL(string: "https://example.invalid/no-file.wav"))
        let result = try await store.importFiles([notLocal, bad, empty, unsupported, valid])
        XCTAssertEqual(result.addedCount, 1)
        XCTAssertEqual(result.failures.count, 4)
        XCTAssertEqual(result.tracks.count, 1)
        XCTAssertTrue(try FileManager.default.contentsOfDirectory(atPath: container.appendingPathComponent("Staging").path).isEmpty)
    }

    func testRemoveLeavesOriginalAndReimportCanHealAMissingCopy() async throws {
        let root = try workspace(), container = root.appendingPathComponent("Store"), bytes = wave()
        let store = LocalLibraryStore(rootDirectory: container)
        let original = try source("Test.wav", in: root, data: bytes)
        let report = try await store.importFiles([original])
        let track = try XCTUnwrap(report.tracks.first)
        try FileManager.default.removeItem(at: track.fileURL)
        let missing = try await store.load()
        XCTAssertTrue(missing.isEmpty)
        let restored = try await store.importFiles([original])
        XCTAssertTrue(restored.failures.isEmpty)
        XCTAssertEqual(restored.tracks.map(\.id), [track.id])
        XCTAssertEqual(try Data(contentsOf: track.fileURL), bytes)
        let remaining = try await store.remove(id: track.id)
        XCTAssertTrue(remaining.isEmpty)
        XCTAssertFalse(FileManager.default.fileExists(atPath: track.fileURL.path))
        XCTAssertEqual(try Data(contentsOf: original), bytes)
    }

    func testReimportRepairsTruncatedCopyWithoutChangingTrackID() async throws {
        let root = try workspace(), container = root.appendingPathComponent("Store"), bytes = wave()
        let original = try source("Track.wav", in: root, data: bytes)
        let store = LocalLibraryStore(rootDirectory: container)
        let imported = try await store.importFiles([original])
        let old = try XCTUnwrap(imported.tracks.first)
        let manifest = container.appendingPathComponent(LocalLibraryStore.manifestFilename)
        let before = try Data(contentsOf: manifest)
        try Data(bytes.prefix(30)).write(to: old.fileURL)
        let unavailable = try await store.load()
        XCTAssertTrue(unavailable.isEmpty)
        let repaired = try await store.importFiles([original])
        XCTAssertEqual(repaired.addedCount, 1)
        XCTAssertEqual(repaired.duplicateCount, 0)
        XCTAssertTrue(repaired.failures.isEmpty)
        XCTAssertEqual(repaired.tracks, [old])
        XCTAssertEqual(try Data(contentsOf: old.fileURL), bytes)
        XCTAssertEqual(try Data(contentsOf: original), bytes)
        XCTAssertEqual(try Data(contentsOf: manifest), before)
        let reloaded = try await LocalLibraryStore(rootDirectory: container).load()
        XCTAssertEqual(reloaded, [old])
    }

    func testReimportRefusesLinkOrDirectoryAtManagedPath() async throws {
        let fm = FileManager.default
        let root = try workspace(), container = root.appendingPathComponent("Store"), bytes = wave()
        let original = try source("Track.wav", in: root, data: bytes)
        let store = LocalLibraryStore(rootDirectory: container)
        let imported = try await store.importFiles([original])
        let old = try XCTUnwrap(imported.tracks.first)
        let targetBytes = Data("outside private media".utf8)
        let decoy = try source("DoNotTouch.wav", in: root, data: targetBytes)
        try fm.removeItem(at: old.fileURL)
        try fm.createSymbolicLink(at: old.fileURL, withDestinationURL: decoy)
        let linked = try await store.importFiles([original])
        XCTAssertEqual(linked.addedCount, 0)
        XCTAssertEqual(linked.failures.count, 1)
        XCTAssertEqual(try Data(contentsOf: decoy), targetBytes)
        XCTAssertTrue(try URL(fileURLWithPath: old.fileURL.path).resourceValues(forKeys: [.isSymbolicLinkKey]).isSymbolicLink == true)
        try fm.removeItem(at: old.fileURL)
        try fm.createDirectory(at: old.fileURL, withIntermediateDirectories: false)
        let marker = old.fileURL.appendingPathComponent("do-not-touch.txt")
        try targetBytes.write(to: marker)
        let directory = try await store.importFiles([original])
        XCTAssertEqual(directory.addedCount, 0)
        XCTAssertEqual(directory.failures.count, 1)
        XCTAssertEqual(try Data(contentsOf: marker), targetBytes)
        XCTAssertEqual(try Data(contentsOf: original), bytes)
    }

    func testBrokenIndexDoesNotOverwriteIndexOrLoseAudio() async throws {
        let root = try workspace(), container = root.appendingPathComponent("Store")
        let store = LocalLibraryStore(rootDirectory: container), bytes = wave()
        let sourceURL = try source("track.wav", in: root, data: bytes)
        let first = try await store.importFiles([sourceURL])
        let track = try XCTUnwrap(first.tracks.first)
        let manifest = container.appendingPathComponent(LocalLibraryStore.manifestFilename)
        let badIndex = Data("{broken".utf8)
        try badIndex.write(to: manifest, options: .atomic)
        do { _ = try await store.importFiles([sourceURL]); XCTFail("Broken index unexpectedly accepted") }
        catch LocalLibraryError.invalidManifest {}
        XCTAssertEqual(try Data(contentsOf: manifest), badIndex)
        XCTAssertEqual(try Data(contentsOf: track.fileURL), bytes)
        try FileManager.default.removeItem(at: manifest)
        _ = try await store.load()
        XCTAssertEqual(try Data(contentsOf: track.fileURL), bytes)
    }

    func testFilenameMetadataAndLocalSearch() {
        let fallback = LocalMediaImporter.parseStem("  Björk - Jóga  ")
        XCTAssertEqual(fallback.artist, "Björk"); XCTAssertEqual(fallback.title, "Jóga")
        let t = LocalTrack(title: fallback.title, artist: fallback.artist, fileURL: URL(fileURLWithPath: "/unused"), album: "Test Album")
        XCTAssertTrue(t.matches("bjork   JOGA")); XCTAssertTrue(t.matches("album björk"))
        XCTAssertTrue(t.matches("   ")); XCTAssertFalse(t.matches("unrelated"))
    }
}
