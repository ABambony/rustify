import Foundation
import XCTest
@testable import RustifyIOS

@MainActor private final class StubAudioVoice: LocalAudioVoice {
    let duration: Double
    var position: Double = 0
    var isPlaying = false
    var callback: ((AudioVoiceEvent) -> Void)?
    var mayPlay = true

    init(duration: Double = 42) { self.duration = duration }
    func setCallback(_ callback: ((AudioVoiceEvent) -> Void)?) { self.callback = callback }
    func play() -> Bool { isPlaying = mayPlay; return mayPlay }
    func pause() { isPlaying = false }
    func stop() { isPlaying = false; position = 0 }
    func complete() {
        // Native decoders may reset currentTime to zero after successful EOF.
        isPlaying = false
        position = 0
        callback?(.finished(true))
    }
}

final class LocalAudioEngineTests: XCTestCase {
    private static func track(_ name: String = "local") -> LocalTrack {
        LocalTrack(title: name, artist: "Test", fileURL: URL(fileURLWithPath: "/test/" + name + ".wav"))
    }

    func testSameTrackReplacementAndSubsequentSeekRejectStaleEOF() async throws {
        try await MainActor.run {
            let first = StubAudioVoice(), second = StubAudioVoice()
            var decoders = [first, second]
            let engine = LocalAudioEngine(makeVoice: { _ in decoders.removeFirst() }, systemIntegration: false)
            defer { engine.shutdown() }
            var finishes = 0
            var clock: (Bool, Double, Double)?
            engine.onEvent = { event in
                switch event {
                case .finished: finishes += 1
                case let .snapshot(playing, position, duration): clock = (playing, position, duration)
                default: break
                }
            }

            let sameTrack = Self.track()
            try engine.load(sameTrack)
            let oldItem = try XCTUnwrap(first.callback)
            try engine.load(sameTrack)
            XCTAssertFalse(first.isPlaying)
            oldItem(.finished(true))
            XCTAssertEqual(finishes, 0)

            let beforeSeek = try XCTUnwrap(second.callback)
            engine.seek(to: 12)
            beforeSeek(.finished(true))
            XCTAssertEqual(finishes, 0)
            XCTAssertEqual(clock?.1, 12)
            let terminal = try XCTUnwrap(second.callback)
            second.complete()
            terminal(.finished(true)) // duplicate callback from the same occurrence
            XCTAssertEqual(finishes, 1)
            XCTAssertEqual(clock?.0, false)
            XCTAssertEqual(clock?.1, 42)
            try engine.play()
            XCTAssertTrue(second.isPlaying)
            XCTAssertEqual(second.position, 0)
        }
    }

    func testExplicitPauseOrRouteLossCancelsAnInterruptionResume() async throws {
        try await MainActor.run {
            let stock = StubAudioVoice()
            let engine = LocalAudioEngine(makeVoice: { _ in stock }, systemIntegration: false)
            defer { engine.shutdown() }
            try engine.load(Self.track())
            engine.receiveNotice(.interrupted)
            XCTAssertFalse(stock.isPlaying)
            engine.receiveNotice(.interruptionEnded(shouldResume: true))
            XCTAssertTrue(stock.isPlaying)

            engine.receiveNotice(.interrupted)
            engine.pause() // user overrides the previous automatic resume intent
            engine.receiveNotice(.interruptionEnded(shouldResume: true))
            XCTAssertFalse(stock.isPlaying)
            try engine.play()
            engine.receiveNotice(.interrupted)
            engine.receiveNotice(.outputDisconnected)
            engine.receiveNotice(.interruptionEnded(shouldResume: true))
            XCTAssertFalse(stock.isPlaying)

            try engine.play()
            engine.receiveNotice(.interrupted)
            engine.receiveNotice(.interruptionEnded(shouldResume: false))
            XCTAssertFalse(stock.isPlaying)
            try engine.play() // missing/incomplete interruption notifications cannot lock out Play
            XCTAssertTrue(stock.isPlaying)
        }
    }

    func testAtEOFSeekOrReplacementDuringSnapshotSuppressesNextRequest() async throws {
        try await MainActor.run {
            let voice = StubAudioVoice()
            let engine = LocalAudioEngine(makeVoice: { _ in voice }, systemIntegration: false)
            defer { engine.shutdown() }
            var completed = 0
            try engine.load(Self.track())
            engine.onEvent = { event in
                switch event {
                case let .snapshot(playing, position, duration) where !playing && duration > 0 && position == duration:
                    engine.seek(to: 2) // UI/app policy changed the state during delivery
                case .finished: completed += 1
                default: break
                }
            }
            voice.complete()
            XCTAssertEqual(completed, 0)
            XCTAssertEqual(voice.position, 2)
        }
    }

