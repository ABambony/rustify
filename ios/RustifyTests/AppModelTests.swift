import Foundation
import XCTest
@testable import RustifyIOS

final class AppModelTests: XCTestCase {
    // A physically silent PCM test file; no recordings or account required.
    private func writeSilence(_ url: URL, frames: Int) throws {
        let count = frames * 2
        var d = Data("RIFF".utf8)
        func append<T: FixedWidthInteger>(_ x: T) {
            var n = x.littleEndian
            withUnsafeBytes(of: &n) { d.append(contentsOf: $0) }
        }
        append(UInt32(36 + count)); d.append(contentsOf: "WAVEfmt ".utf8)
        append(UInt32(16)); append(UInt16(1)); append(UInt16(1))
        append(UInt32(8000)); append(UInt32(16000)); append(UInt16(2)); append(UInt16(16))
        d.append(contentsOf: "data".utf8); append(UInt32(count)); d.append(Data(count: count))
        try d.write(to: url)
    }

    @MainActor
    func testModelImportsThroughLibraryThenQueuesLoopsRestoresAndRemoves() async throws {
        let name = "rustify.tests.\(UUID().uuidString)"
        let root = FileManager.default.temporaryDirectory.appendingPathComponent(name)
        let dir = root.appendingPathComponent("Store")
        let defaults = try XCTUnwrap(UserDefaults(suiteName: name))
        try FileManager.default.createDirectory(at: root, withIntermediateDirectories: true)
        defer { try? FileManager.default.removeItem(at: root); defaults.removePersistentDomain(forName: name) }
        let src1 = root.appendingPathComponent("One.wav"), src2 = root.appendingPathComponent("Two.wav")
        try writeSilence(src1, frames: 40000); try writeSilence(src2, frames: 40001)
        let engine = ModelTransportSpy()
        let model = AppModel(library: LocalLibraryStore(rootDirectory: dir), audio: engine, defaults: defaults)
        model.importFiles([src1, src2, src1])
        await model.waitForLibraryWork()
        XCTAssertFalse(model.isImporting)
        XCTAssertNil(model.errorMessage)
        let tracks = model.tracks
        XCTAssertEqual(tracks.count, 2)
        guard tracks.count == 2 else { return }
        let a = tracks[0], b = tracks[1]
        XCTAssertNotEqual(a.fileURL, src1)
        model.play(a)
        XCTAssertEqual(engine.loaded, a.id)
        model.enqueue(a)
        XCTAssertEqual(model.queue.map(\.id), [a.id, b.id])
        model.seek(to: 1); model.markA(); model.seek(to: 3); model.markB()
        XCTAssertEqual(model.loopA, 1); XCTAssertEqual(model.loopB, 3)
        XCTAssertEqual(engine.lastSeek, 1)
        engine.onEvent?(.seekRequested(4.5))
        XCTAssertEqual(engine.lastSeek, 1)
        engine.onEvent?(.snapshot(isPlaying: false, position: 5, duration: 5)); engine.onEvent?(.finished)
        XCTAssertEqual(engine.loaded, a.id)
        XCTAssertEqual(model.queue.map(\.id), [a.id, b.id])
        model.next()
        XCTAssertEqual(model.currentTrack?.id, a.id) // identical ID, new occurrence
        XCTAssertNil(model.loopA); XCTAssertNil(model.loopB)
        XCTAssertEqual(model.queue.map(\.id), [b.id])
        model.seek(to: 5) // Synchronous EOF switches to b.
        XCTAssertEqual(model.currentTrack?.id, b.id); XCTAssertEqual(model.position, 0)
        model.seek(to: 1.25)
        model.togglePlayback()
        model.saveSession()
        let second = ModelTransportSpy()
        let restored = AppModel(library: LocalLibraryStore(rootDirectory: dir), audio: second, defaults: defaults)
        await restored.start()
        XCTAssertEqual(restored.currentTrack?.id, b.id); XCTAssertEqual(restored.position, 1.25)
        XCTAssertEqual(restored.duration, try XCTUnwrap(b.duration), accuracy: 0.001)
        XCTAssertNil(second.loaded, "Restoring a selection must not start playback.")
        restored.togglePlayback()
        XCTAssertTrue(restored.isPlaying); XCTAssertEqual(second.lastSeek, 1.25)
        restored.removeTrack(b); await restored.waitForLibraryWork()
        XCTAssertEqual(restored.tracks.map(\.id), [a.id]); XCTAssertNil(restored.currentTrack)
        XCTAssertTrue(FileManager.default.fileExists(atPath: src2.path), "Original must survive removal.")
    }

