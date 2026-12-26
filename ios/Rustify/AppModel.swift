import AVFAudio
import CryptoKit
import Foundation
import MediaPlayer
import SwiftUI

@MainActor
final class AppModel: ObservableObject {
    @Published var authenticated = false
    @Published private(set) var needsFreshSignIn = false
    @Published var currentUsername: String?
    @Published var busy = false
    @Published var error: String?
    @Published private(set) var playbackNotice: String?
    private var playbackNoticeSerial: UInt64 = 0
    private var lastPlaybackErrorSerial: UInt64?
    private var lastLegacyPlaybackError: String?
    @Published var deviceCode: DeviceCode?
    @Published var home: HomeData?
    @Published var homeFacet = ""
    @Published private(set) var homeError: String?
    private var homeCache: [String:HomeData] = [:]
    private var loadingHomeFacets: Set<String> = []
    var homeChips: [HomeData.Chip] { home?.chips ?? homeCache[""]?.chips ?? [] }
    @Published var library: LibraryData?
    @Published private(set) var libraryError: String?
    @Published private(set) var folderLibraries: [String: LibraryData] = [:]
    @Published private(set) var libraryLoading: Set<String> = []
    private var savedCheckedAt: [String: Date] = [:]
    private var savedChecking: Set<String> = []
    private var savedMutating: Set<String> = []
    private var catalogSessionSerial: UInt64 = 0
    private var libraryVersions: [String:UInt64] = [:]
    private var pendingLibraryRefresh: Set<String> = []
    @Published private(set) var signOutPending = false
    private var loginAttempt: String?
    var canCancelLogin: Bool { loginAttempt != nil }
    @Published private(set) var signOutWarning: String?
    private var searchGeneration: UInt64 = 0
    private var blockedMutationPending = false
    @Published var localTracks: [Track] = []
    @Published var search: SearchData?
    @Published var searchLoadingGroups: Set<String> = []
    @Published var browse: BrowseData?
    let playbackClock = PlaybackPresentationClock()
    @Published var player: PlayerSnapshot? {
        didSet { playbackClock.accept(player) }
    }
    @Published var offline: OfflineData?
    @Published var savedURIs: Set<String> = []
    @Published var blockedArtistURIs: Set<String> = []
    @Published private(set) var sleepTimerDescription = "Off"

    private let service = RustService.shared
    private var playerTask: Task<Void, Never>?
    private var loginTask: Task<Void, Never>?
    private var lastNowPlaying = ""
    private var started = false
    // The observed context is confirmed by player_state, never guessed from
    // a page's pending play request. Revisions survive account state resets.
    private var observedMixContext: String?
    private var mixProfileSerial: UInt64 = 0
    private var pendingMixProfiles: [String: UInt64] = [:]
    private var mixRetryAt: [String: TimeInterval] = [:]
    private var djRequestSerial: UInt64 = 0
    private var audioObservers: [NSObjectProtocol] = []
    private var lifecycleObservers: [NSObjectProtocol] = []
    private var backgroundDownloadTask: UIBackgroundTaskIdentifier = .invalid
    private var backgroundDownloadMonitor: Task<Void, Never>?
    private var backgroundDownloadExpired = false
    private var sleepUntil: Date?
    private var sleepEndTrackURI: String?
    private var sleepEndTrackGeneration: UInt64?
    private var sleepEndTrackFinishedSerial: UInt64?
    private var playbackReadSerial: UInt64 = 0
    private var activeTransportCommands = 0
    // The queue sheet's presentation token is independent of the playing
    // device/track and owned by exactly this account.
    private var queuePresentation: (id: UUID, account: UInt64)?
    private var queueNotice: (id: UUID, version: UInt64)?
    @Published private(set) var connectTransferPending = false
    @Published private(set) var podcastPacePending = false

    private func accountActive(_ serial: UInt64) -> Bool {
        authenticated && !signOutPending && serial == catalogSessionSerial
    }

    private func catalogCall<T: Decodable>(_ action: String, payload: [String:Any] = [:],
                                            serial expected: UInt64? = nil) async throws -> T {
        let serial = expected ?? catalogSessionSerial
        guard accountActive(serial), !Task.isCancelled else { throw CancellationError() }
        do {
            let result: T = try await service.call(action,payload:payload)
            guard accountActive(serial), !Task.isCancelled else { throw CancellationError() }
            return result
        } catch {
            guard accountActive(serial), !Task.isCancelled else { throw CancellationError() }
            throw error
        }
    }

    private func resetAccountCatalog() {
        home = nil; homeFacet = ""; homeError = nil; homeCache = [:]; loadingHomeFacets = []
        browse = nil; loadingBrowse = false
        library = nil; libraryError = nil; folderLibraries = [:]; libraryLoading = []
        libraryVersions = [:]; pendingLibraryRefresh = []
        search = nil; searchLoadingGroups = []; searchGeneration &+= 1
        savedURIs = []; savedCheckedAt = [:]; savedChecking = []; savedMutating = []
        blockedArtistURIs = []; blockedMutationPending = false
        localTracks = []; offline = nil; connectEnabled = nil; connectSettingPending = false
        discardQueuedEqualizerWork()
        queuePresentation = nil; queueNotice = nil
        lastPlaybackErrorSerial = nil; lastLegacyPlaybackError = nil
        resetMixProfileState()
    }

    private func establish(_ session: SessionResult) -> Bool {
        guard session.authenticated else { return false }
        catalogSessionSerial &+= 1
        resetAccountCatalog()
        currentUsername = session.username
        authenticated = true
        needsFreshSignIn = false
        return true
    }

    func start() async {
        guard !started else { return }
        started = true; busy = true
        defer { busy = false }
        do {
            let session: SessionResult = try await service.call("restore")
            if establish(session) { await didSignIn() }
        } catch is CancellationError {
            // A superseded lifecycle result must not reopen a signed-out page.
        } catch {
            let description = error.localizedDescription
            let normalized = description.lowercased()
            if normalized.contains("token refresh") &&
                (normalized.contains("revoked") || normalized.contains("invalid_grant")) {
                needsFreshSignIn = true
            } else { self.error = description }
        }
    }

    func beginLogin() async {
        guard !busy, !signOutPending, !authenticated, signOutWarning == nil else { return }
        if loginAttempt != nil { await cancelLogin() }
        let attempt = UUID().uuidString
        loginAttempt = attempt; busy = true
        defer { if loginAttempt == attempt { busy = false } }
        do {
            let code: DeviceCode = try await service.call("login_start",payload:["attempt_id":attempt])
            guard loginAttempt == attempt, !Task.isCancelled else { return }
            deviceCode = code
            if let url = code.verificationURL { await UIApplication.shared.open(url) }
            guard loginAttempt == attempt, !Task.isCancelled else { return }
            loginTask = Task { await pollLogin(code,attempt:attempt) }
        } catch {
            guard loginAttempt == attempt else { return }
            loginAttempt = nil; busy = false
            if !(error is CancellationError) { self.error = error.localizedDescription }
        }
    }

    func cancelLogin() async {
        guard let attempt = loginAttempt else { return }
        loginAttempt = nil; deviceCode = nil
        loginTask?.cancel(); loginTask = nil
        busy = true
        defer { busy = false }
        do {
            let status: SessionResult = try await service.call("login_cancel",payload:["attempt_id":attempt])
            // If local acceptance won that exact race, honor the user's
            // cancellation by closing only this newly accepted session.
            if status.authenticated, !authenticated, loginAttempt == nil {
                let result: SessionResult = try await service.call("logout")
                if result.logoutCompleted == false { signOutWarning = result.logoutWarning ?? "Could not remove the saved session. Retry sign-out." }
            } else if status.logoutCompleted == false {
                signOutWarning = status.logoutWarning ?? "Could not remove the saved session. Retry sign-out."
            }
        } catch is CancellationError {
            // An unrelated newer epoch is not ours to sign out.
        } catch { self.error = error.localizedDescription }
    }

    private func pollLogin(_ code: DeviceCode, attempt: String) async {
        var interval = max(1, code.interval)
        let deadline = Date().addingTimeInterval(TimeInterval(code.expiresIn))
        while !Task.isCancelled && loginAttempt == attempt && Date() < deadline {
            do { try await Task.sleep(nanoseconds: interval * 1_000_000_000) } catch { return }
            guard loginAttempt == attempt, !Task.isCancelled else { return }
            do {
                let result: PollResult = try await service.call("login_poll",payload:["device_code":code.deviceCode,"attempt_id":attempt])
                guard loginAttempt == attempt, !Task.isCancelled else { return }
                switch result.status {
                case "approved":
                    let session: SessionResult = try await service.call("login_accept",payload:["attempt_id":attempt])
                    guard loginAttempt == attempt, !Task.isCancelled else { return }
                    loginAttempt = nil; deviceCode = nil; busy = false
                    if establish(session) { await didSignIn() }
                    return
                case "slow_down": interval += 5
                case "denied", "expired":
                    await cancelLogin()
                    error = result.status == "denied" ? "Sign in was denied" : "Sign in expired"
                    return
                default: break
                }
            } catch {
                guard loginAttempt == attempt, !Task.isCancelled else { return }
                if error is CancellationError { return }
                let message = error.localizedDescription
                await cancelLogin()
                self.error = message
                return
            }
        }
        if loginAttempt == attempt && !Task.isCancelled {
            await cancelLogin()
            self.error = "Sign in expired"
        }
    }

