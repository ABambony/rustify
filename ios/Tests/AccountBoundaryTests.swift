import Foundation

// A synthetic C boundary exercises the real RustService implementation.
// It never creates an account, opens a provider endpoint, accesses a
// credential or fetches audio. Every identifier is invented test metadata.
private final class Fixture: @unchecked Sendable {
    let readStarted = DispatchSemaphore(value: 0)
    let releaseRead = DispatchSemaphore(value: 0)
    private let lock = NSLock()
    private var epoch: UInt64 = 0
    private var authenticated = false
    private var stagedAttempt: String?
    private var requests: [(String, UInt64)] = []

    func observed(_ action: String) -> [UInt64] {
        lock.lock(); defer { lock.unlock() }
        return requests.filter { $0.0 == action }.map(\.1)
    }

    func waitForOldRead() -> Bool {
        readStarted.wait(timeout: .now() + 5) == .success
    }

    func request(_ action: String, _ payload: [String: Any]) -> String {
        let incoming = (payload["account_epoch"] as? NSNumber)?.uint64Value
        lock.lock()
        guard let incoming else {
            lock.unlock()
            return "{\"ok\":false,\"error\":\"missing account epoch\"}"
        }
        requests.append((action, incoming))
        guard incoming == epoch else {
            lock.unlock()
            return "{\"ok\":false,\"error\":\"stale account epoch\"}"
        }
        switch action {
        case "restore":
            epoch = 1
            authenticated = true
            lock.unlock()
            return "{\"ok\":true,\"data\":{\"authenticated\":true,\"username\":\"fixture-a\",\"account_epoch\":1}}"
        case "slow_read":
            lock.unlock()
            readStarted.signal()
            guard releaseRead.wait(timeout: .now() + 5) == .success else {
                return "{\"ok\":false,\"error\":\"fixture timed out\"}"
            }
            return "{\"ok\":true,\"data\":{\"saved\":[\"private-old-fixture-a\"]}}"
        case "logout":
            epoch += 1
            authenticated = false
            stagedAttempt = nil
            let current = epoch
            lock.unlock()
            if current == 4 {
                return "{\"ok\":true,\"data\":{\"authenticated\":false,\"account_epoch\":4,\"logout_completed\":false,\"logout_warning\":\"Synthetic Keychain deletion failure\"}}"
            }
            return "{\"ok\":true,\"data\":{\"authenticated\":false,\"account_epoch\":\(current),\"logout_completed\":true}}"
        case "login_poll":
            guard !authenticated, let id = payload["attempt_id"] as? String else {
                lock.unlock()
                return "{\"ok\":false,\"error\":\"invalid sign-in attempt\"}"
            }
            // Approval is only staged. It must not create an account epoch,
            // make private account data available, or commit the session.
            stagedAttempt = id
            let current = epoch
            lock.unlock()
            return "{\"ok\":true,\"data\":{\"status\":\"approved\",\"account_epoch\":\(current)}}"
        case "login_cancel":
            if stagedAttempt == (payload["attempt_id"] as? String) { stagedAttempt = nil }
            let current = epoch
            let signedIn = authenticated
            lock.unlock()
            return "{\"ok\":true,\"data\":{\"authenticated\":\(signedIn),\"account_epoch\":\(current)}}"
        case "login_accept":
            guard !authenticated, let id = payload["attempt_id"] as? String, stagedAttempt == id else {
                lock.unlock()
                return "{\"ok\":false,\"error\":\"sign-in attempt is no longer current\"}"
            }
            stagedAttempt = nil
            authenticated = true
            epoch += 1
            let current = epoch
            lock.unlock()
            return "{\"ok\":true,\"data\":{\"authenticated\":true,\"username\":\"fixture-b\",\"account_epoch\":\(current)}}"
        default:
            let signedIn = authenticated
            lock.unlock()
            guard signedIn else { return "{\"ok\":false,\"error\":\"Sign in first\"}" }
            return "{\"ok\":true,\"data\":{\"saved\":[\"new-account-fixture-b\"]}}"
        }
    }
}

private let fixture = Fixture()

