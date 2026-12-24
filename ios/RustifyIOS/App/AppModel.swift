import Combine
import Foundation
import RustifyCore

/// A narrow boundary for deterministic transport tests; the shipped app always uses LocalAudioEngine.
@MainActor
protocol AudioDriving: AnyObject {
    var onEvent: ((LocalAudioEvent) -> Void)? { get set }
    func load(_ track: LocalTrack, autoplay: Bool) throws
    func play() throws
    func pause()
    func seek(to seconds: Double)
    func stop()
    func setSkipAvailability(next: Bool, previous: Bool)
    func shutdown()
}

extension LocalAudioEngine: AudioDriving {}

@MainActor
final class AppModel: ObservableObject {
    @Published private(set) var tracks: [LocalTrack] = []
    @Published private(set) var currentTrack: LocalTrack?
    @Published private(set) var queue: [LocalTrack] = []
    @Published private(set) var isPlaying = false
    @Published private(set) var position: Double = 0
    @Published private(set) var duration: Double = 0
    @Published private(set) var isImporting = false
    @Published private(set) var loopA: Double?
    @Published private(set) var loopB: Double?
    @Published private(set) var repeatMode: PlaybackRepeatMode = .off
    @Published var errorMessage: String?

    private let library: LocalLibraryStore
    private let audio: any AudioDriving
    private let defaults: UserDefaults
    private let sessionKey = "rustify.ios.local-playback.v1"
    private var timeline = PlaybackTimeline()
    private var markers = RustifyABState()
    private var didLoadLibrary = false
    private var loadedInEngine = false
    private var initialTask: Task<Void, Never>?
    private var libraryTask: Task<Void, Never>?
    private var lastLoopSeek: TimeInterval?
    private var seekInProgress = false

    convenience init() {
        self.init(library: LocalLibraryStore(), audio: LocalAudioEngine(), defaults: .standard)
    }

    init(library: LocalLibraryStore, audio: any AudioDriving, defaults: UserDefaults) {
        self.library = library
        self.audio = audio
        self.defaults = defaults
        audio.onEvent = { [weak self] event in self?.handle(event) }
    }

    /// Idempotent and ordered with importer/delete transactions. No audio session starts at launch.
    func start() async {
        guard !didLoadLibrary else { return }
        if let initialTask {
            await initialTask.value
            return
        }
        let task = Task { @MainActor in
            do {
                tracks = try await library.load()
                didLoadLibrary = true
                if let bytes = defaults.data(forKey: sessionKey), bytes.count <= 384 * 1024,
                   let saved = try? JSONDecoder().decode(PlaybackTimeline.Saved.self, from: bytes),
                   saved.version == 1 {
                    timeline.restore(saved, available: tracks)
                    repeatMode = saved.repeatMode
                    if let track = timeline.current {
                        // The paused, restored player is usable before activating AVAudioSession.
                        let known = track.duration ?? 0
                        duration = known.isFinite && known > 0 ? known : 0
                        let savedPosition = saved.seconds.isFinite ? max(0, saved.seconds) : 0
                        position = duration > 0 ? min(savedPosition, duration) : savedPosition
                    }
                }
                publishTimeline()
            } catch {
                self.errorMessage = error.localizedDescription
            }
        }
        initialTask = task
        await task.value
        initialTask = nil
    }

    func importFiles(_ urls: [URL]) {
        guard !urls.isEmpty, !isImporting else { return }
        isImporting = true
        libraryTask = Task { @MainActor in
            defer { self.isImporting = false; self.libraryTask = nil }
            await start()
            guard didLoadLibrary else { return }
            do {
                let report = try await library.importFiles(urls)
                tracks = report.tracks
                if !report.failures.isEmpty {
                    let lines = report.failures.prefix(3).map { "\($0.fileName): \($0.reason)" }
                    let remaining = report.failures.count - lines.count
                    let suffix = remaining > 0 ? "\n" + String(format: L("+%d more"), remaining) : ""
                    errorMessage = lines.joined(separator: "\n") + suffix
                } else if report.addedCount == 0, report.duplicateCount > 0 {
                    errorMessage = L("These files are already in your library.")
                }
            } catch {
                errorMessage = error.localizedDescription
            }
        }
    }