    private func didSignIn() async {
        let serial = catalogSessionSerial
        guard accountActive(serial) else { return }
        lastPlaybackErrorSerial = nil; lastLegacyPlaybackError = nil
        resetMixProfileState()
        do {
            // Playback already supports AirPlay and A2DP. Those options are only
            // valid when explicitly extending playAndRecord routing on iOS.
            try AVAudioSession.sharedInstance().setCategory(.playback, mode: .default)
            try AVAudioSession.sharedInstance().setActive(true)
        } catch {
            self.error = error.localizedDescription
        }
        installRemoteCommands()
        installAudioObservers()
        installLifecycleObservers()
        let eq = equalizerOptions()
        await applyEqualizer(eq)
        guard accountActive(serial) else { return }
        await applyTranspose(transposeOptions())
        guard accountActive(serial) else { return }
        await send("dj_auto_skip", ["enabled": UserDefaults.standard.bool(forKey: "djAutoSkipVoice")])
        guard accountActive(serial) else { return }
        await send("audio_quality", ["index": UserDefaults.standard.integer(forKey: "audioQuality")])
        guard accountActive(serial) else { return }
        await send("auto_advance", ["enabled": UserDefaults.standard.object(forKey: "autoAdvance") as? Bool ?? true])
        guard accountActive(serial) else { return }
        let defaults = UserDefaults.standard
        if defaults.object(forKey: "autoplay") == nil {
            // The old single toggle disabled both forms of continuation.
            defaults.set(defaults.object(forKey: "autoAdvance") as? Bool ?? true, forKey: "autoplay")
        }
        await send("autoplay", ["enabled": defaults.bool(forKey: "autoplay")])
        guard accountActive(serial) else { return }
        let pace = defaults.object(forKey: "podcastPace") as? Double ?? 1
        await send("podcast_pace", ["pace": min(3, max(0.5, pace.isFinite ? pace : 1))])
        guard accountActive(serial) else { return }
        blockedArtistURIs = blockedPreferenceKey().map { Set(UserDefaults.standard.stringArray(forKey:$0) ?? []) } ?? []
        await send("blocked_artists", ["uris": Array(blockedArtistURIs)])
        guard accountActive(serial) else { return }
        playerTask?.cancel()
        playerTask = Task {
            var ticks = 0
            while !Task.isCancelled && accountActive(serial) {
                await refreshPlayer()
                guard accountActive(serial) else { return }
                ticks += 1
                if ticks % 4 == 0 && offline?.available != false { await loadOffline() }
                try? await Task.sleep(for: .milliseconds(750))
            }
        }
        async let homeLoad: Void = loadHome()
        async let libraryLoad: Void = loadLibrary()
        async let localLoad: Void = loadLocalFiles()
        async let offlineLoad: Void = loadOffline()
        _ = await (homeLoad, libraryLoad, localLoad, offlineLoad)
    }

    func loadHome() async {
        let facet = homeFacet
        let serial = catalogSessionSerial
        guard accountActive(serial), loadingHomeFacets.insert(facet).inserted else { return }
        defer { if serial == catalogSessionSerial { loadingHomeFacets.remove(facet) } }
        do {
            let result: HomeData = try await catalogCall("home",payload:["facet":facet],serial:serial)
            guard serial == catalogSessionSerial, !Task.isCancelled else { return }
            homeCache[facet] = result
            if homeFacet == facet { home = result; homeError = nil }
        } catch {
            guard accountActive(serial), !Task.isCancelled, !(error is CancellationError), homeFacet == facet else { return }
            home = homeCache[facet]
            homeError = error.localizedDescription
        }
    }

    func selectHomeFacet(_ facet: String) async {
        guard homeFacet != facet else { return }
        homeFacet = facet; home = homeCache[facet]; homeError = nil
        await loadHome()
    }

    func libraryData(folderURI: String?) -> LibraryData? {
        if let folderURI { return folderLibraries[folderURI] }
        return library
    }

    var loadedPlaylistChoices: [LibraryData.Item] {
        var seen = Set<String>()
        return ((library?.playlists ?? []) + folderLibraries.values.flatMap(\.playlists))
            .filter { seen.insert($0.uri).inserted }
    }

    func loadLibrary(folderURI: String? = nil, more: Bool = false) async {
        let key = folderURI ?? ""
        let serial = catalogSessionSerial
        guard accountActive(serial), !libraryLoading.contains(key) else { return }
        let previous = libraryData(folderURI:folderURI)
        guard !more || previous?.nextOffset != nil else { return }
        let offset: UInt64 = more ? previous?.nextOffset ?? 0 : 0
        let version = libraryVersions[key, default:0]
        let observedAt = Date()
        libraryLoading.insert(key)
        defer {
            if accountActive(serial) {
                libraryLoading.remove(key)
                if pendingLibraryRefresh.remove(key) != nil {
                    Task { if self.accountActive(serial) { await self.loadLibrary(folderURI:folderURI) } }
                }
            }
        }
        var payload:[String:Any] = ["offset":offset]
        if let folderURI { payload["folder_uri"] = folderURI }
        do {
            let page: LibraryData = try await catalogCall("library",payload:payload,serial:serial)
            guard libraryVersions[key,default:0] == version else { return }
            if let next = page.nextOffset, next <= offset {
                throw RustServiceError.response("The library page did not advance. Retry loading this page.")
            }
            var result = page
            if more, var old = previous { old.append(page); result = old }
            if let folderURI { folderLibraries[folderURI] = result }
            else { library = result; libraryError = nil }
            let knownSaved = result.items.filter { !["library_folder","liked_songs","your_episodes"].contains($0.kind) }
                .map(\.uri).filter { !savedMutating.contains($0) && (savedCheckedAt[$0].map { $0 < observedAt } ?? true) }
            savedURIs.formUnion(knownSaved)
            for uri in knownSaved { savedCheckedAt[uri] = Date() }
        } catch {
            guard accountActive(serial), !Task.isCancelled, !(error is CancellationError),
                  libraryVersions[key,default:0] == version else { return }
            if folderURI == nil && !more {
                libraryError = error.localizedDescription
                // Never read unattributed legacy provider storage.
                if library == nil, canUseProviderDownloads,
                   let fallback: LibraryData = try? await catalogCall("offline_library",serial:serial),
                   accountActive(serial), libraryVersions[key,default:0] == version {
                    library = fallback
                }
            } else { self.error = error.localizedDescription }
        }
    }

    /// A successful mutation invalidates any older in-flight page rather than
    /// dropping its necessary refresh. At most one fresh re-read per folder
    /// follows a pending load, regardless of how many changes arrive.
    private func reloadLibraryAfterMutation(_ folderURI: String?, serial: UInt64) async {
        guard accountActive(serial) else { return }
        let key = folderURI ?? ""
        libraryVersions[key,default:0] &+= 1
        if libraryLoading.contains(key) { pendingLibraryRefresh.insert(key) }
        else { await loadLibrary(folderURI:folderURI) }
    }

    func setLibraryPin(_ uri: String, pinned: Bool, folderURI: String?) async {
        let serial = catalogSessionSerial
        do {
            let _: EmptyResult = try await catalogCall("library_pin",payload:["uri":uri,"pinned":pinned],serial:serial)
            await reloadLibraryAfterMutation(folderURI,serial:serial)
        } catch { if accountActive(serial) && !(error is CancellationError) { self.error = error.localizedDescription } }
    }

    func createFolder(_ name: String, in folderURI: String?) async {
        let serial = catalogSessionSerial
        var payload:[String:Any] = ["name":name]
        if let folderURI { payload["folder_uri"] = folderURI }
        do {
            let _: CreatedPlaylist = try await catalogCall("library_folder_create",payload:payload,serial:serial)
            await reloadLibraryAfterMutation(folderURI,serial:serial)
        } catch { if accountActive(serial) && !(error is CancellationError) { self.error = error.localizedDescription } }
    }

    func renameFolder(_ uri: String, name: String, in folderURI: String?) async {
        let serial = catalogSessionSerial
        do {
            let _: EmptyResult = try await catalogCall("library_folder_rename",payload:["uri":uri,"name":name],serial:serial)
            await reloadLibraryAfterMutation(folderURI,serial:serial)
        } catch { if accountActive(serial) && !(error is CancellationError) { self.error = error.localizedDescription } }
    }

    func fetchSearch(_ query: String) async throws -> SearchData {
        let serial = catalogSessionSerial
        let result: SearchData = try await catalogCall("search",payload:["query":query],serial:serial)
        Task { await refreshSaved(Array(result.tracks.prefix(50).map(\.uri)),sessionSerial:serial) }
        return result
    }

    func fetchSearchPage(_ query: String, group: String, offset: UInt64) async throws -> SearchData {
        let serial = catalogSessionSerial
        let page: SearchData = try await catalogCall("search_next",payload:["query":query,"group":group,"offset":offset],serial:serial)
        if let next = page.next[group], next <= offset { throw RustServiceError.response("The search results did not advance. Retry this page.") }
        if group == "tracks" { await refreshSaved(page.tracks.map(\.uri),sessionSerial:serial) }
        guard accountActive(serial) else { throw CancellationError() }
        return page
    }

    func loadSearch(_ query: String) async {
        searchGeneration &+= 1
        searchLoadingGroups = []
        let generation = searchGeneration, serial = catalogSessionSerial
        guard accountActive(serial) else { return }
        guard !query.trimmingCharacters(in:.whitespaces).isEmpty else { search = nil; return }
        if search?.query != query { search = nil }
        do {
            let result: SearchData = try await fetchSearch(query)
            guard accountActive(serial), searchGeneration == generation else { return }
            search = result
        } catch {
            guard accountActive(serial), searchGeneration == generation, !(error is CancellationError) else { return }
            self.error = error.localizedDescription
        }
    }

    func loadMoreSearch(_ group: String) async {
        let serial = catalogSessionSerial, generation = searchGeneration
        guard accountActive(serial), let current = search, let offset = current.next[group],
              !searchLoadingGroups.contains(group) else { return }
        searchLoadingGroups.insert(group)
        defer { if accountActive(serial), searchGeneration == generation { searchLoadingGroups.remove(group) } }
        do {
            let page = try await fetchSearchPage(current.query,group:group,offset:offset)
            guard accountActive(serial), searchGeneration == generation, var latest = search,
                  latest.query == current.query, latest.next[group] == offset else { return }
            latest.append(page,group:group); search = latest
        } catch {
            if accountActive(serial), searchGeneration == generation, !(error is CancellationError) { self.error = error.localizedDescription }
        }
    }

    private var loadingBrowse = false
    func loadBrowse() async {
        let serial = catalogSessionSerial
        guard accountActive(serial), !loadingBrowse else { return }
        loadingBrowse = true
        defer { if serial == catalogSessionSerial { loadingBrowse = false } }
        do {
            let result: BrowseData = try await catalogCall("browse",serial:serial)
            guard serial == catalogSessionSerial else { return }
            browse = result
        } catch {
            guard serial == catalogSessionSerial else { return }
            if browse == nil { browse = BrowseData(cards: []) }
        }
    }

