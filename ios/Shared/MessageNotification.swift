import Foundation
import UserNotifications

/// What the app and its extension for notifications agree on about a notification of a
/// message: the kind iOS knows it by, which gives it "Reply" and "Mark as read" (the app
/// tells iOS what those are, and does them: ios/Smaltino/NotificationActions.swift), and
/// what it carries beside its words.
enum MessageNotification {
    /// The kind of notification that has the two actions: every message, never an invitation.
    static let category = "message"
    /// What the kind allows besides: to be shown in the car (CarPlay shows a notification only
    /// of a kind that says so). The app tells iOS so with the kind; the extension gives every
    /// message that kind.
    static let options: UNNotificationCategoryOptions = [.allowInCarPlay]
    /// "Reply", with a field to write in.
    static let reply = "reply"
    /// "Mark as read".
    static let markRead = "read"
    /// When the message was written, by the server's clock, in milliseconds since 1970:
    /// how the app tells that it has the message, once it is awake again.
    static let written = "written"
    /// Messages and invitations, even without a timestamp or a reply action.
    static let alert = "message_alert"
    /// What marks the notification of an answer that did not go out: shown even while the
    /// app is on screen, as on Android.
    static let notSent = "not_sent"
}

/// The app and its notification extension share these choices across all accounts
/// on this device. They can quiet an alert, never make a quiet one sound.
enum NotificationSound: String, CaseIterable {
    case message = "silent-messages"
    case call = "silent-calls"

    var silent: Bool { (AppGroup.defaults ?? .standard).bool(forKey: rawValue) }

    /// The push itself gives just a room and event ID. Until the extension has
    /// identified it, silence it only if both kinds are silent.
    static func silent(for info: [AnyHashable: Any]) -> Bool {
        if info[CallNotification.ring] != nil || info[CallNotification.missed] != nil { return call.silent }
        if info[MessageNotification.written] != nil || info[MessageNotification.alert] != nil { return message.silent }
        return message.silent && call.silent
    }

    #if DEBUG
    static func forget() {
        for choice in allCases {
            UserDefaults.standard.removeObject(forKey: choice.rawValue)
            UserDefaults(suiteName: AppGroup.group)?.removeObject(forKey: choice.rawValue)
        }
    }
    #endif
}
