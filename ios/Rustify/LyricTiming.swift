// Pure timing and synchronization logic shared by the native lyrics view and offline tests.
import Foundation

struct PreparedLyricSegment: Equatable {
    let text: String
    let startMs: UInt64?
    let endMs: UInt64?
    let wordStartMs: UInt64?
    let letterCount: Int

    init(_ text: String, startMs: UInt64? = nil, endMs: UInt64? = nil, wordStartMs: UInt64? = nil) {
        self.text = text; self.startMs = startMs; self.endMs = endMs
        self.wordStartMs = wordStartMs ?? startMs
        letterCount = text.filter { $0.isLetter || $0.isNumber }.count
    }

    var held: Bool {
        guard let startMs, let endMs, endMs > startMs, letterCount >= 3 else { return false }
        let length = endMs - startMs
        return length >= 750 && Double(length) >= 90 * Double(letterCount)
    }

    func progress(at position: UInt64, wholeWord: Bool) -> Double {
        guard let start = wholeWord ? wordStartMs : startMs, position >= start else { return 0 }
        let length: UInt64 = wholeWord ? 140 : max(1, (endMs ?? start) > start ? (endMs ?? start) - start : 1)
        return min(1, Double(position - start) / Double(length))
    }

    func stillSettling(at position: UInt64) -> Bool {
        guard held, let endMs, position >= endMs else { return false }
        return position - endMs < 700
    }
}

struct PreparedRubyChunk: Equatable {
    let words: String
    let reading: String?
    let segments: [PreparedLyricSegment]

    init(words: String, reading: String?, segments: [PreparedLyricSegment]) {
        self.words = words; self.reading = reading; self.segments = segments
    }

    static func == (a: Self, b: Self) -> Bool {
        a.words == b.words && a.reading == b.reading && a.segments == b.segments
    }
}

struct PreparedLyricLine: Equatable {
    let index: Int
    let startMs: UInt64
    let words: String
    let roman: String
    let segments: [PreparedLyricSegment]
    let chunks: [PreparedRubyChunk]
    let estimated: Bool
    let hasTiming: Bool

    static func == (a: Self, b: Self) -> Bool {
        a.index == b.index && a.startMs == b.startMs && a.words == b.words &&
        a.roman == b.roman && a.segments == b.segments && a.chunks == b.chunks &&
        a.estimated == b.estimated && a.hasTiming == b.hasTiming
    }

