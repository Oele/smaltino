import UIKit
import UserNotifications

/// Calls said in notifications, as on Android (Notifier.kt `missed`, Ringing.kt): being
/// rung while the app is out of sight, and a call that rang unanswered, "Missed call". Both
/// lead to the room.
///
/// Out of sight a ring is on the iPhone's own call screen, where there is one, and only the
/// call missed after it a notification (SystemCalls.swift). Where there is none (in China, or
/// where iOS does not take the ring), all of this holds:
///
/// Out of sight the app does not run (Background.swift pauses its core), so the ring is
/// said by the extension for notifications (ios/SmaltinoNotifications), which the push for
/// the ring wakes: "… is calling", with a ringtone, and "Missed call" asked of iOS for when
/// the ring is over, in its place. That process cannot hear what follows the ring (the one
/// who called giving up, the user answering on another device): the app can, once it runs
/// and its core has heard the ring itself (`subscribeRings`, rings.rs). What becomes of the
/// ring is then the app's to say, as it is for a ring heard while on screen: the ring's
/// notification goes while the app shows the ring itself and once the ring is over, and a
/// call the core says was missed (`subscribeMissedCalls`) is said here, whether the app is
/// on screen or not (it rang there, unanswered). The extension's "Missed call" that waits
/// is taken back once the app knows what became of the ring: when the ring is over, or as
/// soon as the app shows it on screen. Out of sight it stays until then, as the app can be
/// suspended at any moment, and say what it knows only when it runs again: an iPhone woken
/// out of sight for a moment (Siri reading out) heard a ring and paused again, and the
/// ring's end went unsaid (3 December 2026). Only while notifications are on.
///
/// Missed calls are said in one notification for each room and account, which counts
/// ("2 missed calls", CallNotification.swift), until the user answers them: opens the room
/// (`Push.seen`), or answers, joins or begins a call there on this device (`answered`). A ring
/// alone leaves them standing; but the extension's "Missed call" for the ring's end takes
/// them along meanwhile (iOS could not take them away then): when the app takes such a ring
/// over, what it took along is shown again, or counted in the missed call the app says.
@MainActor
enum CallNotifications {
    /// What is being done to the notifications of calls, one thing after another: what one
    /// shows again, the next is to find, or take away.
    private static var turn: Task<Void, Never>?

    /// The rings the core said lately were missed (their events' IDs): of a ring that is
    /// over, whether `missed` says so, in the place of the extension's "Missed call".
    private static var missedLately: [String] = []

    /// Does `work` once what was asked before is done; the task returned is done with it.
    /// In time asked of iOS for it, so that what is begun out of sight is finished: a ring
    /// heard there whose end the app took up could otherwise lose its "Missed call", taken
    /// back from iOS with nothing said in its place, as the app was suspended in between.
    @discardableResult
    private static func inTurn(_ work: @escaping @MainActor () async -> Void) -> Task<Void, Never> {
        let before = turn
        let asked = AskedTime("call notifications")
        let task = Task { @MainActor in
            await before?.value
            await work()
            asked.done()
        }
        turn = task
        return task
    }

    /// The core's rings now (`on`), and those that were and are over (`gone`): what the
    /// extension said of them makes way for the app.
    static func heard(_ on: [Ring], gone: [Ring]) {
        for ring in on { ringsAgain(ring) }
        let over = Set(gone.map(\.eventId))
        // On screen the app rings itself, and says what becomes of the ring; out of sight it
        // may not run to the ring's end (see above).
        let shown = UIApplication.shared.applicationState == .active ? Set(on.map(\.eventId)) : []
        // The ring's own notification goes while the app shows the ring over the screen,
        // and with the ring once it is over: it would be a ring that no longer is.
        let said = over.union(shown)
        guard !said.isEmpty else { return }
        inTurn {
            await takeBack(waiting: shown)
            await takeAway(rings: said)
            guard !over.isEmpty else { return }
            // One that was missed is said so in a moment (`missed`, which the core tells
            // right after the ring went), counting what its "Missed call" took along.
            try? await Task.sleep(for: .milliseconds(500))
            await takeBack(waiting: over.subtracting(missedLately))
        }
    }

