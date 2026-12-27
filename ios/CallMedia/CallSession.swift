import AVFoundation
import Foundation
import LiveKit
import UIKit

/// Why a call is not going as it should, for whatever shows it to put into words. (This
/// folder is built into the UI tests too, which have no words of the app's:
/// `callProblemWords` in the app's Calls.swift says them.)
enum CallProblem: Equatable {
    /// LiveKit's library, or the session itself, is getting the connection to the SFU back.
    case reconnecting
    /// The SFU sent us away for a reason that coming back would go against.
    case lost
    /// The microphone could not be used: why, or none where iOS did not allow it.
    case microphone(String?)
    /// The camera could not be used: why, or none where iOS did not allow it.
    case camera(String?)
    /// Our screen could not be shown: why.
    case screen(String)
    /// Someone the call rang declined it, with nobody else in the call: who.
    case declined(userId: String, name: String?)
    /// The call ended otherwise than by being left: the core's words for why.
    case ended(String)
    /// The call was not begun at all, somebody's changed identity being in the way: the core's
    /// words, which are all there is to say of it.
    case notBegun(String)
}

/// What a call looks like from outside, for whatever shows it. As Android's `CallState`.
struct CallState {
    /// Whose call it is: the account that is in it.
    let account: String
    let roomId: String
    /// What the room is called, for where the call is shown outside it.
    let roomName: String
    /// Our own standing in the call, as the core tells it; none before it has told.
    var status: CallStatus?
    /// Who is in it, longest first: ourselves among them once others can see us.
    var members: [CallMember] = []
    /// Those of them who are waited for: their homeserver has not heard from them for a while,
    /// and they are there still (`callWaiting`).
    var away: [CallAway] = []
    /// Who left it last, of those who were in it with us, if anyone has: with nobody else in
    /// it, that they left is said, not that they are being called (`callLeft`).
    var left: CallLeaver?
    /// Who has a hand up, longest up first, and the emoji shown for a moment: by the ids the
    /// members go by.
    var hands: [String] = []
    var emoji: [CallEmoji] = []
    /// An emoji of ours, or our hand, that could not be sent: said until the next one.
    var unsaid = false
    /// Whether the SFU our own sound goes to has been reached.
    var connected = false
    /// Whether our microphone is kept silent.
    var muted = false
    /// Whether the call is held, for another call of the device's: nothing of it is played, and
    /// nothing of the microphone sent (`muted` says what is wanted of that otherwise).
    var held = false
    /// Whether our camera is on.
    var camera = false
    /// Whether it is the one on the back of the device, rather than the one facing us.
    var backCamera = false
    /// Whether the device has more than one camera to turn to.
    var cameraChoice = false
    /// Whether our screen is shown to the others. (Not among `pictures`: the screen it shows
    /// would show itself, again and again.)
    var screen = false
    /// Whether what the others say comes from the loudspeaker, rather than the earpiece.
    var speaker = false
    /// Whether there is a choice: a phone has an earpiece besides the loudspeaker.
    var speakerChoice = false
    /// What there is to see, our own first.
    var pictures: [CallPicture] = []
    /// The members, by the id they go by, whose sound or pictures reached us and could be
    /// decrypted: heard since the connection they came through was last reached.
    var heard: Set<String> = []
    /// Why it is not going as it should, if it is not.
    var problem: CallProblem?
    /// Members whose sound and pictures cannot be had, by the id they go by: on an SFU this
    /// device may not use (on plain HTTP elsewhere). Each with the core's words for who and
    /// why, said beside the call until they leave it or can be reached. As Android's.
    var unreachable: [String: String] = [:]
    /// Whoever in it hears and sees nothing of us, longest in it first: their identity changed
    /// since the user verified them, and they get no key until that is settled. Said beside the
    /// call. As Android's.
    var unheard: [Person] = []
    /// The call is over; nothing more will come of it.
    var over = false

    /// Whether our hand is up; nil while an emoji or a hand of ours could reach nobody.
    var ownHand: Bool? {
        guard !over, status == .joined, let own = members.first(where: \.own) else { return nil }
        return hands.contains(own.memberId)
    }
}

/// Something to see in a call: someone's camera or screen, to be drawn by a view of LiveKit's.
struct CallPicture: Identifiable {
    /// Tells it apart from the others, for as long as it lasts.
    let id: String
    /// Whose it is: the id a member goes by, or `CallPicture.own` for ours. (Of someone the
    /// core has not told of yet, the identity it came from on the SFU, until it has.)
    fileprivate(set) var of: String
    let track: VideoTrack
    /// Whether it is their screen, rather than their camera.
    var screen = false
    /// The room of LiveKit's it came through.
    fileprivate let through: ObjectIdentifier
    /// The identity it came from on the SFU, by which whose it is is asked again whenever the
    /// core tells of the members; none for our own.
    fileprivate var identity: String?

    static let own = "own"
}

/// One connection to an SFU: our own (`own`), the one our sound goes to, or that of members
/// on another homeserver. Losing it only counts once it was reached (`up`).
@MainActor
private final class CallConnection {
    let url: String
    let room: Room
    let keys: BaseKeyProvider?
    let own: Bool
    /// What the room tells, passed on to the session. (The room holds it weakly.)
    let events: CallRoomEvents
    var up = false
    /// Whether LiveKit's library says it is getting the connection back: from the start of
    /// its reconnect to its end, whichever way that went.
    var reconnecting = false
    /// The identities whose sound or pictures came through it and could be decrypted, until
    /// they are gone from it: kept also for those the core has not told of yet, whose sound
    /// may well be decrypted first (the library says so once a track, not again).
    var decrypted: Set<String> = []

    /// Whether the library is busy getting the connection back. Its `connectionState` says
    /// so only of a full reconnect (a new join): while it first tries to resume the
    /// connection (a "quick" reconnect) the state stays `.connected`, though the signalling
    /// is down and whatever is asked of the SFU fails at once. Only what it tells its delegate
    /// covers both.
    var settling: Bool { reconnecting || room.connectionState == .reconnecting }

