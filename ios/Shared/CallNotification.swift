import Foundation
import UserNotifications

/// What the app and its extension for notifications agree on about the notification of a
/// call: of being rung (or told of a call) while the app is out of sight, which the
/// extension words, and of a call that rang unanswered ("Missed call"), which the extension
/// has iOS show in its place once the ring is over, or the app says itself when it heard
/// the ring and saw it end (ios/Smaltino/CallNotifications.swift). Both lead to the room.
///
/// Missed calls are said in one notification for each room and account, which counts, as on
/// Android and the web: another missed there while it stands takes its place as "{n} missed
/// calls", saying who called last, until the user answers it (opens the room, or answers or
/// joins a call there on this device), when it goes and the count begins again. What it
/// counts is written on it (`counted`) and read back from what iOS shows and has waiting to
/// show (`standing`): one swiped away counts no more, and nothing kept elsewhere can say
/// otherwise. Out of sight there is a limit: iOS can put one notification in another's place
/// at a set time, but take none away then (a request without words does not take the place
/// of one shown: tried in the simulator, 26 November 2026). The extension's "Missed call" at
/// a ring's end takes the ring's place, so the room's missed calls cannot stand beside the
/// ring until then: the ring takes them along, and gives them back (`before`) where the app
/// takes the ring over and it is not missed after all.
enum CallNotification {
    /// Beside the room, on the notification of a ring and on that of the call missed after
    /// it: the event that rang (its ID), by which the app finds them when it takes the ring
    /// over.
    static let ring = "ring"
    /// What marks the notification of a missed call: shown even while the app is on
    /// screen, as on Android.
    static let missed = "missed_call"
    /// On the notification of missed calls: the rings it says were missed (their events'
    /// IDs, the first first), each once.
    static let counted = "missed_rings"
    /// On a "Missed call" asked for at a ring's end, where the room's missed calls stood
    /// before the ring took them along: what that said (`title`, `subtitle`, `body`, and the
    /// rings it `counted`), to be shown again should the ring not be missed (`given`).
    static let before = "missed_before"
    /// What marks the room's missed calls shown again after a ring that took them along was
    /// taken over by the app: in the list, and not over the app or with a sound.
    static let again = "missed_again"
    /// On the notification of a ring: how many turns of the ringtone its sound lasts (no
    /// longer than the ring has left: RingSound.swift).
    static let turns = "ring_turns"

    /// iOS's name for a ring's notification that the extension shows itself while it holds
    /// back the push's own (`identifier`) and looks at what becomes of the ring
    /// (NotificationService.swift, `watched`): the push's own takes its place after.
    static func shown(_ identifier: String) -> String { "ring shown \(identifier)" }

    /// The thread of a ring's notification: its own, beside its room's. In the room's, iOS
    /// folded a ring into the messages before it ("Smaltino, 4 notifications", on a device
    /// 24 November 2026), and who was calling did not show. The "Missed call" that takes its
    /// place goes back into the room's thread.
    static func thread(of roomId: String) -> String { "ring \(roomId)" }

    /// iOS's name for the notification of missed calls in `roomId` for `account`, where the
    /// app says it: one, so that each takes the place of the one before. (One the extension
    /// asks for at a ring's end has the ring's name, whose place it takes; the next is found
    /// by what it says, `standing`.)
    static func missedIdentifier(_ roomId: String, of account: String) -> String { "missed \(account) \(roomId)" }

    /// The kind of notification that a ring is: it has "Answer" and "Decline", as on
    /// Android (the app tells iOS what those are, and does them:
    /// ios/Smaltino/NotificationActions.swift).
    static let category = "ring"
    /// "Answer": the app comes to the front, in the conversation, and joins its call.
    static let answer = "answer"
    /// "Decline": the one who called is told, without the app coming to the front.
    static let decline = "decline"

    /// Has `content` say that `ring` was missed, as `account`'s (with several accounts here,
    /// under the title), in the thread of its room: opening the room takes it away. After
    /// the rings `earlier` (those missed there that the room's notification counted so far):
    /// "{n} missed calls", each ring counted once. With a sound the first time only: the
    /// ring itself sounded, and a count that grows is the same notification said again. A ring
    /// that goes on from an earlier one (`Ring.goesOnFrom`: whoever called was gone for a
    /// moment) is the same call: the earlier one is not counted beside it.
    static func sayMissed(_ ring: Ring, after earlier: [String] = [], in content: UNMutableNotificationContent,
                          for account: String?, several: Bool, shows: NotificationShows = .chosen) {
        let rings = earlier.filter { $0 != ring.eventId && $0 != ring.goesOnFrom } + [ring.eventId]
        let (title, body) = missedCallWording(ring, count: rings.count, shows: shows)
        content.title = title
        content.body = body
        content.subtitle = several ? account ?? "" : ""
        content.threadIdentifier = ring.roomId
        content.categoryIdentifier = ""
        content.sound = rings.count == 1 && !NotificationSound.call.silent ? .default : nil
        content.userInfo["room_id"] = ring.roomId
        content.userInfo[Self.ring] = ring.eventId
        content.userInfo[missed] = true
        content.userInfo[counted] = rings
        content.userInfo.removeValue(forKey: MessageNotification.written)
        content.userInfo.removeValue(forKey: before)
        if let account { content.userInfo["account"] = account }
    }

