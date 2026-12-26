import Foundation

// Choose only actual artwork variants returned by the catalog. A resolution
// preference never rewrites URLs or invents higher-quality source images.
enum NativeArtworkQuality: String, CaseIterable {
    case low, automatic, highest

    fileprivate func select(_ sources: [(String, Int?)], targetPixels: CGFloat) -> URL? {
        let valid = sources.compactMap { source -> (URL, Int?)? in
            guard !source.0.isEmpty, let url = URL(string: source.0), url.scheme != nil else { return nil }
            return (url, source.1.flatMap { $0 > 0 ? $0 : nil })
        }
        let sized = valid.compactMap { url, width in width.map { (url, $0) } }
            .sorted { $0.1 < $1.1 }
        guard let lowest = sized.first, let highest = sized.last else { return valid.first?.0 }
        switch self {
        case .low: return lowest.0
        case .highest: return highest.0
        case .automatic:
            let target = targetPixels.isFinite ? max(1, targetPixels) : CGFloat(highest.1)
            return sized.first(where: { CGFloat($0.1) >= target })?.0 ?? highest.0
        }
    }
}

struct ImageSource: Codable {
    let url: String
    let width: Int?
}

struct ImageSet: Codable {
    let sources: [ImageSource]

    var url: URL? { preferredURL(quality: .highest, targetPixels: 0) }

    func preferredURL(quality: NativeArtworkQuality, targetPixels: CGFloat) -> URL? {
        quality.select(sources.map { ($0.url, $0.width) }, targetPixels: targetPixels)
    }
}

struct Track: Codable, Identifiable {
    struct Artist: Codable {
        let uri: String
        let name: String
    }

    struct Album: Codable {
        let uri: String
        let name: String
    }

    struct Artwork: Codable {
        struct Source: Codable {
            let url: String
            let width: Int?
            let height: Int?
        }
        let sources: [Source]

        func preferredURL(quality: NativeArtworkQuality, targetPixels: CGFloat) -> URL? {
            quality.select(sources.map { ($0.url, $0.width ?? $0.height) }, targetPixels: targetPixels)
        }
    }

    let uri: String
    let title: String
    let artists: [Artist]
    let artistNames: String
    let album: Album?
    let durationMs: UInt64
    let art: Artwork
    let color: UInt32?
    let playable: Bool
    let explicit: Bool
    let trackNumber: UInt32
    let discNumber: UInt32
    let playcount: UInt64?
    let addedAt: String

    var id: String { uri }
    var artworkURL: URL? { preferredArtworkURL(quality: .highest, targetPixels: 0) }

    func preferredArtworkURL(quality: NativeArtworkQuality, targetPixels: CGFloat) -> URL? {
        art.preferredURL(quality: quality, targetPixels: targetPixels)
    }

    enum CodingKeys: String, CodingKey {
        case uri, title, artists, album, art, color, playable, explicit, playcount
        case artistNames = "artist_names"
        case durationMs = "duration_ms"
        case trackNumber = "track_number"
        case discNumber = "disc_number"
        case addedAt = "added_at"
    }
}

struct Card: Decodable, Identifiable {
    let uri: String
    let kind: String
    let title: String
    let subtitle: String
    let art: ImageSet
    let round: Bool
    let track: Track?
    var color: UInt32? = nil
    var id: String { uri }
}

struct HomeData: Decodable {
    struct Chip: Decodable, Identifiable {
        let id: String
        let label: String
    }
    struct Section: Decodable, Identifiable {
        let title: String
        let subtitle: String
        let cards: [Card]
        var uri: String? = nil
        var recent: Bool? = nil
        var total: Int? = nil
        var cut: Bool? = nil
        var id: String { uri.flatMap { $0.isEmpty ? nil : $0 } ?? title + "|" + (cards.first?.uri ?? "") }
        var hasMore: Bool { !(uri ?? "").isEmpty && ((total ?? 0) > cards.count || cut == true) }
    }
    let greeting: String
    let chips: [Chip]
    let sections: [Section]
}

struct SearchData: Decodable {
    let query: String
    var top: Card? = nil
    var tracks: [Track]
    var albums: [Card]
    var artists: [Card]
    var playlists: [Card]
    var profiles: [Card]
    var podcasts: [Card]
    var audiobooks: [Card]
    var episodes: [Card]
    var authors: [Card]
    var next: [String: UInt64]

