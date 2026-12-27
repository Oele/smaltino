import Intents
import Observation
import UIKit
import UserNotifications

/// Hearing of new messages while the app is not on screen, through Apple's push service.
///
/// Apple gives the app a token for this device. The homeserver is given that token as a
/// *pusher*, with the address of smaltino's gateway (crates/smaltino-push), which hands the
/// homeserver's notifications to Apple. Apple is told only which event in which room, and
/// how much is unread: the notification comes saying "New message", in the device's language
/// (Localizable.strings, which scripts/build-ios.sh makes from the tables). On its way to
/// the screen the app's extension (SmaltinoNotifications) reads the message on this device
/// and has it say who wrote and what; where it cannot, the notification stays as it came.
/// A touch on it opens the room.
///
/// Nothing is asked of iOS before the user asks for it, in a notice above the rooms, as on
/// Android (ui/Rooms.kt). While the app is on screen, what comes for another room than the
/// conversation on screen is shown over it, as in Element X; what comes in that conversation
/// is not: it shows there as it comes (`willPresent`).
///
/// With several accounts signed in, the homeserver of each is told of the device's one
/// token, and wakes it for that account; whether to be woken at all is the device's choice,
/// for all of them. Each account's pusher carries a tag of the account's own
/// (`AccountsHere.tag`), which comes back with every push for it: the extension reads whose
/// it is from that (and guesses, `AccountsHere.owners`, for a push without one), and notes on
/// the notification which account it read it as, for a touch to open it there.
@Observable @MainActor
final class Push {
    static let shared = Push()

    /// What the gateway knows the app by, which says where its notifications go: a build
    /// that Xcode installed (and a simulator) has a token of Apple's sandbox, one from
    /// TestFlight or the App Store a token of the service proper.
    #if DEBUG
    static let appId = "net.oele.smaltino.ios.dev"
    #else
    static let appId = "net.oele.smaltino.ios"
    #endif

    /// The gateway's address for notifications; empty in a build that was given none, as
    /// one for the simulator is (scripts/publish-ios.sh gives it): such a build is not
    /// woken, and offers nothing of this.
    static let gateway: String = {
        #if DEBUG
        // The tests name one: nothing is sent there by the app, the homeserver is told it.
        if let given = argument(after: "--push-gateway") { return given }
        #endif
        return Build.push
    }()

    private static let wantedKey = "notify"
    /// Where the token told to each account's homeserver is kept.
    private static func toldKey(_ userId: String) -> String { "pushToken:\(userId)" }
    /// The token the homeserver of `userId` was told of.
    private static func told(_ userId: String) -> String? { UserDefaults.standard.string(forKey: toldKey(userId)) }
    /// Where it is kept what the pusher of each account was made with (`mark`).
    private static func taggedKey(_ userId: String) -> String { "pushTagged:\(userId)" }
    /// What the pusher of `userId` is to say beside the token: the account's tag, and whether
    /// it is one of several here.
    private static func mark(_ userId: String, several: Bool) -> String {
        AccountsHere.tag(of: userId) + (several ? "+" : "")
    }
    /// Whether the pusher at the homeserver of `userId` says that as it is now: not one made
    /// by a build from before there were tags, nor before an account came or went.
    private static func tagged(_ userId: String) -> Bool {
        UserDefaults.standard.string(forKey: taggedKey(userId)) == mark(userId, several: AccountsHere.several)
    }

    /// What the user decided about notifications; nil until they did.
    private(set) var wanted: Bool? = UserDefaults.standard.object(forKey: wantedKey) as? Bool
    /// Whether iOS does not let the app notify: the user said no when iOS asked, or
    /// switched it off in iOS's settings, which is the only place to change that.
    private(set) var refused = false

    /// Whether notifications are on: wanted here, and allowed by iOS.
    var on: Bool { wanted == true && !refused }
    /// The room of a notification that was touched, for the rooms' screen to open.
    var opened: String?