    /// A call that rang unanswered, as the core says (the one who called gave up, or its
    /// time was over): said as `account`'s, unless the extension said so already, in the
    /// room's one notification of missed calls, which counts those before it. Touched, it
    /// opens the room. `quietly`, without a sound, as for a ring that never rang in the app
    /// (Ringing.swift).
    static func missed(_ ring: Ring, account: String, quietly: Bool = false) {
        missedLately = Array(missedLately.suffix(15)) + [ring.eventId]
        guard Push.shared.on else { return }
        inTurn {
            let center = UNUserNotificationCenter.current()
            // The extension's "Missed call" for this ring, which waits, and what it took along.
            var earlier = await takeBack(waiting: [ring.eventId], givingBack: false)
            await takeAway(rings: [ring.eventId])
            let standing = await CallNotification.standing(in: ring.roomId, of: account)
            // Said already: shown, or counted by a "Missed call" still to come at the end of a
            // later ring, which took it along. The core can say a ring missed late, out of
            // sight: heard on a wake of a moment (Siri reading out), and found over only on
            // the next, after iOS had shown the extension's "Missed call" for it and a later
            // ring had taken that along; said again here, "2 missed calls" stood twice (a
            // test, 3 December 2026).
            let countedToCome = standing.waiting.contains {
                let told = $0.content.userInfo
                return told[CallNotification.ring] as? String != ring.eventId
                    && (told[CallNotification.counted] as? [String] ?? []).contains(ring.eventId)
            }
            guard !standing.said(ring.eventId), !countedToCome else { return }
            for counted in standing.rings where !earlier.contains(counted) { earlier.append(counted) }
            let content = UNMutableNotificationContent()
            CallNotification.sayMissed(ring, after: earlier, in: content, for: account,
                                       several: AccountsHere.all().count > 1)
            if quietly { content.sound = nil }
            // In the place of the one before; one said by the extension (under another name) goes.
            let identifier = CallNotification.missedIdentifier(ring.roomId, of: account)
            let others = standing.shown.map(\.request.identifier).filter { $0 != identifier }
            if !others.isEmpty { center.removeDeliveredNotifications(withIdentifiers: others) }
            do {
                try await center.add(UNNotificationRequest(identifier: identifier, content: content, trigger: nil))
            } catch {
                NSLog("smaltino: the missed call was not said: \(error)")
            }
        }
    }

    /// A ring is on that goes on from an earlier one, whose caller was gone for a moment
    /// (`Ring.goesOnFrom`): the call said to be missed then is not, and goes from the room's
    /// notification of missed calls; what else that counted stays, without a sound.
    private static func ringsAgain(_ ring: Ring) {
        guard let from = ring.goesOnFrom else { return }
        inTurn {
            let center = UNUserNotificationCenter.current()
            await takeBack(waiting: [from])
            for shown in await center.deliveredNotifications().map(\.request)
            where shown.content.userInfo[CallNotification.missed] != nil
                && (shown.content.userInfo[CallNotification.counted] as? [String] ?? []).contains(from) {
                guard let others = CallNotification.without(from, shown.content) else {
                    center.removeDeliveredNotifications(withIdentifiers: [shown.identifier])
                    continue
                }
                do {
                    try await center.add(UNNotificationRequest(identifier: shown.identifier, content: others, trigger: nil))
                } catch {
                    NSLog("smaltino: the other missed calls were not shown again: \(error)")
                }
            }
        }
    }

    /// The notification of a ring (`request`) came while the app is in front, where the app
    /// rings itself and nothing is shown over it. Where the app has the ring itself already,
    /// the "Missed call" the extension asked iOS for after it goes too (it names the ring,
    /// and has the same identifier where the push's own notification is the ring), and what
    /// that took along of the room's missed calls is shown again. Where it does not, that
    /// waits until it does (`heard`), or answers it or hears what became of it: an app on its
    /// way out of sight may never ring it, and its "Missed call" is then all that is said of
    /// it. And whatever iOS keeps of the notification, unseen, among those it delivered goes
    /// a moment after it: an "Incoming call" stood there twenty minutes after the app had
    /// rung on screen (a phone, 4 December 2026).
    static func cameOnScreen(_ request: UNNotificationRequest) async {
        guard let ring = request.content.userInfo[CallNotification.ring] as? String else { return }
        await inTurn {
            if UIApplication.shared.applicationState == .active, Ringing.shared.hears(ring) {
                await takeBack(waiting: [ring])
                UNUserNotificationCenter.current().removePendingNotificationRequests(withIdentifiers: [request.identifier])
            }
            await takeAway(rings: [ring])
        }.value
    }