    func loadGenre(_ uri: String, isAuthor: Bool = false) async throws -> GenreData {
        try await catalogCall(isAuthor ? "author" : "genre", payload: ["uri": uri])
    }

    func loadCatalogCollection(_ route: Route) async throws -> HomeData.Section {
        if route.kind == "home_section" { return try await catalogCall("home_section", payload: ["uri": route.uri]) }
        let shelf = String(route.kind.dropFirst("artist_".count))
        return try await catalogCall("artist_shelf", payload: ["uri": route.uri, "shelf": shelf])
    }

    func likedMoods(_ tracks: [Track]) async throws -> LikedMoods {
        let uris = Array(Set(tracks.map(\.uri).filter { $0.hasPrefix("spotify:track:") })).sorted()
        return try await catalogCall("liked_moods", payload: ["uris":uris])
    }

    func loadProfile(_ uri: String) async throws -> ProfileData {
        try await catalogCall("profile", payload: ["uri": uri])
    }

    func loadCredits(_ uri: String) async throws -> CreditsData {
        try await catalogCall("credits", payload: ["uri": uri])
    }

    func follow(_ uri: String, enabled: Bool) async {
        do {
            let _: EmptyResult = try await catalogCall("follow_user", payload: [
                "uri": uri, "follow": enabled
            ])
        } catch { if !(error is CancellationError) { self.error = error.localizedDescription } }
    }

    func editProfileName(_ name: String) async throws {
        let _: EmptyResult = try await catalogCall("profile_edit_name", payload: ["name": name])
    }

    func loadDetail(_ route: Route, oldest: Bool = false) async throws -> DetailPage {
        let serial = catalogSessionSerial, observedAt = Date()
        do {
            let page: DetailPage = try await catalogCall(route.kind,payload:["uri":route.uri,"oldest":oldest],serial:serial)
            if route.kind == "liked_songs" || page.virtualKind == "your_episodes" {
                let prefix = page.virtualKind == "your_episodes" ? "spotify:episode:" : "spotify:track:"
                let liked = page.tracks.filter { $0.uri.hasPrefix(prefix) }.map(\.uri)
                    .filter { !savedMutating.contains($0) && (savedCheckedAt[$0].map {$0 < observedAt} ?? true) }
                savedURIs.formUnion(liked)
                for uri in liked { savedCheckedAt[uri] = Date() }
            } else {
                Task { await refreshSaved([route.uri] + page.tracks.prefix(50).map(\.uri),sessionSerial:serial) }
            }
            return page
        } catch {
            guard accountActive(serial), !Task.isCancelled, !(error is CancellationError),
                  canUseProviderDownloads, ["playlist","album","liked_songs","track"].contains(route.kind) else { throw error }
            if var page: DetailPage = try? await catalogCall("offline_detail",payload:["uri":route.uri],serial:serial) {
                guard accountActive(serial) else { throw CancellationError() }
                page.offline = true
                return page
            }
            throw error
        }
    }

    func loadMoreEpisodes(_ route: Route, offset: UInt64, oldest: Bool = false) async throws -> DetailPage {
        let page: DetailPage = try await catalogCall(route.kind,payload:["uri":route.uri,"offset":offset,"oldest":oldest])
        if let next = page.nextOffset, next <= offset { throw RustServiceError.response("The episode page did not advance. Retry this page.") }
        return page
    }

    var canUseProviderDownloads: Bool { offline?.available == true }

    func loadOffline() async {
        let serial = catalogSessionSerial
        do {
            let data: OfflineData = try await catalogCall("offline_status",serial:serial)
            guard accountActive(serial) else { return }
            offline = data
            updateBackgroundDownloadTask()
        } catch {
            if accountActive(serial) && !(error is CancellationError) { self.error = error.localizedDescription }
        }
    }

    func refreshSaved(_ uris:[String],sessionSerial:UInt64? = nil) async {
        let now = Date()
        let serial = sessionSerial ?? catalogSessionSerial
        guard accountActive(serial) else { return }
        let unique = Array(Set(uris)).sorted().filter { uri in
            (uri.hasPrefix("spotify:track:") || uri.hasPrefix("spotify:playlist:") ||
             uri.hasPrefix("spotify:album:") || uri.hasPrefix("spotify:artist:") ||
             uri.hasPrefix("spotify:show:") || uri.hasPrefix("spotify:episode:") || uri.hasPrefix("spotify:audiobook:")) &&
            !savedChecking.contains(uri) && !savedMutating.contains(uri) &&
            (savedCheckedAt[uri].map { now.timeIntervalSince($0) > 120 } ?? true)
        }
        guard !unique.isEmpty else { return }
        savedChecking.formUnion(unique)
        defer { if serial == catalogSessionSerial { savedChecking.subtract(unique) } }
        do {
            for start in stride(from: 0, to: unique.count, by: 50) {
                guard !Task.isCancelled, serial == catalogSessionSerial else { return }
                let batch = Array(unique[start..<min(start + 50, unique.count)])
                let result: SavedStatus = try await catalogCall("saved_status",payload:["uris":batch],serial:serial)
                guard serial == catalogSessionSerial else { return }
                let unchanged = batch.filter { !savedMutating.contains($0) && (savedCheckedAt[$0].map { $0 < now } ?? true) }
                savedURIs.subtract(unchanged)
                savedURIs.formUnion(result.saved.filter { unchanged.contains($0) })
                for uri in unchanged { savedCheckedAt[uri] = Date() }
            }
        } catch { /* Keep previous confirmed status; offline remains usable. */ }
    }

    @discardableResult func toggleSaved(_ uri: String) async -> Bool {
        await setSaved(uri,saving:!savedURIs.contains(uri))
    }

    @discardableResult func setSaved(_ uri:String,saving:Bool,folderURI:String? = nil) async -> Bool {
        let serial = catalogSessionSerial
        guard accountActive(serial), savedMutating.insert(uri).inserted else { return false }
        defer { if accountActive(serial) { savedMutating.remove(uri) } }
        do {
            if savedCheckedAt[uri].map({ Date().timeIntervalSince($0) > 120 }) ?? true {
                let status: SavedStatus = try await catalogCall("saved_status",payload:["uris":[uri]],serial:serial)
                if status.saved.contains(uri) { savedURIs.insert(uri) } else { savedURIs.remove(uri) }
                savedCheckedAt[uri] = Date()
                if status.saved.contains(uri) == saving { return true }
            } else if savedURIs.contains(uri) == saving { return true }
            let _: EmptyResult = try await catalogCall(saving ? "library_save" : "library_remove",payload:["uri":uri],serial:serial)
            if saving { savedURIs.insert(uri) } else { savedURIs.remove(uri) }
            savedCheckedAt[uri] = Date()
            if !uri.hasPrefix("spotify:track:") && !uri.hasPrefix("spotify:episode:") {
                await reloadLibraryAfterMutation(nil,serial:serial)
                if let folderURI { await reloadLibraryAfterMutation(folderURI,serial:serial) }
            }
            return accountActive(serial)
        } catch {
            if accountActive(serial), !(error is CancellationError) { self.error = error.localizedDescription }
            return false
        }
    }

    func createPlaylist(_ name: String) async {
        do { try await createPlaylistResult(name) }
        catch { if !(error is CancellationError) { self.error = error.localizedDescription } }
    }

    func createPlaylistResult(_ name: String, folderURI: String? = nil) async throws {
        let serial = catalogSessionSerial
        var payload: [String: Any] = ["name": name]
        if let folderURI { payload["folder_uri"] = folderURI }
        let _: CreatedPlaylist = try await catalogCall("playlist_create", payload: payload)
        await reloadLibraryAfterMutation(folderURI,serial:serial)
    }

    func add(_ track: Track, to playlistURI: String) async {
        do { try await addToPlaylist(track,playlistURI:playlistURI) }
        catch { if !(error is CancellationError) { self.error = error.localizedDescription } }
    }

    func addToPlaylist(_ track: Track, playlistURI: String) async throws {
        let _: EmptyResult = try await catalogCall("playlist_add",payload:["playlist_uri":playlistURI,"track_uri":track.uri])
    }

    func removePlaylistRow(uid: String, from playlistURI: String) async throws {
        let _: EmptyResult = try await catalogCall("playlist_remove_track", payload: [
            "playlist_uri": playlistURI, "uid": uid
        ])
    }

    func movePlaylistRow(uid: String, anchorUID: String, before: Bool, in playlistURI: String) async throws {
        let _: EmptyResult = try await catalogCall("playlist_move_track", payload: [
            "playlist_uri": playlistURI, "uid": uid, "anchor_uid": anchorUID, "position": before ? "before" : "after"
        ])
    }

    func updatePlaylist(_ uri: String, name: String, description: String) async throws {
        let serial = catalogSessionSerial
        let _: EmptyResult = try await catalogCall("playlist_update", payload: [
            "uri": uri, "name": name, "description": description
        ])
        await refreshPlaylistMembership(uri,serial:serial)
    }

    private func refreshPlaylistMembership(_ uri:String,serial:UInt64) async {
        let folders = folderLibraries.filter { entry in entry.value.items.contains { $0.uri == uri } }.map(\.key)
        await refreshPlaylistMembership(uri,serial:serial)
        for folder in folders { await reloadLibraryAfterMutation(folder,serial:serial) }
    }

    func setPlaylistPublic(_ uri: String, `public`: Bool) async throws {
        let _: EmptyResult = try await catalogCall("playlist_public", payload: [
            "uri": uri, "public": `public`
        ])
    }

    func deletePlaylist(_ uri: String) async throws {
        let serial = catalogSessionSerial
        let _: EmptyResult = try await catalogCall("playlist_delete", payload: ["uri": uri])
        await refreshPlaylistMembership(uri,serial:serial)
    }

    func isSavedOffline(_ uri: String) -> Bool {
        canUseProviderDownloads && (offline?.playlists.contains(where: { $0.uri == uri }) == true ||
        offline?.tracks.contains(where: { $0.uri == uri }) == true)
    }