    init(index: Int, source: LyricsData.Line, intervalEnd: UInt64?, timed: Bool) {
        self.index = index; startMs = source.startMs; words = source.words; roman = source.roman
        let bytes = Array(source.words.utf8)
        let characters = Array(source.words)
        var offsets = [0]
        offsets.reserveCapacity(characters.count + 1)
        for c in characters { offsets.append(offsets[offsets.count - 1] + String(c).utf8.count) }
        let boundaries = Set(offsets)
        let indexAt = Dictionary(uniqueKeysWithValues: offsets.enumerated().map { ($0.element, $0.offset) })
        func slice(_ a: Int, _ b: Int) -> String { String(decoding: bytes[a..<b], as: UTF8.self) }
        func add(_ a: UInt64, _ b: UInt64) -> UInt64 {
            let (sum, overflow) = a.addingReportingOverflow(b)
            return overflow ? .max : sum
        }
        // This is the Windows client's line-duration policy (sung.rs), adapted
        // to extended graphemes rather than UTF-8 bytes or individual scalars.
        // It is always an estimate for line-only sources such as legacy LRC.
        func dense(_ c: Character) -> Bool {
            guard c.isLetter || c.isNumber, let scalar = c.unicodeScalars.first else { return false }
            let v = scalar.value
            return (0x2e80...0x9fff).contains(v) || (0xf900...0xfaff).contains(v) ||
                   (0xff66...0xff9f).contains(v) || v >= 0x20000
        }
        var checked: [LyricsData.Line.Syllable] = []
        if timed {
            for cue in source.syllables.sorted(by: { ($0.start, $0.startMs) < ($1.start, $1.startMs) }) {
                guard cue.start < bytes.count, boundaries.contains(cue.start), cue.startMs >= source.startMs,
                      checked.last.map({ cue.start > $0.start && cue.startMs >= $0.startMs }) ?? true else { continue }
                checked.append(cue)
            }
        }
        var built: [PreparedLyricSegment] = []
        var cursor = 0
        var inferred = false
        if !checked.isEmpty {
            // Dropping a malformed cue can change the text covered by another cue.
            // Keep the valid timestamps, but do not present the resulting line as exact.
            inferred = checked.count != source.syllables.count
            let spaced = characters.contains(where: \.isWhitespace)
            var wordStart: UInt64 = checked[0].startMs
            for (i, part) in checked.enumerated() {
                let end = i + 1 < checked.count ? checked[i + 1].start : bytes.count
                guard let ci = indexAt[part.start], end > part.start else { continue }
                if part.start > cursor { built.append(.init(slice(cursor, part.start))) }
                if !spaced || ci == 0 || characters[ci - 1].isWhitespace { wordStart = part.startMs }
                let string = slice(part.start, end)
                let letterCount = string.filter { $0.isLetter || $0.isNumber }.count
                let bound = i + 1 < checked.count ? checked[i + 1].startMs : intervalEnd
                let guess = add(part.startMs, 500 + UInt64(min(10_000, letterCount)) * 350)
                let suppliedEnd = part.endMs.flatMap { $0 > part.startMs ? $0 : nil }
                let expected = suppliedEnd ?? (i + 1 < checked.count ? (bound ?? guess) : guess)
                // Respect an explicit cue end even when its next lyric line overlaps.
                let lineLimit = source.endMs.flatMap { $0 > part.startMs ? $0 : nil }
                let limit = i + 1 < checked.count ? bound : (lineLimit ?? (suppliedEnd == nil ? bound : nil))
                let stop = max(add(part.startMs, 1), min(expected, limit ?? expected))
                // An absent/invalid end or a repaired conflicting interval is not
                // an exact provider cue, even if another timestamp bounds it.
                if suppliedEnd != stop { inferred = true }
                built.append(.init(string, startMs: part.startMs, endMs: stop, wordStartMs: wordStart))
                cursor = end
            }
        } else if timed, let end = intervalEnd, end > source.startMs, !characters.isEmpty {
            let sung = min(5400, UInt64(Double(end - source.startMs) * 0.9))
            var wordStarts: [Int] = []
            for (i, c) in characters.enumerated() where !c.isWhitespace {
                let previous = i > 0 ? characters[i - 1] : " "
                if i == 0 || previous.isWhitespace || dense(c) || (dense(previous) && (c.isLetter || c.isNumber)) {
                    wordStarts.append(i)
                }
            }
            for (i, first) in wordStarts.enumerated() {
                let next = i + 1 < wordStarts.count ? wordStarts[i + 1] : characters.count
                var last = next
                while last > first && characters[last - 1].isWhitespace { last -= 1 }
                let a = offsets[first], b = offsets[last]
                if a > cursor { built.append(.init(slice(cursor, a))) }
                let from = add(source.startMs, UInt64(Double(sung) * Double(first) / Double(characters.count)))
                let until = add(source.startMs, UInt64(Double(sung) * Double(next) / Double(characters.count)))
                if b > a {
                    built.append(.init(slice(a, b), startMs: from, endMs: max(add(from, 1), until)))
                    inferred = true
                }
                cursor = b
            }
        }
        if cursor < bytes.count { built.append(.init(slice(cursor, bytes.count))) }
        segments = built
        estimated = inferred
        hasTiming = built.contains { $0.startMs != nil }

        // A ruby pronunciation can span more than one timed cue. Preserve the
        // actual cue intervals by slicing the segments on grapheme boundaries.
        func portions(_ start: Int, _ end: Int) -> [PreparedLyricSegment] {
            var result: [PreparedLyricSegment] = []
            var at = 0
            for segment in built {
                let next = at + segment.text.utf8.count
                defer { at = next }
                let low = max(at, start), high = min(next, end)
                guard low < high else { continue }
                let text = slice(low, high)
                guard let a = segment.startMs, let b = segment.endMs, b > a else {
                    result.append(.init(text)); continue
                }
                let total = max(1, segment.text.count)
                let before = slice(at, low).count, after = before + text.count
                let from = add(a, UInt64(Double(b - a) * Double(before) / Double(total)))
                let until = add(a, UInt64(Double(b - a) * Double(after) / Double(total)))
                result.append(.init(text, startMs: from, endMs: max(add(from, 1), until), wordStartMs: segment.wordStartMs))
            }
            return result
        }
        var readings: [PreparedRubyChunk] = []
        cursor = 0
        func chunk(_ a: Int, _ b: Int, _ reading: String?) -> PreparedRubyChunk {
            .init(words: slice(a, b), reading: reading, segments: portions(a, b))
        }
        for ruby in source.ruby.sorted(by: { $0.start < $1.start }) {
            guard ruby.start >= cursor, ruby.end > ruby.start,
                  boundaries.contains(ruby.start), boundaries.contains(ruby.end) else { continue }
            if ruby.start > cursor { readings.append(chunk(cursor, ruby.start, nil)) }
            readings.append(chunk(ruby.start, ruby.end, ruby.text))
            cursor = ruby.end
        }
        if cursor < bytes.count && !readings.isEmpty { readings.append(chunk(cursor, bytes.count, nil)) }
        chunks = readings
    }
}