func rustify_ios_new() -> UnsafeMutableRawPointer? { UnsafeMutableRawPointer(bitPattern: 1) }
func rustify_ios_string_free(_ raw: UnsafeMutablePointer<CChar>) { free(raw) }
func rustify_ios_request(_ bridge: UnsafeMutableRawPointer, _ action: UnsafePointer<CChar>, _ input: UnsafePointer<CChar>) -> UnsafeMutablePointer<CChar>? {
    guard let object = try? JSONSerialization.jsonObject(with: Data(String(cString: input).utf8)),
          let payload = object as? [String: Any] else { return nil }
    return strdup(fixture.request(String(cString: action), payload))
}

private func decode<T: Decodable>(_ type: T.Type, _ raw: [String: Any]) throws -> T {
    try JSONDecoder().decode(T.self, from: JSONSerialization.data(withJSONObject: raw))
}

@main
struct AccountBoundaryTests {
    static func main() async throws {
        let service = RustService.shared
        let first: SessionResult = try await service.call("restore")
        precondition(first.accountEpoch == 1 && first.username == "fixture-a")

        let old = Task.detached { () -> Bool in
            do {
                let _: SavedStatus = try await service.call("slow_read")
                return false
            } catch is CancellationError {
                return true
            } catch { return false }
        }
        let started = await Task.detached { fixture.waitForOldRead() }.value
        precondition(started, "Old request never started")
        let signedOut: SessionResult = try await service.call("logout")
        precondition(!signedOut.authenticated && signedOut.accountEpoch == 2)
        fixture.releaseRead.signal()
        let rejected = await old.value
        precondition(rejected, "A private response from the previous account escaped")

        let approval: PollResult = try await service.call("login_poll", payload: ["attempt_id":"synthetic-one"])
        precondition(approval.status == "approved" && approval.accountEpoch == 2)
        do {
            let _: SavedStatus = try await service.call("saved_status")
            preconditionFailure("Staged login exposed account data before acceptance")
        } catch RustServiceError.response(let message) {
            precondition(message == "Sign in first")
        }
        let canceled: SessionResult = try await service.call("login_cancel", payload: ["attempt_id":"synthetic-one"])
        precondition(!canceled.authenticated && canceled.accountEpoch == 2)
        do {
            let _: SessionResult = try await service.call("login_accept", payload: ["attempt_id":"synthetic-one"])
            preconditionFailure("A canceled approval was accepted")
        } catch RustServiceError.response(let message) {
            precondition(message == "sign-in attempt is no longer current")
        }
        let nextApproval: PollResult = try await service.call("login_poll", payload: ["attempt_id":"synthetic-two"])
        precondition(nextApproval.status == "approved" && nextApproval.accountEpoch == 2)
        let staleCancel: SessionResult = try await service.call("login_cancel", payload: ["attempt_id":"synthetic-one"])
        precondition(!staleCancel.authenticated && staleCancel.accountEpoch == 2)
        let accepted: SessionResult = try await service.call("login_accept", payload: ["attempt_id":"synthetic-two"])
        precondition(accepted.authenticated && accepted.accountEpoch == 3 && accepted.username == "fixture-b")
        let current: SavedStatus = try await service.call("saved_status")
        precondition(current.saved == ["new-account-fixture-b"])
        let rejectedBeforeDispatch = await Task.detached { () -> Bool in
            withUnsafeCurrentTask { $0?.cancel() }
            do {
                let _: SavedStatus = try await service.call("canceled_before_dispatch")
                return false
            } catch is CancellationError { return true }
            catch { return false }
        }.value
        precondition(rejectedBeforeDispatch && fixture.observed("canceled_before_dispatch").isEmpty,
                     "A canceled view must not dispatch new work")
        let warning: SessionResult = try await service.call("logout")
        precondition(warning.accountEpoch == 4 && warning.logoutCompleted == false && warning.logoutWarning != nil)
        let retry: SessionResult = try await service.call("logout")
        precondition(retry.accountEpoch == 5 && retry.logoutCompleted == true)
        precondition(fixture.observed("restore") == [0])
        precondition(fixture.observed("slow_read") == [1])
        precondition(fixture.observed("login_poll") == [2, 2])
        precondition(fixture.observed("login_cancel") == [2, 2])
        precondition(fixture.observed("login_accept") == [2, 2])
        precondition(fixture.observed("saved_status") == [2, 3])
        precondition(fixture.observed("logout") == [1, 3, 4])

        let code: [String: Any] = ["device_code":"synthetic", "user_code":"FIXTURE",
            "verification_uri":"https://spotify.com/pair", "verification_uri_complete":"https://accounts.spotify.com/pair",
            "interval":5, "expires_in":600]
        let official = try decode(DeviceCode.self,code)
        precondition(official.verificationURL != nil)
        for invalid in ["http://spotify.com/pair", "https://spotify.com.invalid/pair",
                        "https://notspotify.com/pair", "https://user@spotify.com/pair"] {
            var raw = code
            raw["verification_uri_complete"] = invalid
            let decoded = try decode(DeviceCode.self,raw)
            precondition(decoded.verificationURL == nil, "Unexpected external verification host")
        }

        let art: [String: Any] = ["sources":[]]
        let track: [String: Any] = ["uri":"spotify:track:fixture", "title":"Fixture", "artists":[],
            "artist_names":"Fixture", "duration_ms":10000, "art":art, "playable":true, "explicit":false,
            "track_number":0, "disc_number":0, "added_at":""]
        var playlist: [String: Any] = ["uri":"spotify:playlist:fixture", "title":"Fixture", "subtitle":"",
            "art":art,"tracks":[track,track,track],"uids":["row-a","row-b","row-c"],"total_tracks":3]
        let exact = try decode(DetailPage.self,playlist)
        precondition(exact.rowUID(at:0) == "row-a" && exact.rowUID(at:1) == "row-b")
        playlist["uids"] = ["row-a","row-a","row-c"]
        let ambiguous = try decode(DetailPage.self,playlist)
        precondition(ambiguous.rowUID(at:0) == nil && ambiguous.rowUID(at:1) == nil)
        playlist["uids"] = ["row-a"]
        let incomplete = try decode(DetailPage.self,playlist)
        precondition(incomplete.rowUID(at:0) == nil)

        let unavailable = try decode(OfflineData.self,["available":false, "unavailable_reason":"Fixture reason",
            "playlists":[], "tracks":[]])
        precondition(unavailable.available == false && unavailable.playlists.isEmpty && unavailable.tracks.isEmpty)
        var playbackFixture: [String: Any] = ["track":track, "playing":false, "loading":false,
            "position_ms":1000, "duration_ms":10000, "playback_generation":1, "finished_serial":0,
            "shuffle":false, "repeat":"off", "error":"Synthetic broken stream", "upcoming":[],
            "context_uri":"", "volume":0.5, "ab_repeat":"off", "ab_repeat_available":false,
            "auto_advance":true, "dj_speaking":false]
        let legacyError = try decode(PlayerSnapshot.self,playbackFixture)
        precondition(legacyError.errorSerial == nil && legacyError.error == "Synthetic broken stream")
        playbackFixture["error_serial"] = 7
        let currentError = try decode(PlayerSnapshot.self,playbackFixture)
        precondition(currentError.errorSerial == 7 && currentError.error == legacyError.error)
        // Distinct local fixture URLs test actual provider-resolution selection;
        // this test does not open any URL, fetch any image, or play any audio.
        let variants: [[String: Any]] = [
            ["url":"https://example.invalid/high", "width":1280],
            ["url":"https://example.invalid/unknown"],
            ["url":"https://example.invalid/low", "width":80],
            ["url":"https://example.invalid/mid", "width":320],
            ["url":"", "width":1], ["url":"invalid", "width":2]
        ]
        let artwork = try decode(ImageSet.self, ["sources":variants])
        precondition(artwork.preferredURL(quality:.low,targetPixels:1000)?.lastPathComponent == "low")
        precondition(artwork.preferredURL(quality:.highest,targetPixels:10)?.lastPathComponent == "high")
        for (pixels, expected) in [(CGFloat(80), "low"), (81, "mid"), (320, "mid"), (321, "high"), (4000, "high"), (.nan, "high")] {
            precondition(artwork.preferredURL(quality:.automatic,targetPixels:pixels)?.lastPathComponent == expected)
        }
        let unspecified = try decode(ImageSet.self,["sources":[["url":"file:///fixture/one"],["url":"file:///fixture/two"]]])
        precondition(unspecified.preferredURL(quality:.automatic,targetPixels:320)?.lastPathComponent == "one")
        precondition(ImageSet(sources:[]).preferredURL(quality:.low,targetPixels:1) == nil)
        var trackWithVariants = track
        trackWithVariants["art"] = ["sources":variants]
        let trackArtwork = try decode(Track.self,trackWithVariants)
        precondition(trackArtwork.preferredArtworkURL(quality:.automatic,targetPixels:200)?.lastPathComponent == "mid")
        precondition(exact.completeDurationMs == 30_000)
        playlist["total_tracks"] = 10
        playlist["total_ms"] = 30_000
        do { let decoded = try decode(DetailPage.self,playlist); precondition(decoded.completeDurationMs == nil) }
        playlist["total_tracks"] = 3
        playlist["next_offset"] = 3
        do { let decoded = try decode(DetailPage.self,playlist); precondition(decoded.completeDurationMs == nil) }
        playlist.removeValue(forKey:"next_offset")
        playlist.removeValue(forKey:"total_tracks")
        do { let decoded = try decode(DetailPage.self,playlist); precondition(decoded.completeDurationMs == nil) }
        let profileFixture: [String: Any] = ["uri":"spotify:user:fixture", "username":"fixture", "name":"Fixture",
            "image":art, "followers":5, "following":7, "is_following":false, "is_current_user":false,
            "is_verified":false, "allow_follows":true, "show_follows":false, "edit_name_disabled":true,
            "bio":"", "location":"", "pronouns":"", "playlists":[], "followers_list":[], "following_list":[],
            "recent_artists":[], "top_artists":[], "total_public_playlists":24]
        let privateProfile = try decode(ProfileData.self,profileFixture)
        precondition(!privateProfile.canShowFollows && privateProfile.totalPublicPlaylists == 24)
        var publicFixture = profileFixture; publicFixture["show_follows"] = true
        let publicProfile = try decode(ProfileData.self,publicFixture); precondition(publicProfile.canShowFollows)
        var selfFixture = profileFixture; selfFixture["is_current_user"] = true
        let selfProfile = try decode(ProfileData.self,selfFixture); precondition(selfProfile.canShowFollows)
        var snapshot = ScopedProfileSnapshot()
        let a = ScopedProfileSnapshot.Scope(viewer: "fixture-a", uri: publicProfile.uri)
        let b = ScopedProfileSnapshot.Scope(viewer: "fixture-b", uri: publicProfile.uri)
        let other = ScopedProfileSnapshot.Scope(viewer: "fixture-a", uri: "fixture:other")
        let initial = snapshot.begin(a)!
        snapshot.succeed(publicProfile, request: initial)
        precondition(snapshot.profile(for: a)?.canShowFollows == true)
        precondition(snapshot.profile(for: b) == nil && snapshot.profile(for: other) == nil)
        precondition(snapshot.profile(for: nil) == nil)
        let older = snapshot.begin(a)!
        precondition(snapshot.profile(for: a) == nil, "Old follows remained visible during refresh")
        let newer = snapshot.begin(a)!
        snapshot.fail("Access withdrawn", request: newer)
        snapshot.succeed(publicProfile, request: older)
        precondition(snapshot.profile(for: a) == nil && snapshot.error(for: a) == "Access withdrawn")
        precondition(snapshot.error(for: b) == nil)
        let oldAccount = snapshot.begin(a)!
        let switched = snapshot.begin(b)!
        snapshot.succeed(privateProfile, request: switched)
        snapshot.fail("Previous viewer's error", request: oldAccount)
        precondition(snapshot.profile(for: b)?.canShowFollows == false && snapshot.error(for: b) == nil)
        precondition(snapshot.profile(for: a) == nil)
        let interrupted = snapshot.begin(b)!
        precondition(snapshot.begin(nil) == nil)
        snapshot.succeed(publicProfile, request: interrupted)
        precondition(snapshot.profile(for: b) == nil && snapshot.profile(for: nil) == nil)
        print("PASS: profile refresh revocation, view identity, out-of-order responses, sign-out")
        print("PASS: account epochs, old-response suppression, two-phase login cancellation, sign-out warning epoch, verification host, exact duplicate-row identity, unavailable offline DTO, artwork resolution, complete totals and profile visibility")
    }
}