    func download(_ page: DetailPage) async {
        guard canUseProviderDownloads else { self.error = offline?.unavailableReason ?? "Provider offline downloads are unavailable."; return }
        do {
            let _: EmptyResult = try await catalogCall("offline_start", payload: [
                "uri": page.uri, "title": page.title, "subtitle": page.subtitle,
                "art": encoded(page.art), "tracks": page.tracks.map(encoded)
            ])
            await loadOffline()
        } catch { if !(error is CancellationError) { self.error = error.localizedDescription } }
    }

    func download(_ track: Track) async {
        guard canUseProviderDownloads else { self.error = offline?.unavailableReason ?? "Provider offline downloads are unavailable."; return }
        do {
            let _: EmptyResult = try await catalogCall("offline_start", payload: [
                "uri": track.uri, "title": track.title, "subtitle": track.artistNames,
                "art": encoded(track.art), "tracks": [encoded(track)]
            ])
            await loadOffline()
        } catch { if !(error is CancellationError) { self.error = error.localizedDescription } }
    }

    func removeDownload(_ uri: String) async {
        guard canUseProviderDownloads else { self.error = offline?.unavailableReason ?? "Provider offline downloads are unavailable."; return }
        do {
            let _: EmptyResult = try await catalogCall("offline_remove", payload: ["uri": uri])
            await loadOffline()
        } catch { if !(error is CancellationError) { self.error = error.localizedDescription } }
    }

    func cancelDownload() async {
        do {
            let _: EmptyResult = try await catalogCall("offline_cancel")
            await loadOffline()
        } catch { if !(error is CancellationError) { self.error = error.localizedDescription } }
    }

    func connectDevices() async throws -> ConnectDevices {
        try await catalogCall("connect_devices")
    }

    @Published private(set) var connectEnabled: Bool?
    @Published private(set) var connectSettingPending = false

    func loadConnectEnabled() async {
        let serial = catalogSessionSerial
        guard accountActive(serial), !connectSettingPending else { return }
        do {
            let status: LocalConnectReceiver = try await catalogCall("connect_receiver_status",serial:serial)
            guard !connectSettingPending else { return }
            connectEnabled = status.enabled
        } catch { if accountActive(serial), !(error is CancellationError), connectEnabled == nil { self.error = error.localizedDescription } }
    }

    func setConnectEnabled(_ enabled: Bool) async -> Bool {
        let serial = catalogSessionSerial
        guard accountActive(serial), !connectSettingPending else { return false }
        connectSettingPending = true
        defer { if accountActive(serial) { connectSettingPending = false } }
        do {
            let _: EmptyResult = try await catalogCall("connect_enabled",payload:["enabled":enabled],serial:serial)
            let status: LocalConnectReceiver = try await catalogCall("connect_receiver_status",serial:serial)
            connectEnabled = status.enabled
            await refreshPlayer()
            return status.enabled == enabled
        } catch { if accountActive(serial), !(error is CancellationError) { self.error = error.localizedDescription }; return false }
    }

    func remotePlayback() async throws -> RemotePlayback {
        try await catalogCall("connect_state")
    }

    func controlRemote(_ command: String, deviceID: String?, value: Int? = nil) async throws {
        let serial = catalogSessionSerial
        guard accountActive(serial) else { throw CancellationError() }
        guard !connectTransferPending, activeTransportCommands == 0 else {
            throw RustServiceError.response("Wait for the current playback command to complete.")
        }
        activeTransportCommands += 1
        playbackReadSerial &+= 1
        if ["play","pause","next","previous","seek"].contains(command) { playbackClock.suspend() }
        defer { if accountActive(serial) { activeTransportCommands = max(0,activeTransportCommands - 1) } }
        var payload: [String: Any] = ["command": command, "device_id": deviceID ?? ""]
        if let value { payload["value"] = value }
        let _: EmptyResult = try await catalogCall("connect_command", payload: payload, serial: serial)
        guard accountActive(serial) else { throw CancellationError() }
        await refreshPlayer()
        guard accountActive(serial) else { throw CancellationError() }
    }

    func selectConnectDevice(_ deviceID: String) async throws {
        let serial = catalogSessionSerial
        guard accountActive(serial) else { throw CancellationError() }
        guard !connectTransferPending, activeTransportCommands == 0 else { throw RustServiceError.response("Wait for the current playback command to complete.") }
        connectTransferPending = true
        playbackReadSerial &+= 1
        playbackClock.suspend()
        defer { if accountActive(serial) { connectTransferPending = false } }
        do {
            let _: EmptyResult = try await catalogCall("connect_transfer", payload: ["device_id": deviceID], serial: serial)
            guard accountActive(serial) else { throw CancellationError() }
            await refreshPlayer()
            guard accountActive(serial) else { throw CancellationError() }
        } catch {
            guard accountActive(serial), !(error is CancellationError) else { throw CancellationError() }
            await refreshPlayer()
            guard accountActive(serial) else { throw CancellationError() }
            throw error
        }
    }

    func transferPlayback(to deviceID: String) async {
        let serial = catalogSessionSerial
        do { try await selectConnectDevice(deviceID) }
        catch { if accountActive(serial), !(error is CancellationError) { self.error = error.localizedDescription } }
    }

    func loadLyrics(_ uri: String) async throws -> LyricsData {
        try await catalogCall("lyrics", payload: ["uri": uri])
    }

    func loadCanvas(_ uri: String) async throws -> CanvasData {
        try await catalogCall("canvas", payload: ["uri": uri])
    }

    func loadLocalFiles() async {
        let serial = catalogSessionSerial
        do {
            let data: LocalFilesData = try await catalogCall("local_files", serial: serial)
            guard accountActive(serial) else { return }
            localTracks = data.tracks
        } catch { if accountActive(serial), !(error is CancellationError) { self.error = error.localizedDescription } }
    }

    func importLocalFiles(_ urls: [URL]) async {
        do { try await importLocalFilesResult(urls) }
        catch { if !(error is CancellationError) { self.error = error.localizedDescription } }
    }

    func importLocalFilesResult(_ urls: [URL]) async throws {
        let serial = catalogSessionSerial
        guard accountActive(serial) else { throw CancellationError() }
        guard let support = FileManager.default.urls(for: .applicationSupportDirectory,
                                                     in: .userDomainMask).first else {
            throw RustServiceError.unavailable
        }
        let folder = support.appendingPathComponent("rustify", isDirectory: true)
            .appendingPathComponent("local", isDirectory: true)
        try FileManager.default.createDirectory(at: folder, withIntermediateDirectories: true)
        for url in urls {
            let scoped = url.startAccessingSecurityScopedResource()
            defer { if scoped { url.stopAccessingSecurityScopedResource() } }
            var destination = folder.appendingPathComponent(url.lastPathComponent)
            if FileManager.default.fileExists(atPath: destination.path) {
                let name = url.deletingPathExtension().lastPathComponent
                destination = folder.appendingPathComponent("\(name)-\(UUID().uuidString.prefix(6))")
                    .appendingPathExtension(url.pathExtension)
            }
            try FileManager.default.copyItem(at: url, to: destination)
        }
        let data: LocalFilesData = try await catalogCall("scan_local",serial:serial)
        guard accountActive(serial) else { throw CancellationError() }
        localTracks = data.tracks
    }

    func play(_ track: Track) async {
        await send("play_track", ["track": encoded(track)])
    }

    func queueNext(_ track: Track) async {
        await send("queue_next", ["track": encoded(track)])
    }

    func queueAdd(_ track: Track) async {
        await send("queue_add", ["track": encoded(track)])
    }

    func play(_ page: DetailPage, from index: Int, tracks: [Track]? = nil,
              explicitOrder: Bool = false, startPositionMs: UInt64? = nil) async {
        let originalOrder = !explicitOrder && (tracks == nil || tracks?.map(\.uri) == page.tracks.map(\.uri))
            && page.nextOffset == nil && (page.totalTracks.map { $0 == UInt64(page.tracks.count) } ?? true)
        let tracks = tracks ?? page.tracks
        guard tracks.indices.contains(index), tracks[index].playable else { return }
        let uri = explicitOrder ? "rustify:filtered:" + page.uri : page.uri
        var payload: [String:Any] = ["uri":uri,"label":page.title,"tracks":tracks.map(encoded),"start":index,
            "context_order_known":originalOrder,"explicit_track_list":explicitOrder]
        if let startPositionMs, tracks[index].uri.hasPrefix("spotify:episode:"),
           startPositionMs > 0, startPositionMs < tracks[index].durationMs {
            payload["start_position_ms"] = startPositionMs
        }
        // A successful request is not proof of a changed device/context.
        // refreshPlayer observes the engine's real context and loads Mix there.
        _ = await send("play_context",payload)
    }

    private func mixPreferenceKey(for uri: String) -> String? {
        guard !uri.isEmpty, let account = currentUsername?.trimmingCharacters(in: .whitespacesAndNewlines).lowercased(),
              !account.isEmpty, authenticated else { return nil }
        let digest: (String) -> String = { value in
            SHA256.hash(data: Data(value.utf8)).map { String(format: "%02x", $0) }.joined()
        }
        // Preserve unattributed legacy preferences without assigning them
        // to whichever account happens to sign in next.
        return "mix.v2." + digest(account) + "." + digest(uri)
    }

    func mixOptions(for uri: String) -> MixOptions {
        guard let key = mixPreferenceKey(for: uri), let bytes = UserDefaults.standard.data(forKey: key),
              let options = try? JSONDecoder().decode(MixOptions.self, from: bytes) else { return MixOptions() }
        return options
    }

    private struct EqualizerCommit {
        let options: EqualizerOptions
        let persist: Bool
        let serial: UInt64
        let completion: CheckedContinuation<Bool, Never>
    }
    private var eqCommits: [EqualizerCommit] = []
    private var eqPreview: (options: EqualizerOptions, serial: UInt64)?
    private var eqWriter: Task<Void, Never>?

    private func discardQueuedEqualizerWork() {
        eqPreview = nil
        let pending = eqCommits
        eqCommits.removeAll()
        for commit in pending { commit.completion.resume(returning: false) }
    }

    func equalizerOptions() -> EqualizerOptions {
        guard let bytes = UserDefaults.standard.data(forKey: "equalizer"),
              let options = try? JSONDecoder().decode(EqualizerOptions.self, from: bytes) else {
            return EqualizerOptions()
        }
        return options.sanitized
    }