struct PreparedLyricsDocument {
    let id = UUID()
    let lines: [PreparedLyricLine]
    let starts: [(time: UInt64, line: Int)]
    let primaryByLine: [Int: Int]
    let timed: Bool
    let rtl: Bool
    let provider: String?
    let hasFurigana: Bool
    let hasRomanization: Bool
    let hasEstimatedTiming: Bool

    init(_ source: LyricsData, duration: UInt64) {
        let mode = source.syncType?.uppercased()
        let hasTime = mode != "UNSYNCED" && (mode == "LINE_SYNCED" || mode == "SYLLABLE_SYNCED" ||
            source.lines.contains { $0.startMs > 0 || !$0.syllables.isEmpty || ($0.endMs ?? 0) > 0 })
        timed = hasTime
        let distinct = Array(Set(source.lines.map(\.startMs))).sorted()
        let nextTime = Dictionary(uniqueKeysWithValues: zip(distinct, distinct.dropFirst()).map { ($0.0, $0.1) })
        lines = source.lines.enumerated().map { i, row in
            let next = row.endMs.flatMap { $0 > row.startMs ? $0 : nil } ??
                nextTime[row.startMs] ?? (duration > row.startMs ? duration : nil)
            return PreparedLyricLine(index: i, source: row, intervalEnd: next, timed: hasTime)
        }
        hasEstimatedTiming = lines.contains { $0.estimated }
        rtl = source.isRTL; provider = source.provider
        hasFurigana = source.hasFurigana; hasRomanization = source.hasRomanization
        var table: [(time: UInt64, line: Int)] = []
        var owners: [Int: Int] = [:]
        var groupEnd: UInt64 = 0
        for line in lines.sorted(by: { ($0.startMs, $0.index) < ($1.startMs, $1.index) }) {
            let raw = source.lines[line.index]
            let explicitEnd = max(raw.endMs ?? 0, raw.syllables.compactMap(\.endMs).max() ?? 0)
            if let group = table.last, group.time == line.startMs ||
                (groupEnd >= line.startMs && groupEnd - line.startMs >= 120) {
                owners[line.index] = group.line
                groupEnd = max(groupEnd, explicitEnd)
            } else {
                table.append((line.startMs, line.index))
                owners[line.index] = line.index
                groupEnd = explicitEnd
            }
        }
        starts = table
        primaryByLine = owners
    }

    func contains(_ line: Int, primary: Int) -> Bool {
        primary >= 0 && primaryByLine[line] == primary
    }

    func adjacent(_ old: Int, _ new: Int) -> Bool {
        guard let a = starts.firstIndex(where: { $0.line == old }),
              let b = starts.firstIndex(where: { $0.line == new }) else { return false }
        return b == a + 1
    }

    func cursor(at position: UInt64) -> (line: Int, next: UInt64?) {
        guard timed else { return (-1, nil) }
        var low = 0, high = starts.count
        while low < high {
            let mid = low + (high - low) / 2
            if starts[mid].time <= position { low = mid + 1 } else { high = mid }
        }
        return (low > 0 ? starts[low - 1].line : -1, low < starts.count ? starts[low].time : nil)
    }
}

func lyricPosition(_ position: UInt64, offset: Int) -> UInt64 {
    let adjustment = max(-5000, min(5000, offset))
    if adjustment < 0 {
        let amount = UInt64(-adjustment)
        return position > amount ? position - amount : 0
    }
    let (sum, overflow) = position.addingReportingOverflow(UInt64(adjustment))
    return overflow ? .max : sum
}