    /// "Decline" on the notification of a ring, out of sight (NotificationActions.swift):
    /// declined as `session`'s once its core, woken for it, has heard the ring itself (it
    /// hears what came while it slept a moment after it resumes), as the ring's bar declines
    /// it. Not heard within ten seconds, the ring is over, and there is nothing to decline.
    static func declineOnceHeard(_ session: Session, _ roomId: String) async {
        let seen = RingSeen(roomId)
        let listening = session.client.subscribeRings(listener: RingsHeard { seen.look($0) })
        defer { listening.cancel() }
        let until = Date().addingTimeInterval(10)
        while !seen.seen, Date() < until { try? await Task.sleep(for: .milliseconds(100)) }
        guard seen.seen else {
            NSLog("smaltino-ring: no ring in the room to decline")
            return
        }
        do {
            try await session.client.declineRing(roomId: roomId)
        } catch {
            NSLog("smaltino-ring: could not decline the call: \(said(error))")
        }
    }

    /// The ring `eventId` was declined from its notification: no "Missed call" follows it,
    /// and the room's missed calls it took along are shown again.
    static func declined(_ eventId: String) async {
        await inTurn {
            await takeBack(waiting: [eventId])
            await takeAway(rings: [eventId])
        }.value
    }

    /// The ring `eventId`, on iOS's call screen, was given up (SystemCalls.swift): the "Missed
    /// call" that waits for its end is said now, in the words it has, as the extension says it for a
    /// ring that is a notification (NotificationService.swift, `watched`). Where the core has
    /// said it by then (`missed`), it waits no more.
    static func missedNow(_ eventId: String) {
        inTurn {
            let center = UNUserNotificationCenter.current()
            for waiting in await center.pendingNotificationRequests()
            where waiting.content.userInfo[CallNotification.ring] as? String == eventId {
                center.removePendingNotificationRequests(withIdentifiers: [waiting.identifier])
                do {
                    try await center.add(UNNotificationRequest(identifier: waiting.identifier, content: waiting.content, trigger: nil))
                } catch {
                    NSLog("smaltino: the missed call was not said: \(error)")
                }
            }
        }
    }

    /// A ring that iOS's call screen was to have and has not (iOS refused it, or the app is in a
    /// call): its notification, as the extension shows one, with its ringtone and its two answers.
    /// Its "Missed call" waits with iOS already.
    static func ring(_ handed: CallHandOver.Handed) {
        let content = UNMutableNotificationContent()
        content.title = handed.words
        content.subtitle = AccountsHere.all().count > 1 ? handed.account : ""
        content.threadIdentifier = CallNotification.thread(of: handed.roomId)
        content.categoryIdentifier = CallNotification.category
        if !NotificationSound.call.silent {
            content.sound = RingSound.ready(within: handed.until.timeIntervalSinceNow) ?? .defaultRingtone
        }
        content.userInfo = ["room_id": handed.roomId, "account": handed.account, CallNotification.ring: handed.eventId]
        inTurn {
            do {
                try await UNUserNotificationCenter.current().add(UNNotificationRequest(
                    identifier: CallNotification.shown(handed.eventId), content: content, trigger: nil))
                CallScreenLog.note("(its notification, \(content.sound == nil ? "silent" : "with its ringtone"))", handed.id)
            } catch {
                NSLog("smaltino: a ring was not shown: \(error)")
            }
        }
    }

    /// The ring `eventId` is being answered here: no "Missed call" follows it, and nothing
    /// it took along is shown again, as the room's missed calls are answered with its call
    /// (`answered`).
    static func answering(_ eventId: String) {
        inTurn {
            await takeBack(waiting: [eventId], givingBack: false)
            await takeAway(rings: [eventId])
        }
    }