    /// The token Apple gave this device, in hexadecimal.
    private(set) var token: String?
    /// The token the homeserver of the account on screen was told of, to wake this device
    /// with: for the settings, which say whether push works (PushStatus.swift).
    private(set) var told: String?
    /// The account on screen.
    @ObservationIgnored private weak var session: Session?
    /// The accounts signed in here, for what is done for every one of them.
    @ObservationIgnored private weak var here: Account?
    /// A notification touched before the accounts were there to open it in.
    @ObservationIgnored private var touchedEarly: (roomId: String, userId: String?)?
    /// The conversations on screen, each by what marks the view that shows it (a thread is a
    /// view of its room too): see `onScreen`.
    @ObservationIgnored private var shown: [UUID: (userId: String, roomId: String)] = [:]

    /// Whether this build can be woken at all.
    static var built: Bool { !gateway.isEmpty }

    /// Whether the user is still to be asked: the build can be woken, and they did not say.
    var asks: Bool { Self.built && wanted == nil }

    /// What the user decided, read again: at the start it could not be, where iOS started the
    /// app before the device was unlocked once after it started (Account.swift waits for
    /// that), and nothing decided would then be taken for a question still to ask.
    func readAgain() {
        wanted = UserDefaults.standard.object(forKey: Self.wantedKey) as? Bool
    }

    /// The accounts are there (at the start of the app).
    func met(_ account: Account) {
        here = account
        if let early = touchedEarly {
            touchedEarly = nil
            touched(early.roomId, for: early.userId)
        }
    }

    /// Where the token told to the homeserver was kept before there could be several
    /// accounts: it was told to the one there was, which is `userId`.
    static func carryOver(to userId: String) {
        let kept = UserDefaults.standard
        guard let before = kept.string(forKey: "pushToken") else { return }
        if told(userId) == nil { kept.set(before, forKey: toldKey(userId)) }
        kept.removeObject(forKey: "pushToken")
    }

    #if DEBUG
    /// For the tests, which play what a build from before there could be several accounts
    /// kept: the token told to the homeserver, under the one name it had then.
    static func keptAsOneAccountDid() {
        let kept = UserDefaults.standard
        for key in kept.dictionaryRepresentation().keys where key.hasPrefix("pushToken:") {
            kept.set(kept.string(forKey: key), forKey: "pushToken")
            kept.removeObject(forKey: key)
        }
        // (Nor did it tag its pusher.)
        for key in kept.dictionaryRepresentation().keys where key.hasPrefix("pushTagged:") {
            kept.removeObject(forKey: key)
        }
    }
    #endif

    /// An account is on screen: has it woken, if the user asked for that before.
    func begin(_ session: Session) {
        self.session = session
        told = Self.told(session.userId)
        look()
    }

    /// The app is on screen again: iOS's settings may have been changed meanwhile.
    func cameBack() {
        if session != nil { look() }
    }

    /// What the app asks iOS to let it do with its notifications: show them, count them on its
    /// icon, sound, and show them in the car (CarPlay shows those of an app that asked for
    /// that; the user can switch it off in iOS's settings).
    private static let asked: UNAuthorizationOptions = [.alert, .badge, .sound, .carPlay]
    /// Where it is noted that iOS was asked for all of `asked`: a build from before the car
    /// asked for less.
    private static let askedAllKey = "notifyAskedWithCarPlay"