    mutating func append(_ page: SearchData, group: String) {
        next[group] = page.next[group]
        switch group {
        case "tracks": tracks = uniqueItems(tracks, page.tracks)
        case "albums": albums = uniqueItems(albums, page.albums)
        case "artists": artists = uniqueItems(artists, page.artists)
        case "playlists": playlists = uniqueItems(playlists, page.playlists)
        case "profiles": profiles = uniqueItems(profiles, page.profiles)
        case "podcasts": podcasts = uniqueItems(podcasts, page.podcasts)
        case "audiobooks": audiobooks = uniqueItems(audiobooks, page.audiobooks)
        case "episodes": episodes = uniqueItems(episodes, page.episodes)
        case "authors": authors = uniqueItems(authors, page.authors)
        default: break
        }
    }
}

private func uniqueItems<T: Identifiable>(_ original: [T], _ added: [T]) -> [T] where T.ID == String {
    var seen = Set(original.map(\.id))
    return original + added.filter { seen.insert($0.id).inserted }
}

struct ProfileData: Decodable {
    let uri: String
    let username: String
    let name: String
    let image: ImageSet
    let followers: UInt64
    let following: UInt64
    let isFollowing: Bool
    let isCurrentUser: Bool
    let isVerified: Bool
    let allowFollows: Bool
    let showFollows: Bool
    let editNameDisabled: Bool
    let bio: String
    let location: String
    let pronouns: String
    let playlists: [Card]
    var totalPublicPlaylists: UInt64? = nil
    var canShowFollows: Bool { isCurrentUser || showFollows }
    let followersList: [Card]
    let followingList: [Card]
    let recentArtists: [Card]
    let topArtists: [Card]

    enum CodingKeys: String, CodingKey {
        case uri, username, name, image, followers, following, bio, location, pronouns, playlists
        case totalPublicPlaylists = "total_public_playlists"
        case isFollowing = "is_following"
        case isCurrentUser = "is_current_user"
        case isVerified = "is_verified"
        case allowFollows = "allow_follows"
        case showFollows = "show_follows"
        case editNameDisabled = "edit_name_disabled"
        case followersList = "followers_list"
        case followingList = "following_list"
        case recentArtists = "recent_artists"
        case topArtists = "top_artists"
    }
}

// A response may only reveal the profile for which the active viewer requested it.
// Starting a refresh removes the old snapshot before awaiting the provider.
struct ScopedProfileSnapshot {
    struct Scope: Equatable {
        let viewer: String
        let uri: String
    }
    private var scope: Scope?
    private var outstanding: UUID?
    private var content: ProfileData?
    private var message: String?

    mutating func begin(_ next: Scope?) -> UUID? {
        scope = next
        outstanding = next == nil ? nil : UUID()
        content = nil
        message = nil
        return outstanding
    }

    mutating func succeed(_ profile: ProfileData, request: UUID) {
        guard request == outstanding else { return }
        outstanding = nil
        content = profile
    }

    mutating func fail(_ reason: String, request: UUID) {
        guard request == outstanding else { return }
        outstanding = nil
        content = nil
        message = reason
    }

    func profile(for current: Scope?) -> ProfileData? {
        guard let current, current == scope else { return nil }
        return content
    }

    func error(for current: Scope?) -> String? {
        guard let current, current == scope else { return nil }
        return message
    }
}

struct CreditsData: Decodable {
    struct Person: Decodable {
        let name: String
        let role: String
        let uri: String?
    }
    struct Group: Decodable, Identifiable {
        let name: String
        let people: [Person]
        var id: String { name }
    }
    let groups: [Group]
    let sources: [String]
}

struct BrowseData: Decodable { let cards: [Card] }

struct GenreData: Decodable {
    struct Shelf: Decodable, Identifiable {
        let title: String
        let cards: [Card]
        let uri: String?
        let tiles: [Card]?
        let whole: Bool?
        let related: Bool?
        let total: Int?
        let cut: Bool?
        var id: String { uri.flatMap { $0.isEmpty ? nil : $0 } ?? title + "|" + (cards.first?.uri ?? tiles?.first?.uri ?? "") }
    }
    let title: String
    let subtitle: String?
    let about: String?
    let cut: Bool?
    let shelves: [Shelf]
    let more: [Card]
}