    func testFailedReplacementCannotLeaveOldAudioPlayingAndRefusesRemoteURL() async throws {
        try await MainActor.run {
            let voice = StubAudioVoice()
            var opens = 0
            let engine = LocalAudioEngine(makeVoice: { _ in opens += 1; return voice }, systemIntegration: false)
            defer { engine.shutdown() }
            try engine.load(Self.track())
            let url = try XCTUnwrap(URL(string: "https://example.invalid/not-a-source.wav"))
            let unsupported = LocalTrack(title: "", artist: "", fileURL: url)
            XCTAssertThrowsError(try engine.load(unsupported))
            XCTAssertEqual(opens, 1)
            XCTAssertFalse(voice.isPlaying)
            XCTAssertFalse(engine.receiveRemote(.play))
            XCTAssertThrowsError(try engine.play())
        }
    }

    func testRemoteCommandsUseQueuePolicyAndUnsupportedScrubsAreIgnored() async throws {
        try await MainActor.run {
            let voice = StubAudioVoice()
            let engine = LocalAudioEngine(makeVoice: { _ in voice }, systemIntegration: false)
            defer { engine.shutdown() }
            var skips = 0
            var requested: Double?
            engine.onEvent = { event in
                switch event {
                case .nextRequested: skips += 1
                case let .seekRequested(value): requested = value
                default: break
                }
            }
            try engine.load(Self.track())
            XCTAssertFalse(engine.receiveRemote(.next))
            engine.setSkipAvailability(next: true, previous: false)
            XCTAssertTrue(engine.receiveRemote(.next))
            XCTAssertEqual(skips, 1)
            XCTAssertFalse(engine.receiveRemote(.previous))
            XCTAssertTrue(engine.receiveRemote(.seek(100)))
            XCTAssertEqual(requested, voice.duration)
            XCTAssertEqual(voice.position, 0) // AppModel, including A/B, decides where to seek
            XCTAssertFalse(engine.receiveRemote(.seek(.nan)))
            engine.seek(to: .infinity)
            XCTAssertEqual(voice.position, 0)
            XCTAssertTrue(engine.receiveRemote(.toggle))
            XCTAssertFalse(voice.isPlaying)
            engine.stop()
            XCTAssertFalse(engine.receiveRemote(.next))
        }
    }

    func testNativeDecoderReadsAnExplicitLocalSilentPCMFile() async throws {
        // 800 signed 16-bit zero samples; silence only. No network, third-party content
        // or Apple account needed. Do not start playback or seize the host's audio session.
        let directory = FileManager.default.temporaryDirectory
        let url = directory.appendingPathComponent(UUID().uuidString).appendingPathExtension("wav")
        defer { try? FileManager.default.removeItem(at: url) }
        let pcm = Data(repeating: 0, count: 1600)
        var wave = Data("RIFF".utf8)
        func integer<T: FixedWidthInteger>(_ value: T) {
            var le = value.littleEndian
            withUnsafeBytes(of: &le) { wave.append(contentsOf: $0) }
        }
        integer(UInt32(36 + pcm.count)); wave.append(Data("WAVEfmt ".utf8))
        integer(UInt32(16)); integer(UInt16(1)); integer(UInt16(1))
        integer(UInt32(8000)); integer(UInt32(16000)); integer(UInt16(2)); integer(UInt16(16))
        wave.append(Data("data".utf8)); integer(UInt32(pcm.count)); wave.append(pcm)
        try wave.write(to: url)

        try await MainActor.run {
            let engine = LocalAudioEngine(systemIntegration: false)
            defer { engine.shutdown() }
            var at = -1.0, duration = -1.0, playing = true
            engine.onEvent = {
                if case let .snapshot(isPlaying, position, total) = $0 {
                    at = position; duration = total; playing = isPlaying
                }
            }
            try engine.load(LocalTrack(title: "Silent file", artist: "", fileURL: url), autoplay: false)
            XCTAssertFalse(playing)
            XCTAssertEqual(duration, 0.1, accuracy: 0.001)
            engine.seek(to: 0.05)
            XCTAssertEqual(at, 0.05, accuracy: 0.005)
        }
    }
}
