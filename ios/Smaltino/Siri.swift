import Intents
import UIKit

/// Siri, on the device and in the car (CarPlay, CarPlay.swift): what is new read out, an
/// answer or a new message sent by voice, and what was read out marked as read. As Android
/// Auto does through the notifications (Android's Notifier.kt), and as Apple asks of an app
/// that people write each other in, in the car: the three intents of SiriKit for messages,
/// sending (`INSendMessageIntent`), searching (`INSearchForMessagesIntent`) and marking
/// (`INSetMessageAttributeIntent`). All talk goes through Siri; the app shows nothing for it.
///
/// They are handled in the app itself (`INIntentsSupported` in the Info.plist,
/// `AppDelegate.application(_:handlerFor:)`), not in an extension of their own, which would
/// need an App ID of its own and a core of its own beside the app's: iOS starts the app out
/// of sight for them where it is not running, as for what is chosen on a notification. Each
/// step is done with the core awake (`Background.awake`), and the core stays awake a few
/// seconds after for Siri's next step before it pauses again.
///
/// - Sending: to the conversation Siri names (`conversationIdentifier`: the room, as the
///   notification it answers says it, NotificationFaces.swift, or the car's list), or to the
///   group named (a room's name), or to the person named (the conversation of two with them,
///   by their name or Matrix ID; else a room of that name). The words go out as an answer
///   from a notification does (`Client.answer`), and the room is then read.
/// - Searching: what waits to be read, in the rooms that have something to announce (as
///   their notifications would), or in those named: by room, by name, by the message's
///   identifier, by notification; then by who wrote, words and when, among those. Who wrote
///   each, the room (as a group, where it is not a conversation of two), when, and what,
///   in one line as a notification says it (`Client.unreadMessages`, at most 25 a room, as
///   Android shows in one notification).
/// - Marking: the rooms of the messages named, read (as "Mark as read" on a notification
///   does: up to the room's latest message) or unread again.
///
/// The account is the one on screen (another account's room is answered in as that account,
/// as from its notification). Only what is in the list of rooms the core has given (its most
/// recent ones) is found by name.
///
/// Siri asks the user once whether it may (`ask`), which only a build that has Apple's leave
/// for Siri can do (`allowed`): asked without it, iOS ends the app.
final class MessageIntents: NSObject, INSendMessageIntentHandling, INSearchForMessagesIntentHandling,
    INSetMessageAttributeIntentHandling {
    static let shared = MessageIntents()

    /// Whether `intent` is one of the three handled here.
    static func handles(_ intent: INIntent) -> Bool {
        intent is INSendMessageIntent || intent is INSearchForMessagesIntent || intent is INSetMessageAttributeIntent
    }

    // Sending.

    func resolveRecipients(for intent: INSendMessageIntent) async -> [INSendMessageRecipientResolutionResult] {
        let recipients = await Siri.recipients(of: intent)
        #if DEBUG
        await SiriHeard.note("who \((intent.recipients ?? []).map { SiriHeard.said($0) }) => \(recipients.map { SiriHeard.said($0) })")
        #endif
        return recipients.map { found -> INSendMessageRecipientResolutionResult in
            switch found {
            case let .one(person): .success(with: person)
            case let .several(people): .disambiguation(with: people)
            case .none: .unsupported(forReason: .noAccount)
            case .needed: .needsValue()
            case .notRequired: .notRequired()
            }
        }
    }

    func resolveSpeakableGroupName(for intent: INSendMessageIntent) async -> INSpeakableStringResolutionResult {
        let group = await Siri.group(of: intent)
        #if DEBUG
        await SiriHeard.note("group \(intent.speakableGroupName?.spokenPhrase ?? "-") => \(SiriHeard.said(group))")
        #endif
        return switch group {
        case let .one(name): .success(with: name)
        case let .several(names): .disambiguation(with: names)
        case .none: .unsupported()
        case .needed: .needsValue()
        case .notRequired: .notRequired()
        }
    }

    func resolveContent(for intent: INSendMessageIntent) async -> INStringResolutionResult {
        let words = intent.content?.trimmingCharacters(in: .whitespacesAndNewlines) ?? ""
        #if DEBUG
        await SiriHeard.note("words \(words.isEmpty ? "none" : words)")
        #endif
        return words.isEmpty ? .needsValue() : .success(with: words)
    }

    func resolveOutgoingMessageType(for intent: INSendMessageIntent) async -> INOutgoingMessageTypeResolutionResult {
        // Words only: a voice message is not recorded through Siri.
        intent.outgoingMessageType == .outgoingMessageAudio ? .unsupported() : .success(with: .outgoingMessageText)
    }

    func confirm(intent: INSendMessageIntent) async -> INSendMessageIntentResponse {
        let code = await Siri.sendable(intent)
        #if DEBUG
        await SiriHeard.note("confirm \(SiriHeard.said(intent)) => \(code.rawValue)")
        #endif
        return INSendMessageIntentResponse(code: code, userActivity: nil)
    }

    func handle(intent: INSendMessageIntent) async -> INSendMessageIntentResponse {
        let code = await Siri.send(intent)
        #if DEBUG
        await SiriHeard.note("send \(SiriHeard.said(intent)) => \(code.rawValue)")
        #endif
        return INSendMessageIntentResponse(code: code, userActivity: nil)
    }

    // Searching.

    func handle(intent: INSearchForMessagesIntent) async -> INSearchForMessagesIntentResponse {
        guard let found = await Siri.search(intent) else {
            #if DEBUG
            await SiriHeard.note("search \(SiriHeard.said(intent)) => failure")
            #endif
            return INSearchForMessagesIntentResponse(code: .failure, userActivity: nil)
        }
        let response = INSearchForMessagesIntentResponse(code: .success, userActivity: nil)
        response.messages = found.map(\.message)
        #if DEBUG
        await SiriHeard.note("search \(SiriHeard.said(intent)) => \(SiriHeard.said(response))")
        #endif
        return response
    }

    // Marking.

    func resolveAttribute(for intent: INSetMessageAttributeIntent) async -> INMessageAttributeResolutionResult {
        #if DEBUG
        await SiriHeard.note("attribute \(intent.attribute.rawValue)")
        #endif
        return switch intent.attribute {
        case .read, .unread: .success(with: intent.attribute)
        case .unknown: .needsValue()
        default: .unsupported()
        }
    }

    func handle(intent: INSetMessageAttributeIntent) async -> INSetMessageAttributeIntentResponse {
        let code = await Siri.mark(intent)
        #if DEBUG
        let rooms = Set((intent.identifiers ?? []).map { $0.split(separator: "\n").first ?? "" }).count
        await SiriHeard.note("mark \(intent.attribute == .read ? "read" : intent.attribute == .unread ? "unread" : "\(intent.attribute.rawValue)")"
            + " \(intent.identifiers?.count ?? 0) in \(rooms) => \(code.rawValue)")
        #endif
        return INSetMessageAttributeIntentResponse(code: code, userActivity: nil)
    }
}

