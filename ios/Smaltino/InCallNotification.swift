import UIKit
import UserNotifications

/// The call's notification while the app is out of sight, as Android's (InCall.kt): it says
/// that the app is in a call ("Smaltino is in a call", "Touch to go back to it."); a touch
/// leads back to the call's own screen; "Leave the call" ends the call without the app
/// coming to the front, and so does "Stop showing your screen" (only while the screen is
/// shown) for the screen.
///
/// Android shows its notification for as long as a call lasts, from the service that keeps
/// the app running. On iOS the app goes on running out of sight during a call for its sound
/// (Background.swift), and iOS marks that itself in the status bar (or around the camera),
/// which leads back to the app. Where iOS has the call on its own call screen (SystemCalls.swift),
/// it can be left there, and this comes only while the screen is shown, to stop that. Where it
/// has not (in China, a simulator, or a call iOS did not take), there is nothing of iOS's own to
/// leave a call by from outside the app, on the locked screen or over another app. This is that
/// way.
///
/// It comes when the app leaves the screen during a call, is said anew when the screen comes
/// to be shown or stops being shown meanwhile (with or without "Stop showing your screen"),
/// and goes when the app comes back (its bar is there then), when the call is over, and at
/// the next start of the app (an app ended during a call is no longer in it). (The
/// notifications pulled down over the app send it out of sight too, as iOS has it: the call's
/// is among them then, as Android's is in its shade over the app.) Quiet, as
/// Android's is of low importance: no sound, no banner, the screen not lit (`.passive`); it
/// is there to be found among the notifications and on the locked screen, not to ring over
/// the call it is about. Only where iOS lets the app notify: nothing is asked for it.
@MainActor
enum InCallNotification {
    /// iOS's name for it: one at a time, a later one in place of the one before.
    nonisolated static let identifier = "in call"
    /// Its kinds: with "Leave the call" alone, and with "Stop showing your screen" before it.
    nonisolated static let category = "in-call"
    nonisolated static let categoryShowingScreen = "in-call-screen"
    /// Its actions.
    nonisolated static let leave = "leave-call"
    nonisolated static let stopScreen = "stop-screen"
    /// What marks it among the notifications. (Not "room_id": what is done to a room's
    /// notifications, when it is read or answered, is not done to this one.)
    nonisolated static let marker = "in_call"

    /// Whether the app is out of sight, as iOS last said.
    private static var away = false
    /// What is wanted shown: nothing (nil), or the notification with "Stop showing your
    /// screen" (true) or without (false); and what iOS was last asked to show.
    private static var wanted: Bool?
    private static var asked: Bool?
    /// Whether what is wanted is being asked of iOS now: one change after another.
    private static var asking = false
    private static var listening = false

    /// From the app's start on: follows the app leaving the screen and coming back. What is
    /// left of an earlier run of the app goes.
    static func begin() {
        guard !listening else { return }
        listening = true
        UNUserNotificationCenter.current().removeDeliveredNotifications(withIdentifiers: [identifier])
        let center = NotificationCenter.default
        center.addObserver(forName: UIApplication.didEnterBackgroundNotification, object: nil, queue: .main) { _ in
            MainActor.assumeIsolated {
                away = true
                follow(Calls.shared.state)
            }
        }
        center.addObserver(forName: UIApplication.willEnterForegroundNotification, object: nil, queue: .main) { _ in
            MainActor.assumeIsolated {
                away = false
                follow(Calls.shared.state)
            }
        }
        // (Ended out of sight, as by a swipe in the app switcher, the app is in no call.)
        center.addObserver(forName: UIApplication.willTerminateNotification, object: nil, queue: .main) { _ in
            MainActor.assumeIsolated { hide() }
        }
    }