    func testTimelinePreservesDuplicateOccurrencesAndDropsMissingIDs() {
        func track(_ name: String) -> LocalTrack {
            LocalTrack(title: name, artist: "Test", fileURL: URL(fileURLWithPath: "/local/\(name).wav"))
        }
        let a = track("a"), b = track("b"), c = track("c")
        var t = PlaybackTimeline()
        t.select(a, library: [a,b,c]); t.enqueue(c); t.enqueue(a)
        XCTAssertEqual(t.upcoming.map(\.id), [c.id,a.id,b.id,c.id])
        t.moveUpcoming(IndexSet(integer: 1), to: 0); t.removeUpcoming(IndexSet(integer: 2))
        XCTAssertEqual(t.upcoming.map(\.id), [a.id,c.id,c.id])
        XCTAssertTrue(t.jumpToUpcoming(1))
        let saved = t.save(seconds: 1, mode: .off)
        var r = PlaybackTimeline(); r.restore(saved, available: [a,b,c])
        XCTAssertEqual(r.current?.id, c.id); XCTAssertEqual(r.upcoming.map(\.id), [c.id])
        r.restore(saved, available: [a,b])
        XCTAssertNil(r.current); XCTAssertTrue(r.upcoming.isEmpty)
    }

    func testOfficialHandoffDropsTrackingAndRejectsUntrustedHosts() {
        let id = "1234567890AbCdEfGhIjKl", prefix = "https://open.spotify.com/track/"
        let link = prefix + id
        XCTAssertEqual(SpotifyHandoff.canonicalURL(for: link + "?si=private#foo")?.absoluteString, link)
        XCTAssertEqual(SpotifyHandoff.canonicalURL(for: "spotify:track:"+id)?.absoluteString, link)
        XCTAssertEqual(SpotifyHandoff.canonicalURL(for: "https://open.spotify.com/intl-es/track/"+id)?.absoluteString, link)
        XCTAssertNil(SpotifyHandoff.canonicalURL(for: "https://open.spotify.com.example.org/track/"+id))
        XCTAssertNil(SpotifyHandoff.canonicalURL(for: "https://user@open.spotify.com/track/"+id))
        XCTAssertNil(SpotifyHandoff.canonicalURL(for: "http://open.spotify.com/track/"+id))
        XCTAssertNil(SpotifyHandoff.canonicalURL(for: prefix+"short"))
    }
}

@MainActor
private final class ModelTransportSpy: AudioDriving {
    var onEvent: ((LocalAudioEvent) -> Void)?
    var loaded: UUID?
    var lastSeek: Double?
    var playing = false, pos: Double = 0
    func load(_ track: LocalTrack, autoplay: Bool) throws {
        loaded = track.id; pos = 0; lastSeek = nil; playing = autoplay; publish()
    }
    func play() throws { playing = true; publish() }
    func pause() { playing = false; publish() }
    func seek(to seconds: Double) {
        lastSeek = seconds; pos = min(5, max(0, seconds))
        if pos >= 5 && playing { playing = false; publish(); onEvent?(.finished) }
        else { publish() }
    }
    func stop() { loaded = nil; playing = false; pos = 0; publish() }
    func shutdown() { stop(); onEvent = nil }
    func setSkipAvailability(next: Bool, previous: Bool) {}
    private func publish() { onEvent?(.snapshot(isPlaying: playing, position: pos, duration: loaded == nil ? 0 : 5)) }
}