/// What a name, a person or a room was found to be: one, several to choose from, nothing;
/// or nothing was said where something must be, or need be.
enum Found<T> {
    case one(T)
    case several([T])
    case none
    case needed
    case notRequired

    init(_ all: [T]) {
        self = all.count == 1 ? .one(all[0]) : all.isEmpty ? .none : .several(all)
    }
}

/// A message read out: what `INMessage` is made of, kept as plain values while it is gathered
/// with the core awake.
struct ReadOut: Sendable {
    let roomId: String
    let eventId: String
    let userId: String
    let name: String
    let room: String?
    let text: String
    let sent: UInt64

    /// What Siri knows the message by, for marking it: its room and event, as one string.
    var identifier: String { Siri.identifier(roomId, eventId) }

    var message: INMessage {
        INMessage(identifier: identifier, conversationIdentifier: roomId, content: text,
                  dateSent: date(sent), sender: Siri.person(userId, name), recipients: nil,
                  groupName: room.map { INSpeakableString(vocabularyIdentifier: roomId, spokenPhrase: $0, pronunciationHint: nil) },
                  messageType: .text)
    }
}

@MainActor
enum Siri {
    /// The accounts signed in here, from the start of the app.
    private static weak var here: Account?

    /// How long the core stays awake after a step, for Siri's next one.
    private static let lingering = Duration.seconds(5)
    /// How many messages of a room are read out at most, as Android shows at most in one
    /// notification of a conversation.
    private static let atMost: UInt32 = 25
    /// How long a search may wait for the core to have caught up with what came while it slept,
    /// and then for the rooms' stores to hold what their lists count.
    private static let catchingUpWithin: TimeInterval = 8
    private static let fillingWithin: TimeInterval = 3

