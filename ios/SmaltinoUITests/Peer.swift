import Foundation

/// Another device of an account, in a test: the core itself, signed in from the test, with
/// what it reports kept as it comes (on the core's threads, hence the lock).
final class Peer: @unchecked Sendable {
    let client: Client
    private let lock = NSLock()
    private var latestSecurity: Security?
    private var latestVerification: Verification = .idle
    private var subscriptions: [Subscription] = []

    var security: Security? { lock.withLock { latestSecurity } }
    var verification: Verification { lock.withLock { latestVerification } }

    private init(_ client: Client) {
        self.client = client
    }

    /// Signs in to the lab as a new device named "test peer", and syncs.
    static func signIn(_ lab: Lab, _ name: String, _ password: String) async throws -> Peer {
        let store = FileManager.default.temporaryDirectory
            .appending(path: "smaltino-peers/\(UUID().uuidString)", directoryHint: .isDirectory)
        try FileManager.default.createDirectory(at: store, withIntermediateDirectories: true)
        // (From a device the lab is another machine, on plain HTTP: allowed as in the app's own
        // build for testing.)
        if Phone.onIt { allowPlainHttp(allowed: true) }
        let client = try await Client.login(storeDir: store.path, storeKey: nil, homeserver: lab.url,
                                            username: name, password: password, deviceName: "test peer")
        let peer = Peer(client)
        peer.subscriptions = [
            client.subscribeSecurity(listener: PeerSecurity { [weak peer] in peer?.heard($0) }),
            client.subscribeVerification(listener: PeerVerification { [weak peer] in peer?.heard($0) }),
        ]
        await client.startSync()
        return peer
    }

    private func heard(_ security: Security) { lock.withLock { latestSecurity = security } }
    private func heard(_ verification: Verification) { lock.withLock { latestVerification = verification } }

    deinit { subscriptions.forEach { $0.cancel() } }
}

private final class PeerSecurity: SecurityListener, @unchecked Sendable {
    let heard: @Sendable (Security) -> Void
    init(_ heard: @escaping @Sendable (Security) -> Void) { self.heard = heard }
    func onChange(security: Security) { heard(security) }
}

private final class PeerVerification: VerificationListener, @unchecked Sendable {
    let heard: @Sendable (Verification) -> Void
    init(_ heard: @escaping @Sendable (Verification) -> Void) { self.heard = heard }
    func onChange(verification: Verification) { heard(verification) }
}

/// The rooms of a peer in a test, as its core lists them (on the core's threads, hence the lock).
final class PeerRooms: RoomListListener, @unchecked Sendable {
    private let lock = NSLock()
    private var latest: [RoomSummary] = []
    var rooms: [RoomSummary] { lock.withLock { latest } }
    func onUpdate(list: RoomList) { lock.withLock { latest = list.rooms } }
}
