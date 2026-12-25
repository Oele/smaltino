import AVFoundation
import CallKit
import PushKit
import UIKit

// The iPhone's own call screen (CallKit), for being called while the app is not on screen, and
// for the call that goes on. A ring comes here from the extension for notifications, which has
// read it, by way of iOS (CallHandOver.swift): iOS starts or wakes the app for it, locked or not,
// and has the call screen as soon as the app says so. From then on the app says what becomes of
// it, and iOS what the user chose there.
//
// What a ring needs to be on the call screen is what was handed over, and nothing else: it is
// told of before the core, the keychain, a store or the network is asked anything. It ends by
// whichever says so first (`watch`): the homeserver, asked every second what became of the ring
// (`ringEndFor`, which needs neither the stores nor a sync); or the clock, at the ring's end,
// which needs nobody. Not by the core (Ringing.swift), which is only just awake then and still
// catching up: while it had a say, a ring went from the test iPhone after four seconds with
// nobody having answered it (24 December 2026). "Missed call" stays a notification, which the
// extension asked iOS for before it handed the ring over.
//
// A call that the user joins or begins in the app is told of there as well (`begin`): it shows,
// is muted and is ended in the one place where iOS has every call, and a call by telephone that
// comes meanwhile holds it instead of taking its sound away. iOS then gives the call its sound
// (CallAudio.swift). Where iOS will not have a call there, it goes on without.
//
// Whether a call is by video or by voice is said with it (`video`): iOS shows a video call as
// one, and once it is answered opens the app, where its pictures are. The camera is on only for
// a video call one begins oneself; answered, it is off until it is turned on in the app.
//
// In China there is none of this (`CallHandOver.here`), nor in a simulator, where the tests have
// a stand-in for iOS's part (`StandInCallScreen`): what is said between the two is a protocol.

/// Why a call is no longer on the call screen, as the app says it.
enum SystemCallEnd: String {
    /// The one who called gave up, or the call is over.
    case ended
    /// The ring was over by itself.
    case ranOut
    case answeredElsewhere
    case declinedElsewhere
    /// It could not be joined, or broke off.
    case failed
}

/// Why iOS did not take a call onto its call screen.
enum SystemCallRefused: Error {
    /// The user's Focus, or that they blocked the one who calls: not to be told of it another
    /// way either.
    case quiet
    /// It has it already.
    case known
    case other(String)
}

/// iOS's call screen, as far as the app asks things of it.
@MainActor
protocol SystemCallScreen: AnyObject {
    /// Shows that `who` calls, by `video` or by voice. Asked at once, on the thread this is
    /// called on; `taken` says what came of it.
    func ring(_ id: UUID, from who: String, video: Bool, taken: @escaping @MainActor (SystemCallRefused?) -> Void)
    /// The call is no longer on, for `why`.
    func over(_ id: UUID, _ why: SystemCallEnd)
    /// Asks for a call with `who`, by `video` or not, that the user joins or begins in the app;
    /// throws where iOS will not have it.
    func begin(_ id: UUID, with who: String, video: Bool) async throws
    /// A call begun in the app is one now.
    func connected(_ id: UUID)
    /// The user left the call, or muted themselves, in the app.
    func leave(_ id: UUID) async throws
    func mute(_ id: UUID, _ muted: Bool) async throws
}

/// The rings and the call on iOS's call screen.
@MainActor
final class SystemCalls: NSObject {
    static let shared = SystemCalls()

    /// iOS's call screen; nil where there is none.
    private var screen: SystemCallScreen?
    private var registry: PKPushRegistry?

    /// A ring on the call screen, until it is over or its call is on.
    private final class Rung {
        let handed: CallHandOver.Handed
        var watching: [Task<Void, Never>] = []
        /// Answered there, its call being joined; and what tells iOS that it is.
        var answered = false
        var joined: ((Bool) -> Void)?
        init(_ handed: CallHandOver.Handed) { self.handed = handed }
    }

    private var rung: [UUID: Rung] = [:]