    /// The room's missed calls as `standing` found them, kept on `content` (a "Missed call"
    /// asked for at the end of `ring`), for the app to show them again should the ring not be
    /// missed after all. Not the ring it goes on from: that was not missed, then.
    static func keep(_ standing: Standing, on content: UNMutableNotificationContent, before ring: Ring) {
        let rings = standing.rings.filter { $0 != ring.goesOnFrom }
        guard let latest = standing.latest, !rings.isEmpty else { return }
        content.userInfo[before] = [
            "title": missedTitle(rings.count),
            "subtitle": latest.subtitle, "body": latest.body, "rings": rings,
        ] as [String: Any]
    }

    private static func missedTitle(_ calls: Int) -> String {
        calls > 1 ? t("{n} missed calls", ["n": calls]) : t("Missed call")
    }

    /// What the notification of missed calls `shown` says without the ring `eventId`, which goes
    /// on after all (`Ring.goesOnFrom`): the others, quietly. Nil where it says no other.
    static func without(_ eventId: String, _ shown: UNNotificationContent) -> UNMutableNotificationContent? {
        let rings = (shown.userInfo[counted] as? [String] ?? []).filter { $0 != eventId }
        guard let last = rings.last, let content = shown.mutableCopy() as? UNMutableNotificationContent else { return nil }
        content.title = missedTitle(rings.count)
        content.sound = nil
        content.interruptionLevel = .passive
        content.userInfo[ring] = last
        content.userInfo[counted] = rings
        content.userInfo[again] = true
        return content
    }

    /// What `waiting` (a "Missed call" asked for at a ring's end, taken back) kept of the
    /// room's missed calls before the ring, to be shown again in its place: in the list,
    /// quietly. Nil where there were none.
    static func given(back waiting: UNNotificationContent) -> UNMutableNotificationContent? {
        guard let kept = waiting.userInfo[before] as? [String: Any],
              let rings = kept["rings"] as? [String], !rings.isEmpty else { return nil }
        let content = UNMutableNotificationContent()
        content.title = kept["title"] as? String ?? t("Missed call")
        content.subtitle = kept["subtitle"] as? String ?? ""
        content.body = kept["body"] as? String ?? ""
        content.threadIdentifier = waiting.threadIdentifier
        content.sound = nil
        content.interruptionLevel = .passive
        for key in ["room_id", "account"] { content.userInfo[key] = waiting.userInfo[key] }
        content.userInfo[ring] = rings.last
        content.userInfo[missed] = true
        content.userInfo[counted] = rings
        content.userInfo[again] = true
        return content
    }

    /// The notifications of missed calls in a room for an account: those iOS shows, and those
    /// it is to show at the end of a ring (`waiting`).
    struct Standing {
        var shown: [UNNotification]
        var waiting: [UNNotificationRequest]

        /// The rings they say were missed, the first first, each once.
        var rings: [String] {
            let contents = shown.sorted { $0.date < $1.date }.map(\.request.content) + waiting.map(\.content)
            var all: [String] = []
            for content in contents {
                let rings = content.userInfo[counted] as? [String]
                    ?? [content.userInfo[ring] as? String].compactMap { $0 }
                for ring in rings where !all.contains(ring) { all.append(ring) }
            }
            return all
        }

        /// What the latest of them says.
        var latest: UNNotificationContent? {
            waiting.last?.content ?? shown.max { $0.date < $1.date }?.request.content
        }

        /// Whether one that is shown says that `eventId` was missed.
        func said(_ eventId: String) -> Bool {
            shown.contains {
                let told = $0.request.content.userInfo
                return (told[counted] as? [String])?.contains(eventId) ?? (told[ring] as? String == eventId)
            }
        }

        /// Takes them away, but for the one shown as `kept`.
        func takeAway(but kept: String? = nil) {
            let center = UNUserNotificationCenter.current()
            let shown = shown.map(\.request.identifier).filter { $0 != kept }
            if !shown.isEmpty { center.removeDeliveredNotifications(withIdentifiers: shown) }
            if !waiting.isEmpty { center.removePendingNotificationRequests(withIdentifiers: waiting.map(\.identifier)) }
        }
    }

    /// The notifications of missed calls in `roomId` for `account` that stand now.
    static func standing(in roomId: String, of account: String) async -> Standing {
        let center = UNUserNotificationCenter.current()
        func ours(_ content: UNNotificationContent) -> Bool {
            content.userInfo[missed] != nil && content.userInfo["room_id"] as? String == roomId
                && content.userInfo["account"] as? String == account
        }
        let shown = await center.deliveredNotifications().filter { ours($0.request.content) }
        let waiting = await center.pendingNotificationRequests().filter { ours($0.content) }
        return Standing(shown: shown, waiting: waiting)
    }
}