    /// Asks iOS whether the app may notify, and Apple for the device's token if it may:
    /// at every start, since a token is replaced now and then. Allowed by a build that did not
    /// ask to be shown in the car, iOS is asked again, once: it asks the user nothing a second
    /// time. And Siri is asked about, where it is still to be (Siri.swift).
    ///
    /// Refused, as after the user took it back in iOS's settings, which they can do while the
    /// app is not in front: the homeserver of every account forgets how to wake this device,
    /// as when notifications are switched off here, and iOS is not asked again (only its own
    /// settings can change it). What the user wanted stays: allowed there again, the device is
    /// registered anew the next time the app comes to the front, as on Android (Push.kt,
    /// `follow`). Not for a status still to be settled (`.notDetermined`): a device woken no
    /// more on a doubt would hear of nothing until the app comes to the front.
    private func look() {
        guard wanted == true, Self.built else { return }
        Task {
            let center = UNUserNotificationCenter.current()
            let status = await center.notificationSettings().authorizationStatus
            refused = status == .denied
            if refused { await forgetEveryone(toldOnly: true) }
            guard status == .authorized else { return }
            register()
            if !UserDefaults.standard.bool(forKey: Self.askedAllKey) {
                _ = try? await center.requestAuthorization(options: Self.asked)
                UserDefaults.standard.set(true, forKey: Self.askedAllKey)
            }
            Siri.ask()
        }
    }

    /// The user asked to hear of new messages: iOS asks them once whether the app may.
    /// Where they said no to iOS before, only iOS's own settings can change that: opened.
    func turnOn() {
        want(true)
        Task {
            let center = UNUserNotificationCenter.current()
            if await center.notificationSettings().authorizationStatus == .denied {
                refused = true
                if let settings = URL(string: UIApplication.openNotificationSettingsURLString) {
                    await UIApplication.shared.open(settings)
                }
                return
            }
            let granted = (try? await center.requestAuthorization(options: Self.asked)) ?? false
            UserDefaults.standard.set(true, forKey: Self.askedAllKey)
            refused = !granted
            guard granted else { return }
            register()
            // Then whether Siri may read out what comes, and send what is said to it, also
            // in the car: asked once, now that the user asked to be told (Siri.swift).
            Siri.ask()
        }
    }

    /// The user would rather not: not asked again, and the homeserver of no account wakes
    /// this device any more, where one did.
    func turnOff() {
        want(false)
        guard session != nil else { return }
        Task {
            await forgetEveryone(toldOnly: false)
            try? await UNUserNotificationCenter.current().setBadgeCount(0)
        }
    }

    /// The homeserver of the account on screen forgets how to wake this device, and that of
    /// every other account: switched off here (`turnOff`). Or only those that were told of a
    /// token (`toldOnly`), where iOS no longer lets the app notify (`look`): that is looked at
    /// each time the app comes to the front, and the others have nothing left to forget.
    private func forgetEveryone(toldOnly: Bool) async {
        guard let session else { return }
        let shown = session.userId
        if !toldOnly || Self.told(shown) != nil { await forget(session.client, of: shown) }
        for other in here?.accounts ?? [] where other != shown && (!toldOnly || Self.told(other) != nil) {
            await here?.aside(other) { client in await self.forget(client, of: other) }
        }
    }

    private func want(_ wanted: Bool) {
        self.wanted = wanted
        UserDefaults.standard.set(wanted, forKey: Self.wantedKey)
    }

    private func register() {
        #if DEBUG
        // The tests stand in for Apple, which a test is not to depend on.
        if let given = Self.argument(after: "--push-token") {
            registered(given)
            return
        }
        #endif
        UIApplication.shared.registerForRemoteNotifications()
    }

    /// Apple gave the device's token: the homeserver of the account on screen is told how to
    /// wake it (at every start: it may have forgotten), and that of every other account
    /// whose homeserver was told of no token yet, or of another, or not yet of the account's
    /// tag or of whether it is alone here.
    func registered(_ token: String) {
        self.token = token
        guard let session else { return }
        let shown = session.userId
        let client = session.client
        Task {
            await tell(client, of: shown, token)
            for other in here?.accounts ?? [] where other != shown && (Self.told(other) != token || !Self.tagged(other)) {
                await here?.aside(other) { client in await self.tell(client, of: other, token) }
            }
        }
    }

