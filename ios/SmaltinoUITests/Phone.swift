import AVFoundation
import XCTest

/// A test on a real iPhone, as scripts/ios-device.sh runs them (it says so: SMALTINO_DEVICE),
/// rather than in a simulator: what is different there, and what only a phone can tell.
///
/// The lab is reached over the local test network (scripts/lab-lan.sh), and iOS asks once, for
/// the app and for the tests' own runner each, whether they may reach "devices on your
/// local network": answered "Allow" wherever it is seen. The screen may sleep between
/// runs: every test wakes it first, and the app keeps it on while it is in front
/// (`--stay-awake`).
///
/// A physical device can contain unrelated apps and notifications. A test there
/// keeps nothing of them (docs/IOS-DEVICE.md, "Privacy"): it runs only once it is
/// `cleared`, looks at notifications only through `notifications(_:)` (smaltino's own),
/// and keeps pictures only of smaltino's own screen (`onlySmaltino`, in `AppTest.shot`).
@MainActor
enum Phone {
    /// Whether this run is on a real iPhone.
    static let here = onIt
    /// The same, for what runs off the main actor (XCTestCase's `record`).
    nonisolated static let onIt = ProcessInfo.processInfo.environment["SMALTINO_DEVICE"] == "1"

    private static let springboard = XCUIApplication(bundleIdentifier: "com.apple.springboard")

    // MARK: what a test may look at on the phone, and keep

    /// The tests that run on the phone, as "Class" or "Class/test": those read through for
    /// what they access. They do not open other apps or the photo library. (PhoneLinkTests
    /// opens a link through iOS, which gives it to Safari only where the app does not claim
    /// it; the test then brings the app back at once.) They only find notifications through
    /// `notifications(_:)` and only keep images through `AppTest.shot`. All other tests skip
    /// on a physical device. PhoneCarPlayTests holds the app open for the CarPlay Simulator
    /// and only does what its session asks; anything it says to Siri is about Smaltino's
    /// messages. PhoneSiriTests asks Siri to open Smaltino and about Smaltino's messages
    /// alone; it reads Siri's screen as words only, and keeps of them only what is about those.
    /// PhoneCallScreenTests asks of iOS's own call screen only whether it says the made-up name
    /// of the test's caller and has its buttons, and touches those only where it does; it takes
    /// no picture of it.
    /// Only PhoneSiriTests' control (SMALTINO_SIRI_OPEN_CONTROL) has Siri open two of Apple's apps
    /// (Settings, Clock): of them it asks only whether one is in front, sends it away at once
    /// and closes it, nothing in it read, touched or pictured.
    static let cleared: Set<String> = [
        "PhoneTests", "PhoneCallTests", "PhoneCallScreenTests", "PhoneNotificationTests", "PhoneLinkTests", "PhoneCarPlayTests", "PhoneSiriTests",
        "ChatTests",
        "PushTests/testWhatANotificationShowsIsChosenOnTheDevice",
        "NotificationFilterTests/testOutOfSightWhatParentalControlBarsShowsNothingAtAll",
    ]

    /// Skips `test` on the phone unless it is `cleared`.
    static func mayRun(_ test: XCTestCase) throws {
        guard here else { return }
        let kind = String(describing: type(of: test))
        // XCTest's name for it: "-[Module.Class test]" (an async test may say
        // "testWithCompletionHandler:").
        var method = test.name.split(separator: " ").last.map(String.init) ?? ""
        method = method.trimmingCharacters(in: CharacterSet(charactersIn: "]:()"))
        if method.hasSuffix("WithCompletionHandler") { method.removeLast("WithCompletionHandler".count) }
        guard cleared.contains(kind) || cleared.contains("\(kind)/\(method)") else {
            throw XCTSkip("not cleared for the phone (Phone.cleared): \(kind)/\(method)")
        }
    }

    /// Where a test looks for notifications outside the app (`springboard`'s: banners, the
    /// lock screen, the notifications pulled down): on the phone at smaltino's own alone,
    /// which iOS labels with the app's name first ("SMALTINO, now, Missed call, …",
    /// 2026-12-03); in a simulator, which shows no one else's, at everything, as before.
    static func notifications(_ springboard: XCUIApplication) -> XCUIElementQuery {
        let everything = springboard.descendants(matching: .any)
        return here ? everything.matching(NSPredicate(format: "label BEGINSWITH[c] %@", "Smaltino, ")) : everything
    }

    /// Whether a picture of the screen now would show smaltino alone: the app in front, and
    /// nothing of iOS's over it (`somethingOver`). `AppTest.shot` asks before and after it
    /// takes one, and keeps none where either says no.
    static func onlySmaltino(_ app: XCUIApplication) -> Bool {
        app.state == .runningForeground && !somethingOver
    }