    /// Whether this build has Apple's leave for Siri: `SmaltinoSiri` in the app's Info.plist,
    /// which goes together with the entitlement `com.apple.developer.siri`. Without it, asking
    /// iOS anything about Siri ends the app, and Siri does not come to it.
    static let allowed = Bundle.main.object(forInfoDictionaryKey: "SmaltinoSiri") as? Bool == true

    /// The accounts are there (at the start of the app).
    static func met(_ account: Account) {
        here = account
    }

    /// Asks the user once whether Siri may read out what comes and send what is said to it
    /// (iOS asks, in the words of `NSSiriUsageDescription`): where the build has the leave,
    /// and once notifications are on (Push.swift). A build for testing asks only where the
    /// tests say so (`--ask-siri`): iOS's question would stand over every test that turns
    /// notifications on.
    static func ask() {
        guard allowed, INPreferences.siriAuthorizationStatus() == .notDetermined else { return }
        #if DEBUG
        guard ProcessInfo.processInfo.arguments.contains("--ask-siri") else { return }
        #endif
        INPreferences.requestSiriAuthorization { status in
            NSLog("smaltino: Siri, asked: \(status.rawValue)")
        }
    }

    /// The names Siri was told of last (`learn`).
    private static var learned: Set<String> = []

    /// Tells Siri the names of the conversations of the account on screen, people's and
    /// groups', which are nobody in the device's contacts: so that it hears them when they are
    /// said ("send a message to Pottery in smaltino"), as Apple asks of an app that keeps its
    /// own contacts. Whenever they change; only in a build that has the leave.
    static func learn(_ rooms: [RoomSummary], of userId: String) {
        guard allowed, AccountsHere.shown == userId else { return }
        let joined = rooms.filter { $0.membership == .joined && !$0.isSpace && !$0.name.isEmpty }
        let people = joined.filter(\.isDirect).map {
            INSpeakableString(vocabularyIdentifier: $0.directWith ?? $0.id, spokenPhrase: $0.name, pronunciationHint: nil)
        }
        let groups = joined.filter { !$0.isDirect }.map(spoken)
        let names = Set(people.map { "person \($0.spokenPhrase)" } + groups.map { "group \($0.spokenPhrase)" })
        guard names != learned else { return }
        learned = names
        INVocabulary.shared().setVocabulary(NSOrderedSet(array: people), of: .contactName)
        INVocabulary.shared().setVocabulary(NSOrderedSet(array: groups), of: .contactGroupName)
    }

    // MARK: Who and where

    /// The rooms Siri may mean, of the account awake: those the user is in, no spaces, not a
    /// room replaced by one the user is in.
    private static func conversations(_ session: Session) -> [RoomSummary] {
        let joined = session.rooms.filter { $0.membership == .joined }
        let ids = Set(joined.map(\.id))
        return joined.filter { !$0.isSpace && !($0.replacedBy.map(ids.contains) ?? false) }
    }

    /// The rooms, for resolving names: the core is woken for it, and stays awake for what Siri
    /// asks next. Nil where no account is signed in here.
    private static func rooms(_ step: String) async -> [RoomSummary]? {
        await Background.shared.awake("Siri: \(step)", in: nil, as: nil, lingering: lingering) { session in
            await listed(session)
            return conversations(session)
        }
    }

    /// Waits, for a few seconds at most, until the session's list has come (after a start of
    /// the app out of sight it comes from the store a moment later).
    private static func listed(_ session: Session) async {
        let until = Date().addingTimeInterval(5)
        while session.rooms.isEmpty, Date() < until { try? await Task.sleep(for: .milliseconds(100)) }
    }

    /// Who an `INPerson` of Siri's is: a Matrix ID as the handle and as the app's own
    /// identifier, and the name shown.
    nonisolated static func person(_ userId: String, _ name: String) -> INPerson {
        INPerson(personHandle: INPersonHandle(value: userId, type: .unknown), nameComponents: nil,
                 displayName: name, image: nil, contactIdentifier: nil, customIdentifier: userId)
    }

    /// The other person of a conversation of two, as Siri is to know them.
    private static func person(of room: RoomSummary) -> INPerson {
        person(room.directWith ?? room.id, room.name)
    }

    /// `text` as a name is compared: in small letters, without accents, and without what
    /// stands around it.
    private static func folded(_ text: String) -> [Substring] {
        text.folding(options: [.caseInsensitive, .diacriticInsensitive, .widthInsensitive], locale: nil)
            .split { $0.isWhitespace || $0.isPunctuation }
    }