    init(url: String, room: Room, keys: BaseKeyProvider?, own: Bool, events: CallRoomEvents) {
        self.url = url
        self.room = room
        self.keys = keys
        self.own = own
        self.events = events
    }

    /// A device goes by one of these on the SFU, depending on how it got its token: the key is
    /// set for each, as the bytes it is. Our own key is the one to encrypt with from now on:
    /// LiveKit's senders follow the provider's current index (from 2.19 on; setting a key no
    /// longer moves it, so this has to).
    func set(_ key: CallKey) {
        guard let keys else { return }
        let index = Int32(key.index)
        for identity in key.identities {
            keys.setKey(keyData: key.key, participantId: identity, index: index)
        }
        if key.own { keys.setCurrentKeyIndex(index) }
    }
}

/// What a room of LiveKit's tells, on its own threads, handed on as it comes.
private enum CallRoomEvent: Sendable {
    /// Sound or pictures of this identity could be decrypted: its key reached us.
    case decrypted(identity: String)
    /// Someone came to the SFU.
    case came
    /// Someone is gone from the SFU.
    case gone(identity: String)
    /// Someone's camera or screen is there to be seen, by the id of its publication.
    case seen(id: String, identity: String, track: VideoTrack, screen: Bool)
    /// That camera or screen is gone, or kept dark (turned off).
    case unseen(id: String)
    case reconnecting
    case reconnected
    /// The library let go of the connection for good: why, as far as it says.
    case disconnected(LiveKitErrorType?)
}

private final class CallRoomEvents: NSObject, RoomDelegate, @unchecked Sendable {
    /// Where it goes: set once, before the room connects.
    var heard: @Sendable (CallRoomEvent) -> Void = { _ in }

    func room(_ room: Room, trackPublication: TrackPublication, didUpdateE2EEState state: E2EEState) {
        guard state == .ok else { return }
        // (A publication does not say whose it is: the participant that has it does.)
        let owner = room.remoteParticipants.values.first { $0.trackPublications[trackPublication.sid] != nil }
        if let identity = owner?.identity?.stringValue { heard(.decrypted(identity: identity)) }
    }

    func room(_: Room, participantDidConnect _: RemoteParticipant) { heard(.came) }

    func room(_: Room, participantDidDisconnect participant: RemoteParticipant) {
        if let identity = participant.identity?.stringValue { heard(.gone(identity: identity)) }
    }

    func room(_: Room, participant: RemoteParticipant, didSubscribeTrack publication: RemoteTrackPublication) {
        guard let track = publication.track as? VideoTrack, let identity = participant.identity?.stringValue else { return }
        heard(.seen(id: publication.sid.stringValue, identity: identity, track: track, screen: publication.source == .screenShareVideo))
    }

    func room(_: Room, participant _: RemoteParticipant, didUnsubscribeTrack publication: RemoteTrackPublication) {
        heard(.unseen(id: publication.sid.stringValue))
    }

    // A camera that is turned off is not taken away but kept dark: nothing to show then.
    func room(_: Room, participant: Participant, trackPublication: TrackPublication, didUpdateIsMuted isMuted: Bool) {
        guard participant is RemoteParticipant, trackPublication.kind == .video else { return }
        if isMuted {
            heard(.unseen(id: trackPublication.sid.stringValue))
        } else if let track = trackPublication.track as? VideoTrack, let identity = participant.identity?.stringValue {
            heard(.seen(id: trackPublication.sid.stringValue, identity: identity, track: track,
                        screen: trackPublication.source == .screenShareVideo))
        }
    }

    func room(_: Room, didStartReconnectWithMode mode: ReconnectMode) {
        NSLog("smaltino-call: the library gets the connection back (%@)", "\(mode)")
        heard(.reconnecting)
    }

    func room(_: Room, didCompleteReconnectWithMode mode: ReconnectMode) {
        NSLog("smaltino-call: the library got the connection back (%@)", "\(mode)")
        heard(.reconnected)
    }

    func room(_: Room, didDisconnectWithError error: LiveKitError?) {
        NSLog("smaltino-call: the library let go of the connection: %@", error.map { "\($0)" } ?? "no error")
        heard(.disconnected(error?.type))
    }
}

/// The core tells of the call on its own threads; what it tells is taken up in order.
private final class CallHeard: CallListener, @unchecked Sendable {
    private let heard: @Sendable (CallUpdate) -> Void
    init(_ heard: @escaping @Sendable (CallUpdate) -> Void) { self.heard = heard }
    func onUpdate(update: CallUpdate) { heard(update) }
}

/// A call from its beginning to its end, as Android's `CallSession` (Calls.kt): everything in
/// it happens on the main thread.
///
/// The Matrix side of the call is the core's (who is in it, the keys, the way into the SFU:
/// crates/smaltino-core/src/calls.rs). The media is LiveKit's: the microphone goes out, what
/// the others say is played. In an encrypted room the media is encrypted end to end, each
/// device's with its own key, which the core hands over for every member as it arrives (as
/// Olm messages: the core must go on syncing for as long as the call lasts).
@MainActor
final class CallSession {
    private let client: Client
    private let encrypted: Bool
    /// A tone in the microphone's place, and pictures made here in the camera's, on a
    /// machine that has neither (the tests' simulator: CallTone.swift, CallFrames.swift).
    private let standIn: Bool
    /// Whether iOS has the call on its own call screen, and gives it its sound (CallAudio.swift);
    /// else LiveKit's library sees to the sound itself.
    private let systemSound: Bool
    private var routes: NSObjectProtocol?
    private let tell: (CallState) -> Void
    private(set) var state: CallState

    private var joined: Call?
    private var connections: [CallConnection] = []
    private var keys: [CallKey] = []
    /// Through which SFU each member was heard.
    private var heardThrough: [String: ObjectIdentifier] = [:]
    /// Whom the core was last told the SFUs have; none before it was told or while we cannot know.
    private var toldAtSfu: [String]?

