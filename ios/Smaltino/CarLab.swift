import Intents
import SwiftUI
import UserNotifications

/// For the tests (CarTests), started with `--car-lab` in a build for testing: what neither
/// the car nor Siri can be had for in the simulator, at hand. What the car's list would show
/// (CarPlay.swift), and what kind iOS was told a message's notification is, as elements no
/// one sees; and a small field in which a test writes what Siri would have been asked, which
/// the app's handlers of Siri's intents then answer step by step, as Siri would ask them
/// (Siri.swift), with what they answered under it. Started otherwise, and in every build that
/// is not for testing: nothing.
///
/// What is written in the field, one request at a time:
/// - `send to NAME: WORDS`, `send in GROUP: WORDS`, `send reply ROOMID: WORDS`: a message to
///   a person, to a group, or in a conversation (as an answer to its notification);
/// - `search`, `search in GROUP`, `search from NAME`, `search reply ROOMID`: what is unread;
/// - `read`, `unread`: the messages the last search found, marked.
struct CarLabForTests: ViewModifier {
    func body(content: Content) -> some View {
        #if DEBUG
        if ProcessInfo.processInfo.arguments.contains("--car-lab") {
            content.overlay(alignment: .bottom) { CarLab() }
        } else {
            content
        }
        #else
        content
        #endif
    }
}

#if DEBUG
private struct CarLab: View {
    @State private var list = ""
    @State private var kind = ""
    @State private var asked = ""
    @State private var said = "nothing asked"
    @State private var found: [String] = []

    var body: some View {
        VStack(spacing: Space.xxs) {
            told(list, "car-list")
            told(kind, "message-kind")
            told(said, "siri-said")
            TextField("Siri", text: $asked)
                .textFieldStyle(.roundedBorder)
                .font(.labelSmall)
                .autocorrectionDisabled()
                .textInputAutocapitalization(.never)
                .keyboardType(.asciiCapable)
                .accessibilityIdentifier("siri-asked")
                .frame(width: 240)
                .onSubmit {
                    let request = asked
                    asked = ""
                    said = "\(request) => …"
                    Task { said = "\(request) => \(await answer(request))" }
                }
        }
        .padding(.bottom, Space.xs)
        .task {
            while !Task.isCancelled {
                list = describe(CarPlay.shown(limit: 12))
                let kinds = await UNUserNotificationCenter.current().notificationCategories()
                kind = kinds.first { $0.identifier == MessageNotification.category }.map { message in
                    "\(message.identifier): \(message.options.contains(.allowInCarPlay) ? "carplay" : "not in the car")"
                        + " | " + message.intentIdentifiers.joined(separator: ",")
                } ?? "none"
                try? await Task.sleep(for: .seconds(1))
            }
        }
    }

    private func told(_ text: String, _ identifier: String) -> some View {
        Color.clear.frame(width: 1, height: 1)
            .accessibilityElement()
            .accessibilityLabel(text.isEmpty ? "none" : text)
            .accessibilityIdentifier(identifier)
    }

    /// The car's list, a row after another: name | unread N or read | below the name | time.
    private func describe(_ shown: CarPlay.Shown) -> String {
        switch shown {
        case .starting: return "starting"
        case .signedOut: return "signed out"
        case let .rooms(rows, _):
            return rows.map { row in
                [row.name, row.unread ? "unread \(row.waiting)" : "read", row.detail ?? "-", row.when ?? "-"]
                    .joined(separator: " | ")
            }.joined(separator: " ¶ ")
        }
    }