    /// Whether what was said (`spoken`) names `name`: the same words, or its first ones (Siri
    /// passes "Tom" for "Tom Baker").
    static func says(_ spoken: String, _ name: String) -> Bool {
        let said = folded(spoken), whole = folded(name)
        return !said.isEmpty && whole.starts(with: said)
    }

    /// Whether `person`, as Siri passes them, is the other of the conversation of two `room`.
    private static func isOther(_ person: INPerson, of room: RoomSummary) -> Bool {
        guard room.isDirect, let other = room.directWith else { return false }
        if person.customIdentifier == other || person.personHandle?.value == other { return true }
        let spoken = person.displayName.isEmpty ? (person.personHandle?.value ?? "") : person.displayName
        return says(spoken, room.name) || says(spoken, localpart(other))
    }

    /// Whether `person`, as Siri passes them, names `room` itself, not a person in it: Siri
    /// takes "send a message to Pottery" for a person called Pottery.
    private static func isNamed(_ person: INPerson, _ room: RoomSummary) -> Bool {
        if person.customIdentifier == room.id { return true }
        return !person.displayName.isEmpty && says(person.displayName, room.name)
    }

    /// The rooms `person` stands for: the conversations of two with them; else those named so.
    private static func rooms(for person: INPerson, in rooms: [RoomSummary]) -> [RoomSummary] {
        let theirs = rooms.filter { isOther(person, of: $0) }
        return theirs.isEmpty ? rooms.filter { isNamed(person, $0) } : theirs
    }

    /// The rooms named `group`: by what Siri was told the name stands for, else by the name.
    private static func rooms(named group: INSpeakableString, in rooms: [RoomSummary]) -> [RoomSummary] {
        if let id = group.vocabularyIdentifier, let room = rooms.first(where: { $0.id == id }) { return [room] }
        return rooms.filter { !$0.isDirect && says(group.spokenPhrase, $0.name) }
    }

    /// How a room is to be said back to Siri, as a group's name.
    private static func spoken(_ room: RoomSummary) -> INSpeakableString {
        INSpeakableString(vocabularyIdentifier: room.id, spokenPhrase: room.name, pronunciationHint: nil)
    }

    /// Who the message is for, recipient by recipient: not needed where the conversation or
    /// the group is said; else each named one, as a conversation of two with them (or a room
    /// of that name). One recipient only: a message goes to one room.
    static func recipients(of intent: INSendMessageIntent) async -> [Found<INPerson>] {
        let named = intent.recipients ?? []
        if intent.conversationIdentifier != nil || intent.speakableGroupName != nil {
            return named.isEmpty ? [.notRequired] : named.map { .one($0) }
        }
        guard !named.isEmpty else { return [.needed] }
        guard let rooms = await rooms("who") else { return named.map { _ in Found<INPerson>.none } }
        return named.enumerated().map { at, person -> Found<INPerson> in
            guard at == 0 else { return .none }
            let found = Self.rooms(for: person, in: rooms)
            return switch Found(found) {
            case let .one(room): .one(room.isDirect ? Self.person(of: room) : Self.person(room.id, room.name))
            case let .several(some): .several(some.map { $0.isDirect ? Self.person(of: $0) : Self.person($0.id, $0.name) })
            default: .none
            }
        }
    }

    /// The group the message is for, where one is named.
    static func group(of intent: INSendMessageIntent) async -> Found<INSpeakableString> {
        guard let group = intent.speakableGroupName else { return .notRequired }
        if intent.conversationIdentifier != nil { return .one(group) }
        guard let rooms = await rooms("which group") else { return .none }
        return switch Found(Self.rooms(named: group, in: rooms)) {
        case let .one(room): .one(spoken(room))
        case let .several(some): .several(some.map(spoken))
        default: .none
        }
    }

    /// The room a message is to go to: the conversation Siri names; else the group; else the
    /// one recipient's. Nil where it is not one room.
    private static func room(for intent: INSendMessageIntent, among rooms: [RoomSummary]) -> String? {
        if let id = intent.conversationIdentifier { return id }
        if let group = intent.speakableGroupName {
            guard case let .one(room) = Found(Self.rooms(named: group, in: rooms)) else { return nil }
            return room.id
        }
        guard let named = intent.recipients, named.count == 1 else { return nil }
        guard case let .one(room) = Found(Self.rooms(for: named[0], in: rooms)) else { return nil }
        return room.id
    }