    // What the core tells, taken up one after the other: one thing told may take a while to
    // act on (reaching another SFU), and the next must not overtake it.
    private let told: AsyncStream<CallUpdate>
    private let telling: AsyncStream<CallUpdate>.Continuation
    private var work: [Task<Void, Never>] = []
    private var leaving = false
    private var ended = false
    /// Why the call was left, when that is to be said: a ring that was declined.
    private var reason: CallProblem?
    /// Whether the camera was last asked to be on (a try again must not undo a later "off").
    private var wantsCamera = false
    /// Whether the microphone was last asked to be heard (a try again must not undo a later mute).
    private var wantsMicrophone = true
    /// The pictures made in the camera's place, while they go out.
    private var frames: CallFrames?
    /// The pictures made in the screen's place, while they go out (`share`).
    private var screenFrames: CallFrames?

    init(client: Client, roomId: String, roomName: String, encrypted: Bool, standIn: Bool,
         systemSound: Bool = false, tell: @escaping (CallState) -> Void) {
        self.client = client
        self.encrypted = encrypted
        self.standIn = standIn
        self.systemSound = systemSound
        self.tell = tell
        state = CallState(account: client.userId(), roomId: roomId, roomName: roomName)
        // (Before any connection is made: see there.)
        ScreenBroadcast.takeOver()
        (told, telling) = AsyncStream.makeStream(of: CallUpdate.self)
    }

    private func change(_ with: (inout CallState) -> Void) {
        with(&state)
        tell(state)
    }

    /// Whether the microphone may be used: iOS asks the user before (Calls.swift); the tone
    /// that stands in for it needs no leave.
    private var microphoneAllowed: Bool {
        standIn || AVAudioApplication.shared.recordPermission == .granted
    }

    /// How the microphone's sound is taken: as LiveKit takes a voice (echo cancelled, noise
    /// suppressed, its loudness evened out), but for the stand-in tone, which is no voice,
    /// and which noise suppression is made to take away (a steady sound): as it is.
    private var microphoneOptions: AudioCaptureOptions? { standIn ? .noProcessing : nil }

    /// Begins: the membership first, then the SFU and the microphone. It is the room's call, or
    /// one to `person` alone, which with `video` has the camera on from the start (allowed
    /// already: PersonCalls.swift).
    func start(person: String? = nil, video: Bool = false) {
        let cameras = AVCaptureDevice.DiscoverySession(deviceTypes: [.builtInWideAngleCamera], mediaType: .video, position: .unspecified).devices
        state.cameraChoice = !standIn && cameras.contains { $0.position == .front } && cameras.contains { $0.position == .back }
        // Where the sound goes: a phone has an earpiece besides the loudspeaker, and LiveKit
        // has the loudspeaker until told otherwise.
        state.speakerChoice = UIDevice.current.userInterfaceIdiom == .phone
        state.speaker = systemSound ? CallAudio.onSpeaker : AudioManager.shared.isSpeakerOutputPreferred
        if systemSound {
            // Chosen here or on iOS's call screen, or a headset put on: as iOS has it.
            routes = NotificationCenter.default.addObserver(
                forName: AVAudioSession.routeChangeNotification, object: nil, queue: .main
            ) { [weak self] _ in
                MainActor.assumeIsolated {
                    guard let self, !self.ended, self.state.speaker != CallAudio.onSpeaker else { return }
                    self.change { $0.speaker = CallAudio.onSpeaker }
                }
            }
        }
        tell(state)
        if standIn { CallTone.shared.begin() }
        let told = told
        work.append(Task { [weak self] in
            for await update in told {
                guard let self else { return }
                await self.hear(update)
            }
        })
        let telling = telling
        work.append(Task {
            do {
                NSLog("smaltino-call: joining the call of %@", state.roomId)
                let listener = CallHeard { telling.yield($0) }
                let call = if let person {
                    try await client.joinPersonCall(roomId: state.roomId, userId: person, video: video, listener: listener)
                } else {
                    try await client.joinCall(roomId: state.roomId, listener: listener)
                }
                joined = call
                // Left before it had begun: said to the others now that it can be, and over
                // when the core says so.
                if leaving { return call.leave() }
                // Our own SFU: anything that fails here ends the call, as on Android. (A
                // timeout here was tried twice more while LiveKit's Swift SDK dropped the
                // answer to the SFU's offer of the receiving connection when it came while
                // connecting, which left a second member of a call without it: issue #1196,
                // fixed in 2.20.0 by PR #1197.)
                let own = try await connect(try await call.ownSfu(), own: true)
                if ended { return }
                change { $0.connected = true }
                if microphoneAllowed {
                    await beHeard(own)
                } else {
                    // In the call all the same, to listen.
                    wantsMicrophone = false
                    change {
                        $0.muted = true
                        $0.problem = .microphone(nil)
                    }
                }
                if video { film(true) }
            } catch ClientError.CallNotBegun(let words) {
                finish(.notBegun(words))
            } catch {
                if !ended { finish(.ended(callSaid(error))) }
            }
        })
    }