    /// Tells the homeserver of `userId` how to wake this device: with `token`, in place of
    /// the one it was told of before, and with the account's tag, for the extension to know
    /// whose a push is; and with whether other accounts are here, whose notifications iOS
    /// would else take away with this one's (crates/smaltino-push).
    private func tell(_ client: Client, of userId: String, _ token: String) async {
        let before = Self.told(userId)
        let several = AccountsHere.several
        do {
            if let before, before != token { try? await client.removePusher(appId: Self.appId, pushkey: before) }
            try await client.setPusher(gateway: Self.gateway, appId: Self.appId, pushkey: token,
                                       deviceName: Account.deviceName, language: Language.current,
                                       account: AccountsHere.tag(of: userId), amongSeveral: several)
            UserDefaults.standard.set(token, forKey: Self.toldKey(userId))
            UserDefaults.standard.set(Self.mark(userId, several: several), forKey: Self.taggedKey(userId))
            if session?.userId == userId { told = token }
        } catch {
            // Tried again at the next start.
            NSLog("smaltino: the homeserver did not take the pusher: \(said(error))")
        }
    }

    /// Has the homeserver of `userId` forget how to wake this device: before signing out,
    /// while it still listens.
    func end(_ client: Client, of userId: String) async {
        let shown = session?.userId == userId
        if shown {
            session = nil
            opened = nil
        }
        await forget(client, of: userId)
        if shown { told = nil }
    }

    private func forget(_ client: Client, of userId: String) async {
        guard let told = Self.told(userId) ?? token else { return }
        try? await client.removePusher(appId: Self.appId, pushkey: told)
        UserDefaults.standard.removeObject(forKey: Self.toldKey(userId))
        UserDefaults.standard.removeObject(forKey: Self.taggedKey(userId))
        if session?.userId == userId { self.told = nil }
    }

    /// A notification was touched: its room is opened, in the account the extension read it
    /// as (`userId`), which comes on screen first if another is.
    func touched(_ roomId: String?, for userId: String?) {
        guard let roomId else { return }
        guard let here else {
            touchedEarly = (roomId, userId)
            return
        }
        Task { await here.open(roomId, for: userId) }
    }

    /// A room was opened: what was announced of it is done with.
    func seen(_ roomId: String) {
        let center = UNUserNotificationCenter.current()
        Task {
            let thread = [roomId, CallNotification.thread(of: roomId)]
            let done = await center.deliveredNotifications()
                .filter { thread.contains($0.request.content.threadIdentifier) }
                .map(\.request.identifier)
            if !done.isEmpty { center.removeDeliveredNotifications(withIdentifiers: done) }
        }
        CallNotifications.seen(roomId)
    }

    /// The app is back on screen, with the conversations that were there when it left: what was
    /// announced of them meanwhile is seen, as when they are opened (on Android and the web too).
    func seenAgain() {
        for conversation in shown.values { seen(conversation.roomId) }
    }

    /// Nothing waits in these rooms of `userId` any more: what was announced of messages and
    /// invitations there, by `then` at the latest, goes. Not a call, which says itself what
    /// becomes of it (CallNotifications.swift), nor that an answer was not sent. (The task it
    /// goes in, for who has to wait for that.)
    @discardableResult
    func done(with rooms: Set<String>, of userId: String, before then: Date? = nil) -> Task<Void, Never>? {
        guard !rooms.isEmpty else { return nil }
        let center = UNUserNotificationCenter.current()
        return Task {
            let done = await center.deliveredNotifications().filter { shown in
                let content = shown.request.content
                let told = content.userInfo
                guard rooms.contains(content.threadIdentifier) || (told["room_id"] as? String).map(rooms.contains) == true,
                      told[CallNotification.ring] == nil, told[CallNotification.missed] == nil,
                      told[MessageNotification.notSent] == nil else { return false }
                if let account = told["account"] as? String, account != userId { return false }
                return then.map { shown.date < $0 } ?? true
            }.map(\.request.identifier)
            if !done.isEmpty { center.removeDeliveredNotifications(withIdentifiers: done) }
        }
    }

