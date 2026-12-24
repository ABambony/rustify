import Foundation

// Reads only an explicitly selected local file. Nothing is scanned or fetched.
struct LocalLyricLine: Identifiable, Equatable, Sendable {
    let id: Int
    let time: Double?
    let text: String
}

struct LocalLyricsDocument: Equatable, Sendable {
    let lines: [LocalLyricLine]
    let timed: Bool
    static let byteLimit = 256 * 1024
    private static let lineLimit = 4096

    enum Problem: Error, LocalizedError {
        case invalidType, tooLarge, unsupportedEncoding, empty
        var errorDescription: String? {
            switch self {
            case .invalidType: return L("Choose an LRC or plain-text lyrics file.")
            case .tooLarge: return L("Lyrics must fit within 256 KB, 4,096 lines and 8 KB per line.")
            case .unsupportedEncoding: return L("Use a UTF-8 or UTF-16 text file.")
            case .empty: return L("This file contains no lyrics.")
            }
        }
    }

    static func parse(_ data: Data, isLRC: Bool) throws -> LocalLyricsDocument {
        guard data.count <= byteLimit else { throw Problem.tooLarge }
        let bom16 = data.starts(with: [0xff, 0xfe]) || data.starts(with: [0xfe, 0xff])
        guard let source = String(data: data, encoding: bom16 ? .utf16 : .utf8),
              !source.utf8.contains(0) else { throw Problem.unsupportedEncoding }
        let raw = source.trimmingCharacters(in: CharacterSet(charactersIn: "\u{feff}"))
            .split(omittingEmptySubsequences: false, whereSeparator: \.isNewline)
        guard raw.count <= lineLimit, raw.allSatisfy({ $0.utf8.count <= 8192 }) else { throw Problem.tooLarge }

        var timed: [(Double, Int, String)] = []
        var plain: [String] = []
        var offset = 0.0
        for item in raw {
            var line = item.trimmingCharacters(in: .whitespacesAndNewlines)
            guard !line.isEmpty else { continue }
            if !isLRC { plain.append(line); continue }
            if line.lowercased().hasPrefix("[offset:"), line.last == "]" {
                if let ms = Int(line.dropFirst(8).dropLast().trimmingCharacters(in: .whitespaces)) {
                    offset = Double(ms) / 1000
                }
                continue
            }
            var stamps: [Double] = []
            while line.first == "[", let end = line.firstIndex(of: "]"),
                  let stamp = parseTimestamp(line[line.index(after: line.startIndex)..<end]) {
                stamps.append(stamp)
                line = String(line[line.index(after: end)...]).trimmingCharacters(in: .whitespaces)
            }
            if stamps.isEmpty {
                // Ignore ordinary LRC tags, not legitimate text like "[Chorus]".
                if line.first == "[", line.last == "]", line.contains(":") { continue }
                plain.append(line)
            } else if !line.isEmpty {
                guard stamps.count <= lineLimit - timed.count else { throw Problem.tooLarge }
                for stamp in stamps { timed.append((stamp, timed.count, line)) }
            }
        }
        if !timed.isEmpty {
            let sorted = timed.sorted { $0.0 == $1.0 ? $0.1 < $1.1 : $0.0 < $1.0 }
            return Self(lines: sorted.enumerated().map {
                LocalLyricLine(id: $0.offset, time: max(0, $0.element.0 - offset), text: $0.element.2)
            }, timed: true)
        }
        guard !plain.isEmpty else { throw Problem.empty }
        return Self(lines: plain.enumerated().map { LocalLyricLine(id: $0.offset, time: nil, text: $0.element) },
                    timed: false)
    }

    private static func parseTimestamp(_ tag: Substring) -> Double? {
        let pieces = tag.split(separator: ":", omittingEmptySubsequences: false)
        guard pieces.count == 2,
              !pieces[0].isEmpty, pieces[0].utf8.allSatisfy({ (48...57).contains($0) }),
              let m = Int(pieces[0]), m <= 100_000 else { return nil }
        let seconds = pieces[1].split(separator: ".", omittingEmptySubsequences: false)
        guard (1...2).contains(seconds.count), seconds[0].count == 2,
              (seconds.count == 1 || (1...3).contains(seconds[1].count)),
              seconds.allSatisfy({ $0.utf8.allSatisfy { (48...57).contains($0) } }),
              let sec = Double(pieces[1]), sec < 60 else { return nil }
        return Double(m) * 60 + sec
    }

    /// Binary search, returning nil before the first timestamp. Same-time translations
    /// are highlighted together; the first row in the time group is the scroll anchor.
    func activeIndex(at time: Double) -> Int? {
        guard timed, time.isFinite, time >= 0 else { return nil }
        var lo = 0, hi = lines.count
        while lo < hi {
            let mid = lo + (hi - lo) / 2
            if let stamp = lines[mid].time, stamp <= time { lo = mid + 1 } else { hi = mid }
        }
        guard lo > 0 else { return nil }
        let stamp = lines[lo - 1].time
        hi = lo - 1; lo = 0
        while lo < hi {
            let mid = lo + (hi - lo) / 2
            if (lines[mid].time ?? 0) < (stamp ?? 0) { lo = mid + 1 } else { hi = mid }
        }
        return lo
    }
}