    /// What the core tells of the call.
    private func hear(_ update: CallUpdate) async {
        switch update {
        case .status(let status):
            change { $0.status = status }
        case let .members(members, away, left, unheard):
            // Heard as well: a member whose sound was decrypted before the core told of them,
            // or who was away from the core's list for a moment (as a homeserver that restarts
            // may have them) while their sound went on coming.
            let kept = state.heard.filter { id in members.contains { $0.memberId == id } }
            var through: [String: ObjectIdentifier] = [:]
            for member in members where !member.own && !kept.contains(member.memberId) {
                if let connection = connections.first(where: { !$0.decrypted.isDisjoint(with: member.identities) }) {
                    through[member.memberId] = ObjectIdentifier(connection.room)
                }
            }
            for (id, room) in through { heardThrough[id] = room }
            if !through.isEmpty { NSLog("smaltino-call: %d heard once the core told of them", through.count) }
            // Whose each picture is, as the core now tells it: one that came before the core
            // told of its member (as it may well, while the core lets its list settle, or from
            // an SFU that is back before the homeserver) is theirs from now on, by name.
            var late = 0
            let pictures = state.pictures.map { picture -> CallPicture in
                guard let identity = picture.identity else { return picture }
                let of = Self.member(in: members, goingBy: identity)?.memberId ?? identity
                guard of != picture.of else { return picture }
                if picture.of == identity { late += 1 }
                var owned = picture
                owned.of = of
                return owned
            }
            if late > 0 { NSLog("smaltino-call: %d picture(s) named once the core told of their member", late) }
            change {
                $0.members = members
                $0.away = away
                $0.left = left
                $0.unheard = unheard
                $0.heard = kept.union(through.keys)
                $0.pictures = pictures
                $0.unreachable = $0.unreachable.filter { id, _ in members.contains { $0.memberId == id } }
            }
            // Members of another homeserver publish on an SFU of their own: their sound is
            // fetched there. One this device may not use is said beside the call, by who it is
            // (until the core answers otherwise for them), rather than leave them unheard
            // without a word; what else asking fails with (it could not be asked now) is not.
            for member in members where !member.own {
                guard let call = joined, !ended else { break }
                let found: CallSfu?
                do {
                    found = try await call.sfuOf(memberId: member.memberId)
                    unreached(member.memberId, nil)
                } catch ClientError.MemberNotSecure(let why) {
                    unreached(member.memberId, why)
                    continue
                } catch {
                    unreached(member.memberId, nil)
                    continue
                }
                guard let sfu = found, !connections.isEmpty,
                      !connections.contains(where: { $0.url == sfu.url }) else { continue }
                do {
                    _ = try await connect(sfu, own: false)
                } catch {
                    NSLog("smaltino-call: could not reach the SFU of %@: %@", member.userId, callSaid(error))
                }
            }
        case let .gestures(hands, emoji):
            change {
                $0.hands = hands
                $0.emoji = emoji
            }
        case .key(let key):
            keys.append(key)
            for connection in connections { connection.set(key) }
        case let .declined(userId, name):
            // A ring declined, with nobody else in the call: there is no one to wait for.
            // The one who called is told, and leaves.
            if state.members.allSatisfy(\.own) && !ended && !leaving {
                reason = .declined(userId: userId, name: name)
                leave()
            }
        case .ended(let problem):
            finish(problem.map(CallProblem.ended))
        }
    }

    /// Notes why a member's sound and pictures cannot be had, in the core's words, or that
    /// nothing is to be said of it (`why` nil): only while they are in the call.
    private func unreached(_ memberId: String, _ why: String?) {
        guard !ended, state.unreachable[memberId] != why else { return }
        if why != nil, !state.members.contains(where: { $0.memberId == memberId }) { return }
        change { $0.unreachable[memberId] = why }
    }

    private func connect(_ sfu: CallSfu, own: Bool) async throws -> CallConnection {
        // A key to a device, a ring of 256 and keys derived with HKDF, as MatrixRTC has it
        // (and Android and the web): nothing is ratcheted.
        let provider = encrypted ? BaseKeyProvider(options: KeyProviderOptions(
            sharedKey: false, ratchetWindowSize: 0, failureTolerance: -1, keyRingSize: 256,
            keyDerivationAlgorithm: .hkdf)) : nil
        // Media alone is encrypted, as Android's and the web's options have it: what LiveKit
        // now calls EncryptionOptions would encrypt its data channel too, which they do not.
        // (A screen is encrypted as the camera is: every track that goes out is.)
        // One peer connection for sending and receiving, the Swift SDK's default since 2.21.0, as
        // the web app has it (Android's library still has two, with no choice). Against musivum
        // this needs 7fe5f7d (the answer to an offer made when a second member comes) and
        // 769cfa1 (a camera taken off and put on again in a call of three keeps its codec):
        // CallTests.testAThirdComesIntoACallOfTwoAndAddsHerCameraAndScreen failed on it before.
        let options = RoomOptions(defaultScreenShareCaptureOptions: Self.screenTaken,
                                  e2eeOptions: provider.map { E2EEOptions(keyProvider: $0) },
                                  singlePeerConnection: true)
        let events = CallRoomEvents()
        let room = Room(delegate: events, roomOptions: options)
        let made = CallConnection(url: sfu.url, room: room, keys: provider, own: own, events: events)
        // (In the order they came: a Task each could be taken up in another.)
        events.heard = { [weak self, weak made] event in
            DispatchQueue.main.async {
                MainActor.assumeIsolated {
                    guard let self, let made else { return }
                    self.on(made, event)
                }
            }
        }
        if own { connections.insert(made, at: 0) } else { connections.append(made) }
        // The keys that came before this connection was there: known before anything is sent.
        for key in keys { made.set(key) }
        NSLog("smaltino-call: reaching the SFU %@%@", sfu.url, own ? " (our own)" : "")
        let began = Date()
        do {
            try await room.connect(url: sfu.url, token: sfu.token, connectOptions: Self.connecting)
        } catch {
            NSLog("smaltino-call: the SFU %@ was not reached: %@", sfu.url, callSaid(error))
            connections.removeAll { $0 === made }
            await room.disconnect()
            throw error
        }
        NSLog("smaltino-call: reached the SFU %@ in %.1f s", sfu.url, Date().timeIntervalSince(began))
        made.up = true
        tellAtSfu()
        return made
    }

