import Intents
import UIKit
import UserNotifications

/// "Reply" and "Mark as read" on the notification of a message, as on Android
/// (Notifier.kt): neither brings the app to the front. A long press on the notification
/// shows them; "Reply" opens a field to write in.
///
/// iOS hands the choice to the app (`AppDelegate`), starting it out of sight if it was not
/// running. The app pauses its core while it is out of sight (Background.swift), so the core
/// of the account the notification is for is woken for it (`Background.awake`; another
/// account than the one on screen as the accounts wake one that is put aside,
/// `Account.actAside`): it resumes, waits until it has what the notification was about,
/// answers or marks the room read, waits until the server has it, and pauses again. The
/// words go out through the core's `answer`, as on Android: sent straight to the room, then
/// the room is read up to there. Then what was announced of the room to that account goes;
/// an answer that did not go out says so in a notification of its own, which leads into the
/// room.
///
/// Which notifications have the two: those the extension for notifications worded as a
/// message (not an invitation, and not one that goes on as it came, of which nothing is
/// known), by their kind (`MessageNotification.category`).
///
/// The notification of a ring has two of its own, as on Android: "Answer" brings the app
/// to the front, in the conversation, and joins its call, taking the ring away by its
/// event, which the notification names (Ringing.swift); "Decline" wakes the core out of
/// sight as above and declines the ring by its event (`decline`). Both show when the
/// notification is pressed long or pulled down, on the locked screen too; "Decline" without
/// unlocking.
@MainActor
enum NotificationActions {
    /// Tells iOS what the actions of a message's notification are, in the words of the
    /// language chosen now: at every start, and whenever the app leaves the screen (the
    /// language may have been chosen anew).
    static func offer() {
        let reply = UNTextInputNotificationAction(
            identifier: MessageNotification.reply, title: t("Reply"),
            // (Not from a locked device: whoever holds it would write as the user.)
            options: [.authenticationRequired],
            textInputButtonTitle: t("Send"), textInputPlaceholder: t("Message…"))
        let read = UNNotificationAction(identifier: MessageNotification.markRead, title: t("Mark as read"), options: [])
        // Shown in the car too (CarPlay shows only the kinds that say so; there it says who
        // and where, never the words), and Siri reads it out with what it finds of the room
        // (Siri.swift).
        let message = UNNotificationCategory(identifier: MessageNotification.category, actions: [reply, read],
                                             intentIdentifiers: [INSearchForMessagesIntentIdentifier],
                                             options: MessageNotification.options)
        // A ring's two answers, as on Android (CallNotifications.swift).
        let answer = UNNotificationAction(identifier: CallNotification.answer, title: t("Answer"), options: [.foreground])
        let decline = UNNotificationAction(identifier: CallNotification.decline, title: t("Decline"), options: [.destructive])
        let ring = UNNotificationCategory(identifier: CallNotification.category, actions: [answer, decline],
                                          intentIdentifiers: [], options: [])
        // And the call's own, while the app is out of sight (InCallNotification.swift).
        UNUserNotificationCenter.current().setNotificationCategories(Set([message, ring] + InCallNotification.categories()))
    }

    /// Does what was chosen on a notification, if it was one of the two; says whether it was.
    ///
    /// As the account the notification is for, with several signed in here: the one the
    /// extension read it as (`account`, as a touch opens it there: `Push.touched`), whichever
    /// is on screen; that one stays on screen meanwhile. Where it does not say, the account
    /// whose rooms hold the room (`Account.whose`). Two accounts here can be in one room,
    /// and an answer is to go out as the one it was meant from.
    static func handle(_ response: UNNotificationResponse) async -> Bool {
        // (The call's notification: touched, or one of its actions. InCallNotification.swift.)
        if await InCallNotification.handle(response) { return true }
        let content = response.notification.request.content
        guard let roomId = content.userInfo["room_id"] as? String else { return false }
        let written = (content.userInfo[MessageNotification.written] as? NSNumber)?.uint64Value
        let account = content.userInfo["account"] as? String
        switch response.actionIdentifier {
        case MessageNotification.reply:
            let words = (response as? UNTextInputNotificationResponse)?.userText
                .trimmingCharacters(in: .whitespacesAndNewlines) ?? ""
            guard !words.isEmpty else { return true }
            let outcome = await Background.shared.awake("answer", in: roomId, as: account) { session -> AnswerOutcome in
                await caughtUp(session, roomId, written: written)
                do {
                    try await session.client.answer(roomId: roomId, text: words)
                    return AnswerOutcome(account: session.userId, problem: nil)
                } catch {
                    let problem = said(error)
                    return AnswerOutcome(account: session.userId, problem: problem.isEmpty ? t("That did not work.") : problem)
                }
            } ?? AnswerOutcome(account: account, problem: t("This account is not signed in here."))
            await answered(roomId, as: outcome.account, problem: outcome.problem)
            return true
        case MessageNotification.markRead:
            let marked = await Background.shared.awake("mark as read", in: roomId, as: account) { session -> String in
                await caughtUp(session, roomId, written: written)
                do {
                    try await session.client.markRoomUnread(roomId: roomId, unread: false)
                } catch {
                    // Then it stays unread, as it was.
                    NSLog("smaltino: a room was not marked as read: \(said(error))")
                }
                return session.userId
            }
            await clear(roomId, of: marked ?? account)
            return true
        case CallNotification.answer:
            // iOS brings the app to the front for it: the conversation opens, and its call is
            // joined, by the ring the notification names (Ringing.swift).
            Push.shared.touched(roomId, for: account)
            Ringing.shared.answer(roomId, ring: content.userInfo[CallNotification.ring] as? String, as: account)
            return true
        case CallNotification.decline:
            await decline(roomId, ring: content.userInfo[CallNotification.ring] as? String, as: account)
            return true
        default:
            return false
        }
    }

