import SwiftUI
import UserNotifications

/// For the tests (NotificationFacesTests), started with `--tell-notifications` in a build for
/// testing: what the notifications iOS shows for the app say, as an element no one sees,
/// since a test cannot read iOS's own record of them, and from the banner only its words.
/// Each as `title | subtitle | body | kind | sound | faces | turns`: its kind as iOS knows it
/// (which gives it its actions), "sound" or "silent", the pictures the extension put on it
/// ("who", "room": NotificationFaces.swift; "-" for none put on), and for a ring how many
/// turns of the ringtone its sound lasts ("-" for any other); one notification after
/// another, newest first, separated by " ¶ ". And the kinds the app told iOS of, with their
/// actions (CallNotificationTests). And what the extension showed as nothing at all
/// (`NotificationFilter.heldBack`: `EVENT_ID why`, oldest first, separated by " ¶ "), with what
/// the extension's choice makes of each case it knows (`NotificationFilter.checked`) and
/// whether the build claims Apple's leave for it (NotificationFilterTests). Started otherwise,
/// and in every build that is not for testing: nothing.
struct NotificationsToldForTests: ViewModifier {
    func body(content: Content) -> some View {
        #if DEBUG
        if ProcessInfo.processInfo.arguments.contains("--tell-notifications") {
            content.overlay(alignment: .topLeading) {
                NotificationsToldLabel()
                NotificationKindsLabel()
                NotificationsHeldBackLabel()
                CallScreenToldLabel()
                Color.clear.frame(width: 1, height: 1)
                    .accessibilityElement()
                    .accessibilityLabel("claimed=\(Build.notificationFiltering); \(NotificationFilter.checked)")
                    .accessibilityIdentifier("notification-filter-checked")
            }
        } else {
            content
        }
        #else
        content
        #endif
    }
}

#if DEBUG
/// What the extension showed as nothing at all lately, as it noted it in the settings it
/// shares with the app (`NotificationFilter.heldBack`).
private struct NotificationsHeldBackLabel: View {
    @State private var told = ""

    var body: some View {
        Color.clear.frame(width: 1, height: 1)
            .accessibilityElement()
            .accessibilityLabel(told.isEmpty ? "none" : told)
            .accessibilityIdentifier("notifications-held-back")
            .task {
                while !Task.isCancelled {
                    told = NotificationFilter.heldBack.joined(separator: " ¶ ")
                    try? await Task.sleep(for: .seconds(1))
                }
            }
    }
}

/// The kinds of notification the app told iOS of, with their actions, as iOS has them:
/// `kind: action=Title[options], …`, the kinds in order, separated by " ¶ ". The options are
/// those that say how it is done: "foreground" (it brings the app to the front),
/// "destructive", "unlock" (not from a locked device).
private struct NotificationKindsLabel: View {
    @State private var told = ""

    var body: some View {
        Color.clear.frame(width: 1, height: 1)
            .accessibilityElement()
            .accessibilityLabel(told.isEmpty ? "none" : told)
            .accessibilityIdentifier("notification-kinds-told")
            .task {
                while !Task.isCancelled {
                    let kinds = await UNUserNotificationCenter.current().notificationCategories()
                    told = kinds.sorted { $0.identifier < $1.identifier }.map { kind in
                        let actions = kind.actions.map { action in
                            let options = [(UNNotificationActionOptions.foreground, "foreground"),
                                           (.destructive, "destructive"), (.authenticationRequired, "unlock")]
                                .filter { action.options.contains($0.0) }.map { $0.1 }.joined(separator: " ")
                            return "\(action.identifier)=\(action.title)[\(options)]"
                        }
                        return "\(kind.identifier): " + actions.joined(separator: ", ")
                    }.joined(separator: " ¶ ")
                    try? await Task.sleep(for: .seconds(1))
                }
            }
    }
}

private struct NotificationsToldLabel: View {
    @State private var told = ""

    var body: some View {
        Color.clear.frame(width: 1, height: 1)
            .accessibilityElement()
            .accessibilityLabel(told.isEmpty ? "none" : told)
            .accessibilityIdentifier("notifications-told")
            .task {
                while !Task.isCancelled {
                    let shown = await UNUserNotificationCenter.current().deliveredNotifications()
                    told = shown.sorted { $0.date > $1.date }.map { notification in
                        let said = notification.request.content
                        let faces = said.userInfo["faces"] as? String ?? "-"
                        let turns = (said.userInfo[CallNotification.turns] as? Int).map(String.init) ?? "-"
                        return [said.title, said.subtitle, said.body, said.categoryIdentifier,
                                said.sound == nil ? "silent" : "sound", faces, turns].joined(separator: " | ")
                    }.joined(separator: " ¶ ")
                    try? await Task.sleep(for: .seconds(1))
                }
            }
    }
}
#endif