    @discardableResult
    func saveEqualizer(_ options: EqualizerOptions) async -> Bool {
        await enqueueEqualizerCommit(options.sanitized, persist: true)
    }

    // Live drag can update the real local DSP without writing preferences on
    // every sample. A single worker coalesces previews and orders final writes.
    func previewEqualizer(_ options: EqualizerOptions) {
        let serial = catalogSessionSerial
        guard accountActive(serial) else { return }
        eqPreview = (options.sanitized, serial)
        startEqualizerWriter()
    }

    private func applyEqualizer(_ options: EqualizerOptions) async {
        _ = await enqueueEqualizerCommit(options.sanitized, persist: false)
    }

    private func enqueueEqualizerCommit(_ options: EqualizerOptions, persist: Bool) async -> Bool {
        let serial = catalogSessionSerial
        guard accountActive(serial), !Task.isCancelled else { return false }
        return await withCheckedContinuation { continuation in
            // A commit supersedes any already queued older preview.
            eqPreview = nil
            eqCommits.append(EqualizerCommit(options: options, persist: persist, serial: serial, completion: continuation))
            startEqualizerWriter()
        }
    }

    private func startEqualizerWriter() {
        guard eqWriter == nil else { return }
        eqWriter = Task {
            while true {
                if !eqCommits.isEmpty {
                    let commit = eqCommits.removeFirst()
                    guard accountActive(commit.serial) else {
                        commit.completion.resume(returning: false)
                        continue
                    }
                    do {
                        let bytes = try JSONEncoder().encode(commit.options)
                        try await writeEqualizer(commit.options, serial: commit.serial)
                        guard accountActive(commit.serial) else {
                            commit.completion.resume(returning: false)
                            continue
                        }
                        if commit.persist { UserDefaults.standard.set(bytes, forKey: "equalizer") }
                        commit.completion.resume(returning: true)
                    } catch {
                        // Never restore a previous account's failed write to a new player.
                        if accountActive(commit.serial), !(error is CancellationError) {
                            let failure = error.localizedDescription
                            do {
                                try await writeEqualizer(equalizerOptions(), serial: commit.serial)
                                if accountActive(commit.serial) { self.error = "Equalizer change wasn’t applied. " + failure }
                            } catch {
                                if accountActive(commit.serial), !(error is CancellationError) {
                                    self.error = "Equalizer change failed and local audio settings could not be restored."
                                }
                            }
                        }
                        commit.completion.resume(returning: false)
                    }
                } else if let preview = eqPreview {
                    eqPreview = nil
                    if accountActive(preview.serial) { try? await writeEqualizer(preview.options, serial: preview.serial) }
                } else { break }
            }
            eqWriter = nil
        }
    }

    private func writeEqualizer(_ options: EqualizerOptions, serial: UInt64) async throws {
        let _: EmptyResult = try await catalogCall("equalizer_pro", payload: [
            "enabled": options.enabled, "gains": options.effectiveGains,
            "preamp": options.preamp as Any? ?? NSNull(), "effect": options.effect
        ], serial: serial)
    }

    // Read-only graph metadata, from the actual current local equalizer, not
    // a remote device and not from the spectrum.
    func equalizerGraphInfo() async throws -> EqualizerGraphInfo {
        try await catalogCall("equalizer_graph")
    }

    func transposeOptions() -> TransposeOptions {
        guard let bytes = UserDefaults.standard.data(forKey: "transpose"),
              let options = try? JSONDecoder().decode(TransposeOptions.self, from: bytes) else {
            return TransposeOptions()
        }
        return options
    }

    func saveTranspose(_ options: TransposeOptions) async {
        guard (-12...12).contains(options.all),
              options.songs.values.allSatisfy({ (-12...12).contains($0) }),
              let bytes = try? JSONEncoder().encode(options) else { return }
        UserDefaults.standard.set(bytes, forKey: "transpose")
        await applyTranspose(options)
    }

    private func applyTranspose(_ options: TransposeOptions) async {
        await send("transpose", ["all": options.all, "songs": options.songs])
    }

    func tempo(for uri: String) async throws -> TempoInfo {
        try await catalogCall("track_tempo", payload: ["uri": uri])
    }

    func setDJAutoSkip(_ enabled: Bool) async {
        UserDefaults.standard.set(enabled, forKey: "djAutoSkipVoice")
        await send("dj_auto_skip", ["enabled": enabled])
    }

    func proxyOptions() async throws -> ProxyOptions {
        try await service.call("proxy_get")
    }

    func spectrum() async throws -> SpectrumData {
        try await catalogCall("spectrum")
    }

    func applyProxy(_ options: ProxyOptions) async throws {
        // Proxy settings are also available while signed out.
        let serial = catalogSessionSerial
        guard !signOutPending, !Task.isCancelled else { throw CancellationError() }
        let payload: [String: Any] = [
            "mode": options.mode, "host": options.host, "port": options.port,
            "username": options.username, "password": options.password
        ]
        let _: EmptyResult = try await service.call("proxy_set", payload: payload)
        guard serial == catalogSessionSerial, !signOutPending, !Task.isCancelled else { throw CancellationError() }
        if accountActive(serial) { await didSignIn() }
    }

    func saveAudioQuality(_ index: Int) async {
        UserDefaults.standard.set(index, forKey: "audioQuality")
        await send("audio_quality", ["index": index])
    }

    func setAutoAdvance(_ enabled: Bool) async {
        UserDefaults.standard.set(enabled, forKey: "autoAdvance")
        await send("auto_advance", ["enabled": enabled])
    }

    func setAutoplay(_ enabled: Bool) async {
        UserDefaults.standard.set(enabled, forKey: "autoplay")
        await send("autoplay", ["enabled": enabled])
    }

    func setPodcastPace(_ requested: Double) async {
        let session = catalogSessionSerial
        guard let before = player, before.permitsPace, requested.isFinite,
              (0.5...3).contains(requested), !podcastPacePending, !connectTransferPending,
              accountActive(session) else { return }
        podcastPacePending = true
        MPRemoteCommandCenter.shared().changePlaybackRateCommand.isEnabled = false
        defer {
            if accountActive(session) {
                podcastPacePending = false
                if let player, !player.isRemotePlayback {
                    MPRemoteCommandCenter.shared().changePlaybackRateCommand.isEnabled = player.permitsPace
                }
            }
        }
        playbackClock.suspend()
        playbackReadSerial &+= 1
        do {
            let _: EmptyResult = try await catalogCall("podcast_pace", payload: [
                "pace": requested, "generation": before.playbackGeneration, "uri": before.track?.uri ?? ""
            ], serial: session)
            guard accountActive(session) else { return }
            UserDefaults.standard.set(requested, forKey: "podcastPace")
        } catch {
            guard accountActive(session), !(error is CancellationError) else { return }
            showPlaybackNotice(error.localizedDescription)
        }
        await refreshPlayer()
    }

    func seekRelative(_ seconds: Double) async {
        guard let state = player, state.isSpeech, state.permitsSeek, seconds.isFinite,
              state.durationMs > 0 else { return }
        let position = playbackClock.anchor.matches(state) ? playbackClock.anchor.position() : state.positionMs
        let next = min(Double(state.durationMs), max(0, Double(position) + seconds * 1000))
        guard player?.playbackGeneration == state.playbackGeneration, player?.track?.uri == state.track?.uri else { return }
        await send("seek", ["position_ms": next >= Double(state.durationMs) ? state.durationMs : UInt64(next), "expected_generation": state.playbackGeneration])
    }

    func requestDJ(_ action: String, text: String? = nil, requestID: String) async {
        djRequestSerial &+= 1
        var payload: [String: Any] = ["request_id": requestID, "request_serial": djRequestSerial]
        if let text { payload["text"] = text }
        await send(action, payload)
    }

    func cancelDJ(_ id: String) async {
        let serial = catalogSessionSerial
        do {
            let _: EmptyResult = try await catalogCall("dj_cancel", payload: ["request_id": id], serial: serial)
        } catch {
            if accountActive(serial), !(error is CancellationError) { showPlaybackNotice(error.localizedDescription) }
        }
    }

    func setSleepTimer(minutes: Int) {
        sleepUntil = Date().addingTimeInterval(TimeInterval(minutes * 60))
        sleepEndTrackURI = nil
        sleepEndTrackGeneration = nil
        sleepEndTrackFinishedSerial = nil
        sleepTimerDescription = "\(minutes) minutes"
    }

    func setSleepTimerForTrack() {
        guard let state = player, let uri = state.track?.uri else { return }
        sleepUntil = nil
        sleepEndTrackURI = uri
        sleepEndTrackGeneration = state.playbackGeneration
        sleepEndTrackFinishedSerial = state.finishedSerial
        sleepTimerDescription = "End of track"
        Task { await refreshPlayer() }
    }

    func clearSleepTimer() {
        sleepUntil = nil
        sleepEndTrackURI = nil
        sleepEndTrackGeneration = nil
        sleepEndTrackFinishedSerial = nil
        sleepTimerDescription = "Off"
    }

    private func accountPreferenceKey(_ namespace:String) -> String? {
        guard let username = currentUsername?.trimmingCharacters(in:.whitespacesAndNewlines).lowercased(),
              !username.isEmpty else { return nil }
        let digest = SHA256.hash(data:Data(username.utf8)).map { String(format:"%02x",$0) }.joined()
        // The old global preference is never attributed to a different
        // account. Preserve it in place rather than guessing its owner.
        return namespace + ".v2." + digest
    }

    private func blockedPreferenceKey() -> String? { accountPreferenceKey("blockedArtists") }

    func episodeOldestPreference(_ uri:String, defaultValue:Bool) -> Bool {
        guard let key = accountPreferenceKey("catalog.episodes.oldest") else { return defaultValue }
        let saved = UserDefaults.standard.dictionary(forKey:key) as? [String:Bool] ?? [:]
        return saved[uri] ?? defaultValue
    }

    func setEpisodeOldestPreference(_ uri:String,oldest:Bool) {
        guard let key = accountPreferenceKey("catalog.episodes.oldest") else { return }
        var saved = UserDefaults.standard.dictionary(forKey:key) as? [String:Bool] ?? [:]
        saved[uri] = oldest
        UserDefaults.standard.set(saved,forKey:key)
    }