    /// "Decline" on the notification of the ring `ring` (its event's ID) in `roomId`, for
    /// `account`: the core is woken out of sight, as for an answer, and declines that ring
    /// at once, by its event, whether it has heard it itself yet or not (after a start of the
    /// app for it, its sync may take longer than the ring lasts); it does not ring for it
    /// afterwards. Then no "Missed call" follows it, and the room's missed calls it took
    /// along are shown again. Where the notification does not name its ring, the ring of
    /// the room is declined once the core has heard it.
    static func decline(_ roomId: String, ring: String?, as account: String?) async {
        await Background.shared.awake("decline", in: roomId, as: account) { session in
            guard let ring else { return await CallNotifications.declineOnceHeard(session, roomId) }
            do {
                try await session.client.declineRingEvent(roomId: roomId, eventId: ring)
            } catch {
                NSLog("smaltino-ring: could not decline the call: \(said(error))")
            }
        }
        if let ring { await CallNotifications.declined(ring) }
    }

    /// What came of an answer: as which account it was (to go) out, and why it did not, if
    /// it did not.
    private struct AnswerOutcome: Sendable {
        let account: String?
        let problem: String?
    }

    /// Waits, for a few seconds at most, until the core has what the notification was
    /// about: the room's latest message written at `written` or later, where the
    /// notification says when; else until the room changes once (what came while the app
    /// slept comes in a moment after it woke), or three seconds. Marked read before that,
    /// the room would be read up to the message before, and the new one stay unread.
    private static func caughtUp(_ session: Session, _ roomId: String, written: UInt64?) async {
        let until = Date().addingTimeInterval(written == nil ? 3 : 8)
        var before = session.rooms.first { $0.id == roomId }?.latest?.timestamp
        while Date() < until {
            let latest = session.rooms.first { $0.id == roomId }?.latest?.timestamp
            if let written {
                if let latest, latest >= written { return }
            } else if before == nil {
                // (At a start of the app the rooms are read from the store first.)
                before = latest
            } else if latest != before {
                return
            }
            try? await Task.sleep(for: .milliseconds(100))
        }
    }

    /// What came of an answer as `userId`: what was announced of the room to that account
    /// goes, as the room was read; one that did not go out says so, and a touch on that
    /// leads into the room, in that account.
    private static func answered(_ roomId: String, as userId: String?, problem: String?) async {
        await clear(roomId, of: userId)
        guard let problem else { return }
        let content = UNMutableNotificationContent()
        content.title = t("Your answer was not sent")
        content.body = problem
        content.threadIdentifier = roomId
        content.userInfo = ["room_id": roomId, MessageNotification.notSent: true]
        if let userId { content.userInfo["account"] = userId }
        do {
            try await UNUserNotificationCenter.current().add(
                UNNotificationRequest(identifier: UUID().uuidString, content: content, trigger: nil))
        } catch {
            NSLog("smaltino: could not say that an answer was not sent: \(error)")
        }
    }

    /// Takes away what was announced of `roomId` to the account `userId`, and waits until it
    /// is gone: not what another account here was told of the same room, which it has not
    /// read. (What names no account is anyone's.) Also once Siri has answered in the room or
    /// marked it read (Siri.swift).
    static func clear(_ roomId: String, of userId: String?) async {
        let center = UNUserNotificationCenter.current()
        let done = await center.deliveredNotifications()
            .filter { notification in
                let told = notification.request.content
                guard told.threadIdentifier == roomId || told.threadIdentifier == CallNotification.thread(of: roomId)
                    || told.userInfo["room_id"] as? String == roomId else { return false }
                let whose = told.userInfo["account"] as? String
                return userId == nil || whose == nil || whose == userId
            }
            .map(\.request.identifier)
        if !done.isEmpty { center.removeDeliveredNotifications(withIdentifiers: done) }
    }
}