    /// The call the app is in, as the call screen has it.
    private struct Going {
        let id: UUID
        /// Whether it is said to be one now (`SystemCallScreen.connected`, or its answer).
        var on = false
        var muted = false
    }

    private var going: Going?

    /// From the app's start on, before anything else: a ring may be what it was started for.
    func begin() {
        #if DEBUG
        // For the tests that look at a ring's notification (`CallHandOver.off`).
        let arguments = ProcessInfo.processInfo.arguments
        if arguments.contains("--no-call-screen") {
            CallHandOver.off = true
        } else if arguments.contains("--forget-everything") {
            CallHandOver.off = false
        }
        if let standIn = StandInCallScreen.asked() {
            screen = standIn
            standIn.begin()
        }
        #endif
        if screen == nil, CallHandOver.here {
            screen = CallKitScreen()
            let registry = PKPushRegistry(queue: .main)
            registry.delegate = self
            registry.desiredPushTypes = [.voIP]
            self.registry = registry
        }
        CallHandOver.appRingsItself = false
        CallHandOver.answerWhetherAppRings()
        let center = NotificationCenter.default
        for name in [UIApplication.didBecomeActiveNotification, UIApplication.willResignActiveNotification,
                     UIApplication.didEnterBackgroundNotification] {
            center.addObserver(forName: name, object: nil, queue: .main) { _ in
                MainActor.assumeIsolated { SystemCalls.shared.say(active: name == UIApplication.didBecomeActiveNotification) }
            }
        }
    }

    private var active = false

    /// Tells the extension whether the app rings itself: in front, and in a call.
    private func say(active: Bool? = nil) {
        if let active { self.active = active }
        CallHandOver.appRingsItself = self.active || Calls.shared.going
    }

    // MARK: a ring

    /// Whether the ring `eventId` is on the call screen (or its call is being joined from
    /// there): the app itself does not ring for it then (Ringing.swift).
    func has(_ eventId: String) -> Bool { rung[CallHandOver.id(of: eventId)] != nil }

    /// The extension handed a ring over (`payload`): on the call screen, at once. `must`: iOS
    /// ends an app that tells of no call now. `done` once iOS has it.
    func came(_ payload: [AnyHashable: Any], must: Bool, done: @escaping () -> Void) {
        guard let screen else { return done() }
        guard let handed = CallHandOver.ring(in: payload), handed.until > Date() else {
            // Nothing to ring for (it came too late, or says nothing the app knows): told of
            // where it must be, and over at once. ("Missed call" says the rest.)
            NSLog("smaltino-ring: a ring came to the call screen too late, or none")
            guard must else { return done() }
            let id = UUID()
            return screen.ring(id, from: t("Missed call"), video: false) { _ in
                screen.over(id, .ranOut)
                done()
            }
        }
        // The app came to the front meanwhile, and rings itself; or is in a call: a notification.
        if !must, active, handed.account == AccountsHere.shown { return done() }
        if !must, Calls.shared.going {
            CallNotifications.ring(handed)
            return done()
        }
        let id = handed.id
        screen.ring(id, from: handed.who, video: handed.video) { [self] refused in
            defer { done() }
            switch refused {
            case nil:
                NSLog("smaltino-ring: a ring is on the call screen")
            case .known:
                NSLog("smaltino-ring: the call screen has the ring already")
            case .quiet:
                // As a telephone does then: nothing now, and "Missed call" after.
                NSLog("smaltino-ring: iOS keeps a ring quiet")
                forget(id)
            case let .other(why):
                NSLog("smaltino-ring: iOS did not take a ring onto the call screen: \(why)")
                forget(id)
                CallNotifications.ring(handed)
            }
        }
        guard rung[id] == nil else { return }
        let ring = Rung(handed)
        rung[id] = ring
        Ringing.shared.look()
        watch(id, ring)
    }