    func removeTrack(_ track: LocalTrack) {
        guard !isImporting else { return }
        isImporting = true
        libraryTask = Task { @MainActor in
            defer { self.isImporting = false; self.libraryTask = nil }
            await start()
            guard didLoadLibrary else { return }
            do {
                tracks = try await library.remove(id: track.id)
                let removedCurrent = currentTrack?.id == track.id
                if removedCurrent {
                    loadedInEngine = false
                    audio.stop()
                    resetDisplay()
                }
                timeline.removeEveryOccurrence(of: track.id)
                publishTimeline()
                saveSession()
            } catch {
                errorMessage = error.localizedDescription
            }
        }
    }

    /// Used by deterministic tests and by callers that need the disk transaction to be complete.
    func waitForLibraryWork() async {
        await libraryTask?.value
    }

    func play(_ track: LocalTrack) {
        play(track, in: tracks)
    }

    /// Play in the order the listener sees after filtering or sorting.
    func play(_ track: LocalTrack, in context: [LocalTrack]) {
        let knownIDs = Set(tracks.map(\.id))
        guard knownIDs.contains(track.id) else { return }
        timeline.select(track, library: context.filter { knownIDs.contains($0.id) })
        playCurrent()
    }

    func enqueue(_ track: LocalTrack) {
        guard tracks.contains(where: { $0.id == track.id }) else { return }
        timeline.enqueue(track)
        publishTimeline()
        saveSession()
    }

    func playQueued(at offset: Int) {
        guard timeline.jumpToUpcoming(offset) else { return }
        playCurrent()
    }

    func removeQueued(at offsets: IndexSet) {
        timeline.removeUpcoming(offsets)
        publishTimeline()
        saveSession()
    }

    func moveQueued(from offsets: IndexSet, to destination: Int) {
        timeline.moveUpcoming(offsets, to: destination)
        publishTimeline()
        saveSession()
    }

    func shuffleUpcoming() {
        timeline.shuffleUpcoming(seed: UInt64.random(in: 1...UInt64.max))
        publishTimeline()
        saveSession()
    }

    func cycleRepeat() {
        repeatMode = repeatMode.nextMode
        updateRemoteControls()
        saveSession()
    }

    func togglePlayback() {
        if currentTrack == nil {
            if let first = timeline.stepIndex(1, mode: .off, automatic: false),
               timeline.jump(to: first) {
                playCurrent()
            } else if let track = tracks.first {
                play(track)
            }
            return
        }
        if isPlaying {
            audio.pause()
            saveSession()
        } else if loadedInEngine {
            do { try audio.play() }
            catch { errorMessage = error.localizedDescription }
        } else {
            playCurrent(resumingAt: position)
        }
    }

    private func playCurrent(resumingAt savedSeconds: Double = 0) {
        guard let track = timeline.current else { return }
        loadedInEngine = false
        resetDisplay()
        publishTimeline()
        do {
            // Use a single native transport. No preview player, web requests or duplicate audio.
            let resume = savedSeconds.isFinite && savedSeconds > 0
            try audio.load(track, autoplay: !resume)
            loadedInEngine = true
            if resume {
                let time = duration > 0 && savedSeconds >= duration - 0.15 ? 0 : savedSeconds
                audio.seek(to: time)
                try audio.play()
            }
        } catch {
            loadedInEngine = false
            audio.stop()
            isPlaying = false
            errorMessage = error.localizedDescription
        }
        updateRemoteControls()
        saveSession()
    }

    func next() {
        _ = advance(direction: 1, automatic: false)
    }

    func previous() {
        if currentTrack != nil, position > 3 {
            seek(to: 0)
        } else if !advance(direction: -1, automatic: false), currentTrack != nil {
            seek(to: 0)
        }
    }

    @discardableResult
    private func advance(direction: Int32, automatic: Bool) -> Bool {
        guard let nextIndex = timeline.stepIndex(direction, mode: repeatMode, automatic: automatic),
              timeline.jump(to: nextIndex) else { return false }
        playCurrent()
        return true
    }

    func seek(to seconds: Double) {
        guard currentTrack != nil, seconds.isFinite else { return }
        let target = min(max(0, seconds), duration > 0 ? duration : max(0, seconds))
        let constrained = rustify_ab_seek_target(markers, Self.millis(target))
        let actual = Double(constrained) / 1000
        if loadedInEngine {
            seekInProgress = true
            audio.seek(to: actual)
            seekInProgress = false
            // The backend publishes the actual position. Seek-to-EOF may already have
            // advanced to another occurrence of the same ID; never overwrite its clock.
        } else {
            position = actual
        }
        if !isPlaying { saveSession() }
    }

