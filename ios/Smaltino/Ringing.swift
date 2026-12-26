import AVFoundation
import SwiftUI

// Being called: someone started a call and asked for the user to be rung, as a phone
// rings, or to be told. What is on is the core's to say (`subscribeRings`, rings.rs: until
// it is answered here or on another device, declined, given up or run out). Here it is made
// heard and seen while the app is on screen: a ringtone made of tones, and a bar over the
// screen with who is calling and the two answers. As Android's Ringing.kt and the web's
// Ringing.tsx. While the app is out of sight, the ring is on the iPhone's own call screen
// (SystemCalls.swift), or a notification that the extension for notifications makes, as is the
// missed call after it; what the app hears itself makes way for that (CallNotifications.swift).

/// The rings of the account signed in, and what answers them.
@Observable @MainActor
final class Ringing {
    static let shared = Ringing()

    /// What is on, for the screen: what the core says is on (`heardOn`), but those held.
    private(set) var rings: [Ring] = []
    /// What the core says is on.
    @ObservationIgnored private var heardOn: [Ring] = []
    /// The rings that were on as the app left the screen, neither shown nor sounded once it
    /// is back until the core has looked at them with what the sync brought then (`cameBack`).
    @ObservationIgnored private var held: Set<String> = []

    @ObservationIgnored private weak var session: Session?
    @ObservationIgnored private var listening: Subscription?
    @ObservationIgnored private var missing: Subscription?
    @ObservationIgnored private var tone: RingTone?
    /// The room whose ring is to be answered once it is heard, and until when.
    @ObservationIgnored private var answering: (roomId: String, until: Date)?
    /// The rings that were on lately (their events' IDs): a call missed that never was is
    /// said quietly (`missed`).
    @ObservationIgnored private var wereOn: [String] = []

    /// Hears of the rings of this account from now on.
    func watch(_ session: Session) {
        listening?.cancel()
        self.session = session
        listening = session.client.subscribeRings(listener: RingsHeard { rings in
            onMain { Ringing.shared.heard(rings) }
        })
        // A call that rang unanswered is said so, as on Android.
        missing?.cancel()
        let account = session.userId
        missing = session.client.subscribeMissedCalls(listener: MissedCallsHeard { ring in
            onMain { Ringing.shared.missed(ring, account: account) }
        })
    }

    /// No longer: the account is signed out.
    func stop() {
        listening?.cancel()
        listening = nil
        missing?.cancel()
        missing = nil
        session = nil
        held = []
        heard([])
    }

    /// A call missed, as the core says: with a sound where it rang here, quietly where it
    /// never did, or was over as the app came back (`cameBack`). The core says a ring missed without ringing where the one who called had
    /// left before it was heard: an iPhone opened after Element X had hung up rang again,
    /// with its sound, and then said the call was missed (build 1238, 3 December 2026);
    /// that is shown as missed at once, without a sound (iOS rang it out of sight already,
    /// or it was never heard at all).
    private func missed(_ ring: Ring, account: String) {
        CallScreenLog.note("(missed, says the core)", CallHandOver.id(of: ring.eventId))
        let quietly = !wereOn.contains(ring.eventId) || held.contains(ring.eventId)
        CallNotifications.missed(ring, account: account, quietly: quietly)
    }

    /// Whether the core has the ring `eventId` on: one the app rings itself while it is in
    /// front (or will, once a ring held as the app came back has been looked at).
    func hears(_ eventId: String) -> Bool {
        heardOn.contains { $0.eventId == eventId }
    }

    private func heard(_ now: [Ring]) {
        let gone = heardOn.filter { ring in !now.contains { $0.eventId == ring.eventId } }
        for ring in now where !wereOn.contains(ring.eventId) { wereOn = Array(wereOn.suffix(31)) + [ring.eventId] }
        for ring in now where !hears(ring.eventId) { CallScreenLog.note("(the core hears it)", CallHandOver.id(of: ring.eventId)) }
        for ring in gone { CallScreenLog.note("(the core hears it no more)", CallHandOver.id(of: ring.eventId)) }
        heardOn = now
        CallNotifications.heard(now, gone: gone)
        show()
    }

