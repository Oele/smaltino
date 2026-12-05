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
    /// What marks the notification of an answer that did not go out: shown even while the
    /// app is on screen, as on Android.
    static let notSent = "not_sent"
}