    /// Tells the core whom the SFUs have besides us, or that we cannot know while a connection
    /// to one is being got back: someone whose homeserver loses them for a while is waited for
    /// as long as they are there, rather than taken to have left. As the web's and Android's.
    private func tellAtSfu() {
        guard let joined, !ended, !leaving else { return }
        let reached = connections.filter(\.up)
        let known = reached.contains(where: \.own) && reached.allSatisfy { !$0.settling && $0.room.connectionState == .connected }
        let there = known ? reached.flatMap { $0.room.remoteParticipants.keys.map(\.stringValue) }.sorted() : nil
        guard there != toldAtSfu else { return }
        toldAtSfu = there
        joined.atSfu(identities: there)
    }

    /// What an SFU tells of what comes through it.
    private func on(_ connection: CallConnection, _ event: CallRoomEvent) {
        guard connections.contains(where: { $0 === connection }) else { return }
        // (Once what it means for the connection has been noted below.)
        defer {
            switch event {
            case .came, .gone, .reconnecting, .reconnected: tellAtSfu()
            default: break
            }
        }
        switch event {
        case .came: break
        case .decrypted(let identity):
            connection.decrypted.insert(identity)
            guard let member = memberOf(identity) else {
                NSLog("smaltino-call: sound or pictures decrypted of someone the core has not told of yet")
                return
            }
            heardThrough[member.memberId] = ObjectIdentifier(connection.room)
            if !state.heard.contains(member.memberId) { change { $0.heard.insert(member.memberId) } }
        case .gone(let identity):
            // Heard is what is heard now: someone who is gone from the SFU (as everyone is for
            // a moment when the library joins again) is heard again when their sound comes back.
            connection.decrypted.remove(identity)
            guard let member = memberOf(identity), heardThrough[member.memberId] == ObjectIdentifier(connection.room) else { return }
            heardThrough[member.memberId] = nil
            change { $0.heard.remove(member.memberId) }
        case let .seen(id, identity, track, screen):
            // Whose it is is asked again whenever the core tells of the members (see hear): it
            // may well come before the core has told of them.
            let member = memberOf(identity)
            if member == nil { NSLog("smaltino-call: a picture of someone the core has not told of yet") }
            let picture = CallPicture(id: id, of: member?.memberId ?? identity, track: track, screen: screen,
                                      through: ObjectIdentifier(connection.room), identity: identity)
            NSLog("smaltino-call: a %@ to see came (%@)", screen ? "screen" : "camera", id)
            change { $0.pictures = $0.pictures.filter { $0.id != id } + [picture] }
        case .unseen(let id):
            NSLog("smaltino-call: a picture went (%@)", id)
            if state.pictures.contains(where: { $0.id == id }) { change { $0.pictures.removeAll { $0.id == id } } }
        // LiveKit's library gets a connection back by itself when it can: by resuming it, or
        // by joining again when the SFU says so (a leave with action RECONNECT, as an SFU that
        // was restarted answers). Meanwhile the user is told, and what is asked of the
        // connection waits (`settledOwn`).
        case .reconnecting:
            connection.reconnecting = true
            if connection.own && connection.up && !ended { change { $0.problem = .reconnecting } }
        case .reconnected:
            connection.reconnecting = false
            if connection.own {
                change {
                    $0.connected = true
                    if $0.problem == .reconnecting { $0.problem = nil }
                }
            }
        // What it does not get back, or what the SFU sent away for good, is ours to get back.
        case .disconnected(let why):
            connection.reconnecting = false
            lost(connection, why)
        }
    }

    /// The member that goes by an identity on the SFU: the core knows which it may have there.
    private func memberOf(_ identity: String) -> CallMember? {
        Self.member(in: state.members, goingBy: identity)
    }

    /// Of these members, the one that goes by an identity on the SFU, if any: never ourselves.
    private static func member(in members: [CallMember], goingBy identity: String) -> CallMember? {
        members.first { !$0.own && $0.identities.contains(identity) }
    }

    /// Our own SFU, if it is reached: what we say goes there.
    private var ownConnection: CallConnection? { connections.first { $0.own } }

    /// Why an SFU may send us away for good that coming back would go against: we left, our
    /// own device took our place, someone put us out, the room was done away with.
    private static let staysAway: Set<LiveKitErrorType> = [.cancelled, .duplicateIdentity, .participantRemoved, .roomDeleted]

    /// How long the way for the media may take to be found once the SFU has answered: 20
    /// seconds, as Android's library has it, where LiveKit's Swift SDK gives up after 10. A
    /// device behind a slow or busy network takes longer (the tests' simulator, on a Mac
    /// that builds for others, took 25 once), and a call that gives up has to be begun again.
    private static let connecting = ConnectOptions(primaryTransportConnectTimeout: 20, publisherTransportConnectTimeout: 20)

    /// The id of our own camera's picture.
    private static let ownCamera = "own camera"

    /// How the screen is taken: from the extension that broadcasts it, on every version of
    /// iOS (ScreenBroadcast.swift), not by ScreenCaptureKit, which LiveKit's library would
    /// take from iOS 27 on. As the web sends a screen (1080p at 15 frames a second) and as
    /// Android does, in the shape the device has: the library fits the device's screen into
    /// 1920 by 1920, so an upright screen is not sent with black beside it.
    private static let screenTaken = ScreenShareCaptureOptions(dimensions: .h1080_169, fps: 15,
                                                               useBroadcastExtension: true, useScreenCaptureKit: false)

    /// How it is sent: 2.5 Mbit/s at most, as the web's and Android's, and as VP8, which is
    /// encoded in software: the screen goes on being sent while the app is out of sight
    /// (another app is being shown), where iOS's encoder in hardware may not be used.
    private static let screenSent = VideoPublishOptions(screenShareEncoding: VideoEncoding(maxBitrate: 2_500_000, maxFps: 15),
                                                        preferredCodec: .vp8)

    /// How long to wait before each try at getting a lost SFU back; the last for as long as
    /// the call lasts.
    private static let backAfter: [Duration] = [.seconds(1), .seconds(2), .seconds(4), .seconds(8), .seconds(15), .seconds(30)]