    /// The app is back on screen, and the core is resuming (Background.swift): the rings that
    /// were on as it left are held, neither shown nor sounded, until the core has looked at
    /// them with the first answer of the sync (`ringsLookedAt`). One whose caller left
    /// meanwhile is over by then, and its missed call is said quietly: an iPhone opened
    /// after Element X had given up rang the old ring again, with its sound, for a few
    /// seconds (build 1238, 3 December 2026). One still on is shown and sounded then.
    func cameBack(_ resumed: Task<Void, Never>) {
        guard let client = session?.client, !heardOn.isEmpty else { return }
        let left = Set(heardOn.map(\.eventId))
        held.formUnion(left)
        show()
        Task { @MainActor in
            await resumed.value
            let still = Set(await client.ringsLookedAt().map(\.eventId))
            let over = left.subtracting(still)
            wereOn.removeAll { over.contains($0) }
            held.subtract(left)
            show()
        }
    }

    /// A ring came onto iOS's call screen, or is there no more (SystemCalls.swift): what is on
    /// is shown and sounded anew.
    func look() { show() }

    /// What is on, but those held, shown and sounded.
    private func show() {
        // (Nor one on iOS's own call screen, which rings for it: SystemCalls.swift.)
        let now = heardOn.filter { !held.contains($0.eventId) && !SystemCalls.shared.has($0.eventId) }
        rings = now
        updateTone()
        if let wanted = answering {
            if Date() > wanted.until {
                answering = nil
            } else if let ring = now.first(where: { $0.roomId == wanted.roomId && $0.rings }) {
                answering = nil
                answer(ring)
            }
        }
    }

    /// One sound, however many are calling. A change to the ringtone can silence
    /// it while the call is still waiting to be answered.
    func updateTone() {
        let ringing = !NotificationSound.call.silent && rings.contains { $0.rings }
        if ringing && tone == nil {
            tone = RingTone()
        } else if !ringing {
            tone?.stop()
            tone = nil
        }
    }

    /// "Answer" on the notification of the ring `ring` (its event's ID) in `roomId`, for
    /// `account`, which brought the app to the front (NotificationActions.swift): the ring
    /// is taken away by its event, whether the core has heard it itself yet or not, and the
    /// room's call is joined, as `account`'s once that is on screen (the touch puts it there,
    /// `Push.touched`). After a wake out of sight, as for a "Decline" before, the app's sync
    /// had not brought the ring within twenty seconds, and the call was never joined (a
    /// test, 3 December 2026). Where the notification does not name its ring, the ring of
    /// the room is answered once the app has heard it (`answerOnceHeard`).
    func answer(_ roomId: String, ring: String?, as account: String?) {
        guard let ring else { return answerOnceHeard(roomId) }
        Task { await answered(roomId, ring: ring, as: account) }
    }

    /// The same, for a ring answered on its notification or on iOS's call screen (`call`, as it
    /// goes by there: SystemCalls.swift). Whether its call began to be joined.
    @discardableResult
    func answered(_ roomId: String, ring: String, as account: String?, on call: UUID? = nil) async -> Bool {
        let until = Date().addingTimeInterval(15)
        while Date() < until, session == nil || (account != nil && session?.userId != account) {
            try? await Task.sleep(for: .milliseconds(100))
        }
        guard let session, account == nil || session.userId == account else {
            NSLog("smaltino-ring: no account on screen to answer the call as")
            return false
        }
        CallNotifications.answering(ring)
        do {
            try session.client.dismissRingEvent(roomId: roomId, eventId: ring)
        } catch {
            NSLog("smaltino-ring: the ring answered was not taken away: \(said(error))")
        }
        return await join(roomId, as: session, on: call)
    }

    /// The ring of `roomId` is answered as soon as the app has heard it itself, as it does a
    /// moment after it is back; within twenty seconds, or not at all (it was over by then).
    private func answerOnceHeard(_ roomId: String) {
        answering = (roomId, Date().addingTimeInterval(20))
        show()
    }

    /// Answers: the ring is over, the conversation opens, and its call is joined.
    func answer(_ ring: Ring) {
        guard let session else { return }
        CallNotifications.answering(ring.eventId)
        session.client.dismissRing(roomId: ring.roomId)
        Task { await join(ring.roomId, as: session) }
    }