    /// Looks at what becomes of a ring until it is over: see above.
    private func watch(_ id: UUID, _ ring: Rung) {
        let handed = ring.handed
        ring.watching.append(Task { [weak self] in
            try? await Task.sleep(for: .seconds(max(0, handed.until.timeIntervalSinceNow)))
            guard !Task.isCancelled else { return }
            self?.over(id, .ranOut)
        })
        ring.watching.append(Task { [weak self] in
            while !Task.isCancelled, handed.until.timeIntervalSinceNow > 1 {
                let ended = await Self.became(handed)
                guard !Task.isCancelled else { return }
                switch ended {
                case .givenUp: self?.over(id, .ended)
                case .answered: self?.over(id, .answeredElsewhere)
                case .declined: self?.over(id, .declinedElsewhere)
                case .unknown:
                    // (Refused, as with a token that ran out, which the core renews meanwhile.)
                    try? await Task.sleep(for: .seconds(2))
                    continue
                }
                return
            }
        })
        // The core awake meanwhile, as the ring's account: an answer joins at once, and a decline
        // goes out. It pauses again after, unless the call is on (Background.swift).
        Task {
            await Background.shared.awake("a ring on the call screen", in: handed.roomId, as: handed.account) { _ in
                while self.rung[id] != nil { try? await Task.sleep(for: .milliseconds(200)) }
            }
        }
    }

    /// What the homeserver says became of a ring, asked away from the screen's thread (what
    /// brings the account back is read from the keychain first).
    private nonisolated static func became(_ handed: CallHandOver.Handed) async -> RingEnd {
        guard let kept = AccountsHere.all().first(where: { $0.userId == handed.account })?.kept else { return .unknown }
        return await ringEndFor(session: kept.session, roomId: handed.roomId, eventId: handed.eventId,
                                within: max(0, handed.until.timeIntervalSinceNow))
    }

    /// The ring `id` is over before it was answered here, for `why`.
    private func over(_ id: UUID, _ why: SystemCallEnd) {
        guard let ring = rung[id], !ring.answered else { return }
        NSLog("smaltino-ring: a ring on the call screen is over: \(why.rawValue)")
        screen?.over(id, why)
        forget(id)
        switch why {
        // (At the ring's own end iOS says "Missed call" by itself.)
        case .ranOut, .failed: break
        case .ended: CallNotifications.missedNow(ring.handed.eventId)
        case .answeredElsewhere, .declinedElsewhere:
            Task { await CallNotifications.declined(ring.handed.eventId) }
        }
    }

    private func forget(_ id: UUID) {
        guard let ring = rung.removeValue(forKey: id) else { return }
        for task in ring.watching { task.cancel() }
        Ringing.shared.look()
    }

    // MARK: what the user chose on the call screen

    /// "Accept": the account comes on screen (as when a notification is touched), and the call is
    /// joined, from wherever the app is. `done` once it is (or is not): iOS shows the call as
    /// connecting meanwhile, and gives it its sound after.
    func answer(_ id: UUID, done: @escaping (Bool) -> Void) {
        guard let ring = rung[id], !ring.answered else { return done(false) }
        NSLog("smaltino-ring: answered on the call screen")
        // (A call that was on makes way: `Calls.join` leaves it.)
        leaveBefore()
        ring.answered = true
        ring.joined = done
        for task in ring.watching { task.cancel() }
        let handed = ring.handed
        Task {
            await CallAudio.waitForSystem(speaker: false)
            guard rung[id] != nil else { return }
            going = Going(id: id)
            Push.shared.touched(handed.roomId, for: handed.account)
            let joined = await Ringing.shared.answered(handed.roomId, ring: handed.eventId, as: handed.account, on: id)
            guard joined else { return answered(id, false) }
            // Joined, or over, as the call itself says (`follow`); or neither in time.
            try? await Task.sleep(for: .seconds(Self.joiningWithin))
            guard rung[id] != nil else { return }
            NSLog("smaltino-ring: the call answered was not joined in time")
            Calls.shared.leave()
            answered(id, false)
        }
    }

    /// How long a call may take to be joined once it was answered.
    private static let joiningWithin = 40.0

