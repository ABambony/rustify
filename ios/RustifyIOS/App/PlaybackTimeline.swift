import Foundation
import RustifyCore

enum PlaybackRepeatMode: Int32, Codable {
    case off = 0, all = 1, one = 2

    var nextMode: Self {
        switch self {
        case .off: return .all
        case .all: return .one
        case .one: return .off
        }
    }
}

/// Entries represent *occurrences*, not unique tracks. Queuing the same song twice is valid.
struct PlaybackTimeline {
    struct Entry {
        let track: LocalTrack
        var requested: Bool
    }
    struct SavedEntry: Codable {
        let id: UUID
        let requested: Bool
    }
    struct Saved: Codable {
        let version: Int
        let entries: [SavedEntry]
        let current: Int?
        let seconds: Double
        let repeatMode: PlaybackRepeatMode
    }

    private(set) var entries: [Entry] = []
    private(set) var index: Int?
    private var startOfQueue: Int { index.map { $0 + 1 } ?? 0 }
    var current: LocalTrack? { index.map { entries[$0].track } }
    var upcoming: [LocalTrack] { entries[startOfQueue...].map(\.track) }
    var hasPrevious: Bool { (index ?? 0) > 0 }

    mutating func select(_ track: LocalTrack, library: [LocalTrack]) {
        let requests = entries[startOfQueue...].filter(\.requested)
        let chosen = library.firstIndex { $0.id == track.id } ?? 0
        var list = library.map { Entry(track: $0, requested: false) }
        if !list.indices.contains(chosen) || list[chosen].track.id != track.id {
            list.insert(Entry(track: track, requested: false), at: 0)
            index = 0
        } else {
            index = chosen
        }
        list.insert(contentsOf: requests, at: (index ?? 0) + 1)
        entries = list
    }

    mutating func enqueue(_ track: LocalTrack) {
        let place = entries[startOfQueue...].firstIndex { !$0.requested } ?? entries.endIndex
        entries.insert(Entry(track: track, requested: true), at: place)
    }

    func stepIndex(_ direction: Int32, mode: PlaybackRepeatMode, automatic: Bool) -> Int? {
        guard let count = Int32(exactly: entries.count), count > 0,
              let cursor = Int32(exactly: index ?? -1) else { return nil }
        let result = Int(rustify_queue_step(count, cursor, direction, mode.rawValue, automatic ? 1 : 0))
        return entries.indices.contains(result) ? result : nil
    }

    mutating func jump(to newIndex: Int) -> Bool {
        guard entries.indices.contains(newIndex) else { return false }
        index = newIndex
        return true
    }

    mutating func jumpToUpcoming(_ offset: Int) -> Bool {
        guard offset >= 0, offset < entries.count - startOfQueue else { return false }
        return jump(to: startOfQueue + offset)
    }

    mutating func removeUpcoming(_ offsets: IndexSet) {
        let base = startOfQueue
        let count = entries.count - base
        for row in offsets.reversed() where row >= 0 && row < count {
            entries.remove(at: base + row)
        }
    }

    mutating func moveUpcoming(_ offsets: IndexSet, to destination: Int) {
        let base = startOfQueue
        var future = Array(entries[base...])
        guard destination >= 0, destination <= future.count, !offsets.isEmpty,
              offsets.allSatisfy({ future.indices.contains($0) }) else { return }
        let moved = offsets.map { future[$0] }
        for i in offsets.reversed() { future.remove(at: i) }
        future.insert(contentsOf: moved, at: destination - offsets.filter { $0 < destination }.count)
        for i in future.indices { future[i].requested = true }
        entries.replaceSubrange(base..., with: future)
    }

    mutating func shuffleUpcoming(seed: UInt64) {
        let base = startOfQueue
        guard entries.count - base > 1 else { return }
        var s = seed == 0 ? 1 : seed
        for i in stride(from: entries.count - 1, to: base, by: -1) {
            s = rustify_shuffle_next_seed(s)
            entries.swapAt(i, base + Int(s % UInt64(i - base + 1)))
        }
        for i in base..<entries.count { entries[i].requested = true }
    }

    mutating func removeEveryOccurrence(of id: UUID) {
        if current?.id == id {
            // The current item was explicitly removed. Don't resurrect played history as "Up Next".
            entries = entries[startOfQueue...].filter { $0.track.id != id }
            index = nil
        } else {
            if let cursor = index {
                index = cursor - entries[..<cursor].filter { $0.track.id == id }.count
            }
            entries.removeAll { $0.track.id == id }
        }
    }

    func save(seconds: Double, mode: PlaybackRepeatMode) -> Saved {
        // A capped resume snapshot, not a second music catalog. Full active queues are unchanged.
        let keepBefore = 64
        let cap = 1024
        let lower = max(0, (index ?? 0) - keepBefore)
        let upper = min(entries.endIndex, lower + cap)
        let saved = entries[lower..<upper].map { SavedEntry(id: $0.track.id, requested: $0.requested) }
        return Saved(version: 1, entries: saved, current: index.map { $0 - lower },
                     seconds: seconds.isFinite ? max(0, seconds) : 0, repeatMode: mode)
    }

    mutating func restore(_ saved: Saved, available: [LocalTrack]) {
        guard saved.version == 1, saved.entries.count <= 1024 else { return }
        let lookup = Dictionary(available.map { ($0.id, $0) }, uniquingKeysWith: { first, _ in first })
        let oldCursor = saved.current.flatMap { saved.entries.indices.contains($0) ? $0 : nil }
        let selectedIsAvailable = oldCursor.map { lookup[saved.entries[$0].id] != nil } ?? false
        var recovered: [Entry] = []
        var newCursor: Int?
        for (i, old) in saved.entries.enumerated() {
            if !selectedIsAvailable, let oldCursor, i <= oldCursor { continue }
            guard let track = lookup[old.id] else { continue }
            if i == oldCursor { newCursor = recovered.count }
            recovered.append(Entry(track: track, requested: old.requested))
        }
        entries = recovered
        index = newCursor
    }
}