    /// Whether the message can go: there is one room for it and words.
    static func sendable(_ intent: INSendMessageIntent) async -> INSendMessageIntentResponseCode {
        let words = intent.content?.trimmingCharacters(in: .whitespacesAndNewlines) ?? ""
        guard !words.isEmpty else { return .failure }
        guard let rooms = await rooms("ready?") else { return .failureRequiringAppLaunch }
        return room(for: intent, among: rooms) == nil ? .failure : .ready
    }

    /// Sends the message, as the account whose room it is (the one on screen where both
    /// are in it); what was announced of the room then goes, as the room is read.
    static func send(_ intent: INSendMessageIntent) async -> INSendMessageIntentResponseCode {
        let words = intent.content?.trimmingCharacters(in: .whitespacesAndNewlines) ?? ""
        guard !words.isEmpty else { return .failure }
        guard let rooms = await rooms("send") else { return .failureRequiringAppLaunch }
        guard let roomId = room(for: intent, among: rooms) else { return .failure }
        let shown = await NotificationActions.Delivered(in: roomId)
        let sent = await Background.shared.awake("Siri: send", in: roomId, as: nil, lingering: lingering) { session -> String? in
            do {
                try await session.client.answer(roomId: roomId, text: words)
                return session.userId
            } catch {
                let problem = said(error)
                NSLog("smaltino: Siri's message did not go out: \(problem)")
                // (Siri says that it failed, not why: that somebody's identity is to be settled
                // first is for a notification, as after an answer from one.)
                if notSentOf(said: problem).why == .identityChanged {
                    await NotificationActions.answerFailed(roomId, as: session.userId, problem: problem)
                }
                return nil
            }
        }
        guard let sent, let userId = sent else { return .failure }
        await shown.clear(for: userId)
        return .success
    }

    // MARK: Reading out

    /// What Siri knows a message by: its room and its event.
    nonisolated static func identifier(_ roomId: String, _ eventId: String) -> String { "\(roomId)\n\(eventId)" }

    /// The room and event of a message's identifier.
    private static func message(_ identifier: String) -> (roomId: String, eventId: String)? {
        let parts = identifier.split(separator: "\n", maxSplits: 1)
        guard parts.count == 2 else { return nil }
        return (String(parts[0]), String(parts[1]))
    }

    /// How much waits to be read in a room, as its row in the list counts it.
    static func waiting(in room: RoomSummary) -> UInt64 {
        room.unreadNotifications > 0 ? room.unreadNotifications : room.unreadMessages
    }

    /// What waits to be read, as the search asks: nil where no account is signed in here.
    static func search(_ intent: INSearchForMessagesIntent) async -> [ReadOut]? {
        // The rooms a notification touched names (iOS passes its identifier).
        let touched = await rooms(ofNotifications: intent.notificationIdentifiers ?? [])
        return await Background.shared.awake("Siri: read out", in: nil, as: nil, lingering: lingering) { session in
            await listed(session)
            await caughtUp(session)
            let rooms = conversations(session)
            let named: [RoomSummary]? = chosen(intent, touched: touched, among: rooms)
            // Where nothing is named, the rooms with something to announce, as their
            // notifications would; where rooms are named, whatever waits in them.
            let asked: [RoomSummary] = named ?? rooms.filter { $0.unreadNotifications > 0 }
            var found: [ReadOut] = []
            // What came while the core slept may still be on its way into a room's store for a
            // moment after (`unread_gaps.rs` in the core): asked again until it holds as many
            // as the list counts, for a few seconds in all. (The server's count can be more:
            // it counts corrections too.)
            let until = Date().addingTimeInterval(fillingWithin)
            for room in asked where waiting(in: room) > 0 {
                let counted = min(waiting(in: room), UInt64(atMost))
                var held = await Self.unread(in: room, session)
                while UInt64(held.count) < counted, Date() < until {
                    try? await Task.sleep(for: .milliseconds(200))
                    held = await Self.unread(in: room, session)
                }
                found += held.filter { matches($0, intent) }
            }
            return found
        }
    }

    /// The rooms of the delivered notifications with these identifiers.
    private static func rooms(ofNotifications identifiers: [String]) async -> Set<String> {
        guard !identifiers.isEmpty else { return [] }
        let shown = await UNUserNotificationCenter.current().deliveredNotifications()
        return Set(shown.filter { identifiers.contains($0.request.identifier) }
            .compactMap { $0.request.content.userInfo["room_id"] as? String })
    }