    func markA() { changeMarkers(action: 1) }
    func markB() { changeMarkers(action: 2) }
    func clearLoop() { changeMarkers(action: 0) }

    private func changeMarkers(action: UInt32) {
        guard currentTrack != nil || action == 0 else { return }
        let old = markers
        markers = rustify_ab_apply(markers, action, Self.millis(position), Self.millis(duration))
        publishMarkers()
        if action == 2, old.phase == 1, markers.phase != 2 {
            errorMessage = L("Set B at least half a second after A.")
        } else if action == 1, (duration < 0.5 || position > duration - 0.5) {
            errorMessage = L("Leave at least half a second after A.")
        }
        if action == 2, markers.phase == 2, isPlaying {
            // B is the playhead when set: restart immediately instead of waiting for another tick.
            _ = handleLoop(at: position, elapsedDuration: duration, playing: true, finished: false)
        }
    }

    private func publishMarkers() {
        loopA = markers.phase > 0 ? Double(markers.start_ms) / 1000 : nil
        loopB = markers.phase == 2 ? Double(markers.end_ms) / 1000 : nil
        lastLoopSeek = nil
    }

    private static func millis(_ seconds: Double) -> UInt64 {
        guard seconds.isFinite, seconds > 0 else { return 0 }
        return UInt64(min((seconds * 1000).rounded(), 9_007_199_254_740_991))
    }

    private func handle(_ event: LocalAudioEvent) {
        switch event {
        case let .snapshot(playing, at, total):
            let wasPlaying = isPlaying
            isPlaying = playing
            duration = total.isFinite ? max(0, total) : 0
            let p = at.isFinite ? max(0, at) : 0
            position = duration > 0 ? min(p, duration) : p
            if !seekInProgress {
                _ = handleLoop(at: position, elapsedDuration: duration, playing: playing, finished: false)
            }
            if wasPlaying && !playing { saveSession() }
        case .finished:
            guard loadedInEngine else { return }
            if !handleLoop(at: position, elapsedDuration: duration, playing: true, finished: true) {
                if !advance(direction: 1, automatic: true) { saveSession() }
            }
        case .nextRequested: next()
        case .previousRequested: previous()
        case let .seekRequested(seconds): seek(to: seconds)
        case let .failed(message):
            loadedInEngine = false
            isPlaying = false
            errorMessage = message
        }
    }

    @discardableResult
    private func handleLoop(at pos: Double, elapsedDuration: Double, playing: Bool, finished: Bool) -> Bool {
        guard loadedInEngine, markers.phase == 2, !seekInProgress else { return false }
        let target = rustify_ab_loop_target(markers, Self.millis(pos), Self.millis(elapsedDuration),
                                            playing ? 1 : 0, finished ? 1 : 0)
        guard target != UInt64.max else { return false }
        let now = ProcessInfo.processInfo.systemUptime
        // Async native seek may produce one stale clock tick before it lands. EOF must still resume.
        if !finished, let lastLoopSeek, now - lastLoopSeek < 0.20 { return true }
        lastLoopSeek = now
        seekInProgress = true
        audio.seek(to: Double(target) / 1000)
        if finished {
            do { try audio.play() }
            catch { errorMessage = error.localizedDescription }
        }
        seekInProgress = false
        return true
    }

    private func resetDisplay() {
        isPlaying = false
        position = 0
        duration = 0
        markers = RustifyABState()
        publishMarkers()
    }

    private func publishTimeline() {
        currentTrack = timeline.current
        queue = timeline.upcoming
        updateRemoteControls()
    }

    private func updateRemoteControls() {
        audio.setSkipAvailability(next: timeline.stepIndex(1, mode: repeatMode, automatic: false) != nil,
                                  previous: timeline.current != nil)
    }

    func saveSession() {
        guard didLoadLibrary else { return }
        let state = timeline.save(seconds: position, mode: repeatMode)
        if let bytes = try? JSONEncoder().encode(state) { defaults.set(bytes, forKey: sessionKey) }
    }
}