    /// Something was read on another device, by the account whose tag here is `tag` (else the
    /// one awake): its homeserver said so with a push that names no event, only how much is
    /// still unread (`news`), of that account alone; what was said of the messages read goes,
    /// as at once on Android. Says whether the account could be woken for it.
    func readElsewhere(tag: String?, news: Int?) async -> Bool {
        let userId = tag.flatMap(AccountsHere.account(tagged:))
        // (Of an account that has left this device.)
        if tag != nil, userId == nil { return false }
        if let userId, let news { count(news, of: userId) }
        return await Background.shared.awake("read elsewhere", in: nil, as: userId) { session in
            await session.readElsewhere()
            return true
        } ?? false
    }

    /// The conversation `roomId` of `userId` is on screen, in the view that `view` marks.
    func showing(_ roomId: String, of userId: String, in view: UUID) {
        shown[view] = (userId, roomId)
    }

    /// The view that `view` marks is no longer on screen.
    func notShowing(_ view: UUID) {
        shown[view] = nil
    }

    /// Whether `roomId` is a conversation on screen, of `userId` (or of any account, where a
    /// notification does not say whose): what comes there shows as it comes, and nothing is
    /// shown over it while the app is in front.
    func onScreen(_ roomId: String, of userId: String?) -> Bool {
        shown.values.contains { $0.roomId == roomId && (userId == nil || $0.userId == userId) }
    }

    /// How many conversations of `userId` have something new: for the number on the app's icon,
    /// with those of the other accounts here.
    func count(_ news: Int, of userId: String) {
        let everyones = AccountsHere.onIcon(news, of: userId)
        guard wanted == true else { return }
        UNUserNotificationCenter.current().setBadgeCount(everyones)
    }

    /// An account has left this device: what is new there no longer counts on the icon, and
    /// one that stays behind alone says so to its homeserver.
    func countWithout() {
        if let token { registered(token) }
        guard wanted == true else { return }
        UNUserNotificationCenter.current().setBadgeCount(AccountsHere.onIcon())
    }

    #if DEBUG
    /// For the tests, which cannot have Apple deliver anything: says what the core announces
    /// for `userId` while the app is on screen as a notification from Apple's push service
    /// would come, worded by the extension (`--announce-arrivals`). iOS then asks the app
    /// whether to show it over itself, as it does for one from Apple (`willPresent`).
    func arrived(_ announcement: Announcement, for userId: String) {
        guard on else { return }
        let content = UNMutableNotificationContent()
        // As much as the user chose a notification to show here, as the extension does.
        let shows = NotificationShows.chosen
        let (title, body) = wording(announcement, shows: shows)
        content.title = title
        content.body = body
        content.threadIdentifier = announcement.roomId
        content.userInfo = ["room_id": announcement.roomId, "account": userId]
        if let event = announcement.eventId { content.userInfo["event_id"] = event }
        content.userInfo[MessageNotification.alert] = true
        if !announcement.isInvitation && shows != .nothing { content.categoryIdentifier = MessageNotification.category }
        UNUserNotificationCenter.current().add(UNNotificationRequest(identifier: UUID().uuidString, content: content, trigger: nil)) { error in
            if let error { NSLog("smaltino: the arrival was not announced: \(error)") }
        }
    }

    /// Whether the tests want what arrives said as a notification from Apple would come.
    static let announcesArrivals = ProcessInfo.processInfo.arguments.contains("--announce-arrivals")