    /// The rooms the search names: by conversation, by the messages it names, by the
    /// notifications it names, by the groups' names. Nil where it names none.
    private static func chosen(_ intent: INSearchForMessagesIntent, touched: Set<String>,
                               among rooms: [RoomSummary]) -> [RoomSummary]? {
        var ids = Set(intent.conversationIdentifiers ?? []).union(touched)
        ids.formUnion((intent.identifiers ?? []).compactMap { message($0)?.roomId })
        var named = rooms.filter { ids.contains($0.id) }
        for group in intent.speakableGroupNames ?? [] {
            named += Self.rooms(named: group, in: rooms).filter { room in !named.contains { $0.id == room.id } }
        }
        let asked = !ids.isEmpty || !(intent.speakableGroupNames ?? []).isEmpty
        return asked ? named : nil
    }

    /// Whether a message read out fits what else the search asks: who wrote it, the words in
    /// it, when, and which messages.
    private static func matches(_ said: ReadOut, _ intent: INSearchForMessagesIntent) -> Bool {
        if let senders = intent.senders, !senders.isEmpty {
            let from = senders.contains { person in
                person.customIdentifier == said.userId || person.personHandle?.value == said.userId
                    || says(person.displayName, said.name) || says(person.displayName, localpart(said.userId))
            }
            if !from { return false }
        }
        if let terms = intent.searchTerms, !terms.isEmpty {
            let text = said.text.folding(options: [.caseInsensitive, .diacriticInsensitive], locale: nil)
            let has = terms.map { text.contains($0.folding(options: [.caseInsensitive, .diacriticInsensitive], locale: nil)) }
            if intent.searchTermsOperator == .all ? has.contains(false) : !has.contains(true) { return false }
        }
        if let range = intent.dateTimeRange {
            let sent = date(said.sent)
            if let start = range.startDateComponents?.date, sent < start { return false }
            if let end = range.endDateComponents?.date, sent > end { return false }
        }
        if let identifiers = intent.identifiers, !identifiers.isEmpty, !identifiers.contains(said.identifier) {
            return false
        }
        return true
    }

    /// What waits to be read in `room`, as Siri reads it out.
    private static func unread(in room: RoomSummary, _ session: Session) async -> [ReadOut] {
        let announced = (try? await session.client.unreadMessages(roomId: room.id, atMost: atMost)) ?? []
        return announced.compactMap { said in
            guard let eventId = said.eventId else { return nil }
            let name = said.sender.displayName ?? localpart(said.sender.userId)
            // A conversation of two is named after the other: no group.
            let group = said.isDirect || said.roomName.isEmpty || said.roomName == name ? nil : said.roomName
            return ReadOut(roomId: said.roomId, eventId: eventId, userId: said.sender.userId, name: name,
                           room: group, text: oneLine(said.text), sent: said.timestamp)
        }
    }

    /// Waits, for a few seconds at most, until the core has caught up with what came while it
    /// slept (Siri may have woken it), and its rooms have what their lists count.
    private static func caughtUp(_ session: Session) async {
        let until = Date().addingTimeInterval(catchingUpWithin)
        // (Caught up is said at once; catching up a moment after the core resumed.)
        try? await Task.sleep(for: .milliseconds(300))
        while session.catchingUpNow, Date() < until { try? await Task.sleep(for: .milliseconds(100)) }
    }

    // MARK: Marking

    /// Marks the rooms of the messages named read, or unread again.
    static func mark(_ intent: INSetMessageAttributeIntent) async -> INSetMessageAttributeIntentResponseCode {
        let read: Bool
        switch intent.attribute {
        case .read: read = true
        case .unread: read = false
        default: return .failure
        }
        let rooms = Set((intent.identifiers ?? []).compactMap { message($0)?.roomId })
        guard !rooms.isEmpty else { return .failure }
        var marked = true
        for roomId in rooms.sorted() {
            let shown = read ? await NotificationActions.Delivered(in: roomId) : nil
            let done = await Background.shared.awake("Siri: mark", in: roomId, as: nil, lingering: lingering) { session -> String? in
                do {
                    try await session.client.markRoomUnread(roomId: roomId, unread: !read)
                    return session.userId
                } catch {
                    NSLog("smaltino: Siri could not mark a room: \(said(error))")
                    return nil
                }
            }
            guard let done, let userId = done else {
                marked = false
                continue
            }
            await shown?.clear(for: userId)
        }
        return marked ? .success : .failure
    }
}