    /// The conversation `roomId` opens, and its call is joined, as `session`'s (as `call`, where
    /// it was answered on iOS's call screen). Whether it began to be: the account has the room.
    @discardableResult
    private func join(_ roomId: String, as session: Session, on call: UUID? = nil) async -> Bool {
        Push.shared.opened = roomId
        // Past the step after signing in, should it still be open (DeviceCheckView.swift): the call's
        // own screen lies over the rooms, which go on saying that this device is not verified.
        session.confirming = false
        // (Right after a start of the app its rooms can still be on their way.)
        let until = Date().addingTimeInterval(10)
        var room = session.rooms.first { $0.id == roomId }
        while room == nil, Date() < until {
            try? await Task.sleep(for: .milliseconds(100))
            room = session.rooms.first { $0.id == roomId }
        }
        guard let room else { return false }
        await Calls.shared.join(session, room: room, answered: call)
        return true
    }

    /// Declines: the ring is over here, and the one who called is told, as are the
    /// account's other devices, which stop ringing. Its notification goes, with the "Missed
    /// call" that waits for its end. The word to the one who called is tried again for a
    /// while where it does not go out at once (the core's `declineRing`), as right after a
    /// start of the app from the ring's notification, when it did not reach Element X on a
    /// device (2 December 2026); should the app leave the screen meanwhile, it is finished
    /// before the core pauses (`Background.finishing`).
    func decline(_ ring: Ring) {
        guard let client = session?.client else { return }
        Task { await CallNotifications.declined(ring.eventId) }
        Task {
            await Background.shared.finishing("decline") {
                do {
                    try await client.declineRing(roomId: ring.roomId)
                } catch {
                    NSLog("smaltino-ring: could not decline the call: \(said(error))")
                }
            }
        }
    }
}

final class RingsHeard: RingListener, @unchecked Sendable {
    private let heard: @Sendable ([Ring]) -> Void
    init(_ heard: @escaping @Sendable ([Ring]) -> Void) { self.heard = heard }
    func onRings(rings: [Ring]) { heard(rings) }
}

/// One of a ring's answers: a drawing on a round ground of its own colour, 44 points across;
/// on no ground of its own (nil), the system's quiet fill.
private struct RingButton: View {
    /// The green of answering a call: the same on Android (Calls.kt) and the web (styles.css).
    static let answerGreen = Color(red: 0x1E / 255, green: 0x8E / 255, blue: 0x3E / 255)

    let symbol: String
    let label: String
    let ground: Color?
    let id: String
    let act: () -> Void

    var body: some View {
        Button(action: act) {
            // (A drawing, not words: kept outside the type roles, at iOS's size for a symbol in a
            // circle of 44.)
            Image(systemName: symbol)
                .font(.title3)
                // (Larger text makes the drawing larger only so far: it stays in its circle.)
                .dynamicTypeSize(...DynamicTypeSize.xxxLarge)
                .foregroundStyle(ground == nil ? AnyShapeStyle(Theme.onSurface) : AnyShapeStyle(Color.white))
                .frame(width: 44, height: 44)
                // (Kept outside the roles: a button without a colour of its own on iOS's own fill,
                // as the system's grounds are kept (design step 9, Q1).)
                .background(ground.map { AnyShapeStyle($0) } ?? AnyShapeStyle(Color(.tertiarySystemFill)), in: Circle())
                .contentShape(Circle())
        }
        .buttonStyle(.pressed)
        .accessibilityLabel(label)
        .accessibilityIdentifier(id)
    }
}

/// Being called, said above the screen: who is calling, the way into the call and the way
/// to be left alone. Nothing while nobody is.
struct RingingBar: View {
    let session: Session
    @Environment(\.dynamicTypeSize) private var typeSize

    var body: some View {
        let rings = Ringing.shared.rings
        if !rings.isEmpty {
            VStack(spacing: Space.s) {
                ForEach(rings, id: \.eventId) { ring in
                    HStack(spacing: Space.s) {
                        // Who is calling, by their picture, as on Android and the web.
                        Avatar(session: session, id: ring.caller.userId, name: ring.caller.displayName ?? localpart(ring.caller.userId),
                               mxc: ring.caller.avatarUrl, size: 36)
                        // At an accessibility size of text (LargeText.swift) the two answers
                        // stand under the words, together, where they begin, where beside them
                        // the longest of the words would break (`BesideOrUnder`), as on Android
                        // and the web: beside them the caller's name broke. Below those sizes
                        // beside them, by the same layout: the same views at every size.
                        BesideOrUnder(gap: Space.s, under: Space.s, large: typeSize.isAccessibilitySize) {
                            told(ring)
                            HStack(spacing: Space.s) { answers(ring) }
                            HiddenWords(text: ring.rings ? "\(ringWording(ring)) \(ringKind(ring))" : ringWording(ring), font: .titleSmall)
                        }
                    }
                    .padding(.leading, Space.m)
                    .padding(.trailing, Space.s)
                    .padding(.vertical, Space.s)
                    .background(.regularMaterial, in: RoundedRectangle(cornerRadius: Radius.l))
                    .elevation(.overlay)
                    .accessibilityElement(children: .contain)
                    .accessibilityIdentifier("ring")
                }
            }
            .padding(.horizontal, Space.m)
            .padding(.top, Space.xs)
        }
    }