    func toggleBlockedArtist(_ uri:String) async {
        let serial = catalogSessionSerial
        guard accountActive(serial), !blockedMutationPending, uri.hasPrefix("spotify:artist:") else { return }
        guard let key = blockedPreferenceKey() else {
            self.error = "Your account identity is unavailable. Sign in to manage your local block list."
            return
        }
        blockedMutationPending = true
        defer { if accountActive(serial) { blockedMutationPending = false } }
        var updated = blockedArtistURIs
        if !updated.insert(uri).inserted { updated.remove(uri) }
        guard await send("blocked_artists",["uris":updated.sorted()]), accountActive(serial) else { return }
        UserDefaults.standard.set(updated.sorted(),forKey:key)
        blockedArtistURIs = updated
    }

    private struct MixProfileResult: Decodable { let accepted: Bool }

    private func resetMixProfileState() {
        observedMixContext = nil
        pendingMixProfiles.removeAll()
        mixRetryAt.removeAll()
    }

    private func reserveMixProfile(_ uri: String) -> UInt64 {
        mixProfileSerial &+= 1
        let revision = mixProfileSerial
        pendingMixProfiles[uri] = revision
        return revision
    }

    /// Save only a preference the bridge accepted for this exact account and
    /// context. The bridge stores inactive profiles without ever mixing a
    /// remote device or fetching media. Later local playback uses that profile.
    @discardableResult
    func saveMix(_ options: MixOptions, for uri: String) async -> Bool {
        let account = catalogSessionSerial
        guard accountActive(account), let key = mixPreferenceKey(for: uri),
              let bytes = try? JSONEncoder().encode(options) else {
            showPlaybackNotice("Sign in to save Mix settings for this context.")
            return false
        }
        let revision = reserveMixProfile(uri)
        let accepted = await submitMixProfile(options, uri: uri, account: account,
                                              revision: revision, persistence: (key, bytes))
        if accepted, player?.isRemotePlayback == false, player?.contextUri == uri {
            await refreshPlayer()
        }
        return accepted && accountActive(account)
    }

    func previewMix(first: Track, second: Track, options: MixPairOptions,
                    audition: Bool = false) async throws -> MixPreview {
        var payload: [String: Any] = encoded(options)
        payload["first"] = encoded(first)
        payload["second"] = encoded(second)
        return try await catalogCall(audition ? "mix_audition" : "mix_preview", payload: payload)
    }

    private func observeMixContext(_ state: PlayerSnapshot, account: UInt64) {
        guard accountActive(account), !state.isRemotePlayback, state.track != nil,
              !state.contextUri.isEmpty, mixPreferenceKey(for: state.contextUri) != nil else {
            observedMixContext = nil
            return
        }
        let uri = state.contextUri
        guard observedMixContext != uri, (mixRetryAt[uri] ?? 0) <= PlaybackMonotonicTime.now() else { return }
        observedMixContext = uri
        // A more recent explicit save is the desired profile; do not send
        // an old saved value from the same context while that save is pending.
        guard pendingMixProfiles[uri] == nil else { return }
        let options = mixOptions(for: uri)
        let revision = reserveMixProfile(uri)
        Task { @MainActor [weak self] in
            _ = await self?.submitMixProfile(options, uri: uri, account: account,
                                             revision: revision, persistence: nil)
        }
    }

    private func submitMixProfile(_ options: MixOptions, uri: String, account: UInt64, revision: UInt64,
                                  persistence: (String, Data)?) async -> Bool {
        guard accountActive(account), pendingMixProfiles[uri] == revision else { return false }
        defer {
            if accountActive(account), pendingMixProfiles[uri] == revision {
                pendingMixProfiles.removeValue(forKey: uri)
            }
        }
        do {
            let reply: MixProfileResult = try await catalogCall("mix_prepare", payload: [
                "uri": uri, "profile_revision": revision, "enabled": options.enabled,
                "preset": options.preset, "bars": options.bars, "beatmatch": options.beatmatch,
                "pairs": options.pairs.mapValues { encoded($0) }
            ], serial: account)
            guard accountActive(account), pendingMixProfiles[uri] == revision else { return false }
            guard reply.accepted else {
                throw RustServiceError.response("A newer Mix setting has already been applied.")
            }
            if let (key, bytes) = persistence { UserDefaults.standard.set(bytes, forKey: key) }
            mixRetryAt.removeValue(forKey: uri)
            return true
        } catch {
            guard accountActive(account), pendingMixProfiles[uri] == revision, !(error is CancellationError) else { return false }
            if observedMixContext == uri {
                observedMixContext = nil
                // A failed refresh must not repeatedly call the bridge every
                // 750 ms; retry only after a bounded interval or explicit Save.
                mixRetryAt[uri] = PlaybackMonotonicTime.now() + 10
            }
            showPlaybackNotice(error.localizedDescription)
            return false
        }
    }

    func dismissPlaybackNotice() { playbackNoticeSerial &+= 1; playbackNotice = nil }

    private func showPlaybackNotice(_ message: String) {
        playbackNoticeSerial &+= 1
        let version = playbackNoticeSerial
        playbackNotice = message
        Task { @MainActor in
            try? await Task.sleep(for: .seconds(8))
            if playbackNoticeSerial == version { playbackNotice = nil }
        }
    }

    @discardableResult
    func send(_ action: String, _ payload: [String: Any] = [:]) async -> Bool {
        let serial = catalogSessionSerial
        guard accountActive(serial) else { return false }
        let transport = ["toggle_pause","pause","next","previous","seek","shuffle","repeat","volume","queue_add","queue_next","queue_move","play_upcoming","ab_repeat","play_track","play_context","dj_start","dj_request","dj_more"].contains(action)
        if transport && connectTransferPending {
            showPlaybackNotice("Wait for the selected device to confirm playback.")
            return false
        }
        if transport && activeTransportCommands > 0 && player?.isRemotePlayback == true {
            showPlaybackNotice("The preceding Spotify command is still pending.")
            return false
        }
        var request = payload
        if transport {
            activeTransportCommands += 1
            playbackReadSerial &+= 1
            if ["toggle_pause","pause","next","previous","seek","play_track","play_context","play_upcoming","ab_repeat"].contains(action) {
                playbackClock.suspend()
            }
            if let player {
                request["expected_device_id"] = player.remoteDeviceId ?? ""
                if action == "seek" && request["expected_generation"] == nil {
                    request["expected_generation"] = player.playbackGeneration
                }
            }
        }
        defer { if transport && accountActive(serial) { activeTransportCommands = max(0,activeTransportCommands - 1) } }
        do {
            let _: EmptyResult = try await catalogCall(action,payload:request,serial:serial)
            await refreshPlayer()
            return accountActive(serial)
        } catch {
            guard accountActive(serial), !(error is CancellationError) else { return false }
            if transport {
                await refreshPlayer()
                if accountActive(serial), error.localizedDescription != "DJ request cancelled" { showPlaybackNotice(error.localizedDescription) }
            } else { self.error = error.localizedDescription }
            return false
        }
    }

    func signOut() async {
        guard !signOutPending else { return }
        signOutPending = true
        signOutWarning = nil
        error = nil
        catalogSessionSerial &+= 1
        authenticated = false
        currentUsername = nil
        loginTask?.cancel(); loginTask = nil; loginAttempt = nil; deviceCode = nil
        playerTask?.cancel(); playerTask = nil
        playbackReadSerial &+= 1; playbackClock.suspend()
        activeTransportCommands = 0; connectTransferPending = false; podcastPacePending = false
        finishBackgroundDownloadTask()
        MPNowPlayingInfoCenter.default().nowPlayingInfo = nil
        lastNowPlaying = ""
        player = nil
        resetAccountCatalog()
        dismissPlaybackNotice(); clearSleepTimer()
        defer { signOutPending = false; busy = false }
        do {
            let result: SessionResult = try await service.call("logout")
            if result.logoutCompleted == false { signOutWarning = result.logoutWarning ?? "Could not remove the saved session. Retry sign-out." }
        } catch {
            signOutWarning = error is CancellationError ? "Sign-out was not confirmed. Retry sign-out." : error.localizedDescription
        }
    }

    func refreshPlaybackClock() async { await refreshPlayer() }

    func queueDidAppear(_ id: UUID) {
        let account = catalogSessionSerial
        guard accountActive(account) else { return }
        queuePresentation = (id, account)
    }

    func queueDidDisappear(_ id: UUID) {
        if queuePresentation?.id == id { queuePresentation = nil }
        if let notice = queueNotice, notice.id == id {
            // Do not leave a dismissed sheet's read error above another view.
            if playbackNoticeSerial == notice.version { dismissPlaybackNotice() }
            queueNotice = nil
        }
    }

    private func queueIsVisible(account: UInt64) -> Bool {
        accountActive(account) && queuePresentation?.account == account &&
            UIApplication.shared.applicationState == .active
    }

    // Only the user's opening of this sheet is an explicit queue request.
    // Subsequent observations are scheduled by player_state's cache policy.
    func refreshRemoteQueueOnOpen(_ id: UUID) async {
        let account = catalogSessionSerial
        guard queuePresentation?.id == id, queueIsVisible(account: account),
              player?.isRemotePlayback == true, !Task.isCancelled else { return }
        do {
            let _: EmptyResult = try await catalogCall("connect_queue_refresh", serial: account)
            // The regular player poll will observe the completed cache fill.
        } catch {
            guard queuePresentation?.id == id, queueIsVisible(account: account),
                  player?.isRemotePlayback == true, !Task.isCancelled, !(error is CancellationError) else { return }
            showPlaybackNotice(error.localizedDescription)
            queueNotice = (id, playbackNoticeSerial)
        }
    }