#if DEBUG
/// What the handlers of Siri's intents were asked and what they answered, step by step: for
/// the tests, in a build for testing only. The car's lab shows it (`siri-heard`, CarLab.swift),
/// so that a test on a real iPhone, where Siri itself asks (PhoneSiriTests), can tell what Siri
/// was given to say: the messages of a search as they come out of the archive that takes them
/// to Siri's process, each with who wrote it, where and its words. Siri's own voice is heard
/// by no test.
@MainActor
enum SiriHeard {
    private(set) static var steps: [String] = []

    /// Notes a step, with whether the app was in front then.
    static func note(_ step: String) {
        let state = switch UIApplication.shared.applicationState {
        case .active: "active"
        case .inactive: "inactive"
        case .background: "background"
        @unknown default: "?"
        }
        steps.append("\(step) [\(state)]")
        if steps.count > 40 { steps.removeFirst(steps.count - 40) }
    }

    nonisolated static func said(_ person: INPerson) -> String {
        "\(person.displayName)/\(person.personHandle?.value ?? "-")/\(person.customIdentifier ?? "-")"
    }

    nonisolated static func said(_ found: Found<INPerson>) -> String {
        switch found {
        case let .one(person): "one(\(said(person)))"
        case let .several(people): "several(\(people.map { said($0) }.joined(separator: "; ")))"
        case .none: "none"
        case .needed: "needed"
        case .notRequired: "not required"
        }
    }

    nonisolated static func said(_ found: Found<INSpeakableString>) -> String {
        switch found {
        case let .one(name): "one(\(name.spokenPhrase))"
        case let .several(names): "several(\(names.map(\.spokenPhrase).joined(separator: "; ")))"
        case .none: "none"
        case .needed: "needed"
        case .notRequired: "not required"
        }
    }

    /// What a message to send says, and to whom or where.
    nonisolated static func said(_ intent: INSendMessageIntent) -> String {
        let to = (intent.recipients ?? []).map { said($0) }.joined(separator: "; ")
        return "to [\(to)] group \(intent.speakableGroupName?.spokenPhrase ?? "-")"
            + " conversation \(intent.conversationIdentifier ?? "-") words \(intent.content ?? "-")"
    }

    /// What a search asks for.
    nonisolated static func said(_ intent: INSearchForMessagesIntent) -> String {
        var asked = ["attributes \(intent.attributes.rawValue)"]
        if let senders = intent.senders, !senders.isEmpty { asked.append("from [\(senders.map { said($0) }.joined(separator: "; "))]") }
        if let groups = intent.speakableGroupNames, !groups.isEmpty {
            asked.append("in [\(groups.map(\.spokenPhrase).joined(separator: "; "))]")
        }
        if let rooms = intent.conversationIdentifiers, !rooms.isEmpty { asked.append("conversations \(rooms.count)") }
        if let ids = intent.identifiers, !ids.isEmpty { asked.append("messages \(ids.count)") }
        if let shown = intent.notificationIdentifiers, !shown.isEmpty { asked.append("notifications \(shown.count)") }
        if let terms = intent.searchTerms, !terms.isEmpty { asked.append("words [\(terms.joined(separator: "; "))]") }
        if intent.dateTimeRange != nil { asked.append("when") }
        return "(" + asked.joined(separator: ", ") + ")"
    }

    /// The messages of a search's answer, as Siri's process gets them (through the archive).
    nonisolated static func said(_ response: INSearchForMessagesIntentResponse) -> String {
        guard let data = try? NSKeyedArchiver.archivedData(withRootObject: response, requiringSecureCoding: true),
              let taken = try? NSKeyedUnarchiver.unarchivedObject(ofClass: INSearchForMessagesIntentResponse.self, from: data)
        else { return "not archived" }
        let messages = taken.messages ?? []
        return (["code \(taken.code.rawValue), \(messages.count)"] + messages.map { message in
            let who = message.sender?.displayName ?? "?"
            let group = message.groupName?.spokenPhrase ?? "-"
            return "\(who) in \(group) (type \(message.messageType.rawValue)): \(message.content ?? "<no words>")"
        }).joined(separator: " | ")
    }
}
#endif