    /// Whether iOS shows something of its own over the app in front: a notification of any
    /// app (a banner; the notifications pulled down), or an alert. Asked as a yes or no, of
    /// which nothing else is read: a notification is known by iOS's name for its view, or
    /// by its label, which has the app's name and when ("APP, now, …", "APP, 5m ago, …").
    static var somethingOver: Bool {
        let named = NSPredicate(format: "identifier BEGINSWITH 'NotificationShortLook' OR identifier BEGINSWITH 'NotificationCell' OR identifier BEGINSWITH 'NotificationList' OR identifier BEGINSWITH 'BannerView'")
        let said = NSPredicate(format: "label MATCHES %@", notificationLabel)
        let any = springboard.descendants(matching: .any)
        return any.matching(named).firstMatch.exists || any.matching(said).firstMatch.exists
            || springboard.alerts.firstMatch.exists
    }

    /// A notification's label, of whichever app: its name, and when, among what it says.
    private static let notificationLabel =
        #"(?s)[^,]{1,60}, (.*, )?(now|[0-9]+ ?[a-z]+ ago|yesterday|[0-9]{1,2}:[0-9]{2}( ?[AP]M)?)(, .*)?"#

    /// Skips a test that only means something on a real iPhone.
    static func needed() throws {
        guard here else { throw XCTSkip("only on a real iPhone: scripts/ios-device.sh") }
    }

    /// Wakes the phone and leaves its lock screen (it has no passcode): the home button, as
    /// XCTest presses it on an iPhone that has none. Twice: the first press may only light
    /// the screen.
    static func wake() {
        XCUIDevice.shared.press(.home)
        Thread.sleep(forTimeInterval: 0.6)
        XCUIDevice.shared.press(.home)
        Thread.sleep(forTimeInterval: 0.6)
    }

    /// Locks the phone, as its side button does: the screen goes dark, and what comes then
    /// comes to the lock screen. (XCTest's own way, not offered to tests in so many words:
    /// XCUIDevice's `pressLockButton`.)
    static func lock() {
        let press = NSSelectorFromString("pressLockButton")
        guard XCUIDevice.shared.responds(to: press) else {
            XCTFail("this XCTest has no way to press the side button (pressLockButton)")
            return
        }
        XCUIDevice.shared.perform(press)
        Thread.sleep(forTimeInterval: 1)
    }

    /// Answers iOS's question whether the app (or this runner) may reach devices on the
    /// local network, where it stands on the screen: "Allow". Says whether it did.
    @discardableResult
    static func allowLocalNetwork() -> Bool {
        let allow = springboard.buttons["Allow"]
        guard allow.exists else { return false }
        let asked = springboard.descendants(matching: .any)
            .matching(NSPredicate(format: "label CONTAINS[c] 'local network'")).firstMatch
        guard asked.exists else { return false }
        allow.tap()
        _ = allow.waitForNonExistence(timeout: 5)
        return true
    }

    /// Waits until this runner reaches the lab server at `url`, answering iOS's question on
    /// the way; fails, saying so, where it does not within a minute: the phone is then not
    /// on the network the lab is opened to.
    ///
    /// The runner is out of sight while the tests run (the home screen, or the app under
    /// test, is in front), and iOS does not ask an app out of sight: it refuses it the local
    /// network outright ("Local network prohibited", the first run on the phone,
    /// 2026-12-03). The runner is then brought to the front to be asked, and answered (iOS
    /// lets it in some seconds later); where iOS does not ask, it is let in where iOS keeps
    /// that answer, Settings → Privacy & Security → Local Network (where a runner never
    /// asked is not listed: so not first).
    static func reach(_ url: String) async {
        var last = "nothing tried"
        var tried: [String] = []
        var until = Date().addingTimeInterval(60)
        while Date() < until {
            var request = URLRequest(url: URL(string: url + "/_matrix/client/versions")!)
            request.timeoutInterval = 5
            do {
                let (_, response) = try await URLSession.shared.data(for: request)
                if (response as? HTTPURLResponse)?.statusCode == 200 {
                    if !tried.isEmpty { keep("local-network", tried.joined(separator: "\n")) }
                    return
                }
                last = "status \((response as? HTTPURLResponse)?.statusCode ?? 0)"
            } catch {
                last = "\(error)"
                if last.contains("Local network prohibited"), tried.count < 2 {
                    let front = tried.isEmpty
                    tried.append(front ? "to the front: " + toTheFront() : "settings: " + letIn(runner))
                    if front, tried.last?.hasSuffix("allowed") == true { tried.append("(allowed in front)") }
                    until = max(until, Date().addingTimeInterval(45))
                }
            }
            allowLocalNetwork()
            try? await Task.sleep(for: .seconds(1))
        }
        keep("local-network", (tried + ["last: \(last)"]).joined(separator: "\n"))
        XCTFail("the phone does not reach the lab at \(url) (is it on the test network?): \(tried.joined(separator: "; ")); \(last)")
    }