    private func refreshPlayer() async {
        let account = catalogSessionSerial
        guard accountActive(account) else { return }
        playbackReadSerial &+= 1
        let serial = playbackReadSerial
        do {
            let state: PlayerSnapshot = try await catalogCall("player_state", payload: [
                "mix_whole_track": sleepEndTrackURI != nil,
                "queue_visible": queueIsVisible(account: account)
            ], serial: account)
            guard accountActive(account), serial == playbackReadSerial else { return }
            player = state
            observePlaybackError(state)
            observeMixContext(state, account: account)
            // A remote device belongs to the system that is actually producing audio,
            // not this iPhone's lock-screen/audio-session widget.
            if !state.isRemotePlayback { updateNowPlaying(state) }
            else {
                let commands = MPRemoteCommandCenter.shared()
                commands.playCommand.isEnabled = false
                commands.pauseCommand.isEnabled = false
                commands.nextTrackCommand.isEnabled = false
                commands.previousTrackCommand.isEnabled = false
                commands.togglePlayPauseCommand.isEnabled = false
                commands.changePlaybackPositionCommand.isEnabled = false
                commands.skipForwardCommand.isEnabled = false
                commands.skipBackwardCommand.isEnabled = false
                commands.changePlaybackRateCommand.isEnabled = false
                if !lastNowPlaying.isEmpty {
                    MPNowPlayingInfoCenter.default().nowPlayingInfo = nil
                    lastNowPlaying = ""
                }
            }
            let timeExpired = sleepUntil.map { Date() >= $0 } ?? false
            let trackEnded = sleepEndTrackURI.map { uri in
                // The remote command generation can change on a public state
                // refresh without a new occurrence. Only use generation as an
                // end-of-track signal for the local player.
                let advanced = (!state.isRemotePlayback && state.playbackGeneration != sleepEndTrackGeneration) ||
                    state.finishedSerial != sleepEndTrackFinishedSerial ||
                    state.track?.uri != uri
                // A mixed handover starts the next track while the old tail is still audible.
                return advanced && state.mixingFromURI != uri
            } ?? false
            if timeExpired || trackEnded {
                clearSleepTimer()
                if state.isTransportOn {
                    if state.isRemotePlayback { await send("pause") }
                    else { await setLocalPlaybackPaused(state, paused: true) }
                }
            }
        } catch { if accountActive(account), serial == playbackReadSerial, !(error is CancellationError) { self.error = error.localizedDescription } }
    }

    private func observePlaybackError(_ state: PlayerSnapshot) {
        guard let message = state.error, !message.isEmpty else {
            lastLegacyPlaybackError = nil
            return
        }
        if let serial = state.errorSerial {
            guard lastPlaybackErrorSerial != serial else { return }
            lastPlaybackErrorSerial = serial
        } else {
            guard lastLegacyPlaybackError != message else { return }
            lastLegacyPlaybackError = message
        }
        showPlaybackNotice(message)
    }

    private func setLocalPlaybackPaused(_ state: PlayerSnapshot, paused: Bool) async {
        let serial = catalogSessionSerial
        guard accountActive(serial), !state.isRemotePlayback, state.track != nil else { return }
        playbackReadSerial &+= 1
        playbackClock.suspend()
        do {
            let _: EmptyResult = try await catalogCall(paused ? "pause_local" : "resume_local", payload: [
                "expected_generation": state.playbackGeneration
            ], serial: serial)
        } catch {
            guard accountActive(serial), !(error is CancellationError) else { return }
            // The engine may have moved to another track or output. Never
            // retry a stale audio-session command as a toggle or remote write.
            showPlaybackNotice(error.localizedDescription)
        }
        if accountActive(serial) { await refreshPlayer() }
    }

    private func installRemoteCommands() {
        let commands = MPRemoteCommandCenter.shared()
        commands.playCommand.removeTarget(nil)
        commands.pauseCommand.removeTarget(nil)
        commands.nextTrackCommand.removeTarget(nil)
        commands.previousTrackCommand.removeTarget(nil)
        commands.togglePlayPauseCommand.removeTarget(nil)
        commands.changePlaybackPositionCommand.removeTarget(nil)
        commands.skipForwardCommand.removeTarget(nil)
        commands.skipBackwardCommand.removeTarget(nil)
        commands.changePlaybackRateCommand.removeTarget(nil)
        commands.skipForwardCommand.preferredIntervals = [15]
        commands.skipBackwardCommand.preferredIntervals = [15]
        commands.changePlaybackRateCommand.supportedPlaybackRates = [0.5, 0.75, 1, 1.25, 1.5, 1.75, 2, 2.5, 3]
        commands.playCommand.isEnabled = false
        commands.pauseCommand.isEnabled = false
        commands.nextTrackCommand.isEnabled = false
        commands.previousTrackCommand.isEnabled = false
        commands.togglePlayPauseCommand.isEnabled = false
        commands.changePlaybackPositionCommand.isEnabled = false
        commands.skipForwardCommand.isEnabled = false
        commands.skipBackwardCommand.isEnabled = false
        commands.changePlaybackRateCommand.isEnabled = false
        commands.playCommand.addTarget { [weak self] _ in
            guard let self else { return .commandFailed }
            Task { @MainActor in
                if let state = self.player, !state.isRemotePlayback, !state.isTransportOn {
                    await self.setLocalPlaybackPaused(state, paused: false)
                }
            }
            return .success
        }
        commands.pauseCommand.addTarget { [weak self] _ in
            guard let self else { return .commandFailed }
            Task { @MainActor in
                if let state = self.player, !state.isRemotePlayback, state.isTransportOn {
                    await self.setLocalPlaybackPaused(state, paused: true)
                }
            }
            return .success
        }
        commands.nextTrackCommand.addTarget { [weak self] _ in
            guard let self else { return .commandFailed }
            Task { @MainActor in if self.player?.isRemotePlayback == false { await self.send("next") } }
            return .success
        }
        commands.previousTrackCommand.addTarget { [weak self] _ in
            guard let self else { return .commandFailed }
            Task { @MainActor in if self.player?.isRemotePlayback == false { await self.send("previous") } }
            return .success
        }
        commands.togglePlayPauseCommand.addTarget { [weak self] _ in
            guard let self else { return .commandFailed }
            Task { @MainActor in if self.player?.isRemotePlayback == false { await self.send("toggle_pause") } }
            return .success
        }
        commands.changePlaybackPositionCommand.addTarget { [weak self] event in
            guard let self, let event = event as? MPChangePlaybackPositionCommandEvent else { return .commandFailed }
            guard event.positionTime.isFinite, event.positionTime >= 0 else { return .commandFailed }
            Task { @MainActor in
                guard let state = self.player, !state.isRemotePlayback, state.permitsSeek, state.durationMs > 0 else { return }
                let seconds = min(Double(state.durationMs) / 1000, event.positionTime)
                await self.send("seek", ["position_ms": seconds >= Double(state.durationMs) / 1000 ? state.durationMs : UInt64(seconds * 1000), "expected_generation": state.playbackGeneration])
            }
            return .success
        }
        commands.skipForwardCommand.addTarget { [weak self] _ in
            guard let self else { return .commandFailed }
            Task { @MainActor in if self.player?.isRemotePlayback == false { await self.seekRelative(15) } }
            return .success
        }
        commands.skipBackwardCommand.addTarget { [weak self] _ in
            guard let self else { return .commandFailed }
            Task { @MainActor in if self.player?.isRemotePlayback == false { await self.seekRelative(-15) } }
            return .success
        }
        commands.changePlaybackRateCommand.addTarget { [weak self] event in
            guard let self, let event = event as? MPChangePlaybackRateCommandEvent else { return .commandFailed }
            Task { @MainActor in await self.setPodcastPace(Double(event.playbackRate)) }
            return .success
        }
    }

    private func installAudioObservers() {
        guard audioObservers.isEmpty else { return }
        let center = NotificationCenter.default
        audioObservers.append(center.addObserver(forName: AVAudioSession.interruptionNotification,
                                                  object: AVAudioSession.sharedInstance(), queue: .main) { [weak self] notice in
            guard let kind = notice.userInfo?[AVAudioSessionInterruptionTypeKey] as? UInt,
                  kind == AVAudioSession.InterruptionType.began.rawValue else { return }
            Task { @MainActor [weak self] in
                guard let self, let state = self.player, state.isTransportOn, !state.isRemotePlayback else { return }
                await self.setLocalPlaybackPaused(state, paused: true)
            }
        })
        audioObservers.append(center.addObserver(forName: AVAudioSession.routeChangeNotification,
                                                  object: AVAudioSession.sharedInstance(), queue: .main) { [weak self] notice in
            guard let raw = notice.userInfo?[AVAudioSessionRouteChangeReasonKey] as? UInt,
                  let reason = AVAudioSession.RouteChangeReason(rawValue: raw) else { return }
            Task { @MainActor [weak self] in
                guard let self, let state = self.player, state.track != nil,
                      state.isTransportOn, !state.isRemotePlayback else { return }
                switch reason {
                case .oldDeviceUnavailable:
                    // Unplugging headphones must not restart playback through the speaker.
                    await self.setLocalPlaybackPaused(state, paused: true)
                case .newDeviceAvailable, .override, .routeConfigurationChange:
                    await self.send("reload_audio")
                default:
                    break
                }
            }
        })
    }

    private func installLifecycleObservers() {
        guard lifecycleObservers.isEmpty else { return }
        let center = NotificationCenter.default
        lifecycleObservers.append(center.addObserver(forName: UIApplication.didEnterBackgroundNotification,
                                                      object: nil, queue: .main) { [weak self] _ in
            Task { @MainActor [weak self] in
                guard let self else { return }
                self.playbackClock.suspend()
                let _: EmptyResult? = try? await self.service.call("connect_foreground", payload:["visible":false])
                self.updateBackgroundDownloadTask()
                await self.loadOffline()
            }
        })
        lifecycleObservers.append(center.addObserver(forName: UIApplication.willEnterForegroundNotification,
                                                      object: nil, queue: .main) { [weak self] _ in
            Task { @MainActor [weak self] in
                guard let self else { return }
                let _: EmptyResult? = try? await self.service.call("connect_foreground", payload:["visible":true])
                self.finishBackgroundDownloadTask()
                self.backgroundDownloadExpired = false
                await self.loadOffline()
                await self.refreshPlayer()
            }
        })
    }

