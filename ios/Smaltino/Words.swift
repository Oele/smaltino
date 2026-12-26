import Foundation

// Turning view models into words. The core hands over structure; language lives here, as
// it does in the web client's format.ts and Android's ui/Words.kt, which this follows.

private let day: UInt64 = 24 * 60 * 60 * 1000

func date(_ timestamp: UInt64) -> Date { Date(timeIntervalSince1970: Double(timestamp) / 1000) }

private var calendar: Calendar { Calendar.current }

private var locale: Locale { Locale(identifier: Language.current) }

func clockTime(_ timestamp: UInt64) -> String {
    date(timestamp).formatted(Date.FormatStyle(date: .omitted, time: .shortened).locale(locale))
}

/// The day and the time something happened, shortly ("1 Dec 2026, 19:52"): a forward's original.
func dayAndTime(_ timestamp: UInt64) -> String {
    date(timestamp).formatted(Date.FormatStyle(date: .abbreviated, time: .shortened).locale(locale))
}

/// Compact "when" for the room list: a time today, a weekday this week, else a date.
func recency(_ timestamp: UInt64, now: Date = .now) -> String {
    let then = date(timestamp)
    if calendar.isDate(then, inSameDayAs: now) { return clockTime(timestamp) }
    if now.timeIntervalSince(then) < 6 * 24 * 60 * 60 {
        return then.formatted(Date.FormatStyle().weekday(.abbreviated).locale(locale))
    }
    return then.formatted(Date.FormatStyle().day().month(.abbreviated).locale(locale))
}

/// The words on a line between two days of a conversation.
func dayLabel(_ timestamp: UInt64, now: Date = .now) -> String {
    let then = date(timestamp)
    if calendar.isDate(then, inSameDayAs: now) { return t("Today") }
    if calendar.isDateInYesterday(then) { return t("Yesterday") }
    var style = Date.FormatStyle().weekday(.wide).day().month(.wide).locale(locale)
    if calendar.component(.year, from: then) != calendar.component(.year, from: now) { style = style.year() }
    return then.formatted(style)
}

/// When someone read a message, shortly, at the end of their row in "Read by": the time alone
/// today ("04:32"), as Element X has it; "Yesterday, 04:32" as the line between two days and a
/// search's finding say yesterday; an earlier day by its date ("30 Nov, 04:32"), with its year
/// where that is another year's. As on Android and the web.
func readAt(_ timestamp: UInt64, now: Date = .now) -> String {
    let then = date(timestamp)
    if calendar.isDate(then, inSameDayAs: now) { return clockTime(timestamp) }
    if let yesterday = calendar.date(byAdding: .day, value: -1, to: now), calendar.isDate(then, inSameDayAs: yesterday) {
        return "\(t("Yesterday")), \(clockTime(timestamp))"
    }
    if calendar.component(.year, from: then) != calendar.component(.year, from: now) { return dayAndTime(timestamp) }
    return "\(then.formatted(Date.FormatStyle().day().month(.abbreviated).locale(locale))), \(clockTime(timestamp))"
}

// (`localpart` and `oneLine` are in ios/Shared/Wording.swift: the extension for
// notifications words with them too.)

/// Each change of someone's standing in a room, as a sentence about them.
private func membership(_ change: String, _ who: String) -> String? {
    switch change {
    case "joined", "invitation_accepted": t("{who} joined", ["who": who])
    case "left": t("{who} left", ["who": who])
    case "invited": t("{who} was invited", ["who": who])
    case "banned": t("{who} was banned", ["who": who])
    case "unbanned": t("{who} was unbanned", ["who": who])
    case "kicked": t("{who} was removed", ["who": who])
    case "kicked_and_banned": t("{who} was removed and banned", ["who": who])
    case "invitation_rejected": t("{who} declined the invitation", ["who": who])
    case "invitation_revoked": t("{who} had the invitation withdrawn", ["who": who])
    case "knocked": t("{who} asked to join", ["who": who])
    case "knock_accepted": t("{who} was let in", ["who": who])
    case "knock_retracted": t("{who} no longer asks to join", ["who": who])
    case "knock_denied": t("{who} was refused", ["who": who])
    default: nil
    }
}

/// The changes someone makes to another's standing, as a sentence that names who made it.
private func doneTo(_ change: String, _ actor: String, _ who: String) -> String? {
    switch change {
    case "invited": t("{actor} invited {who}", ["actor": actor, "who": who])
    case "banned": t("{actor} banned {who}", ["actor": actor, "who": who])
    case "unbanned": t("{actor} unbanned {who}", ["actor": actor, "who": who])
    case "kicked": t("{actor} removed {who}", ["actor": actor, "who": who])
    case "kicked_and_banned": t("{actor} removed and banned {who}", ["actor": actor, "who": who])
    case "invitation_revoked": t("{actor} withdrew {who}'s invitation", ["actor": actor, "who": who])
    case "knock_accepted": t("{actor} let {who} in", ["actor": actor, "who": who])
    case "knock_denied": t("{actor} refused {who}", ["actor": actor, "who": who])
    default: nil
    }
}