struct LibraryData: Decodable {
    struct Item: Decodable, Identifiable {
        let uri: String
        let routeURI: String?
        let title: String
        let subtitle: String
        let kind: String
        let art: ImageSet
        let pinned: Bool
        let count: UInt64?
        let addedAt: String?
        let playedAt: String?
        let year: UInt32?
        let description: String
        var id: String { uri }
        var owner: String { subtitle }

        enum CodingKeys: String, CodingKey {
            case uri, title, subtitle, kind, art, pinned, count, year, description, owner
            case routeURI = "route_uri", addedAt = "added_at", playedAt = "played_at"
        }
        init(from decoder: Decoder) throws {
            let c = try decoder.container(keyedBy: CodingKeys.self)
            uri = try c.decode(String.self, forKey: .uri)
            routeURI = try c.decodeIfPresent(String.self, forKey: .routeURI)
            title = try c.decode(String.self, forKey: .title)
            art = try c.decode(ImageSet.self, forKey: .art)
            subtitle = try c.decodeIfPresent(String.self, forKey: .subtitle) ?? c.decodeIfPresent(String.self, forKey: .owner) ?? ""
            kind = try c.decodeIfPresent(String.self, forKey: .kind) ?? (uri.hasPrefix("spotify:album:") ? "album" : uri == "spotify:collection:tracks" ? "liked_songs" : "playlist")
            pinned = try c.decodeIfPresent(Bool.self, forKey: .pinned) ?? false
            count = try c.decodeIfPresent(UInt64.self, forKey: .count)
            addedAt = try c.decodeIfPresent(String.self, forKey: .addedAt)
            playedAt = try c.decodeIfPresent(String.self, forKey: .playedAt)
            year = try c.decodeIfPresent(UInt32.self, forKey: .year)
            description = try c.decodeIfPresent(String.self, forKey: .description) ?? ""
        }
    }
    typealias Playlist = Item
    var items: [Item]
    var nextOffset: UInt64?
    var totalCount: UInt64?
    var legacy: Bool
    var playlists: [Item] { items.filter { $0.kind == "playlist" } }
    enum CodingKeys: String, CodingKey {
        case items, playlists
        case nextOffset = "next_offset", totalCount = "total_count"
    }
    init(from decoder: Decoder) throws {
        let c = try decoder.container(keyedBy: CodingKeys.self)
        legacy = !c.contains(.items)
        items = try c.decodeIfPresent([Item].self, forKey: .items) ?? c.decode([Item].self, forKey: .playlists)
        nextOffset = try c.decodeIfPresent(UInt64.self, forKey: .nextOffset)
        totalCount = try c.decodeIfPresent(UInt64.self, forKey: .totalCount)
    }
    mutating func append(_ page: LibraryData) {
        items = uniqueItems(items, page.items)
        nextOffset = page.nextOffset
        totalCount = page.totalCount ?? totalCount
    }
}

struct LikedMoods: Decodable {
    struct Mood: Decodable, Identifiable {
        let title: String
        let query: String
        let uris: [String]
        var id: String { query }
    }
    let moods: [Mood]
}

struct EpisodeMetadata: Decodable, Identifiable {
    let uri: String
    let title: String
    let showUri: String
    let description: String
    let releaseDate: String
    let playedMs: UInt64
    let finished: Bool
    let durationMs: UInt64
    let transcriptAvailable: Bool
    let track: Track
    var id: String { uri }
    enum CodingKeys: String, CodingKey {
        case uri, title, description, finished, track
        case showUri = "show_uri", releaseDate = "release_date", playedMs = "played_ms"
        case durationMs = "duration_ms", transcriptAvailable = "transcript_available"
    }
}

