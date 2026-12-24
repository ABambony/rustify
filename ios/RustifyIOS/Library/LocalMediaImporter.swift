import Foundation
import AVFoundation
import CryptoKit

/// The only outside URL this code opens is a file the user explicitly picked.
enum LocalMediaImporter {
    static let extensions: Set<String> = ["mp3", "m4a", "aac", "wav", "wave", "aif", "aiff", "aifc", "caf", "flac"]

    struct Copy {
        let digest: String
        let bytes: Int64
    }
    struct Tags {
        let title: String
        let artist: String
        let album: String?
        let duration: Double?
    }

    /// Coordinate with the selected Files provider, hold security scope only while
    /// reading, and never read the entire recording into memory.
    static func copyPickedFile(_ source: URL, to destination: URL) throws -> Copy {
        guard source.isFileURL, source.host == nil || source.host == "" || source.host == "localhost" else {
            throw LocalLibraryError.invalidFile
        }
        let scoped = source.startAccessingSecurityScopedResource()
        defer { if scoped { source.stopAccessingSecurityScopedResource() } }
        var coordinationError: NSError?
        var result: Result<Copy, Error>?
        NSFileCoordinator(filePresenter: nil).coordinate(readingItemAt: source, options: .withoutChanges, error: &coordinationError) { coordinatedURL in
            result = Result { try copyData(coordinatedURL, to: destination) }
        }
        if let error = coordinationError { throw error }
        guard let result else { throw LocalLibraryError.invalidFile }
        return try result.get()
    }

    private static func copyData(_ source: URL, to destination: URL) throws -> Copy {
        let values = try source.resourceValues(forKeys: [.isRegularFileKey, .isSymbolicLinkKey])
        guard values.isRegularFile == true, values.isSymbolicLink != true else { throw LocalLibraryError.invalidFile }
        let input = try FileHandle(forReadingFrom: source)
        defer { try? input.close() }
        // The store supplied a fresh staging path in its own sandbox.
        try Data().write(to: destination, options: [.withoutOverwriting, .completeFileProtectionUntilFirstUserAuthentication])
        let output = try FileHandle(forWritingTo: destination)
        var closed = false
        defer { if !closed { try? output.close() } }
        var hash = SHA256()
        var count: Int64 = 0
        while true {
            try Task.checkCancellation()
            guard let data = try input.read(upToCount: 256 * 1024), !data.isEmpty else { break }
            try output.write(contentsOf: data)
            hash.update(data: data)
            count += Int64(data.count)
        }
        try output.close()
        closed = true
        guard count > 0 else { throw LocalLibraryError.emptyFile }
        return Copy(digest: hash.finalize().map { String(format: "%02x", $0) }.joined(), bytes: count)
    }

    static func readTags(of audioURL: URL, originalName: String) async throws -> Tags {
        // Probe the managed private copy, never the provider URL. AVAudioFile
        // opens local decodable containers, not web streams/DRM playlists.
        let duration = try localDuration(audioURL)
        try Task.checkCancellation()
        let asset = AVURLAsset(url: audioURL)
        let protected = try await asset.load(.hasProtectedContent)
        guard !protected else { throw LocalLibraryError.unreadableAudio }
        let metadata = (try? await asset.load(.commonMetadata)) ?? []
        let (fallbackArtist, fallbackTitle) = parseStem((originalName as NSString).deletingPathExtension)
        let title = await text(.commonIdentifierTitle, in: metadata)
        let artist = await text(.commonIdentifierArtist, in: metadata)
        let album = await text(.commonIdentifierAlbumName, in: metadata)
        try Task.checkCancellation()
        return Tags(title: title ?? fallbackTitle, artist: artist ?? fallbackArtist, album: album, duration: duration)
    }

    private static func localDuration(_ url: URL) throws -> Double? {
        let audio: AVAudioFile
        do { audio = try AVAudioFile(forReading: url) }
        catch { throw LocalLibraryError.unreadableAudio }
        let rate = audio.processingFormat.sampleRate
        guard rate.isFinite, rate > 0, audio.length > 0 else { throw LocalLibraryError.unreadableAudio }
        let seconds = Double(audio.length) / rate
        guard seconds.isFinite, seconds > 0 else { throw LocalLibraryError.unreadableAudio }
        return seconds
    }

    private static func text(_ identifier: AVMetadataIdentifier, in metadata: [AVMetadataItem]) async -> String? {
        let matches = AVMetadataItem.metadataItems(from: metadata, filteredByIdentifier: identifier)
        for item in matches.prefix(4) {
            if let value = try? await item.load(.stringValue), let clean = cleanText(value) { return clean }
        }
        return nil
    }

    private static func cleanText(_ s: String) -> String? {
        let stripped = String(s.prefix(2048)).components(separatedBy: .controlCharacters).joined(separator: " ").trimmingCharacters(in: .whitespacesAndNewlines)
        return stripped.isEmpty ? nil : String(stripped.prefix(512))
    }

    /// Matches desktop Rustify's fallback: "Artist - Title", else "Local Files".
    static func parseStem(_ stem: String) -> (artist: String, title: String) {
        if let sep = stem.range(of: " - "),
           let artist = cleanText(String(stem[..<sep.lowerBound])),
           let title = cleanText(String(stem[sep.upperBound...])) {
            return (artist, title)
        }
        return ("Local Files", cleanText(stem) ?? "Untitled")
    }
}