/// The same, made by the user.
private func doneByYou(_ change: String, _ who: String) -> String? {
    switch change {
    case "invited": t("You invited {who}", ["who": who])
    case "banned": t("You banned {who}", ["who": who])
    case "unbanned": t("You unbanned {who}", ["who": who])
    case "kicked": t("You removed {who}", ["who": who])
    case "kicked_and_banned": t("You removed and banned {who}", ["who": who])
    case "invitation_revoked": t("You withdrew {who}'s invitation", ["who": who])
    case "knock_accepted": t("You let {who} in", ["who": who])
    case "knock_denied": t("You refused {who}", ["who": who])
    default: nil
    }
}

/// Text for events that are shown as a line of narration rather than a message, or nil for
/// events that are messages. An event that is neither is not shown: see `isVisible`. `own`
/// says that the user sent the event: a change they made to someone else's standing says
/// "You" (as the room list does), not their name.
func narration(_ body: EventBody, sender: String, own: Bool = false) -> String? {
    switch body {
    case let .membership(userId, displayName, change, actor, actorName, reason):
        guard let change else { return nil }
        let who = displayName ?? localpart(userId)
        // Who made a change to someone else is named; what one does oneself says only who.
        let done: String? = actor == userId ? nil : own ? doneByYou(change, who) : doneTo(change, actorName ?? localpart(actor), who)
        guard let line = done ?? membership(change, who) else { return nil }
        // Why, where it was said: as the words it is, never as markup.
        guard let reason else { return line }
        return "\(line): \(reason)"
    case let .profileChange(userId, nameChanged, avatarChanged):
        let who = localpart(userId)
        if nameChanged && avatarChanged { return t("{who} changed their name and picture", ["who": who]) }
        if nameChanged { return t("{who} changed their name", ["who": who]) }
        return t("{who} changed their picture", ["who": who])
    case let .state(eventType):
        switch eventType {
        case "m.room.create": return t("{who} created the room", ["who": sender])
        case "m.room.name": return t("{who} changed the room name", ["who": sender])
        case "m.room.topic": return t("{who} changed the topic", ["who": sender])
        case "m.room.avatar": return t("{who} changed the room picture", ["who": sender])
        case "m.room.encryption": return t("Messages here are end-to-end encrypted")
        default: return nil
        }
    case let .call(standing):
        return callLine(standing, sender: sender)
    case .verificationRequest:
        return own ? t("You asked to verify") : t("{who} asked to verify", ["who": sender])
    default:
        return nil
    }
}

/// The word of a call, as the call stands (the core follows it): who started it while it is
/// on (or where a later word says how it stands), what became of it once it is over. As on
/// Android and the web.
func callLine(_ standing: CallStanding, sender: String) -> String {
    switch standing {
    case let .ended(durationMs):
        guard let durationMs else { return t("Call ended") }
        return t("Call ended · {length}", ["length": callLength(durationMs)])
    case .unanswered: return t("No answer")
    case .missed: return t("Missed call")
    case .started, .ongoing: return t("{who} started a call", ["who": sender])
    }
}

/// How long a call lasted: "0:12", "12:40", "1:02:05", as the web says it.
func callLength(_ milliseconds: UInt64) -> String {
    let seconds = Int((milliseconds + 500) / 1000)
    let (hours, minutes) = (seconds / 3600, seconds % 3600 / 60)
    return hours > 0 ? String(format: "%d:%02d:%02d", hours, minutes, seconds % 60) : String(format: "%d:%02d", minutes, seconds % 60)
}

/// Whether an event with this body is drawn at all.
func isVisible(_ body: EventBody) -> Bool {
    switch body {
    case .membership, .profileChange, .state, .call: narration(body, sender: "") != nil
    default: true
    }
}

/// A conversation without what is not shown, and without the lines of days of which
/// nothing is: a day's line stands over at least one event. So does the line above what
/// is new, as on Android and the web: the core puts it after where the reader left when
/// anything follows, also what is not shown (a call's members, what is pinned), which
/// would leave it at the foot of the conversation with nothing under it.
func shown(_ items: [TimelineItem]) -> [TimelineItem] {
    var kept: [TimelineItem] = []
    var something = false
    var anything = false
    for item in items.reversed() {
        switch item {
        case .dateDivider:
            if something { kept.append(item) }
            something = false
        case .readMarker:
            if anything { kept.append(item) }
        case .event:
            guard let message = item.message, isVisible(message.body) else { continue }
            something = true
            anything = true
            kept.append(item)
        default:
            kept.append(item)
        }
    }
    return kept.reversed()
}

