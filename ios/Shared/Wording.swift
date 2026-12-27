import Foundation

// The words that the app and its extension for notifications both say: what the core
// hands over in one line, and a notification's two lines. As Android's ui/Words.kt has
// them. (Everything else that is worded is the app's alone: ios/Smaltino/Words.swift.)

/// The Matrix ID without its server part, for when there is no display name.
func localpart(_ userId: String) -> String {
    let plain = userId.hasPrefix("@") ? String(userId.dropFirst()) : userId
    return plain.split(separator: ":", maxSplits: 1).first.map(String.init) ?? plain
}

/// A message in one line, as the core words it for the list of rooms, a notification or a
/// thread's latest answer, in the user's language. The core writes these in English, the
/// same few forms every time; what a person wrote is left as it is.
func oneLine(_ text: String) -> String {
    switch text {
    case "Voice message", "Message deleted", "Waiting for this message", "Room updated", "Call", "Verification request", "Unsupported message": return t(text)
    // What a notification says of a sticker, a poll, or a message this device cannot read yet.
    case "Sticker", "Poll", "New message", "Message with a spoiler": return t(text)
    case "[Location]": return "[\(t("Location"))]"
    case "[Live location]": return "[\(t("Live location"))]"
    default: break
    }
    for (kind, name) in [("image", "picture"), ("video", "video"), ("audio", "sound"), ("file", "file")] {
        if text.hasPrefix("[\(kind)] ") { return "[\(t(name))] \(text.dropFirst(kind.count + 3))" }
    }
    // A message with something hidden in it, and why, in its writer's words.
    if text.hasPrefix("Message with a spoiler (") { return t("Message with a spoiler") + text.dropFirst(22) }
    if text.hasPrefix("[Location] ") { return "[\(t("Location"))] \(text.dropFirst(11))" }
    if text.hasPrefix("Poll: ") { return t("Poll: {question}", ["question": String(text.dropFirst(6))]) }
    return text
}

/// What the core hands over in one line for a call (`EventBody::Call` there), as against
/// what a message says: the core's name for that kind, which `oneLine` translates.
private let callInOneLine = "Call"

/// How much a notification shows, as Signal and WhatsApp let one choose: who wrote, where and
/// what (`all`, as it comes); who and where, without the words (`names`); or only that
/// something came, "New message" or "Incoming call" (`nothing`). Chosen for this device,
/// which is where the notifications are seen (as on Android, and on the web for its browser),
/// and kept in the settings the app shares with its extension for notifications (`AppGroup`),
/// which words what comes while the app is out of sight: every notification of a message, an
/// invitation, a ring and a missed call follows it. Kept by the names the web keeps it by.
enum NotificationShows: String, CaseIterable, Identifiable {
    case all, names, nothing

    var id: String { rawValue }

    private static let key = "notification-shows"
    private static var kept: UserDefaults { AppGroup.defaults ?? .standard }

    /// What is chosen here; as it comes until something else is.
    static var chosen: NotificationShows {
        kept.string(forKey: key).flatMap(NotificationShows.init(rawValue:)) ?? .all
    }

    /// Chooses what a notification shows here, from now on.
    static func choose(_ shows: NotificationShows) {
        if shows == .all {
            kept.removeObject(forKey: key)
        } else {
            kept.set(shows.rawValue, forKey: key)
        }
    }

    #if DEBUG
    /// For the tests, which start from nothing.
    static func forget() {
        UserDefaults.standard.removeObject(forKey: key)
        UserDefaults(suiteName: AppGroup.group)?.removeObject(forKey: key)
    }
    #endif
}

