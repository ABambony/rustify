import Foundation
import AVFoundation

/// Events are delivered synchronously on the main actor. The queue and A/B policy belong
/// to AppModel (including for remote seeks); the engine never chooses the next song.
enum LocalAudioEvent {
    case snapshot(isPlaying: Bool, position: Double, duration: Double)
    case finished
    case nextRequested
    case previousRequested
    case seekRequested(Double)
    case failed(String)
}

enum LocalAudioProblem: LocalizedError {
    case notLocal, unreadable, invalidDuration, nothingLoaded, refusedPlayback

    var errorDescription: String? {
        switch self {
        case .notLocal: return "Choose an audio file from Files."
        case .unreadable: return "This audio file can no longer be read."
        case .invalidDuration: return "This file does not contain playable audio."
        case .nothingLoaded: return "Choose a track to play."
        case .refusedPlayback: return "Audio could not start. Check the output and try again."
        }
    }
}

// A tiny seam for deterministic tests. Production uses a real local AVAudioPlayer.
enum AudioVoiceEvent { case finished(Bool), decodeError(String) }
@MainActor protocol LocalAudioVoice: AnyObject {
    var duration: Double { get }
    var position: Double { get set }
    var isPlaying: Bool { get }
    func setCallback(_ callback: ((AudioVoiceEvent) -> Void)?)
    func play() -> Bool
    func pause()
    func stop()
}

@MainActor private final class NativeAudioVoice: LocalAudioVoice {
    private let player: AVAudioPlayer
    // AVAudioPlayer's delegate is weak. Each run/seek gets a *new* immutable receiver.
    private var receiver: Receiver?

    init(url: URL) throws {
        guard url.isFileURL, (url.host ?? "").isEmpty || url.host == "localhost" else {
            throw LocalAudioProblem.notLocal
        }
        guard FileManager.default.isReadableFile(atPath: url.path) else {
            throw LocalAudioProblem.unreadable
        }
        player = try AVAudioPlayer(contentsOf: url)
        player.numberOfLoops = 0
    }

    var duration: Double { player.duration }
    var position: Double {
        get { player.currentTime }
        set { player.currentTime = newValue }
    }
    var isPlaying: Bool { player.isPlaying }
    func play() -> Bool { player.play() }
    func pause() { player.pause() }
    func stop() { player.stop() }

    func setCallback(_ callback: ((AudioVoiceEvent) -> Void)?) {
        receiver = callback.map { Receiver($0) }
        player.delegate = receiver
    }

    @MainActor private final class Receiver: NSObject, AVAudioPlayerDelegate {
        let callback: (AudioVoiceEvent) -> Void
        init(_ callback: @escaping (AudioVoiceEvent) -> Void) { self.callback = callback }

        func audioPlayerDidFinishPlaying(_ player: AVAudioPlayer, successfully flag: Bool) {
            callback(.finished(flag))
        }
        func audioPlayerDecodeErrorDidOccur(_ player: AVAudioPlayer, error: Error?) {
            callback(.decodeError(error?.localizedDescription ?? "The audio file could not be decoded."))
        }
    }
}

@MainActor final class LocalAudioEngine {
    var onEvent: ((LocalAudioEvent) -> Void)?
    private let makeVoice: (URL) throws -> LocalAudioVoice
    private var system: LocalAudioSystem?
    private var voice: LocalAudioVoice?
    private var track: LocalTrack?
    private var ticker: Task<Void, Never>?
    private var epoch: UInt64 = 0
    private var wantsPlayback = false
    private var ended = false
    private var canResumeAfterInterruption = false
    private var ownsAudioSession = false
    private var lastPosition: Double = 0
    private var canGoNext = false
    private var canGoPrevious = false

    convenience init() { self.init(systemIntegration: true) }

    convenience init(systemIntegration: Bool) {
        self.init(makeVoice: { try NativeAudioVoice(url: $0) }, systemIntegration: systemIntegration)
    }

