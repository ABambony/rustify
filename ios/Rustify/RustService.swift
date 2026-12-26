import Foundation

enum RustServiceError: LocalizedError {
    case unavailable
    case response(String)

    var errorDescription: String? {
        switch self {
        case .unavailable: "Rust engine unavailable"
        case .response(let message): message
        }
    }
}

private struct AccountEpoch: Decodable {
    let accountEpoch: UInt64?
    enum CodingKeys: String, CodingKey { case accountEpoch = "account_epoch" }
}

private struct Envelope<T: Decodable>: Decodable {
    let ok: Bool
    let data: T?
    let error: String?
    let accountEpoch: UInt64?
    enum CodingKeys: String, CodingKey { case ok, data, error }
    init(from decoder: Decoder) throws {
        let c = try decoder.container(keyedBy:CodingKeys.self)
        ok = try c.decode(Bool.self,forKey:.ok)
        data = try c.decodeIfPresent(T.self,forKey:.data)
        error = try c.decodeIfPresent(String.self,forKey:.error)
        accountEpoch = (try? c.decodeIfPresent(AccountEpoch.self,forKey:.data))?.accountEpoch
    }
}

final class RustService: @unchecked Sendable {
    static let shared = RustService()
    private let bridge = rustify_ios_new()
    private let queue = DispatchQueue(label:"rustify.bridge", qos:.userInitiated, attributes:.concurrent)
    private let epochLock = NSLock()
    private var epoch: UInt64 = 0

    private init() {}

    private func capturedEpoch() -> UInt64 {
        epochLock.lock()
        defer { epochLock.unlock() }
        return epoch
    }

    // Only a successful authoritative lifecycle response may advance the
    // account generation. A response from the preceding account never
    // becomes observable through a call made after a sign-out or switch.
    private func accepts(captured: UInt64, returned: UInt64?, lifecycle: Bool) -> Bool {
        epochLock.lock()
        defer { epochLock.unlock() }
        if lifecycle, let returned {
            guard returned >= epoch, returned >= captured else { return false }
            if returned > epoch { epoch = returned }
            return true
        }
        return captured == epoch
    }

    func call<T: Decodable>(_ action: String, payload: [String: Any] = [:]) async throws -> T {
        let lifecycle = ["restore","login_poll","login_accept","login_cancel","logout"].contains(action)
        // A canceled view must not send new catalog/transport work to Rust.
        // Lifecycle cleanup remains authoritative even if its caller vanishes.
        if !lifecycle { try Task.checkCancellation() }
        guard bridge != nil else { throw RustServiceError.unavailable }
        let accountEpoch = capturedEpoch()
        var request = payload
        request["account_epoch"] = accountEpoch
        let bytes = try JSONSerialization.data(withJSONObject:request)
        let input = String(decoding:bytes,as:UTF8.self)
        let value: T = try await withCheckedThrowingContinuation { continuation in
            queue.async {
                // Access the process-lifetime bridge through its Sendable owner;
                // do not capture an UnsafeMutableRawPointer in a @Sendable closure.
                guard let bridge = self.bridge else {
                    continuation.resume(throwing:RustServiceError.unavailable)
                    return
                }
                if !lifecycle && !self.accepts(captured:accountEpoch,returned:nil,lifecycle:false) {
                    continuation.resume(throwing:CancellationError())
                    return
                }
                let raw = action.withCString { actionPointer in
                    input.withCString { inputPointer in
                        rustify_ios_request(bridge,actionPointer,inputPointer)
                    }
                }
                guard let raw else {
                    continuation.resume(throwing:self.accepts(captured:accountEpoch,returned:nil,lifecycle:false) ?
                        RustServiceError.unavailable : CancellationError())
                    return
                }
                let response = String(cString:raw)
                rustify_ios_string_free(raw)
                do {
                    let envelope = try JSONDecoder().decode(Envelope<T>.self,from:Data(response.utf8))
                    guard self.accepts(captured:accountEpoch,returned:envelope.ok ? envelope.accountEpoch : nil,lifecycle:lifecycle) else {
                        continuation.resume(throwing:CancellationError())
                        return
                    }
                    if let data = envelope.data, envelope.ok { continuation.resume(returning:data) }
                    else { continuation.resume(throwing:RustServiceError.response(envelope.error ?? "Unknown error")) }
                } catch {
                    if self.accepts(captured:accountEpoch,returned:nil,lifecycle:false) { continuation.resume(throwing:error) }
                    else { continuation.resume(throwing:CancellationError()) }
                }
            }
        }
        if !lifecycle {
            guard capturedEpoch() == accountEpoch else { throw CancellationError() }
            try Task.checkCancellation()
        }
        return value
    }
}