    /// For the tests, which cannot have Apple deliver anything: announces `roomId` as a
    /// notification from Apple's push service would be, a moment from now: asked for as the
    /// app leaves the screen, it comes once the app is out of sight (`StandInSoon`).
    func announce(_ roomId: String) {
        let content = UNMutableNotificationContent()
        content.body = t("New message")
        content.threadIdentifier = roomId
        content.userInfo = ["room_id": roomId]
        // As the account the tests name (`--announce-as`), as the extension notes whose it
        // read a notification as, and says so under the title with several accounts.
        if let account = Self.announcedAs {
            content.userInfo["account"] = account
            content.subtitle = account
        }
        // With "Reply" and "Mark as read", as the extension words a message (NotificationActions.swift).
        content.categoryIdentifier = MessageNotification.category
        StandInSoon.ask(UNNotificationRequest(identifier: UUID().uuidString, content: content, trigger: nil),
                        in: 2, failing: "the notification was not announced")
    }

    /// The room the tests want announced when the app leaves the screen, if they named one.
    static let announced = argument(after: "--announce")
    /// The account the tests want it announced as, if they named one.
    static let announcedAs = argument(after: "--announce-as")

    /// What follows `name` among the arguments the app was started with.
    private static func argument(after name: String) -> String? {
        let arguments = ProcessInfo.processInfo.arguments
        guard let at = arguments.firstIndex(of: name), at + 1 < arguments.count else { return nil }
        return arguments[at + 1]
    }
    #endif
}

#if DEBUG
/// A notification that a stand-in of the tests for Apple asks iOS to show a moment from now
/// (`Push.announce`, `RingStandIn`). The app waits for that moment itself, in time asked of
/// iOS so that it still runs then should it have left the screen, and then asks for it to be
/// shown at once (`trigger: nil`), as the app's own notifications are. Not with a time
/// trigger, iOS waiting: xcodebuild runs the test classes side by side, each on a clone of
/// the simulator, and on a clone where the app was installed before the clone's service for
/// notifications had started, iOS refuses every notification with a time trigger, for good
/// ("Source is not authorized", UNErrorDomain 2003; "Dropping records because local client
/// does not exist"), and shows those asked for at once all the same. A night's whole suite
/// lost thirteen tests to it, each of which passed alone (9 December 2026). Should iOS say
/// the time it gave is up before the moment comes, the notification is asked for then.
@MainActor
final class StandInSoon {
    private let request: UNNotificationRequest
    private let failing: String
    private var time = UIBackgroundTaskIdentifier.invalid
    private var asked = false

    /// Asks iOS for `request`, which has no trigger, `seconds` from now. Should iOS keep refusing
    /// it, the log says `failing` with iOS's error: a test that waits for it would otherwise only
    /// see nothing.
    static func ask(_ request: UNNotificationRequest, in seconds: TimeInterval, failing: String) {
        let soon = StandInSoon(request, failing: failing)
        Task { @MainActor in
            try? await Task.sleep(for: .seconds(seconds))
            soon.askNow()
        }
    }

    private init(_ request: UNNotificationRequest, failing: String) {
        self.request = request
        self.failing = failing
        time = UIApplication.shared.beginBackgroundTask(withName: "a stand-in's notification") { [self] in
            MainActor.assumeIsolated {
                askNow()
                done()
            }
        }
    }

    /// Asks for it, once. Where iOS refuses it, it is asked for again a second later, for ten
    /// seconds: on a clone whose service for notifications was only just starting, iOS refused
    /// even one asked for at once, and took the next a few minutes later (9 December 2026).
    /// The time asked of iOS is given back when iOS has it, or gives up.
    private func askNow() {
        guard !asked else { return }
        asked = true
        ask(again: 10)
    }

    private func ask(again times: Int) {
        let failing = failing
        UNUserNotificationCenter.current().add(request) { [self] error in
            Task { @MainActor in
                guard let error else { return done() }
                guard times > 0, time != .invalid else {
                    NSLog("smaltino: \(failing): \(error)")
                    return done()
                }
                NSLog("smaltino: a stand-in's notification was refused, asked for again in a second: \(error)")
                try? await Task.sleep(for: .seconds(1))
                ask(again: times - 1)
            }
        }
    }

    private func done() {
        guard time != .invalid else { return }
        UIApplication.shared.endBackgroundTask(time)
        time = .invalid
    }
}
#endif