    /// The call answered as `id` is on, or could not be joined.
    private func answered(_ id: UUID, _ joined: Bool) {
        guard let ring = rung[id] else { return }
        NSLog("smaltino-ring: the call answered on the call screen \(joined ? "is on" : "could not be joined")")
        ring.joined?(joined)
        forget(id)
        if joined {
            soundWithin()
        } else {
            screen?.over(id, .failed)
            if going?.id == id { going = nil }
        }
        say()
    }

    /// "Decline", or "End": the ring is declined, as from its notification, or the call left.
    /// Gone from the call screen at once, whatever the word of it takes.
    func end(_ id: UUID) {
        if let ring = rung[id], !ring.answered {
            NSLog("smaltino-ring: declined on the call screen")
            let handed = ring.handed
            Task {
                await NotificationActions.decline(handed.roomId, ring: handed.eventId, as: handed.account)
            }
            // (After: the core stays awake from the one to the other.)
            Task { forget(id) }
            return
        }
        if let ring = rung[id] {
            // Given up while it was being joined.
            ring.joined?(false)
            forget(id)
        }
        guard going?.id == id else { return }
        going = nil
        Calls.shared.leave()
        say()
    }

    /// "Mute" on the call screen.
    func mute(_ id: UUID, _ muted: Bool) {
        guard going?.id == id else { return }
        going?.muted = muted
        if Calls.shared.state?.muted != muted { Calls.shared.mute(muted) }
    }

    /// The call is held, for another that was answered, or taken up again.
    func hold(_ id: UUID, _ held: Bool) {
        guard going?.id == id else { return }
        Calls.shared.hold(held)
    }

    /// iOS lost its calls (its part for them started anew): none is on any more.
    func reset() {
        for id in rung.keys { forget(id) }
        guard going != nil else { return }
        going = nil
        Calls.shared.leave()
        say()
    }

    // MARK: the call

    /// Whether the call the app is in is on the call screen.
    var hasTheCall: Bool { going != nil }

    /// A call with `who` is joined or begun in the app, by `video` where the camera is on from the
    /// start: on the call screen too, in the place of the one before. Whether iOS has it, and
    /// gives it its sound; else it goes on without.
    func join(with who: String, video: Bool) async -> Bool {
        leaveBefore()
        guard let screen else { return false }
        let id = UUID()
        await CallAudio.waitForSystem(speaker: true)
        going = Going(id: id)
        do {
            try await screen.begin(id, with: NotificationShows.chosen == .nothing ? t("Call") : who, video: video)
            soundWithin()
            return true
        } catch {
            NSLog("smaltino-call: iOS did not take the call onto the call screen: \(error)")
            if going?.id == id { going = nil }
            await CallAudio.own()
            return false
        }
    }

    /// The call that was on makes way for another.
    private func leaveBefore() {
        guard let before = going else { return }
        going = nil
        screen?.over(before.id, .ended)
    }

    /// Before the call answered as `id` on the call screen is joined in the app (Calls.swift):
    /// whether it is still wanted.
    func joins(_ id: UUID) -> Bool { going?.id == id && rung[id] != nil }

    /// iOS is to give the call its sound now; where it does not within a few seconds, the call
    /// begins it itself (CallAudio.swift).
    private func soundWithin() {
        Task {
            try? await Task.sleep(for: .seconds(6))
            guard going != nil, Calls.shared.state?.held != true else { return }
            CallAudio.beginIfNot()
        }
    }

    /// What the call is now (Calls.swift), whenever that changes: what of it the call screen
    /// shows, or it is over there too.
    func follow(_ state: CallState?) {
        defer { say() }
        guard let call = going else { return }
        guard let state, !state.over else {
            going = nil
            if let ring = rung[call.id] {
                // Over before it was on.
                ring.joined?(false)
                forget(call.id)
            }
            NSLog("smaltino-call: the call is over on the call screen too")
            if state?.problem != nil {
                screen?.over(call.id, .failed)
            } else {
                Task { [screen] in
                    // (As the user leaving it, which it mostly is; over all the same where iOS
                    // will not take that.)
                    do { try await screen?.leave(call.id) } catch { screen?.over(call.id, .ended) }
                }
            }
            return
        }
        if state.connected, !call.on {
            if rung[call.id] != nil {
                going?.on = true
                answered(call.id, true)
            } else if state.members.contains(where: { !$0.own }) {
                going?.on = true
                screen?.connected(call.id)
            }
        }
        if state.muted != call.muted, going?.on == true {
            going?.muted = state.muted
            Task { [screen] in try? await screen?.mute(call.id, state.muted) }
        }
    }
}