struct DetailPage: Decodable {
    struct Rating: Decodable { let value: Double; let count: UInt64 }
    struct Topic: Decodable, Identifiable { let title: String; let uri: String; var id: String { uri } }
    let uri: String
    let title: String
    let subtitle: String
    let ownerId: String?
    let description: String?
    let art: ImageSet
    let tracks: [Track]
    let albums: [Card]?
    let singles: [Card]?
    let nextOffset: UInt64?
    var uids: [String]? = nil
    var totalTracks: UInt64? = nil
    var totalMs: UInt64? = nil
    var madeFor: String? = nil
    var isPublic: Bool? = nil
    var popular: [Card]? = nil
    var featuring: [Card]? = nil
    var related: [Card]? = nil
    var appearsOn: [Card]? = nil
    var episodes: [EpisodeMetadata]? = nil
    var rating: Rating? = nil
    var topics: [Topic]? = nil
    var trailer: EpisodeMetadata? = nil
    var offline: Bool? = nil
    var virtualKind: String? = nil

    // The bridge's total_ms is the sum of received tracks, not necessarily
    // the complete collection. Only an independently confirmed count qualifies.
    var completeDurationMs: UInt64? {
        guard !tracks.isEmpty, nextOffset == nil,
              totalTracks.map({ $0 == UInt64(tracks.count) }) ?? false,
              tracks.allSatisfy({ $0.durationMs > 0 }) else { return nil }
        var sum: UInt64 = 0
        for track in tracks {
            let (next, overflow) = sum.addingReportingOverflow(track.durationMs)
            guard !overflow else { return nil }
            sum = next
        }
        return sum
    }

    func rowUID(at index: Int) -> String? {
        guard let uids, uids.count == tracks.count, uids.indices.contains(index),
              !uids[index].isEmpty, uids.filter({ $0 == uids[index] }).count == 1 else { return nil }
        return uids[index]
    }
    enum CodingKeys: String, CodingKey {
        case uri, title, subtitle, description, art, tracks, albums, singles, uids, popular, featuring, related, episodes, rating, topics, trailer, offline
        case ownerId = "owner_id", nextOffset = "next_offset", totalTracks = "total_tracks", totalMs = "total_ms", virtualKind = "virtual_kind"
        case madeFor = "made_for", isPublic = "public", appearsOn = "appears_on"
    }
}

struct OfflineData: Decodable {
    struct SavedItem: Decodable, Identifiable {
        let uri: String
        let title: String
        var id: String { uri }
    }
    struct Active: Decodable {
        let uri: String
        let title: String
        let done: Int
        let total: Int
    }
    var available: Bool? = nil
    var unavailableReason: String? = nil
    let active: Active?
    let lastError: String?
    let playlists: [SavedItem]
    let tracks: [Track]

    enum CodingKeys: String, CodingKey {
        case active, playlists, tracks, available
        case unavailableReason = "unavailable_reason"
        case lastError = "last_error"
    }
}

struct ConnectDevices: Decodable {
    struct Device: Decodable {
        let id: String?
        let name: String
        let type: String
        let isActive: Bool
        let isRestricted: Bool
        var isLocal: Bool? = nil
        var supportsVolume: Bool? = nil
        var canTransfer: Bool? = nil

        enum CodingKeys: String, CodingKey {
            case id, name, type
            case isActive = "is_active"
            case isRestricted = "is_restricted"
            case isLocal = "is_local"
            case supportsVolume = "supports_volume"
            case canTransfer = "can_transfer"
        }
    }
    let devices: [Device]
}

struct LocalConnectReceiver: Decodable {
    let enabled: Bool
    let connected: Bool
    let status: String
    let localId: String
    let retryAfterSeconds: UInt64?
    let quotaExceeded: Bool?
    let quotaProbeWait: UInt64?
    let quotaProbeAllowed: Bool?
    let publicConnected: Bool?
    let publicStatus: String?
    let publicRefreshing: Bool?
    let preferredDeviceId: String?

    enum CodingKeys: String, CodingKey {
        case enabled, connected, status
        case localId = "local_id"
        case retryAfterSeconds = "retry_after_seconds"
        case quotaExceeded = "quota_exceeded"
        case quotaProbeWait = "quota_probe_wait"
        case quotaProbeAllowed = "quota_probe_allowed"
        case publicConnected = "public_connected"
        case publicStatus = "public_status"
        case publicRefreshing = "public_refreshing"
        case preferredDeviceId = "preferred_device_id"
    }
}