    /// An SFU has let go of us for good, as far as LiveKit's library goes: it gave up getting
    /// the connection back, or the SFU sent us away (a leave with action DISCONNECT, as a
    /// LiveKit that shuts down sends everyone). Unless the reason says to stay away, we try on
    /// ourselves, with a new token, for as long as the call lasts.
    private func lost(_ connection: CallConnection, _ why: LiveKitErrorType?) {
        guard !ended, connection.up, connections.contains(where: { $0 === connection }) else { return }
        connections.removeAll { $0 === connection }
        tellAtSfu()
        // What came through it is gone.
        let room = ObjectIdentifier(connection.room)
        let unheard = heardThrough.filter { $0.value == room }.map(\.key)
        for id in unheard { heardThrough[id] = nil }
        if connection.own {
            stopFrames()
            stopScreen()
        }
        change {
            $0.heard.subtract(unheard)
            $0.pictures.removeAll { $0.through == room }
            if connection.own {
                $0.connected = false
                // Shown again only when the user asks, as on Android and the web.
                $0.screen = false
            }
        }
        let gone = connection.room
        Task { await gone.disconnect() }
        if let why, Self.staysAway.contains(why) {
            if connection.own { change { $0.problem = .lost } }
            return
        }
        work.append(Task { await getBack(connection) })
    }

    private func getBack(_ lost: CallConnection) async {
        if lost.own { change { $0.problem = .reconnecting } }
        var attempt = 0
        while !Task.isCancelled {
            try? await Task.sleep(for: Self.backAfter[min(attempt, Self.backAfter.count - 1)])
            attempt += 1
            guard let call = joined, !ended else { return }
            do {
                if lost.own {
                    // (A token does not last: the core asks for a new one.)
                    let own = try await connect(try await call.ownSfu(), own: true)
                    // Left while it was being reached: let go of it again.
                    if ended { return hangUp() }
                    change {
                        $0.connected = true
                        $0.problem = nil
                    }
                    // What went out before goes out again.
                    if wantsMicrophone && microphoneAllowed && !state.held { await beHeard(own) }
                    if state.camera { await publishCamera(true) }
                } else {
                    // Only while a member who is still in the call is reached through it.
                    for member in state.members where !member.own {
                        guard !ended, !connections.contains(where: { $0.url == lost.url }) else { break }
                        if let sfu = try? await call.sfuOf(memberId: member.memberId), sfu.url == lost.url {
                            _ = try await connect(sfu, own: false)
                        }
                    }
                }
                return
            } catch {
                NSLog("smaltino-call: could not get the SFU of the call back yet: %@", callSaid(error))
            }
        }
    }

    /// Our own SFU, once LiveKit's library is not busy getting the connection to it back (by
    /// resuming it or by joining again: `settling`): what is asked of it meanwhile fails, or
    /// comes to nothing without a word. None while we are getting it back ourselves. The wait
    /// lasts as long as the library's reconnect, which ends by itself, one way or the other
    /// (ten tries, as LiveKit's options have it).
    private func settledOwn() async -> CallConnection? {
        var own = ownConnection
        let began = Date()
        while let going = own, going.settling {
            try? await Task.sleep(for: .milliseconds(100))
            own = ownConnection
        }
        let waited = Date().timeIntervalSince(began)
        if waited > 0.05 {
            NSLog("smaltino-call: waited %.1f s for the library to get the connection back%@", waited, own == nil ? " (lost)" : "")
        }
        return own
    }

    /// Keeps the microphone silent, or lets it be heard again.
    func mute(_ muted: Bool) {
        guard ownConnection != nil else { return }
        wantsMicrophone = !muted
        work.append(Task {
            // Being got back: the microphone goes out as it is wanted once it is (getBack).
            guard let own = await settledOwn() else { return change { $0.muted = muted } }
            do {
                if !muted && !microphoneAllowed {
                    wantsMicrophone = false
                    return change {
                        $0.muted = true
                        $0.problem = .microphone(nil)
                    }
                }
                if muted {
                    try await own.room.localParticipant.setMicrophone(enabled: false, captureOptions: microphoneOptions)
                } else if !state.held {
                    await beHeard(own)
                }
                // (What was asked for since says so itself; a microphone that could not be
                // used has said so.)
                guard wantsMicrophone == !muted else { return }
                change {
                    $0.muted = muted
                    if case .microphone = $0.problem { $0.problem = nil }
                }
            } catch {
                microphoneFailed(callSaid(error))
            }
        })
    }

    /// Holds the call for another of the device's, or takes it up again (iOS's call screen says
    /// so): the microphone is silent meanwhile, and heard again after, unless it was muted.
    /// What the others say is not played, as iOS takes the sound away (CallAudio.swift).
    func hold(_ on: Bool) {
        guard !ended, state.held != on else { return }
        NSLog("smaltino-call: the call is %@", on ? "held" : "taken up again")
        change { $0.held = on }
        work.append(Task {
            guard let own = await settledOwn(), state.held == on, !ended, wantsMicrophone, microphoneAllowed else { return }
            if on {
                _ = try? await own.room.localParticipant.setMicrophone(enabled: false, captureOptions: microphoneOptions)
            } else {
                await beHeard(own)
            }
        })
    }

    /// Lets our microphone be heard through our own SFU, for as long as that is wanted. A
    /// publication on its way to the SFU when the connection goes fails in LiveKit's library
    /// (its request to add the track is answered with the leave, or dropped with the
    /// connection), which publishes again only what was published already: a microphone that
    /// is still wanted is asked for again a moment later, once the library has the connection
    /// back, as the camera is (`publishCamera`). Where the connection is given up instead, it
    /// goes out on the new one (`getBack`). One that still does not go out is said to be
    /// unusable, and kept muted. (On 2026-12-11 a homeserver restarted for a deploy right as
    /// the web app joined a call, and its microphone stayed off for the rest of the call:
    /// here the failure ended the call.)
    private func beHeard(_ own: CallConnection, tries: Int = 0) async {
        var failure: Error?
        do {
            let publication = try await own.room.localParticipant.setMicrophone(enabled: true, captureOptions: microphoneOptions)
            if publication?.track != nil { return }
        } catch {
            failure = error
        }
        guard wantsMicrophone, !ended else { return }
        if tries < 3 {
            NSLog("smaltino-call: the microphone came to nothing, tried again (%d)%@", tries + 1, failure.map { ": \(callSaid($0))" } ?? "")
            try? await Task.sleep(for: .seconds(1))
            // (Got back by us meanwhile: it goes out on the new connection.)
            guard await settledOwn() === own, wantsMicrophone, !ended else { return }
            return await beHeard(own, tries: tries + 1)
        }
        microphoneFailed(failure.map(callSaid) ?? "LiveKit's library did not publish it")
    }