// MARK: a push for a call

extension SystemCalls: PKPushRegistryDelegate {
    nonisolated func pushRegistry(_ registry: PKPushRegistry, didUpdate pushCredentials: PKPushCredentials, for type: PKPushType) {
        // (Nobody is told of the token: what comes here comes from the app's own extension.)
        NSLog("smaltino-ring: ready for the call screen")
    }

    nonisolated func pushRegistry(_ registry: PKPushRegistry, didReceiveIncomingPushWith payload: PKPushPayload,
                                  for type: PKPushType, completion: @escaping () -> Void) {
        MainActor.assumeIsolated { came(payload.dictionaryPayload, must: true, done: completion) }
    }

    @available(iOS 26.4, *)
    nonisolated func pushRegistry(_ registry: PKPushRegistry, didReceiveIncomingVoIPPushWith payload: PKPushPayload,
                                  metadata: PKVoIPPushMetadata, withCompletionHandler completion: @escaping () -> Void) {
        let must = metadata.mustReport
        MainActor.assumeIsolated { came(payload.dictionaryPayload, must: must, done: completion) }
    }
}

// MARK: CallKit

/// iOS's call screen itself.
@MainActor
private final class CallKitScreen: NSObject, SystemCallScreen, CXProviderDelegate {
    private let provider: CXProvider
    private let controller = CXCallController()
    /// Whether it was told to ring without a sound.
    private var silent = NotificationSound.call.silent

    /// With the ringtone the user has for calls, or none (`NotificationSound`): iOS rings on its
    /// call screen itself, and is kept from that only with a sound that has nothing in it.
    private static func configuration(silent: Bool) -> CXProviderConfiguration {
        let has = CXProviderConfiguration()
        if silent { has.ringtoneSound = "no-ringtone.wav" }
        // One call at a time, of any number of people, as the app has it.
        has.maximumCallGroups = 1
        has.maximumCallsPerCallGroup = 1
        has.supportsVideo = true
        has.supportedHandleTypes = [.generic]
        // Not among the calls of the telephone, which iCloud keeps with the user's other
        // devices: who one talks with stays in the app.
        has.includesCallsInRecents = false
        // On the call screen's way back into the app.
        has.iconTemplateImageData = UIImage(named: "CallMark")?.pngData()
        return has
    }

    override init() {
        provider = CXProvider(configuration: Self.configuration(silent: silent))
        super.init()
        provider.setDelegate(self, queue: nil)
    }

    private static func update(_ who: String, video: Bool) -> CXCallUpdate {
        let update = CXCallUpdate()
        update.remoteHandle = CXHandle(type: .generic, value: who)
        update.localizedCallerName = who
        update.hasVideo = video
        update.supportsHolding = true
        update.supportsGrouping = false
        update.supportsUngrouping = false
        update.supportsDTMF = false
        return update
    }

    func ring(_ id: UUID, from who: String, video: Bool, taken: @escaping @MainActor (SystemCallRefused?) -> Void) {
        CallScreenLog.note(video ? "ring (video)" : "ring", id)
        if silent != NotificationSound.call.silent {
            silent.toggle()
            provider.configuration = Self.configuration(silent: silent)
        }
        provider.reportNewIncomingCall(with: id, update: Self.update(who, video: video)) { error in
            onMain {
                guard let error else {
                    CallScreenLog.note("ringing", id)
                    return taken(nil)
                }
                CallScreenLog.note("refused \((error as NSError).domain) \((error as NSError).code)", id)
                switch (error as? CXErrorCodeIncomingCallError)?.code {
                case .filteredByDoNotDisturb, .filteredByBlockList: taken(.quiet)
                case .callUUIDAlreadyExists: taken(.known)
                default: taken(.other("\(error)"))
                }
            }
        }
    }