    /// Who is calling, and where; and under it, by voice or by video.
    private func told(_ ring: Ring) -> some View {
        VStack(alignment: .leading, spacing: 0) {
            Text(ringWording(ring))
                .font(.titleSmall)
                .accessibilityIdentifier("ring-told")
            if ring.rings {
                Text(ringKind(ring))
                    .font(.bodyMedium)
                    .foregroundStyle(Theme.onSurfaceVariant)
                    .accessibilityIdentifier("ring-kind")
            }
        }
        .frame(maxWidth: .infinity, alignment: .leading)
    }

    /// The two answers, side by side. Drawn as a telephone's, without words, as on Android
    /// and the web: the words are what VoiceOver says. Declining in iOS's own red, as its call
    /// screens have it (design step 9, Q2).
    @ViewBuilder private func answers(_ ring: Ring) -> some View {
        RingButton(symbol: "phone.fill", label: ring.rings ? t("Answer") : t("Join the call"),
                   ground: RingButton.answerGreen, id: "ring-answer") { Ringing.shared.answer(ring) }
        RingButton(symbol: ring.rings ? "phone.down.fill" : "xmark", label: ring.rings ? t("Decline") : t("Not now"),
                   ground: ring.rings ? .red : nil, id: "ring-decline") { Ringing.shared.decline(ring) }
    }
}

/// The sound of being called: a chime of four notes rising, twice, then a pause, three
/// seconds a turn (`ringtoneTurn`, in ios/Shared/RingSound.swift); made on the spot, the
/// very same as the web's (no file to carry or to license). It keeps to the ring switch: a device set to silent shows the ring
/// and does not sound it. During a call it sounds within the call's sound, which it leaves
/// as it is.
@MainActor
final class RingTone {
    private let engine = AVAudioEngine()

    init() {
        guard let format = AVAudioFormat(standardFormatWithSampleRate: RingWave.rate, channels: 1) else { return }
        let ringing = RingWave()
        let source = AVAudioSourceNode(format: format) { _, _, frames, buffers in
            let list = UnsafeMutableAudioBufferListPointer(buffers)
            guard let samples = list.first?.mData?.assumingMemoryBound(to: Float.self) else { return noErr }
            for index in 0..<Int(frames) { samples[index] = ringing.next() }
            return noErr
        }
        engine.attach(source)
        engine.connect(source, to: engine.mainMixerNode, format: format)
        #if DEBUG
        // For the tests: rung as ever, and not heard. A simulator's sound comes out of the
        // speaker of the Mac it runs on.
        if ProcessInfo.processInfo.arguments.contains("--mute") { engine.mainMixerNode.outputVolume = 0 }
        #endif
        let engine = engine
        let inCall = Calls.shared.going
        // Begun and ended where the app's other sounds set up iOS's audio session, after
        // them: not to be waited for on the screen's thread (SoundSession.swift).
        SoundSession.queue.async {
            if !inCall { try? AVAudioSession.sharedInstance().setCategory(.ambient) }
            ringing.prepare()
            do {
                try engine.start()
            } catch {
                // A device that will not sound it: seen, then, not heard.
                NSLog("smaltino-ring: no ringtone: \(error.localizedDescription)")
            }
        }
    }

    func stop() {
        let engine = engine
        SoundSession.queue.async { engine.stop() }
    }
}

/// The ringtone's samples, one after the other: a turn made once and played over and over.
private final class RingWave: @unchecked Sendable {
    static let rate = 48_000.0
    /// Made the first time a ring sounds, away from the screen's thread (it takes a moment).
    private static let turn = ringtoneTurn(rate: rate)
    private var samples: [Float] = []
    private var at = 0

    /// Before the engine starts, on the ringtone's queue: from then on it is only read, by
    /// the thread that plays it.
    func prepare() { samples = Self.turn }

    func next() -> Float {
        guard !samples.isEmpty else { return 0 }
        let sample = samples[at]
        at = (at + 1) % samples.count
        return sample
    }
}