    /// A room was opened: what waits to be said of calls there goes with what was said.
    static func seen(_ roomId: String) {
        inTurn {
            let center = UNUserNotificationCenter.current()
            let waiting = await center.pendingNotificationRequests()
                .filter { $0.content.threadIdentifier == roomId && $0.content.userInfo[CallNotification.ring] != nil }
                .map(\.identifier)
            if !waiting.isEmpty { center.removePendingNotificationRequests(withIdentifiers: waiting) }
        }
    }

    /// A call in `roomId` was answered, joined or begun here as `account` (Calls.swift): the
    /// room's missed calls are answered with it, and their notification goes; the next one
    /// missed there counts from one again.
    static func answered(_ roomId: String, account: String) {
        inTurn {
            // (Twice: one shown again a moment before, as a ring answered from its
            // notification is taken over, can come to be shown only after it was asked for.)
            for time in 0..<2 {
                if time > 0 { try? await Task.sleep(for: .seconds(1)) }
                await CallNotification.standing(in: roomId, of: account).takeAway()
                UNUserNotificationCenter.current().removeDeliveredNotifications(
                    withIdentifiers: [CallNotification.missedIdentifier(roomId, of: account)])
            }
        }
    }

    /// Takes back the "Missed call" that the extension asked iOS to show after the rings
    /// `events`, where it is still to come. What it took along of its room's missed calls
    /// is shown again (`givingBack`), as it was, in the list only; or else the rings it
    /// counted are handed back, for a missed call said in its place.
    @discardableResult
    private static func takeBack(waiting events: Set<String>, givingBack: Bool = true) async -> [String] {
        guard !events.isEmpty else { return [] }
        let center = UNUserNotificationCenter.current()
        let waiting = await center.pendingNotificationRequests()
            .filter { ($0.content.userInfo[CallNotification.ring] as? String).map(events.contains) ?? false }
        guard !waiting.isEmpty else { return [] }
        center.removePendingNotificationRequests(withIdentifiers: waiting.map(\.identifier))
        var earlier: [String] = []
        for request in waiting {
            guard let back = CallNotification.given(back: request.content) else { continue }
            guard givingBack, let roomId = back.userInfo["room_id"] as? String,
                  let account = back.userInfo["account"] as? String else {
                earlier += back.userInfo[CallNotification.counted] as? [String] ?? []
                continue
            }
            do {
                try await center.add(UNNotificationRequest(
                    identifier: CallNotification.missedIdentifier(roomId, of: account), content: back, trigger: nil))
            } catch {
                NSLog("smaltino: the missed calls before a ring were not shown again: \(error)")
            }
        }
        return earlier
    }

    /// Takes away the notifications of the rings `events` that are on screen (not those
    /// of a call missed); and again a moment later, twice. The extension shows a ring itself
    /// while it holds back the push's own notification and looks at what becomes of the ring
    /// (NotificationService.swift, `watched`); once the app has taken the ring over, it hands
    /// the push's own over within a second, saying quietly that a call was begun, which is
    /// to go as well.
    private static func takeAway(rings events: Set<String>) async {
        guard !events.isEmpty else { return }
        await takeAwayNow(rings: events)
        let asked = AskedTime("a ring's notification, handed over late")
        Task { @MainActor in
            for wait in [1.5, 2.0] {
                try? await Task.sleep(for: .seconds(wait))
                await takeAwayNow(rings: events)
            }
            asked.done()
        }
    }

    private static func takeAwayNow(rings events: Set<String>) async {
        let center = UNUserNotificationCenter.current()
        let shown = await center.deliveredNotifications()
            .filter {
                let told = $0.request.content.userInfo
                return (told[CallNotification.ring] as? String).map(events.contains) ?? false
                    && told[CallNotification.missed] == nil
            }
            .map(\.request.identifier)
        if !shown.isEmpty { center.removeDeliveredNotifications(withIdentifiers: shown) }
    }
}