    /// Disabling system integration in tests keeps their clocks/remote controls separate
    /// from those of the running application. It never changes the production backend.
    init(makeVoice: @escaping (URL) throws -> LocalAudioVoice, systemIntegration: Bool) {
        self.makeVoice = makeVoice
        if systemIntegration {
            system = LocalAudioSystem(
                remote: { [weak self] action in self?.receiveRemote(action) ?? false },
                notice: { [weak self] notice in self?.receiveNotice(notice) }
            )
        }
    }

    func load(_ track: LocalTrack, autoplay: Bool = true) throws {
        // Never leave a previous item sounding after a failed replacement, including
        // two occurrences of the same UUID. Retain the session across successful skips.
        discardVoice()
        do {
            let url = track.fileURL
            guard url.isFileURL, (url.host ?? "").isEmpty || url.host == "localhost" else {
                throw LocalAudioProblem.notLocal
            }
            let candidate = try makeVoice(url)
            guard candidate.duration.isFinite, candidate.duration > 0 else {
                throw LocalAudioProblem.invalidDuration
            }
            self.track = track
            voice = candidate
            if autoplay { try play() }
            else { deactivateIfNeeded(); publish(changed: true) }
        } catch {
            // This can also be a session activation error. There is no loaded track
            // on a failed load(), so callers can select another track immediately.
            discardVoice()
            deactivateIfNeeded()
            publish(changed: true)
            throw error
        }
    }

    func play() throws {
        guard let voice else { throw LocalAudioProblem.nothingLoaded }
        if wantsPlayback && voice.isPlaying { return }
        // Explicit Play can recover even if iOS omitted an interruption-end notification.
        canResumeAfterInterruption = false
        if !ownsAudioSession {
            try system?.activate()
            ownsAudioSession = true
        }
        if ended { voice.position = 0; ended = false }
        wantsPlayback = true
        armDelegate(on: voice)
        if !voice.play() {
            invalidateRun()
            wantsPlayback = false
            deactivateIfNeeded()
            publish(changed: true)
            throw LocalAudioProblem.refusedPlayback
        }
        startTicker()
        publish(changed: true)
    }

    func pause() {
        canResumeAfterInterruption = false
        pauseVoice()
        deactivateIfNeeded()
        publish(changed: true)
    }

    func seek(to seconds: Double) {
        guard let voice, seconds.isFinite else { return }
        let target = min(max(0, seconds), voice.duration)
        if target >= voice.duration {
            if wantsPlayback { finishCurrent() }
            else {
                invalidateRun()
                ended = true
                publish(changed: true)
            }
            return
        }
        ended = false
        if wantsPlayback { armDelegate(on: voice) }
        else { invalidateRun() }
        voice.position = target
        // If the decoder reached EOF just before this seek, its old completion was
        // invalidated above. Restart the same occurrence rather than leaving it stalled.
        if wantsPlayback, !voice.isPlaying, !voice.play() {
            fail(LocalAudioProblem.refusedPlayback.localizedDescription)
            return
        }
        publish(changed: true)
    }

    func setSkipAvailability(next: Bool, previous: Bool) {
        canGoNext = next
        canGoPrevious = previous
        system?.setAvailability(loaded: voice != nil, next: next, previous: previous)
    }

    func stop() {
        discardVoice()
        deactivateIfNeeded()
        publish(changed: true)
    }

    func shutdown() {
        stop()
        onEvent = nil
        system?.shutdown()
        system = nil
    }

    deinit { ticker?.cancel() }

    // MARK: Transport and stale callbacks
    private func invalidateRun() {
        epoch &+= 1
        voice?.setCallback(nil)
    }

    private func discardVoice() {
        invalidateRun()
        stopTicker()
        voice?.stop()
        voice = nil
        track = nil
        ended = false
        wantsPlayback = false
        canResumeAfterInterruption = false
        lastPosition = 0
    }

    private func pauseVoice() {
        invalidateRun()
        wantsPlayback = false
        voice?.pause()
        stopTicker()
    }