    private func microphoneFailed(_ why: String) {
        wantsMicrophone = false
        change {
            $0.muted = true
            $0.problem = .microphone(why)
        }
    }

    /// Has what the others say come from the loudspeaker, or from the earpiece (or a headset
    /// that is connected, which iOS then chooses whatever this says).
    func speak(_ on: Bool) {
        if systemSound {
            CallAudio.speak(on)
        } else {
            AudioManager.shared.isSpeakerOutputPreferred = on
        }
        change { $0.speaker = on }
    }

    /// Turns to the other camera of the device: the one on its back, or the one facing us.
    func turnCamera() {
        guard let own = ownConnection,
              let track = own.room.localParticipant.trackPublications.values.first(where: { $0.source == .camera })?.track as? LocalVideoTrack,
              let camera = track.capturer as? CameraCapturer else { return }
        work.append(Task {
            do {
                try await camera.switchCameraPosition()
                change { $0.backCamera = camera.position == .back }
            } catch {
                change { $0.problem = .camera(callSaid(error)) }
            }
        })
    }

    /// Turns our camera on or off.
    func film(_ on: Bool) {
        guard ownConnection != nil else { return }
        work.append(Task { await publishCamera(on) })
    }

    private func publishCamera(_ on: Bool, tries: Int = 0) async {
        // Being got back: the camera goes out as it is wanted once it is (getBack).
        guard let own = await settledOwn() else { return change { $0.camera = on } }
        // A camera on its way to the SFU when the connection goes can come to nothing in
        // LiveKit's library, without a word, or fail at once: one that is still wanted is
        // tried again a moment later, through the connection as it is then (as on Android),
        // once the library has got it back (`settledOwn`, which waits for as long as that
        // takes: a homeserver with the SFU inside it that restarts is joined again some 4 to
        // 9 s later, after a resume that fails, and three tries a second apart ran out first).
        if tries == 0 { wantsCamera = on }
        let refused = on && !standIn && AVCaptureDevice.authorizationStatus(for: .video) != .authorized
        let again = on && !refused && wantsCamera && tries < 3 && !ended
        do {
            if refused { throw CallRefused() }
            let track: VideoTrack?
            if standIn {
                track = try await publishFrames(on, through: own)
            } else {
                let publication = try await own.room.localParticipant.setCamera(enabled: on)
                track = on ? publication?.track as? VideoTrack : nil
            }
            if on && track == nil && again {
                NSLog("smaltino-call: the camera came to nothing, tried again (%d)", tries + 1)
                try? await Task.sleep(for: .seconds(1))
                return await publishCamera(on, tries: tries + 1)
            }
            if on, let track {
                let picture = CallPicture(id: Self.ownCamera, of: CallPicture.own, track: track, through: ObjectIdentifier(own.room))
                change {
                    $0.camera = true
                    // (A camera turned on is the one that faces us, whichever it was before.)
                    $0.backCamera = false
                    if case .camera = $0.problem { $0.problem = nil }
                    $0.pictures = [picture] + $0.pictures.filter { $0.id != Self.ownCamera }
                }
            } else {
                change {
                    $0.camera = false
                    $0.pictures.removeAll { $0.id == Self.ownCamera }
                }
            }
        } catch {
            if again {
                NSLog("smaltino-call: the camera failed, tried again (%d): %@", tries + 1, callSaid(error))
                try? await Task.sleep(for: .seconds(1))
                return await publishCamera(on, tries: tries + 1)
            }
            change {
                $0.camera = false
                $0.pictures.removeAll { $0.id == Self.ownCamera }
                $0.problem = .camera(refused ? nil : callSaid(error))
            }
        }
    }

    /// The pictures made in the camera's place go out, as the camera's track, or stop.
    private func publishFrames(_ on: Bool, through own: CallConnection) async throws -> VideoTrack? {
        let participant = own.room.localParticipant
        if let going = participant.trackPublications.values.first(where: { $0.source == .camera }) as? LocalTrackPublication {
            try await participant.unpublish(publication: going)
        }
        stopFrames()
        guard on else { return nil }
        let track = await LocalVideoTrack.createBufferTrack(name: Track.cameraName, source: .camera)
        guard let capturer = track.capturer as? BufferCapturer else { return nil }
        let made = CallFrames(into: capturer)
        frames = made
        made.begin()
        _ = try await participant.publish(videoTrack: track)
        return track
    }

    private func stopFrames() {
        frames?.end()
        frames = nil
    }

    /// Shows our screen to the others, or stops showing it: through our own SFU, as a track
    /// of its own, encrypted as the camera is.
    ///
    /// In the app the screen is the device's, whatever app is on it, from the extension that
    /// broadcasts it (ScreenBroadcast.swift): it can only be sent once the user has begun a
    /// broadcast in iOS's picker, and the app calls this when one begins (Calls.swift);
    /// stopping takes the screen out of the call and asks the broadcast to end, if it has not.
    /// Where there is no such extension (the tests' own side of a call) pictures made here
    /// stand in for it, as for the camera.
    func share(_ on: Bool) {
        work.append(Task { await publishScreen(on) })
    }