struct RemotePlayback: Decodable {
    let active: Bool
    let deviceId: String?
    let deviceName: String?
    let isPlaying: Bool?
    let title: String?
    let artists: String?
    let progressMs: Int?
    let durationMs: Int?
    let volumePercent: Int?
    let supportsVolume: Bool?
    let isLocal: Bool?
    let controlsAvailable: Bool?
    let supportsSeek: Bool?
    let supportsNext: Bool?
    let supportsPrevious: Bool?
    let supportsToggle: Bool?

    enum CodingKeys: String, CodingKey {
        case active, title, artists
        case isLocal = "is_local"
        case controlsAvailable = "controls_available"
        case supportsSeek = "supports_seek"
        case supportsNext = "supports_next"
        case supportsPrevious = "supports_previous"
        case supportsToggle = "supports_toggle"
        case deviceId = "device_id", deviceName = "device_name"
        case isPlaying = "is_playing", progressMs = "progress_ms"
        case durationMs = "duration_ms", volumePercent = "volume_percent"
        case supportsVolume = "supports_volume"
    }
}

struct SavedStatus: Decodable { let saved: [String] }
struct CreatedPlaylist: Decodable { let uri: String }

struct MixOptions: Codable {
    var enabled = false
    var preset = "auto"
    var bars = 8
    var beatmatch = true
    var pairs: [String: MixPairOptions] = [:]

    enum CodingKeys: String, CodingKey { case enabled, preset, bars, beatmatch, pairs }

    init() {}

    init(from decoder: Decoder) throws {
        let container = try decoder.container(keyedBy: CodingKeys.self)
        enabled = try container.decodeIfPresent(Bool.self, forKey: .enabled) ?? false
        preset = try container.decodeIfPresent(String.self, forKey: .preset) ?? "auto"
        bars = try container.decodeIfPresent(Int.self, forKey: .bars) ?? 8
        beatmatch = try container.decodeIfPresent(Bool.self, forKey: .beatmatch) ?? true
        pairs = try container.decodeIfPresent([String: MixPairOptions].self, forKey: .pairs) ?? [:]
    }
}

struct MixPairOptions: Codable {
    var preset: String
    var bars: Int
    var beatmatch: Bool
    var effect = "none"
    var looping = "none"
    var shiftOut = 0
    var shiftIn = 0
    var volume: String?
    var eq: String?
    var filter: String?
    var startOutMs: Int?
    var startInMs: Int?
    var curves: [String: [MixCurvePoint]] = [:]

    enum CodingKeys: String, CodingKey {
        case preset, bars, beatmatch, effect, looping, volume, eq, filter, curves
        case shiftOut = "shift_out"
        case shiftIn = "shift_in"
        case startOutMs = "start_out_ms"
        case startInMs = "start_in_ms"
    }

    init(preset: String, bars: Int, beatmatch: Bool) {
        self.preset = preset
        self.bars = bars
        self.beatmatch = beatmatch
    }

    init(from decoder: Decoder) throws {
        let container = try decoder.container(keyedBy: CodingKeys.self)
        preset = try container.decodeIfPresent(String.self, forKey: .preset) ?? "auto"
        bars = try container.decodeIfPresent(Int.self, forKey: .bars) ?? 8
        beatmatch = try container.decodeIfPresent(Bool.self, forKey: .beatmatch) ?? true
        effect = try container.decodeIfPresent(String.self, forKey: .effect) ?? "none"
        looping = try container.decodeIfPresent(String.self, forKey: .looping) ?? "none"
        shiftOut = try container.decodeIfPresent(Int.self, forKey: .shiftOut) ?? 0
        shiftIn = try container.decodeIfPresent(Int.self, forKey: .shiftIn) ?? 0
        volume = try container.decodeIfPresent(String.self, forKey: .volume)
        eq = try container.decodeIfPresent(String.self, forKey: .eq)
        filter = try container.decodeIfPresent(String.self, forKey: .filter)
        startOutMs = try container.decodeIfPresent(Int.self, forKey: .startOutMs)
        startInMs = try container.decodeIfPresent(Int.self, forKey: .startInMs)
        curves = try container.decodeIfPresent([String: [MixCurvePoint]].self, forKey: .curves) ?? [:]
    }
}

struct MixCurvePoint: Codable, Equatable {
    var position: Double
    var value: Double
}