/// What iOS tells the app as a whole: the token Apple gave, and a notification touched. And
/// what it asks of it: Siri's requests about messages (Siri.swift).
///
/// Not the scenes: the car's screen is a scene of its own, declared in Smaltino-Info.plist
/// with its delegate (CarPlay.swift), and the device's windows are SwiftUI's. A scene's
/// delegate handed over here (application(_:configurationForConnecting:options:)) is taken by
/// SwiftUI, which then configured the car's scene with no delegate at all, and CarPlay stopped
/// the app at once in the car (12 December 2026). CarTests sees to it that this is not done
/// here again.
final class AppDelegate: NSObject, UIApplicationDelegate, UNUserNotificationCenterDelegate {
    func application(_ application: UIApplication,
                     didFinishLaunchingWithOptions launchOptions: [UIApplication.LaunchOptionsKey: Any]? = nil) -> Bool {
        UNUserNotificationCenter.current().delegate = self
        // A ring for iOS's call screen may be what the app was started for (SystemCalls.swift).
        MainActor.assumeIsolated { SystemCalls.shared.begin() }
        // Before any scene connects: the car's scene has its own delegate, whatever came between.
        MainActor.assumeIsolated { CarPlayScene.watchForTheCar() }
        MainActor.assumeIsolated { NotificationActions.offer() }
        #if DEBUG
        // For the tests (CallNotificationTests): "Decline" on the notification of a ring, as
        // iOS hands it over (`NotificationActions.decline`), where a test cannot press a
        // notification long: `--decline-from-notification ROOM EVENT`.
        let arguments = ProcessInfo.processInfo.arguments
        if let at = arguments.firstIndex(of: "--decline-from-notification"), at + 2 < arguments.count {
            let (roomId, ring) = (arguments[at + 1], arguments[at + 2])
            Task { @MainActor in await NotificationActions.decline(roomId, ring: ring, as: nil) }
        }
        // For the tests on a real iPhone (scripts/ios-device.sh): the screen stays on while
        // the app is in front, whatever its Auto-Lock says.
        if arguments.contains("--stay-awake") { application.isIdleTimerDisabled = true }
        // For the tests (CallNotificationTests): a ring as the extension says it, without
        // Apple: `--ring-stand-in WHEN ACCOUNT ROOM CALLER` (RingStandIn, CallNotifications.swift).
        if let at = arguments.firstIndex(of: "--ring-stand-in"), at + 4 < arguments.count {
            let (when, account, roomId, caller) = (arguments[at + 1], arguments[at + 2], arguments[at + 3], arguments[at + 4])
            MainActor.assumeIsolated { RingStandIn.ask(when: when, account: account, roomId: roomId, caller: caller) }
        }
        #endif
        return true
    }

    /// Siri's requests to send, read out and mark messages, handled in the app (Siri.swift).
    func application(_ application: UIApplication, handlerFor intent: INIntent) -> Any? {
        MessageIntents.handles(intent) ? MessageIntents.shared : nil
    }

    func application(_ application: UIApplication, didRegisterForRemoteNotificationsWithDeviceToken deviceToken: Data) {
        Push.shared.registered(deviceToken.map { String(format: "%02x", $0) }.joined())
    }

    func application(_ application: UIApplication, didFailToRegisterForRemoteNotificationsWithError error: Error) {
        // Tried again at the next start.
        NSLog("smaltino: Apple gave no token: \(error.localizedDescription)")
    }

    /// iOS woke or started the app out of sight for a push that names no event: something was
    /// read on another device (`Push.readElsewhere`). On screen the app hears of that itself.
    func application(_ application: UIApplication,
                     didReceiveRemoteNotification userInfo: [AnyHashable: Any]) async -> UIBackgroundFetchResult {
        guard userInfo["event_id"] == nil, application.applicationState == .background else { return .noData }
        // (Beside `aps` where there are several accounts here: iOS is not to go by it then.)
        let news = userInfo["unread"] as? Int ?? (userInfo["aps"] as? [String: Any])?["badge"] as? Int
        return await Push.shared.readElsewhere(tag: userInfo["account"] as? String, news: news) ? .newData : .failed
    }