    /// What the call is now (Calls.swift), whenever that changes: shown while the app is out
    /// of sight and the call goes on, as it stands.
    static func follow(_ state: CallState?) {
        // (Where iOS has the call on its own call screen, that is the way back and out: only for
        // "Stop showing your screen", which it has no button for.)
        let now: Bool? = if let state, !state.over, away, state.screen || !SystemCalls.shared.hasTheCall {
            state.screen
        } else {
            nil
        }
        guard now != wanted else { return }
        wanted = now
        guard !asking else { return }
        asking = true
        Task {
            while asked != wanted {
                let next = wanted
                if let screen = next { await show(screen) } else { hide() }
                asked = next
            }
            asking = false
        }
    }

    /// Has iOS show it, with "Stop showing your screen" where `screen` is shown.
    private static func show(_ screen: Bool) async {
        let center = UNUserNotificationCenter.current()
        switch await center.notificationSettings().authorizationStatus {
        case .authorized, .provisional, .ephemeral: break
        default: return
        }
        guard let state = Calls.shared.state else { return }
        let content = UNMutableNotificationContent()
        content.title = t("Smaltino is in a call")
        content.body = t("Touch to go back to it.")
        content.categoryIdentifier = screen ? categoryShowingScreen : category
        // (Kept apart from the rooms' notifications, and from rings.)
        content.threadIdentifier = identifier
        content.interruptionLevel = .passive
        #if DEBUG
        // For the tests of its actions: a banner shows them at a long press, where the
        // simulator's list of notifications takes that for a touch (CallOutOfSightTests).
        if ProcessInfo.processInfo.arguments.contains("--call-notification-banner") { content.interruptionLevel = .active }
        #endif
        content.userInfo = [marker: state.roomId, "account": state.account]
        do {
            try await center.add(UNNotificationRequest(identifier: identifier, content: content, trigger: nil))
        } catch {
            NSLog("smaltino-call: the call's notification was not shown: \(error)")
        }
    }

    private static func hide() {
        UNUserNotificationCenter.current().removeDeliveredNotifications(withIdentifiers: [identifier])
    }

    /// Its two kinds, with their actions in the words of the language chosen now
    /// (NotificationActions.swift tells iOS of them).
    static func categories() -> [UNNotificationCategory] {
        // (Not behind the device's code: whoever holds it may end the call, as on Android.)
        let leaving = UNNotificationAction(identifier: leave, title: t("Leave the call"), options: [.destructive])
        let stopping = UNNotificationAction(identifier: stopScreen, title: t("Stop showing your screen"), options: [])
        return [
            UNNotificationCategory(identifier: category, actions: [leaving], intentIdentifiers: [], options: []),
            UNNotificationCategory(identifier: categoryShowingScreen, actions: [stopping, leaving], intentIdentifiers: [], options: []),
        ]
    }

    /// Does what was chosen on it, if `response` is about it; says whether it was. A touch
    /// brings the app to the front (iOS does that), at the call's own screen over its
    /// conversation; the two actions are done out of sight, where the app stays, and iOS
    /// lets the app be until they are done: the call left, the screen no longer shown (or a
    /// few seconds, whichever is sooner).
    static func handle(_ response: UNNotificationResponse) async -> Bool {
        guard response.notification.request.content.userInfo[marker] != nil else { return false }
        switch response.actionIdentifier {
        case leave:
            NSLog("smaltino-call: leaving the call, as asked on its notification")
            Calls.shared.leave()
            await until(seconds: 10) { !Calls.shared.going }
        case stopScreen:
            NSLog("smaltino-call: the screen is no longer shown, as asked on the call's notification")
            Calls.shared.shareScreen(false)
            await until(seconds: 5) { Calls.shared.state?.screen != true }
        case UNNotificationDefaultActionIdentifier:
            guard let state = Calls.shared.state, !state.over else { break }
            Push.shared.opened = state.roomId
            Calls.shared.showScreen(true)
        default:
            break
        }
        return true
    }

    private static func until(seconds: Double, _ done: () -> Bool) async {
        let end = Date().addingTimeInterval(seconds)
        while !done(), Date() < end { try? await Task.sleep(for: .milliseconds(100)) }
    }
}