struct MixPreview: Decodable {
    struct Beat: Decodable {
        let atMs: Int
        let bar: Bool
        enum CodingKeys: String, CodingKey { case atMs = "at_ms", bar }
    }
    let leaveMs: Int?
    let enterMs: Int?
    let lengthMs: Int?
    let outDurationMs: Int
    let inDurationMs: Int
    let outWave: [[Int]]
    let inWave: [[Int]]
    let outBeats: [Beat]
    let inBeats: [Beat]

    enum CodingKeys: String, CodingKey {
        case leaveMs = "leave_ms", enterMs = "enter_ms", lengthMs = "length_ms"
        case outDurationMs = "out_duration_ms", inDurationMs = "in_duration_ms"
        case outWave = "out_wave", inWave = "in_wave"
        case outBeats = "out_beats", inBeats = "in_beats"
    }
}

struct EqualizerOptions: Codable, Equatable {
    var enabled: Bool
    var gains: [Double]
    var preamp: Double?
    var effect: Int
    var pro: Bool

    static let frequencies: [Double] = [30, 60, 95, 150, 250, 400, 630, 1000, 2400, 4800, 8000, 15000]
    static let basicIndices = [1, 3, 5, 7, 8, 11]
    static let gainLimit = 6.0

    var sanitized: Self {
        var copy = self
        copy.gains = gains.count == 12 ? gains.map { $0.isFinite ? min(Self.gainLimit, max(-Self.gainLimit, $0)) : 0 } :
            Array(repeating: 0, count: 12)
        copy.preamp = preamp.map { $0.isFinite ? min(6, max(-18, $0)) : 0 }
        copy.effect = (0...7).contains(effect) ? effect : 0
        return copy
    }

    // As on desktop, Basic applies six filters. Keep the other six stored
    // values so a return to Pro restores them rather than discarding edits.
    var effectiveGains: [Double] {
        let clean = sanitized.gains
        return pro ? clean : clean.enumerated().map { Self.basicIndices.contains($0.offset) ? $0.element : 0 }
    }

    enum CodingKeys: String, CodingKey { case enabled, gains, preamp, effect, pro }

    init(enabled: Bool = false, gains: [Double] = Array(repeating: 0, count: 12),
         preamp: Double? = nil, effect: Int = 0, pro: Bool = false) {
        self.enabled = enabled
        self.gains = gains
        self.preamp = preamp
        self.effect = effect
        self.pro = pro
    }

    init(from decoder: Decoder) throws {
        let container = try decoder.container(keyedBy: CodingKeys.self)
        enabled = try container.decodeIfPresent(Bool.self, forKey: .enabled) ?? false
        let stored = try container.decodeIfPresent([Double].self, forKey: .gains) ?? []
        if stored.count == 12 { gains = stored }
        else if stored.count == 6 {
            gains = Array(repeating: 0, count: 12)
            for (index, band) in [1, 3, 5, 7, 8, 11].enumerated() { gains[band] = stored[index] }
        } else { gains = Array(repeating: 0, count: 12) }
        preamp = try container.decodeIfPresent(Double.self, forKey: .preamp)
        effect = try container.decodeIfPresent(Int.self, forKey: .effect) ?? 0
        pro = try container.decodeIfPresent(Bool.self, forKey: .pro) ?? false
    }
}

// Values originate from the same Rust filter bank that drives local audio.
struct EqualizerGraphInfo: Decodable, Equatable {
    let sampleRate: Double
    let centerHz: [Double]
    let basicIndices: [Int]
    let q: Double
    let gainLimitDb: Double
    let frequencies: [Double]?
    let responseDb: [Double]?
    let headroomDb: Double?

    enum CodingKeys: String, CodingKey {
        case sampleRate = "sample_rate"
        case centerHz = "center_hz"
        case basicIndices = "basic_indices"
        case q
        case gainLimitDb = "gain_limit_db"
        case frequencies
        case responseDb = "response_db"
        case headroomDb = "headroom_db"
    }

    var matchesModel: Bool {
        sampleRate.isFinite && sampleRate >= 1000 && q.isFinite && q > 0 &&
            centerHz == EqualizerOptions.frequencies && basicIndices == EqualizerOptions.basicIndices &&
            gainLimitDb == EqualizerOptions.gainLimit
    }
}