    /// Asks the app's handlers what Siri would ask of them for `request`, and says what they answered.
    private func answer(_ request: String) async -> String {
        let handler = MessageIntents.shared
        let (verb, rest) = split(request, " ")
        switch verb {
        case "send":
            let (target, words) = split(rest, ": ")
            let (how, name) = split(target, " ")
            var intent = INSendMessageIntent(
                recipients: how == "to" ? [spoken(name)] : nil,
                outgoingMessageType: .outgoingMessageText, content: words,
                speakableGroupName: how == "in" ? INSpeakableString(spokenPhrase: name) : nil,
                conversationIdentifier: how == "reply" ? name : nil, serviceName: nil, sender: nil, attachments: nil)
            // Step by step, as Siri goes: who, which group, then what was found goes on.
            let who = await Siri.recipients(of: intent)
            let group = await Siri.group(of: intent)
            var people = intent.recipients
            if case let .one(person) = who.first { people = [person] }
            var named = intent.speakableGroupName
            if case let .one(found) = group { named = found }
            intent = INSendMessageIntent(recipients: people, outgoingMessageType: .outgoingMessageText, content: words,
                                         speakableGroupName: named, conversationIdentifier: intent.conversationIdentifier,
                                         serviceName: nil, sender: nil, attachments: nil)
            let ready = await handler.confirm(intent: intent).code
            guard ready == .ready else {
                return "who: \(who.map(describe).joined(separator: ", ")) | group: \(describe(group)) | confirm: \(describe(ready))"
            }
            let done = await handler.handle(intent: intent).code
            return "who: \(who.map(describe).joined(separator: ", ")) | group: \(describe(group)) | confirm: \(describe(ready))"
                + " | handle: \(describe(done))"
        case "search":
            let (how, name) = split(rest, " ")
            let intent = INSearchForMessagesIntent(
                recipients: nil,
                senders: how == "from" ? [spoken(name)] : nil,
                searchTerms: nil, attributes: .unread, dateTime: nil, identifiers: nil, notificationIdentifiers: nil,
                speakableGroupNames: how == "in" ? [INSpeakableString(spokenPhrase: name)] : nil,
                conversationIdentifiers: how == "reply" ? [name] : nil)
            let response = await handler.handle(intent: intent)
            let messages = response.messages ?? []
            found = messages.map { $0.identifier }
            let read = messages.map { message in
                let who = message.sender?.displayName ?? "?"
                let where_ = message.groupName.map { " in \($0.spokenPhrase)" } ?? ""
                return "\(who)\(where_): \(message.content ?? "")"
            }
            return ([response.code == .success ? "success \(messages.count)" : "code \(response.code.rawValue)"] + read)
                .joined(separator: " ¶ ")
        case "read", "unread":
            let intent = INSetMessageAttributeIntent(identifiers: found, attribute: verb == "read" ? .read : .unread)
            let code = await handler.handle(intent: intent).code
            return code == .success ? "success" : "code \(code.rawValue)"
        default:
            return "not understood"
        }
    }

    /// Someone as Siri passes who was named: by the name said, nothing more.
    private func spoken(_ name: String) -> INPerson {
        INPerson(personHandle: INPersonHandle(value: name, type: .unknown), nameComponents: nil, displayName: name,
                 image: nil, contactIdentifier: nil, customIdentifier: nil)
    }

    /// `text` up to the first `separator`, and what follows it.
    private func split(_ text: String, _ separator: String) -> (String, String) {
        guard let at = text.range(of: separator) else { return (text, "") }
        return (String(text[..<at.lowerBound]), String(text[at.upperBound...]))
    }

    private func describe(_ found: Found<INPerson>) -> String {
        switch found {
        case let .one(person): "one(\(person.displayName))"
        case let .several(people): "several(\(people.map(\.displayName).joined(separator: "; ")))"
        case .none: "none"
        case .needed: "needed"
        case .notRequired: "not required"
        }
    }

    private func describe(_ found: Found<INSpeakableString>) -> String {
        switch found {
        case let .one(name): "one(\(name.spokenPhrase))"
        case let .several(names): "several(\(names.map(\.spokenPhrase).joined(separator: "; ")))"
        case .none: "none"
        case .needed: "needed"
        case .notRequired: "not required"
        }
    }

    private func describe(_ code: INSendMessageIntentResponseCode) -> String {
        switch code {
        case .ready: "ready"
        case .success: "success"
        case .failure: "failure"
        case .failureRequiringAppLaunch: "failure, the app to be opened"
        default: "code \(code.rawValue)"
        }
    }
}
#endif