    func over(_ id: UUID, _ why: SystemCallEnd) {
        CallScreenLog.note("over \(why.rawValue)", id)
        let reason: CXCallEndedReason = switch why {
        case .ended: .remoteEnded
        case .ranOut: .unanswered
        case .answeredElsewhere: .answeredElsewhere
        case .declinedElsewhere: .declinedElsewhere
        case .failed: .failed
        }
        provider.reportCall(with: id, endedAt: nil, reason: reason)
    }

    func begin(_ id: UUID, with who: String, video: Bool) async throws {
        CallScreenLog.note(video ? "begin (video)" : "begin", id)
        let action = CXStartCallAction(call: id, handle: CXHandle(type: .generic, value: who))
        action.isVideo = video
        try await controller.request(CXTransaction(action: action))
        provider.reportCall(with: id, updated: Self.update(who, video: video))
        provider.reportOutgoingCall(with: id, startedConnectingAt: nil)
    }

    func connected(_ id: UUID) {
        CallScreenLog.note("connected", id)
        provider.reportOutgoingCall(with: id, connectedAt: nil)
    }

    func leave(_ id: UUID) async throws {
        CallScreenLog.note("leave", id)
        try await controller.request(CXTransaction(action: CXEndCallAction(call: id)))
    }

    func mute(_ id: UUID, _ muted: Bool) async throws {
        CallScreenLog.note(muted ? "mute" : "unmute", id)
        try await controller.request(CXTransaction(action: CXSetMutedCallAction(call: id, muted: muted)))
    }

    // What the user chose there, or iOS did. (On the main thread: the delegate has no queue of
    // its own.)

    nonisolated func providerDidReset(_ provider: CXProvider) {
        MainActor.assumeIsolated {
            CallAudio.ended()
            SystemCalls.shared.reset()
        }
    }

    nonisolated func provider(_ provider: CXProvider, perform action: CXStartCallAction) {
        action.fulfill()
    }

    nonisolated func provider(_ provider: CXProvider, perform action: CXAnswerCallAction) {
        MainActor.assumeIsolated {
            CallScreenLog.note("user answers", action.callUUID)
            SystemCalls.shared.answer(action.callUUID) { joined in
                CallScreenLog.note(joined ? "answer fulfilled" : "answer failed", action.callUUID)
                if joined { action.fulfill() } else { action.fail() }
            }
        }
    }

    nonisolated func provider(_ provider: CXProvider, perform action: CXEndCallAction) {
        MainActor.assumeIsolated {
            CallScreenLog.note("user ends", action.callUUID)
            SystemCalls.shared.end(action.callUUID)
            action.fulfill()
        }
    }

    nonisolated func provider(_ provider: CXProvider, perform action: CXSetMutedCallAction) {
        MainActor.assumeIsolated {
            CallScreenLog.note(action.isMuted ? "muted" : "unmuted", action.callUUID)
            SystemCalls.shared.mute(action.callUUID, action.isMuted)
            action.fulfill()
        }
    }

    nonisolated func provider(_ provider: CXProvider, perform action: CXSetHeldCallAction) {
        MainActor.assumeIsolated {
            CallScreenLog.note(action.isOnHold ? "held" : "taken up", action.callUUID)
            SystemCalls.shared.hold(action.callUUID, action.isOnHold)
            action.fulfill()
        }
    }

    nonisolated func provider(_ provider: CXProvider, timedOutPerforming action: CXAction) {
        MainActor.assumeIsolated { CallScreenLog.note("timed out \(type(of: action))", (action as? CXCallAction)?.callUUID) }
    }

    nonisolated func provider(_ provider: CXProvider, didActivate audioSession: AVAudioSession) {
        MainActor.assumeIsolated { CallScreenLog.note("sound on", nil) }
        CallAudio.began()
    }

    nonisolated func provider(_ provider: CXProvider, didDeactivate audioSession: AVAudioSession) {
        MainActor.assumeIsolated { CallScreenLog.note("sound off", nil) }
        CallAudio.ended()
    }
}
