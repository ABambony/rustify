import Foundation
import Darwin

/// App-private imported copies. No Spotify credentials, shared music-library
/// permission, network calls, recursive folder scans, or persistent security bookmarks.
actor LocalLibraryStore {
    private let root: URL?
    private let fm = FileManager.default
    static let manifestFilename = "library-v1.json"
    private static let maxManifestBytes = 32 * 1024 * 1024
    private static let maxEntries = 100_000
    private static let writers = LibraryWriters()

    /// With a supplied root, all managed files stay under that folder (also useful for tests).
    init(rootDirectory: URL? = nil) {
        root = rootDirectory ?? FileManager.default.urls(for: .applicationSupportDirectory, in: .userDomainMask).first?
            .appendingPathComponent("Rustify", isDirectory: true)
            .appendingPathComponent("LocalLibrary", isDirectory: true)
    }

    func load() throws -> [LocalTrack] {
        let p = try paths()
        // Other scenes may call load while AVFoundation is reading tags. Their
        // snapshot may be the previous committed one, but is never a partial index.
        let acquired = Self.writers.begin(p.root.path)
        defer { if acquired { Self.writers.end(p.root.path) } }
        let index = try readIndex(p)
        if acquired { collectAbandonedStaging(p) }
        return try snapshot(index, p)
    }

    func importFiles(_ urls: [URL]) async throws -> LibraryImportResult {
        let p = try paths()
        guard Self.writers.begin(p.root.path) else { throw LocalLibraryError.busy }
        defer { Self.writers.end(p.root.path) }
        var index = try readIndex(p)
        collectAbandonedStaging(p)
        var byDigest = Dictionary(uniqueKeysWithValues: index.records.map { ($0.sha256, $0) })
        var added = 0, duplicates = 0
        var failures: [LibraryImportFailure] = []
        var promoted: [URL] = []
        var indexChanged = false, committed = false
        defer {
            // The old manifest remains valid on cancellation or an index-write failure.
            if !committed { for url in promoted { try? fm.removeItem(at: url) } }
        }

        for url in urls {
            try Task.checkCancellation()
            do {
                guard url.isFileURL else { throw LocalLibraryError.invalidFile }
                let ext = url.pathExtension.lowercased()
                guard LocalMediaImporter.extensions.contains(ext) else {
                    throw LocalLibraryError.unsupportedFormat(String(ext.prefix(20)))
                }
                let stage = p.staging.appendingPathComponent(UUID().uuidString.lowercased() + "." + ext)
                defer { try? fm.removeItem(at: stage) }
                let copy = try LocalMediaImporter.copyPickedFile(url, to: stage)
                if let existing = byDigest[copy.digest] {
                    guard existing.bytes == copy.bytes else { throw LocalLibraryError.damagedCopy }
                    let destination = existing.url(in: p.media)
                    switch try managedFileState(destination, expectedBytes: existing.bytes) {
                    case .present:
                        duplicates += 1
                    case .missing:
                        // Re-importing a removed private copy repairs it without
                        // changing its track ID or invalidating saved queue entries.
                        try fm.moveItem(at: stage, to: destination)
                        // Repairs belong to the existing committed manifest, not
                        // the rollback list for unrelated new tracks in this batch.
                        added += 1
                    case .damaged:
                        // A verified re-import may heal a truncated regular file
                        // in-place without changing its ID. Never follow a link,
                        // replace a directory, or delete an old file first.
                        guard try isNormalFile(destination) else { throw LocalLibraryError.damagedCopy }
                        try atomicallyReplaceManagedFile(at: destination, with: stage)
                        added += 1
                    }
                    continue
                }
                guard index.records.count < Self.maxEntries else { throw LocalLibraryError.libraryFull }
                let tags = try await LocalMediaImporter.readTags(of: stage, originalName: url.lastPathComponent)
                try Task.checkCancellation()
                let item = StoredTrack(id: UUID(), ext: ext, sha256: copy.digest, bytes: copy.bytes,
                                       title: tags.title, artist: tags.artist, album: tags.album, duration: tags.duration)
                let destination = item.url(in: p.media)
                try fm.moveItem(at: stage, to: destination)
                promoted.append(destination)
                byDigest[copy.digest] = item
                index.records.append(item)
                indexChanged = true
                added += 1
            } catch is CancellationError {
                throw CancellationError()
            } catch {
                // Show the selected name, not a full File Provider or account path.
                let name = url.isFileURL ? String(url.lastPathComponent.prefix(160)) : "Non-file URL"
                let reason = (error as? LocalLibraryError)?.localizedDescription
                    ?? "Could not read or copy this file. Check Files access and available storage."
                failures.append(LibraryImportFailure(fileName: name, reason: reason))
            }
        }

        try Task.checkCancellation()
        let visible = try snapshot(index, p)
        if indexChanged { try save(index, p) }
        committed = true
        return LibraryImportResult(tracks: visible, addedCount: added, duplicateCount: duplicates, failures: failures)
    }

    /// Removes only the indexed app-private file. Never alters the original in Files.
    func remove(id: UUID) throws -> [LocalTrack] {
        let p = try paths()
        guard Self.writers.begin(p.root.path) else { throw LocalLibraryError.busy }
        defer { Self.writers.end(p.root.path) }
        var index = try readIndex(p)
        collectAbandonedStaging(p)
        guard let i = index.records.firstIndex(where: { $0.id == id }) else { return try snapshot(index, p) }
        let item = index.records.remove(at: i)
        let url = item.url(in: p.media)
        let state = try managedFileState(url, expectedBytes: item.bytes)
        // Commit first: an interrupted removal may leave an unreferenced private
        // copy, but never a committed index with an intentionally lost file.
        try save(index, p)
        if state != .missing, try isNormalFile(url) { try fm.removeItem(at: url) }
        return try snapshot(index, p)
    }

    private struct Paths {
        let root: URL, media: URL, staging: URL, manifest: URL
    }
    private struct Manifest: Codable {
        let version: Int
        var records: [StoredTrack]
        static let empty = Manifest(version: 1, records: [])
    }
    private struct StoredTrack: Codable {
        let id: UUID
        let ext: String
        let sha256: String
        let bytes: Int64
        let title: String
        let artist: String
        let album: String?
        let duration: Double?

        func url(in media: URL) -> URL {
            media.appendingPathComponent(id.uuidString.lowercased() + "." + ext)
        }
        func resolved(in media: URL) -> LocalTrack {
            LocalTrack(id: id, title: title, artist: artist, fileURL: url(in: media), album: album, duration: duration)
        }
    }
    private enum FileState { case missing, damaged, present }

    private func paths() throws -> Paths {
        guard let root, root.isFileURL else { throw LocalLibraryError.missingRoot }
        var base = root.standardizedFileURL
        let media = base.appendingPathComponent("Media", isDirectory: true)
        let staging = base.appendingPathComponent("Staging", isDirectory: true)
        for dir in [base, media, staging] {
            if !fm.fileExists(atPath: dir.path) {
                try fm.createDirectory(at: dir, withIntermediateDirectories: true,
                                       attributes: [.protectionKey: FileProtectionType.completeUntilFirstUserAuthentication])
            }
            let v = try dir.resourceValues(forKeys: [.isDirectoryKey, .isSymbolicLinkKey])
            guard v.isDirectory == true, v.isSymbolicLink != true else { throw LocalLibraryError.invalidRoot }
        }
        // These are imported copies; the user's originals stay in Files. Exclude
        // both media and index from normal backups so restoring one without the
        // other does not recreate a catalogue of unavailable tracks.
        var values = URLResourceValues()
        values.isExcludedFromBackup = true
        try? base.setResourceValues(values)
        return Paths(root: base, media: media, staging: staging, manifest: base.appendingPathComponent(Self.manifestFilename))
    }

    private func readIndex(_ p: Paths) throws -> Manifest {
        do {
            let v = try p.manifest.resourceValues(forKeys: [.isRegularFileKey, .isSymbolicLinkKey, .fileSizeKey])
            guard v.isRegularFile == true, v.isSymbolicLink != true,
                  let size = v.fileSize, size > 0, size <= Self.maxManifestBytes else {
                throw LocalLibraryError.invalidManifest
            }
            let data = try Data(contentsOf: p.manifest)
            let index: Manifest
            do { index = try JSONDecoder().decode(Manifest.self, from: data) }
            catch { throw LocalLibraryError.invalidManifest }
            guard index.version == 1 else { throw LocalLibraryError.unsupportedVersion(index.version) }
            guard index.records.count <= Self.maxEntries else { throw LocalLibraryError.libraryFull }
            var ids = Set<UUID>(), digests = Set<String>()
            for e in index.records {
                // Never trust a filename from disk. Only the validated extension
                // and UUID can become path components, even for a modified index.
                guard LocalMediaImporter.extensions.contains(e.ext), e.bytes > 0,
                      e.sha256.utf8.count == 64, e.sha256.utf8.allSatisfy({ (48...57).contains($0) || (97...102).contains($0) }),
                      !e.title.isEmpty, !e.artist.isEmpty,
                      e.duration.map({ $0.isFinite && $0 >= 0 }) ?? true,
                      ids.insert(e.id).inserted, digests.insert(e.sha256).inserted else {
                    throw LocalLibraryError.invalidManifest
                }
            }
            return index
        } catch where Self.isNotFound(error) {
            return .empty
        }
    }

    private func save(_ index: Manifest, _ p: Paths) throws {
        let encoder = JSONEncoder()
        encoder.outputFormatting = [.sortedKeys]
        let data = try encoder.encode(index)
        guard data.count <= Self.maxManifestBytes else { throw LocalLibraryError.libraryFull }
        try data.write(to: p.manifest, options: [.atomic, .completeFileProtectionUntilFirstUserAuthentication])
    }

    private func managedFileState(_ url: URL, expectedBytes: Int64) throws -> FileState {
        do {
            let v = try url.resourceValues(forKeys: [.isRegularFileKey, .isSymbolicLinkKey, .fileSizeKey])
            guard v.isRegularFile == true, v.isSymbolicLink != true,
                  let actual = v.fileSize, Int64(actual) == expectedBytes else { return .damaged }
            return .present
        } catch where Self.isNotFound(error) {
            return .missing
        }
    }

    private func snapshot(_ index: Manifest, _ p: Paths) throws -> [LocalTrack] {
        try index.records.compactMap { entry in
            let track = entry.resolved(in: p.media)
            return try managedFileState(track.fileURL, expectedBytes: entry.bytes) == .present ? track : nil
        }
    }

    /// Staging and Media are under the same private root. POSIX rename performs
    /// a same-filesystem atomic replacement without opening the destination,
    /// so even a concurrently substituted symlink is never followed.
    private func atomicallyReplaceManagedFile(at destination: URL, with staged: URL) throws {
        try staged.withUnsafeFileSystemRepresentation { source in
            try destination.withUnsafeFileSystemRepresentation { target in
                guard let source, let target else { throw LocalLibraryError.invalidFile }
                guard Darwin.rename(source, target) == 0 else {
                    let code = errno
                    throw NSError(domain: NSPOSIXErrorDomain, code: Int(code))
                }
            }
        }
    }

    private func isNormalFile(_ url: URL) throws -> Bool {
        let v = try url.resourceValues(forKeys: [.isRegularFileKey, .isSymbolicLinkKey])
        return v.isRegularFile == true && v.isSymbolicLink != true
    }

    private func collectAbandonedStaging(_ p: Paths) {
        // Only stale temporary imports have disposable names here. A missing or
        // restored index is never permission to delete anything from Media.
        let urls = (try? fm.contentsOfDirectory(at: p.staging, includingPropertiesForKeys: [.isRegularFileKey, .isSymbolicLinkKey])) ?? []
        for url in urls {
            guard LocalMediaImporter.extensions.contains(url.pathExtension),
                  let id = UUID(uuidString: url.deletingPathExtension().lastPathComponent),
                  url.lastPathComponent == id.uuidString.lowercased() + "." + url.pathExtension,
                  (try? isNormalFile(url)) == true else { continue }
            try? fm.removeItem(at: url)
        }
    }

    private static func isNotFound(_ error: Error) -> Bool {
        let e = error as NSError
        return (e.domain == NSCocoaErrorDomain && (e.code == NSFileReadNoSuchFileError || e.code == NSFileNoSuchFileError))
            || (e.domain == NSPOSIXErrorDomain && e.code == Int(POSIXErrorCode.ENOENT.rawValue))
    }
}

/// One in-flight mutation per root, including across scenes/store instances.
/// The lock only protects the set; it is never held during I/O or across await.
private final class LibraryWriters: @unchecked Sendable {
    private let lock = NSLock()
    private var roots = Set<String>()
    func begin(_ root: String) -> Bool {
        lock.lock(); defer { lock.unlock() }
        return roots.insert(root).inserted
    }
    func end(_ root: String) {
        lock.lock(); defer { lock.unlock() }
        roots.remove(root)
    }
}
