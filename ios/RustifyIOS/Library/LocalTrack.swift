import Foundation

/// A resolved local track in the current installation. Persist its ID, not this URL:
/// iOS can move the app's sandbox between launches/updates.
struct LocalTrack: Identifiable, Codable, Hashable, Sendable {
    let id: UUID
    let title: String
    let artist: String
    let fileURL: URL
    let album: String?
    let duration: Double?

    init(id: UUID = UUID(), title: String, artist: String, fileURL: URL, album: String? = nil, duration: Double? = nil) {
        self.id = id
        self.title = title
        self.artist = artist
        self.fileURL = fileURL
        self.album = album
        self.duration = duration
    }

    /// Every word may occur in any of the displayed fields, in any order.
    func matches(_ query: String) -> Bool {
        let words = query.split(whereSeparator: { $0.isWhitespace })
        let fields = [title, artist, album ?? ""].joined(separator: " ")
        return words.allSatisfy {
            fields.range(of: String($0), options: [.caseInsensitive, .diacriticInsensitive], locale: .current) != nil
        }
    }
}

struct LibraryImportFailure: Sendable {
    let fileName: String
    let reason: String
}

struct LibraryImportResult: Sendable {
    /// Full committed library, not just newly added tracks.
    let tracks: [LocalTrack]
    let addedCount: Int
    let duplicateCount: Int
    let failures: [LibraryImportFailure]
}

enum LocalLibraryError: LocalizedError {
    case busy, missingRoot, invalidRoot, invalidFile, emptyFile, unreadableAudio
    case unsupportedFormat(String), invalidManifest, unsupportedVersion(Int), libraryFull
    case damagedCopy

    var errorDescription: String? {
        switch self {
        case .busy: return "Another library change is still in progress."
        case .missingRoot: return "Application Support is unavailable."
        case .invalidRoot: return "The private library folder is unavailable."
        case .invalidFile: return "Select a regular audio file from Files."
        case .emptyFile: return "The selected file is empty."
        case .unreadableAudio: return "This file is not playable local audio on this device."
        case .unsupportedFormat(let ext): return ext.isEmpty ? "The file has no supported audio extension." : "Unsupported audio extension: " + ext
        case .invalidManifest: return "The library index is damaged. Your audio files have not been changed."
        case .unsupportedVersion(let n): return "This library was saved by a different version (" + String(n) + ")."
        case .libraryFull: return "The library index exceeds the supported size."
        case .damagedCopy: return "The app-private media path is obstructed. The original file has not been changed."
        }
    }
}