/// Whether the core has a ring on in a room, as it says while it hears rings.
private final class RingSeen: @unchecked Sendable {
    private let roomId: String
    private let lock = NSLock()
    private var heard = false
    init(_ roomId: String) { self.roomId = roomId }
    var seen: Bool { lock.withLock { heard } }
    func look(_ rings: [Ring]) {
        if rings.contains(where: { $0.roomId == roomId && $0.rings }) { lock.withLock { heard = true } }
    }
}

final class MissedCallsHeard: MissedCallListener, @unchecked Sendable {
    private let heard: @Sendable (Ring) -> Void
    init(_ heard: @escaping @Sendable (Ring) -> Void) { self.heard = heard }
    func onMissed(ring: Ring) { heard(ring) }
}

#if DEBUG
/// For the tests (CallNotificationTests), which cannot have Apple deliver a ring when they
/// like: the two notifications the extension asks iOS for when a ring comes (its
/// NotificationService.swift, `rung` and `watched`), with words a test can find. The ring
/// itself, for `account` in `roomId` from `caller` ("… is calling", with its ringtone and
/// its two answers), and the "Missed call" at its end, twenty seconds later, which takes its
/// place unless the app takes it back. The ring comes a second after the app is first no
/// longer active once it started (`when` "inactive"), or two seconds after the start
/// ("now"). Its event is made up: the core knows nothing of it.
///
/// The ring is asked for when it comes, as the extension asks for its own (`StandInSoon`).
/// The "Missed call" waits with iOS meanwhile, as the extension's does, for the app to take
/// it back or not, which is what the tests look at. On a clone of the simulator where iOS
/// refuses whatever waits with it (see `StandInSoon`), it waits in the app instead, and is
/// asked for when it is due: the tests still pass there, though what the app took back is
/// not seen.
@MainActor
enum RingStandIn {
    private static var waiting: NSObjectProtocol?

    static func ask(when: String, account: String, roomId: String, caller: String) {
        guard when == "inactive" else { return ring(in: 2, account: account, roomId: roomId, caller: caller) }
        waiting = NotificationCenter.default.addObserver(
            forName: UIApplication.willResignActiveNotification, object: nil, queue: .main
        ) { _ in
            MainActor.assumeIsolated {
                if let waiting { NotificationCenter.default.removeObserver(waiting) }
                waiting = nil
                ring(in: 1, account: account, roomId: roomId, caller: caller)
            }
        }
    }

    private static func ring(in seconds: TimeInterval, account: String, roomId: String, caller: String) {
        let event = "$stand-in-\(UUID().uuidString)"
        let identifier = "stand-in \(event)"
        let rung = UNMutableNotificationContent()
        rung.title = t("{name} is calling", ["name": caller])
        rung.threadIdentifier = CallNotification.thread(of: roomId)
        rung.categoryIdentifier = CallNotification.category
        rung.sound = .defaultRingtone
        rung.userInfo = ["room_id": roomId, "account": account, CallNotification.ring: event]
        let missed = UNMutableNotificationContent()
        missed.title = t("Missed call")
        missed.body = caller
        missed.threadIdentifier = roomId
        missed.sound = .default
        missed.userInfo = ["room_id": roomId, "account": account, CallNotification.ring: event,
                           CallNotification.missed: true, CallNotification.counted: [event]]
        let failing = "the stand-in for a ring was not asked for"
        StandInSoon.ask(UNNotificationRequest(identifier: CallNotification.shown(identifier), content: rung, trigger: nil),
                        in: seconds, failing: failing)
        let due = Date().addingTimeInterval(seconds + 20)
        let then = UNTimeIntervalNotificationTrigger(timeInterval: seconds + 20, repeats: false)
        Task { @MainActor in
            do {
                try await UNUserNotificationCenter.current().add(UNNotificationRequest(identifier: identifier, content: missed, trigger: then))
            } catch {
                NSLog("smaltino: the stand-in's missed call waits in the app instead: \(error)")
                StandInSoon.ask(UNNotificationRequest(identifier: identifier, content: missed, trigger: nil),
                                in: max(0, due.timeIntervalSinceNow), failing: failing)
            }
        }
    }
}
#endif