    /// The name iOS shows this runner by (SmaltinoUITests-Runner).
    static var runner: String {
        Bundle.main.object(forInfoDictionaryKey: "CFBundleDisplayName") as? String
            ?? Bundle.main.object(forInfoDictionaryKey: "CFBundleName") as? String ?? "SmaltinoUITests-Runner"
    }

    private static let settings = XCUIApplication(bundleIdentifier: "com.apple.Preferences")

    /// The Settings opened anew, at the page that the rows `path` lead to.
    static func settingsPage(_ path: [String]) {
        settings.terminate()
        settings.launch()
        for label in path {
            let found = settingsRow(label)
            for _ in 0..<8 where !(found.exists && found.isHittable) { settings.swipeUp() }
            guard found.exists else { return }
            // Still gliding after a swipe, the list takes a touch as one that stops it (the
            // passcode's page was never opened so, 2026-12-03).
            Thread.sleep(forTimeInterval: 1.5)
            found.tap()
            Thread.sleep(forTimeInterval: 1)
        }
    }

    /// The row of the Settings that says `label`.
    static func settingsRow(_ label: String) -> XCUIElement {
        settings.descendants(matching: .any).matching(NSPredicate(format: "label == %@", label)).firstMatch
    }

    /// Lets `name` reach the local network where iOS keeps that answer: Settings → Privacy &
    /// Security → Local Network, its switch on. Says what it found there.
    static func letIn(_ name: String) -> String {
        settingsPage(["Privacy & Security", "Local Network"])
        defer { settings.terminate() }
        // (inspect only the test runner’s switch)
        let toggle = settings.switches.matching(NSPredicate(format: "label == %@", name)).firstMatch
        guard toggle.exists else { return "\(name) not listed" }
        if (toggle.value as? String) == "1" { return "\(name) was let in already" }
        // The switch inside the row, where iOS has one; the row's right end otherwise (its
        // middle is the name, which does nothing).
        let inner = toggle.switches.firstMatch
        if inner.exists { inner.tap() } else { toggle.coordinate(withNormalizedOffset: CGVector(dx: 0.92, dy: 0.5)).tap() }
        Thread.sleep(forTimeInterval: 1)
        return "\(name) switched on: \((toggle.value as? String) ?? "?")"
    }

    /// Brings this runner to the front, so that iOS asks it, and answers.
    private static func toTheFront() -> String {
        guard let id = Bundle.main.bundleIdentifier else { return "no bundle identifier" }
        XCUIApplication(bundleIdentifier: id).activate()
        Thread.sleep(forTimeInterval: 2)
        return allowLocalNetwork() ? "asked, allowed" : "not asked"
    }

    /// Keeps `text` with the results of the running test.
    static func keep(_ name: String, _ text: String) {
        XCTContext.runActivity(named: name) { activity in
            let attachment = XCTAttachment(string: text)
            attachment.name = name
            attachment.lifetime = .keepAlways
            activity.add(attachment)
        }
    }

    /// After "Sign in" was touched: waits until the app shows the rooms. iOS asks the first
    /// time whether the app may reach the local network, and the sign-in that asked it fails
    /// meanwhile: "Allow", and signed in once more.
    static func signedIn(_ app: XCUIApplication, timeout: TimeInterval = 90) -> Bool {
        let rooms = app.navigationBars.firstMatch
        let signIn = app.buttons["sign-in"]
        var allowed: Date?
        let until = Date().addingTimeInterval(timeout)
        while Date() < until {
            if rooms.exists { return true }
            if allowLocalNetwork() { allowed = Date() }
            if let at = allowed, Date().timeIntervalSince(at) > 5, signIn.exists, signIn.isHittable, signIn.isEnabled {
                signIn.tap()
                allowed = nil
            }
            Thread.sleep(forTimeInterval: 0.5)
        }
        return rooms.exists
    }

    /// Whether some other app (the one under test, out of sight) is playing sound now, as
    /// iOS tells this runner: the app's own ringtone counts, a notification's sound may not.
    static var soundElsewhere: Bool { AVAudioSession.sharedInstance().isOtherAudioPlaying }
}