    private func armDelegate(on active: LocalAudioVoice) {
        invalidateRun()
        let started = epoch
        active.setCallback { [weak self] event in
            guard let self, self.epoch == started, self.wantsPlayback else { return }
            switch event {
            case .finished(true):
                // A late decoder callback after scrubbing must not end a fresh run.
                guard self.voice?.isPlaying == false else { return }
                self.finishCurrent()
            case .finished(false):
                self.fail("Audio playback stopped unexpectedly.")
            case .decodeError(let message):
                self.fail(message)
            }
        }
    }

    private func finishCurrent() {
        guard wantsPlayback, voice != nil, !ended else { return }
        canResumeAfterInterruption = false
        pauseVoice()
        ended = true
        let finishedEpoch = epoch
        publish(changed: true)
        // Event handlers can seek, pause, stop or replace the occurrence while handling
        // the snapshot. Deliver EOF only if it still refers to this terminal state.
        if finishedEpoch == epoch, ended { onEvent?(.finished) }
        // Keep focus during a synchronous queue hand-off, otherwise yield it.
        if finishedEpoch == epoch, !wantsPlayback { deactivateIfNeeded() }
    }

    private func fail(_ message: String) {
        stop()
        onEvent?(.failed(message))
    }

    private func startTicker() {
        stopTicker()
        ticker = Task { @MainActor [weak self] in
            while !Task.isCancelled {
                do { try await Task.sleep(nanoseconds: 125_000_000) } catch { return }
                guard let self, !Task.isCancelled, self.wantsPlayback else { return }
                self.publish(changed: false)
            }
        }
    }

    private func stopTicker() {
        ticker?.cancel()
        ticker = nil
    }

    private func deactivateIfNeeded() {
        if ownsAudioSession {
            system?.deactivate()
            ownsAudioSession = false
        }
    }

    private func publish(changed: Bool) {
        let duration = voice?.duration ?? 0
        let raw = ended ? duration : (voice?.position ?? 0)
        let position = raw.isFinite ? min(max(raw, 0), duration) : 0
        let playing = wantsPlayback && (voice?.isPlaying ?? false)
        lastPosition = position
        if changed {
            system?.setAvailability(loaded: voice != nil, next: canGoNext, previous: canGoPrevious)
            system?.publish(track: track, playing: playing, position: position, duration: duration)
        }
        onEvent?(.snapshot(isPlaying: playing, position: position, duration: duration))
    }

    // MARK: System events
    @discardableResult
    func receiveRemote(_ command: LocalRemoteAction) -> Bool {
        guard voice != nil else { return false }
        switch command {
        case .play:
            do { try play(); return true } catch { onEvent?(.failed(error.localizedDescription)); return false }
        case .pause:
            pause()
        case .toggle:
            return receiveRemote(wantsPlayback ? .pause : .play)
        case .next:
            guard canGoNext else { return false }
            onEvent?(.nextRequested)
        case .previous:
            guard canGoPrevious else { return false }
            onEvent?(.previousRequested)
        case .seek(let seconds):
            guard seconds.isFinite else { return false }
            onEvent?(.seekRequested(min(max(0, seconds), voice?.duration ?? 0)))
        }
        return true
    }

    func receiveNotice(_ notice: LocalAudioNotice) {
        switch notice {
        case .interrupted:
            if wantsPlayback { canResumeAfterInterruption = true }
            // The system has taken focus away. Do not call setActive(false) in response.
            ownsAudioSession = false
            pauseVoice()
            publish(changed: true)
        case .interruptionEnded(let shouldResume):
            let resume = shouldResume && canResumeAfterInterruption && voice != nil
            canResumeAfterInterruption = false
            if resume {
                do { try play() } catch { onEvent?(.failed(error.localizedDescription)) }
            }
        case .outputDisconnected:
            // Headphones/Bluetooth disappearing never sends a surprise blast to speakers.
            pause()
        case .mediaServicesReset:
            ownsAudioSession = false
            guard let track else { return }
            let previousPosition = lastPosition
            do {
                try load(track, autoplay: false)
                seek(to: previousPosition)
            } catch {
                onEvent?(.failed(error.localizedDescription))
            }
        }
    }
}