    private func publishScreen(_ on: Bool) async {
        let broadcast = ScreenBroadcast.here
        // Being got back, or not reached yet: nothing to show it through, and a broadcast
        // begun meanwhile is let go of. Shown again only when the user asks.
        guard let own = await settledOwn(), !ended else {
            if broadcast && ScreenBroadcast.going { ScreenBroadcast.stop() }
            if state.screen { change { $0.screen = false } }
            return
        }
        let participant = own.room.localParticipant
        do {
            if !broadcast {
                guard standIn else { return }
                try await publishScreenFrames(on, through: participant)
            } else if on {
                // (Only a broadcast that has begun can be sent: LiveKit's library would show
                // the picker itself otherwise.)
                guard ScreenBroadcast.going else { return }
                let publication = try await participant.set(source: .screenShareVideo, enabled: true,
                                                            captureOptions: nil, publishOptions: Self.screenSent)
                guard let track = publication?.track as? LocalVideoTrack else { throw CallScreenNotShown() }
                // On a machine with no screen to broadcast (the tests' simulator, where a test
                // plays the extension's part), pictures made here stand in for the extension's,
                // into the very track the broadcast's would go: an SFU passes a track on to the
                // others only once something comes through it.
                if standIn, let capturer = track.capturer as? BufferCapturer {
                    screenFrames?.end()
                    screenFrames = CallFrames(into: capturer, width: 360, height: 780)
                    screenFrames?.begin()
                }
            } else {
                try await participant.setScreenShare(enabled: false)
                stopScreen()
            }
            NSLog("smaltino-call: our screen %@", on ? "is shown" : "is no longer shown")
            change {
                $0.screen = on
                if case .screen = $0.problem { $0.problem = nil }
            }
        } catch {
            NSLog("smaltino-call: our screen could not be shown: %@", callSaid(error))
            if broadcast && ScreenBroadcast.going { ScreenBroadcast.stop() }
            if broadcast { _ = try? await participant.setScreenShare(enabled: false) }
            change {
                $0.screen = false
                $0.problem = .screen(callSaid(error))
            }
        }
    }

    /// The pictures made in the screen's place go out, as a screen's track, or stop.
    private func publishScreenFrames(_ on: Bool, through participant: LocalParticipant) async throws {
        if let going = participant.trackPublications.values.first(where: { $0.source == .screenShareVideo }) as? LocalTrackPublication {
            try await participant.unpublish(publication: going)
        }
        screenFrames?.end()
        screenFrames = nil
        guard on else { return }
        let track = await LocalVideoTrack.createBufferTrack(name: Track.screenShareVideoName, source: .screenShareVideo)
        guard let capturer = track.capturer as? BufferCapturer else { throw CallScreenNotShown() }
        // Upright, as a device's screen is.
        let made = CallFrames(into: capturer, width: 360, height: 780)
        screenFrames = made
        made.begin()
        _ = try await participant.publish(videoTrack: track, options: Self.screenSent)
    }

    /// Our screen is no longer shown, however that came: what makes it stops, and a
    /// broadcast that is still going is asked to end. (Once: called again before it has said
    /// so, as when a call that was left is over a moment later, our screen is no longer
    /// shown, and nothing is asked.)
    private func stopScreen() {
        screenFrames?.end()
        screenFrames = nil
        if state.screen && ScreenBroadcast.here && ScreenBroadcast.going { ScreenBroadcast.stop() }
    }

    /// An emoji or a hand of ours. (What is seen of it, the core tells.)
    func gesture(_ send: @escaping (Call) async throws -> Void) {
        guard let call = joined, !ended, !leaving else { return }
        change { $0.unsaid = false }
        Task {
            do {
                try await send(call)
            } catch {
                NSLog("smaltino-call: a gesture was not sent: %@", callSaid(error))
                if !ended && !leaving { change { $0.unsaid = true } }
            }
        }
    }

    /// Leaves the call.
    func leave() {
        guard !ended, !leaving else { return }
        leaving = true
        // Not in it yet: what was asked of the homeserver is taken back as soon as it has
        // answered (`start` sees to that), and then the call is over.
        if let joined { joined.leave() } else { change { $0.status = .leaving } }
        // Nothing more is said or heard from this moment, whatever the homeserver takes.
        hangUp()
    }

    private func hangUp() {
        let rooms = connections.map(\.room)
        connections.removeAll()
        heardThrough.removeAll()
        stopFrames()
        stopScreen()
        if state.connected || state.camera || state.screen || !state.pictures.isEmpty {
            change {
                $0.connected = false
                $0.camera = false
                $0.screen = false
                $0.pictures = []
            }
        }
        // (Not on the main thread, which may be busy: whom the SFU has still, the others in the call
        // wait for when their membership goes, `tellAtSfu`.)
        for room in rooms { Task.detached(priority: .userInitiated) { await room.disconnect() } }
    }

    private func finish(_ problem: CallProblem?) {
        guard !ended else { return }
        NSLog("smaltino-call: the call is over%@", problem.map { ": \($0)" } ?? "")
        ended = true
        hangUp()
        telling.finish()
        if standIn { CallTone.shared.end() }
        if let routes { NotificationCenter.default.removeObserver(routes) }
        routes = nil
        // Asked to leave, it ends without a word, unless it was left for a reason; what broke
        // it off otherwise is said.
        change {
            $0.status = .left
            $0.over = true
            $0.problem = leaving ? reason : problem ?? reason
        }
        joined = nil
        for task in work { task.cancel() }
        work.removeAll()
    }
}

/// iOS has not let the app use the camera (the app asks first: Calls.swift).
private struct CallRefused: Error {}

/// LiveKit's library published nothing for the screen, without saying why.
private struct CallScreenNotShown: LocalizedError {
    var errorDescription: String? { "nothing was sent" }
}

/// What went wrong, in words: what the core said, or what iOS or LiveKit did.
func callSaid(_ error: Error) -> String {
    if case .Failed(let message) = error as? ClientError { return message }
    return error.localizedDescription
}
