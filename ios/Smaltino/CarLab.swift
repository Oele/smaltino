import CarPlay
import Intents
import SwiftUI
import UserNotifications

/// For the tests (CarTests), started with `--car-lab` in a build for testing: what neither
/// the car nor Siri can be had for in the simulator, at hand. What the car's list would show
/// (CarPlay.swift), worked out and as made of CarPlay's own types; how the car's scene is
/// wired (`CarSceneCheck`); and what kind iOS was told a message's notification is, as elements
/// no one sees; and a small field in which a test writes what Siri would have been asked, which
/// the app's handlers of Siri's intents then answer step by step, as Siri would ask them
/// (Siri.swift), with what they answered under it. Started otherwise, and in every build that
/// is not for testing: nothing.
///
/// What is written in the field, one request at a time:
/// - `send to NAME: WORDS`, `send in GROUP: WORDS`, `send reply ROOMID: WORDS`: a message to
///   a person, to a group, or in a conversation (as an answer to its notification);
/// - `search`, `search in GROUP`, `search from NAME`, `search reply ROOMID`: what is unread;
/// - `read`, `unread`: the messages the last search found, marked;
/// - `siri status`, `siri allow`: whether the build has Apple's leave for Siri, whether the user
///   let Siri use the app (`allow` asks iOS, which asks the user, where it is still to be),
///   Siri's language, and the device's own (its first three, and its region: Siri may speak
///   another language than the device): for the tests on a real iPhone, where Siri itself is
///   asked (PhoneSiriTests). Only on request: iOS ends an app without the leave that asks.
///
/// And what the handlers were asked and answered, as Siri or the field asked them (`siri-heard`,
/// SiriHeard in Siri.swift).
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
    @State private var items = ""
    @State private var scene = ""
    @State private var kind = ""
    @State private var asked = ""
    @State private var said = "nothing asked"
    @State private var heard = ""
    @State private var found: [String] = []

    var body: some View {
        VStack(spacing: Space.xxs) {
            told(list, "car-list")
            told(items, "car-items")
            told(scene, "car-scene")
            told(kind, "message-kind")
            told(said, "siri-said")
            told(heard, "siri-heard")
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
            scene = CarSceneCheck.describe()
            while !Task.isCancelled {
                let shown = CarPlay.shown(limit: 12)
                list = describe(shown)
                items = CarSceneCheck.items(shown)
                heard = SiriHeard.steps.joined(separator: " ¶¶ ")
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
            // Read the archived reply too. Looking straight at the objects the handler
            // made would miss words lost when encoding the reply for another process.
            found = []
            let reply = await handler.handle(intent: intent)
            guard let data = try? NSKeyedArchiver.archivedData(withRootObject: reply, requiringSecureCoding: true),
                  let response = try? NSKeyedUnarchiver.unarchivedObject(ofClass: INSearchForMessagesIntentResponse.self,
                                                                         from: data) else {
                return "could not archive and restore the search reply"
            }
            let messages = response.messages ?? []
            guard messages.allSatisfy({ $0.messageType == .text }) else { return "expected text messages" }
            found = messages.map { $0.identifier }
            let read = messages.map { message in
                let who = message.sender?.displayName ?? "?"
                let where_ = message.groupName.map { " in \($0.spokenPhrase)" } ?? ""
                return "\(who)\(where_): \(message.content ?? "")"
            }
            return ([response.code == .success ? "success \(messages.count)" : "code \(response.code.rawValue)"] + read)
                .joined(separator: " ¶ ")
        case "siri":
            guard Siri.allowed else { return "leave: no" }
            if rest == "allow", INPreferences.siriAuthorizationStatus() == .notDetermined {
                let _: INSiriAuthorizationStatus = await withCheckedContinuation { done in
                    INPreferences.requestSiriAuthorization { done.resume(returning: $0) }
                }
            }
            let status = switch INPreferences.siriAuthorizationStatus() {
            case .authorized: "authorized"
            case .denied: "denied"
            case .restricted: "restricted"
            case .notDetermined: "not asked"
            @unknown default: "?"
            }
            let device = Locale.preferredLanguages.prefix(3).joined(separator: ", ")
            return "leave: yes | user: \(status) | language: \(INPreferences.siriLanguageCode())"
                + " | device: \(device.isEmpty ? "-" : device) | region: \(Locale.current.region?.identifier ?? "-")"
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

/// What can be seen of the car's screen without a car (CarPlay.swift), for the tests: how its
/// scene is wired, and its list as made of CarPlay's own types. The car's scene never connects
/// in a test here: from iOS 27 on, Apple has CarPlay tried with a device on a cable, in its
/// CarPlay Simulator (a Mac app with a window); no command opens a car's screen in the
/// simulator, and asked for a scene of the car's (`activateSceneSession`), iOS answers there
/// that the device does not support several scenes. So what UIKit, SwiftUI and CarPlay would
/// do with one is asked of them as far as they answer without a car.
@MainActor
enum CarSceneCheck {
    /// How the car's scene is wired, part after part:
    /// - `declared`: the scene's and its delegate's classes, as the app's Info.plist declares them;
    /// - `uikit`: those UIKit makes of that declaration;
    /// - `answers`: whether that delegate is CarPlay's kind, and answers what CarPlay calls on
    ///   connecting, disconnecting and coming back to the app;
    /// - `return`: whether it refreshes a scrolled list once on returning;
    /// - `swiftui`: the delegate the app's delegate, which is SwiftUI's, configures for a
    ///   session of the car's, as one comes when a car connects;
    /// - `app delegate configures scenes`: whether ours does (it must not: SwiftUI takes what
    ///   it gives, and configured the car's scene with no delegate, "swiftui: none none").
    static func describe() -> String {
        let role = UISceneSession.Role.carTemplateApplication
        let manifest = Bundle.main.object(forInfoDictionaryKey: "UIApplicationSceneManifest") as? [String: Any]
        let declarations = manifest?["UISceneConfigurations"] as? [String: Any]
        let car = (declarations?[role.rawValue] as? [[String: Any]])?.first
        let declared = [car?["UISceneClassName"], car?["UISceneDelegateClassName"]]
            .map { $0 as? String ?? "none" }.joined(separator: " ")
        let made = UISceneConfiguration(name: car?["UISceneConfigurationName"] as? String, sessionRole: role)
        let uikit = "\(name(made.sceneClass)) \(name(made.delegateClass))"
        let delegate = made.delegateClass as? NSObject.Type
        var answers: [String] = []
        if delegate?.conforms(to: CPTemplateApplicationSceneDelegate.self) == true { answers.append("delegate") }
        for (call, selector) in [("connect", "templateApplicationScene:didConnectInterfaceController:"),
                                 ("disconnect", "templateApplicationScene:didDisconnectInterfaceController:"),
                                 ("background", "sceneDidEnterBackground:"),
                                 ("foreground", "sceneWillEnterForeground:")]
        where delegate?.instancesRespond(to: NSSelectorFromString(selector)) == true {
            answers.append(call)
        }
        let app = UIApplication.shared
        let swiftui = app.delegate?.application?(app, configurationForConnecting: carSession(), options: noOptions())
        let ours = AppDelegate.instancesRespond(to: #selector(UIApplicationDelegate.application(_:configurationForConnecting:options:)))
        return ["declared: \(declared)", "uikit: \(uikit)", "answers: \(answers.joined(separator: ", "))",
                "swiftui: \(name(swiftui?.sceneClass)) \(name(swiftui?.delegateClass))",
                "app delegate configures scenes: \(ours ? "yes" : "no")",
                "return: \(reopen())"].joined(separator: " | ")
    }

    /// Simulate the app returning before its account has caught up. The display is a
    /// stand-in. Only a real car can tell where it scrolls the new list.
    private static func reopen() -> String {
        guard let scene = UIApplication.shared.connectedScenes.first else { return "no scene" }
        let car = CarPlayScene()
        var sent: [CPListTemplate] = []
        car.connect { list, done in
            sent.append(list)
            done(sent.count <= 2, nil)
        }
        car.sceneWillEnterForeground(scene)
        guard sent.count == 1 else { return "replaced at launch" }
        car.sceneDidEnterBackground(scene)
        car.sceneWillEnterForeground(scene)
        guard sent.count == 2, sent[0] !== sent[1], car.list === sent[1] else { return "old list" }
        car.sceneWillEnterForeground(scene)
        car.draw(.starting)
        car.draw(.signedOut)
        guard sent.count == 2, sent[1].emptyViewTitleVariants == [t("Not signed in.")] else {
            return "list changed or stopped updating"
        }
        // The third display request fails. The car still has the second list.
        car.sceneDidEnterBackground(scene)
        car.sceneWillEnterForeground(scene)
        guard sent.count == 3, car.list === sent[1] else { return "lost list on failure" }
        return "fresh once"
    }

    /// The car's list as `CarPlayScene` makes it of `shown`, a row after another: name | unread
    /// or read | star or - | below the name | at its end | the conversation Siri is handed;
    /// or, without rows, what the empty list says.
    static func items(_ shown: CarPlay.Shown) -> String {
        let list = CarPlayScene.newList()
        CarPlayScene.fill(list, with: shown)
        let items = list.sections.flatMap(\.items).compactMap { $0 as? CPMessageListItem }
        guard !items.isEmpty else { return "empty: " + list.emptyViewTitleVariants.joined(separator: " / ") }
        return items.map { item in
            [item.text ?? "-", item.leadingConfiguration.isUnread ? "unread" : "read",
             item.leadingConfiguration.leadingItem == .star ? "star" : "-",
             item.detailText ?? "-", item.trailingText ?? "-", item.conversationIdentifier ?? "-"]
                .joined(separator: " | ")
        }.joined(separator: " ¶ ")
    }

    private static func name(_ type: AnyClass?) -> String {
        type.map(NSStringFromClass) ?? "none"
    }

    /// A session of the car's, as UIKit hands one to the app's delegate when a car connects:
    /// made here without UIKit, which makes them only then.
    private final class CarSession: UISceneSession {
        override var role: UISceneSession.Role { .carTemplateApplication }
        override var configuration: UISceneConfiguration {
            UISceneConfiguration(name: "CarPlay", sessionRole: .carTemplateApplication)
        }
        override var persistentIdentifier: String { "car-lab" }
    }

    private static func carSession() -> UISceneSession {
        class_createInstance(CarSession.self, 0) as! UISceneSession
    }

    /// Nothing more said of the connection: no address, activity or notification with it.
    private static func noOptions() -> UIScene.ConnectionOptions {
        class_createInstance(UIScene.ConnectionOptions.self, 0) as! UIScene.ConnectionOptions
    }
}
#endif
