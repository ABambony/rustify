import AVFoundation
import Foundation
import MediaPlayer

enum LocalRemoteAction: Sendable {
    case play, pause, toggle, next, previous
    case seek(Double)
}

enum LocalAudioNotice: Sendable {
    case interrupted, interruptionEnded(shouldResume: Bool), outputDisconnected, mediaServicesReset
}

/// The OS, not a background timer, interpolates the lock-screen clock. Write metadata
/// once per meaningful state transition; in-app progress observations never rewrite it.
@MainActor final class LocalAudioSystem {
    private let session = AVAudioSession.sharedInstance()
    private let inputs: AudioInputRegistrations
    private var metadataPublished = false

    init(remote: @escaping @MainActor @Sendable (LocalRemoteAction) -> Bool,
         notice: @escaping @MainActor @Sendable (LocalAudioNotice) -> Void) {
        inputs = AudioInputRegistrations(remote: remote, notice: notice)
        setAvailability(loaded: false, next: false, previous: false)
    }

    func activate() throws {
        if session.category != .playback || session.mode != .default {
            try session.setCategory(.playback, mode: .default, options: [])
        }
        try session.setActive(true)
    }

    func deactivate() {
        // A phone call or unplug event may already have deactivated us.
        try? session.setActive(false, options: [.notifyOthersOnDeactivation])
    }

    func setAvailability(loaded: Bool, next: Bool, previous: Bool) {
        let center = MPRemoteCommandCenter.shared()
        let commands: [(MPRemoteCommand, Bool)] = [
            (center.playCommand, loaded), (center.pauseCommand, loaded),
            (center.togglePlayPauseCommand, loaded), (center.changePlaybackPositionCommand, loaded),
            (center.nextTrackCommand, loaded && next), (center.previousTrackCommand, loaded && previous)
        ]
        for (command, available) in commands where command.isEnabled != available {
            command.isEnabled = available
        }
    }

    func publish(track: LocalTrack?, playing: Bool, position: Double, duration: Double) {
        let center = MPNowPlayingInfoCenter.default()
        guard let track else {
            if metadataPublished { center.nowPlayingInfo = nil; metadataPublished = false }
            return
        }
        var metadata: [String: Any] = [
            MPMediaItemPropertyTitle: track.title,
            MPMediaItemPropertyArtist: track.artist,
            MPMediaItemPropertyPlaybackDuration: duration,
            MPNowPlayingInfoPropertyElapsedPlaybackTime: position,
            MPNowPlayingInfoPropertyPlaybackRate: playing ? 1.0 : 0.0,
            MPNowPlayingInfoPropertyDefaultPlaybackRate: 1.0
        ]
        if let album = track.album, !album.isEmpty { metadata[MPMediaItemPropertyAlbumTitle] = album }
        center.nowPlayingInfo = metadata
        metadataPublished = true
    }

    func shutdown() {
        inputs.removeAll()
        setAvailability(loaded: false, next: false, previous: false)
        publish(track: nil, playing: false, position: 0, duration: 0)
    }
}

// This bridge is deliberately not actor-isolated: accessory callbacks can arrive on
// an arbitrary queue. No raw MPRemoteCommandEvent or Notification crosses actors.
private final class AudioInputRegistrations {
    private var commands: [(command: MPRemoteCommand, token: Any)] = []
    private var notifications: [NSObjectProtocol] = []

    init(remote: @escaping @MainActor @Sendable (LocalRemoteAction) -> Bool,
         notice: @escaping @MainActor @Sendable (LocalAudioNotice) -> Void) {
        let center = MPRemoteCommandCenter.shared()

        func bind(_ command: MPRemoteCommand, _ decode: @escaping (MPRemoteCommandEvent) -> LocalRemoteAction?) {
            let token = command.addTarget { event -> MPRemoteCommandHandlerStatus in
                guard let action = decode(event) else { return .commandFailed }
                // Commands return real acceptance/failure; never blindly return success.
                // Avoid sync dispatch when MediaPlayer has already called on the main thread.
                let handled: Bool
                if Thread.isMainThread {
                    handled = MainActor.assumeIsolated { remote(action) }
                } else {
                    handled = DispatchQueue.main.sync { remote(action) }
                }
                return handled ? .success : .commandFailed
            }
            commands.append((command, token))
        }

        bind(center.playCommand) { _ in .play }
        bind(center.pauseCommand) { _ in .pause }
        bind(center.togglePlayPauseCommand) { _ in .toggle }
        bind(center.nextTrackCommand) { _ in .next }
        bind(center.previousTrackCommand) { _ in .previous }
        bind(center.changePlaybackPositionCommand) { event in
            guard let scrub = event as? MPChangePlaybackPositionCommandEvent,
                  scrub.positionTime.isFinite else { return nil }
            return .seek(scrub.positionTime)
        }

        let bus = NotificationCenter.default
        let audio = AVAudioSession.sharedInstance()
        let interrupt = bus.addObserver(forName: AVAudioSession.interruptionNotification,
                                        object: audio, queue: .main) { event in
            guard let raw = (event.userInfo?[AVAudioSessionInterruptionTypeKey] as? NSNumber)?.uintValue,
                  let kind = AVAudioSession.InterruptionType(rawValue: raw) else { return }
            let signal: LocalAudioNotice
            switch kind {
            case .began:
                signal = .interrupted
            case .ended:
                let bits = (event.userInfo?[AVAudioSessionInterruptionOptionKey] as? NSNumber)?.uintValue ?? 0
                signal = .interruptionEnded(shouldResume: AVAudioSession.InterruptionOptions(rawValue: bits).contains(.shouldResume))
            @unknown default:
                return
            }
            MainActor.assumeIsolated { notice(signal) }
        }
        let route = bus.addObserver(forName: AVAudioSession.routeChangeNotification,
                                    object: audio, queue: .main) { event in
            guard let raw = (event.userInfo?[AVAudioSessionRouteChangeReasonKey] as? NSNumber)?.uintValue,
                  AVAudioSession.RouteChangeReason(rawValue: raw) == .oldDeviceUnavailable else { return }
            MainActor.assumeIsolated { notice(.outputDisconnected) }
        }
        let reset = bus.addObserver(forName: AVAudioSession.mediaServicesWereResetNotification,
                                    object: audio, queue: .main) { _ in
            MainActor.assumeIsolated { notice(.mediaServicesReset) }
        }
        notifications = [interrupt, route, reset]
    }

    func removeAll() {
        commands.forEach { $0.command.removeTarget($0.token) }
        commands.removeAll()
        notifications.forEach { NotificationCenter.default.removeObserver($0) }
        notifications.removeAll()
    }

    deinit { removeAll() }
}