struct TransposeOptions: Codable {
    var all = 0
    var songs: [String: Int] = [:]

    func shift(for uri: String) -> Int { songs[uri] ?? all }
}

struct TempoInfo: Decodable {
    let bpm: Double?
    let key: String?
}

struct ProxyOptions: Codable {
    var mode = "auto"
    var host = ""
    var port = 0
    var username = ""
    var password = ""
}

struct SpectrumData: Decodable { let levels: [Double] }

struct UpcomingQueueRow: Decodable, Identifiable {
    let index: Int
    let source: String
    let sourceIndex: Int
    let track: Track
    var id: String { "\(source):\(sourceIndex):\(index)" }

    enum CodingKeys: String, CodingKey {
        case index, source, track
        case sourceIndex = "source_index"
    }

    func guardPayload(for snapshot: PlayerSnapshot) -> [String: Any]? {
        guard let context = snapshot.contextRevision, let revision = snapshot.upcomingRevision else { return nil }
        return ["generation": snapshot.playbackGeneration, "context_revision": context,
                "upcoming_revision": revision, "index": index, "source": source,
                "source_index": sourceIndex, "uri": track.uri]
    }
}

struct PlayerSnapshot: Decodable {
    let track: Track?
    let playing: Bool
    let loading: Bool
    let positionMs: UInt64
    let durationMs: UInt64
    let playbackGeneration: UInt64
    let finishedSerial: UInt64
    let mixingFromURI: String?
    let shuffle: Bool
    let `repeat`: String
    let error: String?
    let errorSerial: UInt64?
    let upcoming: [Track]
    let upcomingItems: [UpcomingQueueRow]?
    let upcomingRevision: UInt64?
    let contextRevision: UInt64?
    let contextIndex: Int?
    let transportOn: Bool?
    let pace: Double?
    let speed: Double?
    let autoplay: Bool?
    let formatLabel: String?
    let sampleRate: Int?
    let contextUri: String
    let contextLabel: String?
    let volume: Double
    let abRepeat: String
    let abRepeatAvailable: Bool
    let autoAdvance: Bool
    let djSpeaking: Bool
    let remoteDeviceId: String?
    let remoteDeviceName: String?
    let remoteControlsAvailable: Bool?
    let remoteVolumeAvailable: Bool?
    let remoteSeekAvailable: Bool?
    let remoteSkipNextAvailable: Bool?
    let remoteSkipPrevAvailable: Bool?
    let remoteToggleAvailable: Bool?
    let remoteShuffleAvailable: Bool?
    let remoteRepeatAvailable: Bool?

    var isRemotePlayback: Bool { remoteDeviceId != nil }
    var isTransportOn: Bool { transportOn ?? playing }
    var isSpeech: Bool { track?.uri.hasPrefix("spotify:episode:") == true }
    var permitsPace: Bool { !isRemotePlayback && isSpeech && pace != nil }
    var verifiedPlaybackRate: Double? {
        if let speed, speed.isFinite, (0.5...3).contains(speed) { return speed }
        // Legacy local music snapshots are always 1x. No guessed episode or
        // remote rate: the position stays authoritative until the next sample.
        return !isRemotePlayback && !isSpeech && track != nil ? 1 : nil
    }
    var canEditUpcoming: Bool {
        !isRemotePlayback && upcomingItems != nil && upcomingRevision != nil && contextRevision != nil
    }
    var permitsSeek: Bool { !isRemotePlayback || remoteSeekAvailable == true }
    var permitsVolume: Bool { !isRemotePlayback || remoteVolumeAvailable == true }
    var permitsToggle: Bool { !isRemotePlayback || remoteToggleAvailable == true }
    var permitsNext: Bool { !isRemotePlayback || remoteSkipNextAvailable == true }
    var permitsPrevious: Bool { !isRemotePlayback || remoteSkipPrevAvailable == true }
    var permitsShuffle: Bool { !isRemotePlayback || remoteShuffleAvailable == true }
    var permitsRepeat: Bool { !isRemotePlayback || remoteRepeatAvailable == true }