/// The two lines of a notification: who wrote, and where if that is not said by who; and
/// what was written. For an invitation, who invited, and where to. As much of that as `shows`
/// lets it say: with names only, "New message" in the words' place (an invitation and a call
/// say what they would: nobody wrote anything in them); with nothing, "New message", or
/// "Incoming call" for a call. As Android's `wording`.
func wording(_ announcement: Announcement, shows: NotificationShows = .chosen) -> (title: String, body: String) {
    if shows == .nothing {
        return (announcement.text == callInOneLine && !announcement.isInvitation ? t("Incoming call") : t("New message"), "")
    }
    let who = announcement.sender.displayName ?? localpart(announcement.sender.userId)
    let room = announcement.roomName
    if announcement.isInvitation {
        return (t("{who} invited you", ["who": who]),
                announcement.isDirect || room.isEmpty ? t("to talk") : t("to {room}", ["room": room]))
    }
    // A conversation between two is named after the other person.
    let elsewhere = !(announcement.isDirect || room.isEmpty || room == who)
    // A call that is not the user's to be rung for (one from an older kind of call app, or
    // one not meant for them), which the core words as "Call": said who started it, and
    // where, as a call the user is told of (`ringWording`).
    if announcement.text == callInOneLine {
        return (elsewhere ? t("{name} started a call in {room}", ["name": who, "room": room])
                          : t("{name} started a call", ["name": who]), "")
    }
    let title = elsewhere ? t("{who} in {room}", ["who": who, "room": room]) : who
    return (title, shows == .names ? t("New message") : oneLine(announcement.text))
}

/// Whether the title of `announcement`'s notification (`wording`) says no more than who wrote,
/// and where: what iOS shows in its place on a notification with the pictures of who and
/// where (the extension's NotificationFaces.swift). An invitation's and a call's say more.
func saysOnlyWhoAndWhere(_ announcement: Announcement) -> Bool {
    !announcement.isInvitation && announcement.text != callInOneLine
}

/// What a ring says, in one line: who is calling, and where if that is not said by who.
/// The same on the ring's bar over the app (Ringing.swift) and on its notification, which
/// the extension words while the app is out of sight. As Android's `wording(ring)`.
func ringWording(_ ring: Ring) -> String {
    let name = ring.caller.displayName ?? localpart(ring.caller.userId)
    let room = ring.roomName
    // A conversation of two is named after the other: saying it twice says nothing.
    let elsewhere = !room.isEmpty && room != name
    return switch (ring.rings, elsewhere) {
    case (true, true): t("{name} is calling, in {room}", ["name": name, "room": room])
    case (true, false): t("{name} is calling", ["name": name])
    case (false, true): t("{name} started a call in {room}", ["name": name, "room": room])
    case (false, false): t("{name} started a call", ["name": name])
    }
}

/// Whether a ring is for a voice or a video call, said under who is calling; not where the
/// caller's app does not say.
func ringKind(_ ring: Ring) -> String {
    switch ring.video {
    case true?: t("Incoming video call")
    case false?: t("Incoming voice call")
    case nil: t("Incoming call")
    }
}

/// What the notification of a ring says: who is calling, and where (`ringWording`), also with
/// names only; with nothing (`NotificationShows`), that someone is.
func ringNotificationWording(_ ring: Ring, shows: NotificationShows = .chosen) -> String {
    shows == .nothing ? t("Incoming call") : ringWording(ring)
}

/// The two lines of the notification of a call that rang unanswered: that it was missed,
/// or how many were (`count`, of the room's notification of missed calls, which counts); and
/// who called, and where if that is not said by who, unless a notification is to say
/// nothing of who (`NotificationShows`). As Android's `Notifier.missed`.
func missedCallWording(_ ring: Ring, count: Int = 1, shows: NotificationShows = .chosen) -> (title: String, body: String) {
    let name = ring.caller.displayName ?? localpart(ring.caller.userId)
    let room = ring.roomName
    let body = shows == .nothing ? "" : room.isEmpty || room == name ? name : t("{name} in {room}", ["name": name, "room": room])
    return (count > 1 ? t("{n} missed calls", ["n": count]) : t("Missed call"), body)
}