/// The words of a message, and whether they stand in for one that cannot be shown.
func messageText(_ body: EventBody) -> (text: String, standIn: Bool) {
    switch body {
    case let .text(text, _), let .notice(text, _), let .emote(text, _): (text, false)
    case let .location(text, place, description, _): (place != nil ? "" : description ?? text, false)
    case let .media(_, text, _, _, _, _, _, _, _, _, _, _, _), let .gallery(text, _, _): (text, false)
    case .redacted: (t("Message deleted"), true)
    case .unableToDecrypt: (t("Waiting for the key to this message…"), true)
    case .poll, .liveLocation: ("", false)
    default: (t("Unsupported message"), true)
    }
}

/// One file of a message, by an ID of its own (by which the core forwards that file alone);
/// `words` are the core's for it, and `together` what was said of all that were sent with it.
struct OneFile: Identifiable {
    let id: String
    let body: EventBody
    var words: String?
    var together: String?
}

/// What a message holds to be looked at, listened to or kept: its one file, or the several that
/// were sent together (a gallery). As on Android and the web.
func filesOf(_ message: Message) -> [OneFile] {
    switch message.body {
    case .media: return [OneFile(id: message.id, body: message.body, words: message.words)]
    case let .gallery(text, _, files):
        let together = text.isEmpty ? nil : message.words.map(oneLine) ?? text
        return files.enumerated().map { at, file in
            // (Of a file among others the core gives the plain words already.)
            let words = messageText(file).text
            return OneFile(id: "\(message.id) \(at)", body: file, words: words.isEmpty ? nil : words, together: together)
        }
    default: return []
    }
}

/// The kind of a file, by the end of its name ("PDF"); none where it has no such end.
func fileKind(_ name: String) -> String? {
    name.firstMatch(of: #/[^.]\.([A-Za-z0-9]{1,5})$/#).map { $0.1.uppercased() }
}

/// A file's size as people read it.
func fileSize(_ bytes: UInt64) -> String {
    if bytes < 1000 { return "\(bytes) B" }
    if bytes < 1000 * 1000 { return "\((bytes + 500) / 1000) kB" }
    return String(format: "%.1f MB", Double(bytes) / 1_000_000)
}

/// A message in a few words, for the card of what is answered and the mark that chooses it: a
/// file by its words or its name, a poll by its question (as on Android and the web).
func preview(_ message: Message) -> String {
    // (The core's words, where the text as it was sent is Markdown, or tells what a spoiler hides.)
    if let words = message.words { return oneLine(words) }
    return switch message.body {
    case let .media(_, text, _, filename, _, _, _, _, _, _, _, _, _): text.isEmpty ? filename : text
    case let .gallery("", _, files):
        files.compactMap { if case let .media(_, _, _, filename, _, _, _, _, _, _, _, _, _) = $0 { filename } else { nil } }.joined(separator: ", ")
    case let .poll(question, _, _, _, _): t("Poll: {question}", ["question": question])
    case let .liveLocation(_, _, _, _, description): "📍 " + (description ?? t("Live location"))
    default: messageText(message.body).text
    }
}

/// Who is in a room's call, in a sentence; nil when nobody is. The user's own presence in
/// it can only be on another device or in another app: calls cannot be joined from here yet.
func inCallLine(_ people: [Person], ownId: String) -> String? {
    if people.isEmpty { return nil }
    let names = people.filter { $0.userId != ownId }.map { $0.displayName ?? localpart($0.userId) }
    return switch names.count {
    case 0: t("You are in a call here, on another device.")
    case 1: t("{name} is in a call here.", ["name": names[0]])
    case 2: t("{one} and {other} are in a call here.", ["one": names[0], "other": names[1]])
    case 3: t("{one}, {other} and 1 other are in a call here.", ["one": names[0], "other": names[1]])
    default: t("{one}, {other} and {n} others are in a call here.", ["one": names[0], "other": names[1], "n": names.count - 2])
    }
}

/// "Ann is typing…", "Ann and Bob are typing…", "Ann, Bob and 2 others are typing…": the names in
/// bold, as Element X has them, and the dots after it, as the owner chose (2026-12-23).
func typingLine(_ people: [Person]) -> AttributedString {
    let names = people.map { $0.displayName ?? localpart($0.userId) }
    let line = switch names.count {
    case 0: ""
    case 1: t("{name} is typing…", ["name": names[0]])
    case 2: t("{one} and {other} are typing…", ["one": names[0], "other": names[1]])
    case 3: t("{one}, {other} and 1 other are typing…", ["one": names[0], "other": names[1]])
    default: t("{one}, {other} and {n} others are typing…", ["one": names[0], "other": names[1], "n": names.count - 2])
    }
    var shown = AttributedString(line)
    var from = shown.startIndex
    for name in names.prefix(2) {
        guard let found = shown[from...].range(of: name) else { continue }
        shown[found].font = .bodySmall.weight(.semibold)
        from = found.upperBound
    }
    return shown
}