    private func updateBackgroundDownloadTask() {
        guard UIApplication.shared.applicationState == .background,
              offline?.active != nil, !backgroundDownloadExpired else {
            finishBackgroundDownloadTask()
            return
        }
        guard backgroundDownloadTask == .invalid else { return }
        backgroundDownloadTask = UIApplication.shared.beginBackgroundTask(withName: "Rustify download") { [weak self] in
            Task { @MainActor [weak self] in
                guard let self else { return }
                self.backgroundDownloadExpired = true
                // The Rust job can resume only while iOS gives this process execution time.
                let _: EmptyResult? = try? await self.service.call("offline_cancel")
                self.finishBackgroundDownloadTask()
            }
        }
        guard backgroundDownloadTask != .invalid else { return }
        backgroundDownloadMonitor?.cancel()
        backgroundDownloadMonitor = Task {
            while !Task.isCancelled {
                try? await Task.sleep(for: .seconds(3))
                guard !Task.isCancelled else { return }
                await loadOffline()
            }
        }
    }

    private func finishBackgroundDownloadTask() {
        backgroundDownloadMonitor?.cancel()
        backgroundDownloadMonitor = nil
        guard backgroundDownloadTask != .invalid else { return }
        UIApplication.shared.endBackgroundTask(backgroundDownloadTask)
        backgroundDownloadTask = .invalid
    }

    private func updateNowPlaying(_ state: PlayerSnapshot) {
        let controls = MPRemoteCommandCenter.shared()
        let hasTrack = state.track != nil && !state.isRemotePlayback
        let speech = hasTrack && state.isSpeech
        controls.playCommand.isEnabled = hasTrack && state.permitsToggle
        controls.pauseCommand.isEnabled = hasTrack && state.permitsToggle
        controls.nextTrackCommand.isEnabled = hasTrack && state.permitsNext
        controls.previousTrackCommand.isEnabled = hasTrack && state.permitsPrevious
        controls.togglePlayPauseCommand.isEnabled = hasTrack && state.permitsToggle
        controls.changePlaybackPositionCommand.isEnabled = hasTrack && state.permitsSeek && state.durationMs > 0
        controls.skipForwardCommand.isEnabled = speech && state.permitsSeek && state.durationMs > 0
        controls.skipBackwardCommand.isEnabled = speech && state.permitsSeek && state.durationMs > 0
        controls.changePlaybackRateCommand.isEnabled = state.permitsPace && !podcastPacePending
        guard let track = state.track else {
            MPNowPlayingInfoCenter.default().nowPlayingInfo = nil
            lastNowPlaying = ""
            return
        }
        let playbackRate = state.playing && !state.loading ? (state.verifiedPlaybackRate ?? 0) : 0
        let identity = "\(track.uri):\(state.positionMs):\(state.durationMs):\(playbackRate)"
        if identity != lastNowPlaying || state.playing {
            MPNowPlayingInfoCenter.default().nowPlayingInfo = [
                MPMediaItemPropertyTitle: track.title,
                MPMediaItemPropertyArtist: track.artistNames,
                MPMediaItemPropertyPlaybackDuration: Double(state.durationMs) / 1000,
                MPNowPlayingInfoPropertyElapsedPlaybackTime: Double(state.positionMs) / 1000,
                MPNowPlayingInfoPropertyPlaybackRate: playbackRate
            ]
            lastNowPlaying = identity
        }
    }
}

// A presentation-only anchor. The Rust engine remains the authority; UI ticks
// never issue bridge calls and never mutate the player's real position.
// Process-local monotonic time; never inspect a device uptime or a wall clock.
enum PlaybackMonotonicTime {
    private static let clock = ContinuousClock()
    private static let origin = clock.now
    static func now() -> TimeInterval {
        let start = origin
        let components = start.duration(to: clock.now).components
        return Double(components.seconds) + Double(components.attoseconds) / 1e18
    }
}

struct PlaybackClockAnchor: Equatable {
    let uri: String?
    let generation: UInt64?
    let confirmedMs: UInt64
    let durationMs: UInt64
    let measuredAt: TimeInterval
    let correctionMs: Double
    let advancing: Bool
    let rate: Double

    static let empty = Self(uri: nil, generation: nil, confirmedMs: 0, durationMs: 0,
                            measuredAt: 0, correctionMs: 0, advancing: false, rate: 1)
    static let maximumProjection: TimeInterval = 1.10

    func position(at time: TimeInterval = PlaybackMonotonicTime.now()) -> UInt64 {
        guard advancing else { return durationMs == 0 ? confirmedMs : min(confirmedMs, durationMs) }
        let elapsed = min(Self.maximumProjection, max(0, time - measuredAt))
        let correction = correctionMs * max(0, 1 - elapsed / 0.35)
        let projected = max(0, Double(confirmedMs) + elapsed * rate * 1000 + correction)
        let maximum = min(Double(durationMs), Double(confirmedMs) + Self.maximumProjection * rate * 1000)
        let bounded = min(projected, maximum)
        return bounded >= Double(UInt64.max) ? .max : UInt64(bounded)
    }

    func stillAdvancing(at time: TimeInterval = PlaybackMonotonicTime.now()) -> Bool {
        advancing && time < measuredAt + Self.maximumProjection && position(at: time) < durationMs
    }

    func matches(_ state: PlayerSnapshot) -> Bool {
        uri == state.track?.uri && generation == state.playbackGeneration && uri != nil
    }
}

@MainActor
final class PlaybackPresentationClock: ObservableObject {
    @Published private(set) var anchor = PlaybackClockAnchor.empty
    private var previous: (uri: String, generation: UInt64, device: String?, position: UInt64, time: TimeInterval, running: Bool, rate: Double?)?
    private var progressConfirmed = false

    func accept(_ state: PlayerSnapshot?, allowsPrediction: Bool = true,
                receivedAt now: TimeInterval = PlaybackMonotonicTime.now()) {
        guard let state, let uri = state.track?.uri else {
            previous = nil; progressConfirmed = false
            if anchor != .empty { anchor = .empty }
            return
        }
        let old = previous
        let position = state.durationMs == 0 ? state.positionMs : min(state.positionMs, state.durationMs)
        let running = state.playing && !state.loading && state.error == nil
        let verifiedRate = state.verifiedPlaybackRate
        let rate = verifiedRate ?? 1
        let same = old?.uri == uri && old?.generation == state.playbackGeneration &&
            old?.device == state.remoteDeviceId && old?.rate == verifiedRate
        let elapsed = same ? max(0, now - (old?.time ?? now)) : 0
        let delta = same ? Double(position) - Double(old?.position ?? position) : 0
        // Closely spaced status/volume replies can legally share a single Rust
        // position. They shouldn't toggle a confirmed clock on and off.
        let reasonableProgress = same && old?.running == true && elapsed <= 2.0 &&
            delta > 0 && abs(delta - elapsed * rate * 1000) <= max(180, elapsed * rate * 650)
        if !same || !running || !allowsPrediction || old?.running != true {
            progressConfirmed = false
        } else if reasonableProgress {
            progressConfirmed = true
        } else if delta < 0 || delta > 0 || elapsed >= 0.14 {
            // Backward/large seeks, a stalled output, or a discontinuity.
            progressConfirmed = false
        }
        let mayRun = running && allowsPrediction && verifiedRate != nil && progressConfirmed &&
            state.durationMs > 0 && position < state.durationMs
        let projected = Double(anchor.position(at: now))
        let difference = projected - Double(position)
        let continuous = same && anchor.advancing && mayRun && abs(difference) <= 110
        anchor = PlaybackClockAnchor(uri: uri, generation: state.playbackGeneration,
                                     confirmedMs: position, durationMs: state.durationMs,
                                     measuredAt: now, correctionMs: continuous ? difference : 0,
                                     advancing: mayRun, rate: rate)
        // Keep the age of an unchanged position (rather than extending a stale
        // anchor indefinitely via several simultaneous metadata responses).
        if !same || old?.running != running || delta != 0 || old == nil {
            previous = (uri, state.playbackGeneration, state.remoteDeviceId, position, now, running, verifiedRate)
        }
    }

    func suspend(at now: TimeInterval = PlaybackMonotonicTime.now()) {
        previous = nil; progressConfirmed = false
        guard anchor.uri != nil else { return }
        anchor = PlaybackClockAnchor(uri: anchor.uri, generation: anchor.generation,
                                     confirmedMs: anchor.position(at: now), durationMs: anchor.durationMs,
                                     measuredAt: now, correctionMs: 0, advancing: false, rate: anchor.rate)
    }
}

// The renderer is hosted only around the moving bar/active lyric, never around
// a song catalog or a whole ScrollView. It reads monotonic time, not wall time.
struct PlaybackVisualPosition<Content: View>: View {
    @ObservedObject var clock: PlaybackPresentationClock
    @Environment(\.scenePhase) private var scenePhase
    @Environment(\.nativePlaybackLowPower) private var playbackLowPower
    @State private var expiredSample: PlaybackClockAnchor?
    let fallbackMs: UInt64
    let uri: String?
    let generation: UInt64?
    var interactivelyPaused = false
    var minimumInterval: TimeInterval = 1.0 / 30.0
    @ViewBuilder let content: (UInt64) -> Content

    var body: some View {
        let sample = clock.anchor
        let matches = uri != nil && sample.uri == uri && sample.generation == generation
        // Scope this to our presentation clock; system scroll/video refresh
        // remains under iOS control. The clock and authoritative position are
        // unchanged, only the requested visual cadence is capped.
        let interval = playbackLowPower ? max(minimumInterval, 1.0 / 30.0) : minimumInterval
        TimelineView(.animation(minimumInterval: interval,
                                paused: scenePhase != .active || interactivelyPaused || !matches ||
                                    !sample.advancing || expiredSample == sample)) { _ in
            let position = scenePhase == .active ? sample.position() : sample.confirmedMs
            content(matches ? position : fallbackMs)
        }
        .task(id: sample) {
            expiredSample = nil
            guard sample.advancing else { return }
            let wait = max(0, sample.measuredAt + PlaybackClockAnchor.maximumProjection - PlaybackMonotonicTime.now())
            do { try await Task.sleep(for: .seconds(wait)) } catch { return }
            guard !Task.isCancelled else { return }
            expiredSample = sample
        }
    }
}

private func encoded<T: Encodable>(_ item: T) -> [String: Any] {
    guard let data = try? JSONEncoder().encode(item),
          let object = try? JSONSerialization.jsonObject(with: data),
          let value = object as? [String: Any] else { return [:] }
    return value
}