    enum CodingKeys: String, CodingKey {
        case track, playing, loading, shuffle, `repeat`, error, upcoming
        case positionMs = "position_ms"
        case durationMs = "duration_ms"
        case errorSerial = "error_serial"
        case playbackGeneration = "playback_generation"
        case finishedSerial = "finished_serial"
        case mixingFromURI = "mixing_from_uri"
        case contextUri = "context_uri"
        case contextLabel = "context_label"
        case upcomingItems = "upcoming_items"
        case upcomingRevision = "upcoming_revision"
        case contextRevision = "context_revision"
        case contextIndex = "context_index"
        case transportOn = "transport_on"
        case pace, speed, autoplay
        case formatLabel = "format_label"
        case sampleRate = "sample_rate"
        case volume
        case abRepeat = "ab_repeat"
        case abRepeatAvailable = "ab_repeat_available"
        case autoAdvance = "auto_advance"
        case djSpeaking = "dj_speaking"
        case remoteDeviceId = "remote_device_id"
        case remoteDeviceName = "remote_device_name"
        case remoteControlsAvailable = "remote_controls_available"
        case remoteVolumeAvailable = "remote_volume_available"
        case remoteSeekAvailable = "remote_seek_available"
        case remoteSkipNextAvailable = "remote_skip_next_available"
        case remoteSkipPrevAvailable = "remote_skip_prev_available"
        case remoteToggleAvailable = "remote_toggle_available"
        case remoteShuffleAvailable = "remote_shuffle_available"
        case remoteRepeatAvailable = "remote_repeat_available"
    }
}

struct SessionResult: Decodable {
    let authenticated: Bool
    let username: String?
    var accountEpoch: UInt64? = nil
    var logoutCompleted: Bool? = nil
    var logoutWarning: String? = nil
    enum CodingKeys: String, CodingKey {
        case authenticated, username
        case accountEpoch = "account_epoch", logoutCompleted = "logout_completed", logoutWarning = "logout_warning"
    }
}

struct DeviceCode: Decodable {
    let deviceCode: String
    let userCode: String
    let verificationURI: String
    let verificationURIComplete: String
    let interval: UInt64
    let expiresIn: UInt64
    // Never follow a provider-supplied sign-in link to an unrelated host.
    var verificationURL: URL? {
        guard let url = URL(string:verificationURIComplete), url.scheme?.lowercased() == "https",
              let host = url.host?.lowercased(), host == "spotify.com" || host.hasSuffix(".spotify.com"),
              url.user == nil, url.password == nil else { return nil }
        return url
    }

    enum CodingKeys: String, CodingKey {
        case interval
        case deviceCode = "device_code"
        case userCode = "user_code"
        case verificationURI = "verification_uri"
        case verificationURIComplete = "verification_uri_complete"
        case expiresIn = "expires_in"
    }
}

struct PollResult: Decodable {
    let status: String
    var accountEpoch: UInt64? = nil
    enum CodingKeys: String, CodingKey { case status; case accountEpoch = "account_epoch" }
}
struct EmptyResult: Decodable {}
struct LocalFilesData: Decodable { let tracks: [Track] }
struct CanvasData: Decodable { let kind: String; let url: String? }

struct LyricsData: Decodable {
    struct Line: Decodable, Identifiable {
        struct Ruby: Decodable {
            let start: Int
            let end: Int
            let text: String
        }
        struct Syllable: Decodable {
            let start: Int
            let startMs: UInt64
            let endMs: UInt64?

            enum CodingKeys: String, CodingKey {
                case start
                case startMs = "start_ms"
                case endMs = "end_ms"
            }
        }
        let startMs: UInt64
        let endMs: UInt64?
        let words: String
        let roman: String
        let ruby: [Ruby]
        let syllables: [Syllable]
        var id: UInt64 { startMs }

        enum CodingKeys: String, CodingKey {
            case words, syllables, roman, ruby
            case startMs = "start_ms"
            case endMs = "end_ms"
        }
    }
    let provider: String?
    var syncType: String? = nil
    let lines: [Line]
    let isRTL: Bool
    let hasFurigana: Bool
    let hasRomanization: Bool

    enum CodingKeys: String, CodingKey {
        case provider, lines
        case syncType = "sync_type"
        case isRTL = "is_rtl"
        case hasFurigana = "has_furigana"
        case hasRomanization = "has_romanization"
    }
}