    /// While the app is on screen, a message or an invitation for another room than the
    /// conversation on screen is shown over it, as in Element X: as a banner, kept with the
    /// others, with the sound the extension gave it. One in the conversation on screen is
    /// not: it shows there as it comes.
    func userNotificationCenter(_ center: UNUserNotificationCenter,
                                willPresent notification: UNNotification) async -> UNNotificationPresentationOptions {
        // (A test notification from the settings is told to whoever waits for it there.)
        await PushTest.came(notification.request.content.userInfo["event_id"] as? String)
        // (But for an answer from a notification that did not go out, as on Android.)
        let told = notification.request.content.userInfo
        if told[MessageNotification.notSent] != nil { return [.banner, .list] }
        // (And for a missed call, as on Android, with a sound where it has one: the first in
        // its room, not a count that grows; the app rings itself for a ring:
        // CallNotifications.swift. Missed calls shown again, after a ring that took them
        // along was taken over, go back into the list only.)
        if told[CallNotification.missed] != nil {
            if told[CallNotification.again] != nil { return [.list] }
            return notification.request.content.sound == nil || NotificationSound.call.silent
                ? [.banner, .list] : [.banner, .list, .sound]
        }
        if told[CallNotification.ring] != nil {
            // (Only the account on screen hears its rings itself: another's is shown. So is
            // one that comes while the app is no longer active, though iOS still asks it: the
            // device locked a moment before, the app on its way out of sight, where its core
            // pauses and it rings nowhere. Swallowed here, with its "Missed call", a ring right
            // after the lock was never heard, nor missed: a phone, 4 December 2026.)
            guard told["account"] as? String == AccountsHere.shown,
                  await MainActor.run(body: { UIApplication.shared.applicationState == .active }) else {
                return NotificationSound.call.silent ? [.banner, .list] : [.banner, .list, .sound]
            }
            await CallNotifications.cameOnScreen(notification.request)
            return []
        }
        // (That of the call that goes on is for while the app is out of sight, and is said as
        // the app leaves the screen (InCallNotification.swift): iOS can ask here still, the app
        // not yet out of sight in its eyes, and does with it only what it is told here. Told
        // nothing, it was neither shown nor among the notifications, where it was looked for
        // after a pull of them over the call (CallOutOfSightTests, 2026-12-11). Into the list,
        // then, quiet as it is; as a banner too only where a build for testing has it come so.)
        if told[InCallNotification.marker] != nil {
            return notification.request.content.interruptionLevel == .passive ? [.list] : [.banner, .list]
        }
        // (Not a test notification, which the settings say came.)
        guard let roomId = told["room_id"] as? String,
              (told["event_id"] as? String)?.hasPrefix(PushTest.mark) != true else { return [] }
        // (Whose it is, as the extension read it; not said where it could not tell.)
        let account = told["account"] as? String
        if await MainActor.run(body: { Push.shared.onScreen(roomId, of: account) }) { return [] }
        return NotificationSound.silent(for: told) ? [.banner, .list] : [.banner, .list, .sound]
    }

    /// A notification was touched: its room is opened, in its account. Or "Reply" or "Mark
    /// as read" was chosen on it, which is done without the app coming to the front.
    func userNotificationCenter(_ center: UNUserNotificationCenter, didReceive response: UNNotificationResponse) async {
        if await NotificationActions.handle(response) { return }
        let told = response.notification.request.content.userInfo
        let room = told["room_id"] as? String
        // (Put there by the extension, which read the notification as that account's.)
        let account = told["account"] as? String
        await MainActor.run { Push.shared.touched(room, for: account) }
    }
}
