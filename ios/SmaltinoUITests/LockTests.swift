import notify
import XCTest

/// The lock over the whole app: a code of its own, asked before anything of the app shows,
/// when it is opened and when it comes back after long enough away (a minute; for these
/// tests a few seconds, `--lock-away`). As Android's AppLockTest, which locks by a call into
/// the app; here the app is really left and come back to.
final class LockTests: AppTest {
    /// How long the app may be away in these tests before it locks, in seconds.
    private let away = 6
    /// How long the first wait after too many wrong codes is in these tests, in seconds
    /// (half a minute otherwise): long enough to start the app again on a busy machine.
    private let firstWait = 300

    /// What the app is started with again, in a test, keeping what is kept.
    private var startedAgainWith: [String] { ["--mute", "--lock-away", "\(away)", "--lock-wait", "\(firstWait)"] }

    override func setUp() async throws {
        try await super.setUp()
        app.launchArguments += ["--lock-away", "\(away)", "--lock-wait", "\(firstWait)"]
        // No face for the next test to be known by. (Not in a `tearDown` of this class's
        // own: a test that fails by an assertion has XCTest wait for that on the main
        // thread, which the assertion still holds, for ever.)
        addTeardownBlock { Face.enrol(false) }
    }

    /// The field for a code that the tests know as `id`, with `code` typed into it.
    private func enter(_ code: String, in id: String) {
        let field = app.secureTextFields[id]
        XCTAssertTrue(field.waitForExistence(timeout: 30), "the field \(id)")
        enterWithKeyboard(code, in: field)
    }

    /// The lock's switch in the settings, brought within reach, clear of the foot of the
    /// screen (where a touch on it was lost).
    private func lockSwitch() -> XCUIElement {
        let lock = toggle("app-lock")
        clearOfTheFoot(lock)
        return lock
    }

    /// Touches a switch that asks something before it turns.
    private func turn(_ toggle: XCUIElement) {
        toggle.coordinate(withNormalizedOffset: CGVector(dx: 0.92, dy: 0.5)).tap()
    }

    /// Waits until the switch is on, or off.
    private func turned(_ toggle: XCUIElement, on: Bool, _ what: String) {
        let expected = XCTNSPredicateExpectation(predicate: NSPredicate(format: "value == %@", on ? "1" : "0"), object: toggle)
        XCTAssertEqual(XCTWaiter().wait(for: [expected], timeout: 15), .completed, what)
    }

    /// Switches the lock on in the settings, with `code`; the settings are open after it.
    private func switchLockOn(with code: String) {
        openSettings("security")
        let lock = lockSwitch()
        XCTAssertFalse(isOn(lock), "no lock to begin with")
        XCTAssertTrue(showing("Off: whoever has this device unlocked can read your conversations.").exists, "what that means")
        turn(lock)
        enter(code, in: "lock-new-code")
        app.buttons["lock-next"].tap()
        enter(code, in: "lock-new-code-again")
        app.buttons["lock-next"].tap()
        turned(lock, on: true, "the lock on")
    }

    /// Leaves the app for `seconds`, and comes back to it.
    private func leave(for seconds: Int) {
        XCUIDevice.shared.press(.home)
        Thread.sleep(forTimeInterval: TimeInterval(seconds))
        app.activate()
    }

    /// The lock's screen.
    private var locked: XCUIElement { element("app-locked") }

    func testACodeLocksTheAppAndOpensIt() async throws {
        let lab = try Lab()
        let name = "lou\(Lab.run)"
        try await lab.register(name, "lou-secret-1")
        signIn(lab, name, "lou-secret-1")
        openSettings("security")
        let lock = lockSwitch()
        XCTAssertFalse(isOn(lock), "no lock to begin with")
        turn(lock)
        // The code twice; two that differ lead back to the first.
        enter("1234", in: "lock-new-code")
        XCTAssertTrue(showing("4 digits that only you know").exists, "what the code is for")
        app.buttons["lock-next"].tap()
        enter("1243", in: "lock-new-code-again")
        shot("app-lock-code")
        app.buttons["lock-next"].tap()
        XCTAssertTrue(showing("The two were not the same: choose it again.").waitForExistence(timeout: 10), "told they differed")
        enter("1234", in: "lock-new-code")
        app.buttons["lock-next"].tap()
        enter("1234", in: "lock-new-code-again")
        app.buttons["lock-next"].tap()
        turned(lock, on: true, "the lock on")
        XCTAssertTrue(showing("On: Smaltino asks for its code when it is opened").waitForExistence(timeout: 10), "what the lock does")
        shot("app-lock-setting")
        closeAccount()
        XCTAssertFalse(locked.exists, "open, right after the code was chosen")

        // A moment away is not leaving it.
        leave(for: 1)
        XCTAssertTrue(app.buttons["account"].waitForExistence(timeout: 30), "the rooms, after a moment away")
        XCTAssertFalse(locked.exists, "not locked after a moment away")

        // Away long enough: locked, and nothing of the app shows.
        leave(for: away + 4)
        XCTAssertTrue(locked.waitForExistence(timeout: 30), "the lock's screen")
        XCTAssertTrue(showing("Smaltino is locked").exists)
        XCTAssertFalse(app.buttons["account"].exists, "the app hidden")
        XCTAssertFalse(app.buttons["search-open"].exists, "the app hidden")
        shot("app-locked")
        enter("9999", in: "lock-code")
        XCTAssertTrue(showing("That is not the code. 4 more tries before a wait.").waitForExistence(timeout: 10), "a wrong code refused")
        XCTAssertTrue(locked.exists, "still locked")
        enter("1234", in: "lock-code")
        XCTAssertTrue(locked.waitForNonExistence(timeout: 15), "open again")
        XCTAssertTrue(app.buttons["account"].waitForExistence(timeout: 15), "the rooms again")

        // Asked when the app is opened: a new start of it.
        app.terminate()
        app.launchArguments = startedAgainWith
        app.launch()
        XCTAssertTrue(locked.waitForExistence(timeout: 60), "the lock's screen, at a new start")
        XCTAssertFalse(app.buttons["account"].exists, "the app hidden at a new start")
        enter("1234", in: "lock-code")
        XCTAssertTrue(locked.waitForNonExistence(timeout: 15), "open")

        // Taken away again, after the code.
        openSettings("security")
        let again = lockSwitch()
        XCTAssertTrue(isOn(again), "the lock, still on")
        turn(again)
        enter("4321", in: "lock-remove-code")
        // (Its answer at the sheet's bar's end, plain: the lock can be set again, no danger.)
        inTheBar(app.buttons["lock-remove"], wayOut: app.buttons["cancel"], "taking the lock away")
        notRed(app.buttons["lock-remove"], "taking the lock away")
        shot("app-lock-remove")
        app.buttons["lock-remove"].tap()
        XCTAssertTrue(showing("That is not the code.").waitForExistence(timeout: 10), "a wrong code refused")
        XCTAssertTrue(isOn(again), "the lock, not taken away by a wrong code")
        enter("1234", in: "lock-remove-code")
        app.buttons["lock-remove"].tap()
        turned(again, on: false, "the lock off")
        closeAccount()
        // And gone it is: the app comes back without it, and starts without it.
        leave(for: away + 4)
        XCTAssertTrue(app.buttons["account"].waitForExistence(timeout: 30), "the rooms")
        XCTAssertFalse(locked.exists, "no lock after it was taken away")
        app.terminate()
        app.launch()
        XCTAssertTrue(app.buttons["account"].waitForExistence(timeout: 60), "the rooms, at a new start")
        XCTAssertFalse(locked.exists, "no lock at a new start")
    }

    /// Five wrong codes, and the next has to wait, the right one too. Who forgot the code
    /// gets out by signing out: the account is gone from the device (and the device from
    /// the account), and the lock with it.
    func testWrongCodesWaitAndAForgottenCodeIsGotOutOfBySigningOut() async throws {
        let lab = try Lab()
        let name = "mo\(Lab.run)"
        try await lab.register(name, "mo-secret-1")
        signIn(lab, name, "mo-secret-1")
        switchLockOn(with: "2468")
        let beside = try await lab.login(name, "mo-secret-1")
        let before = try await devices(of: beside)
        XCTAssertEqual(before.count, 2, "the app's device and the one that looks: \(before)")

        app.terminate()
        app.launchArguments = startedAgainWith
        app.launch()
        XCTAssertTrue(locked.waitForExistence(timeout: 60), "the lock's screen")
        for left in [4, 3, 2, 1] {
            enter("1111", in: "lock-code")
            XCTAssertTrue(showing("That is not the code. \(left) more tries before a wait.").waitForExistence(timeout: 10),
                          "a wrong code refused, \(left) left")
        }
        enter("1111", in: "lock-code")
        XCTAssertTrue(showing("Too many wrong codes: try again in \(firstWait) seconds.").waitForExistence(timeout: 10), "the fifth has the next one wait")
        shot("app-lock-wait")
        // The right one waits too.
        enter("2468", in: "lock-code")
        XCTAssertTrue(showing("Too many wrong codes: try again in").waitForExistence(timeout: 10), "the right code, too soon")
        XCTAssertTrue(locked.exists, "still locked")
        // And a new start does not end the wait.
        app.terminate()
        app.launch()
        XCTAssertTrue(locked.waitForExistence(timeout: 60), "the lock's screen, at a new start")
        enter("2468", in: "lock-code")
        XCTAssertTrue(showing("Too many wrong codes: try again in").waitForExistence(timeout: 10), "the wait outlasts a new start")

        // Forgotten: out by signing out, asked first.
        app.buttons["lock-forgotten"].tap()
        XCTAssertTrue(showing("Sign out of every account here?").waitForExistence(timeout: 10), "asked first")
        XCTAssertTrue(showing("Without the code Smaltino cannot be opened.").exists, "what it means")
        shot("app-lock-forgotten")
        // (iOS has two buttons of that name in its question, one in the other.)
        app.alerts.buttons["lock-sign-out"].firstMatch.tap()
        XCTAssertTrue(app.textFields["server"].waitForExistence(timeout: 60), "the sign-in form")
        XCTAssertFalse(locked.exists, "the lock gone with the account")
        try await eventually("the app's device signed out at the server", seconds: 30) {
            try await self.devices(of: beside).count == 1
        }
        // Gone for good: a new start has neither account nor lock.
        app.terminate()
        app.launch()
        XCTAssertTrue(app.textFields["server"].waitForExistence(timeout: 60), "the sign-in form, at a new start")
        XCTAssertFalse(locked.exists, "no lock at a new start")
    }

    /// The face opens the lock too, where that is chosen: the simulator is given a face to
    /// know, and shown it (`Face`). A face it does not know opens nothing, and the code
    /// still does.
    func testTheFaceOpensTheLock() async throws {
        let lab = try Lab()
        let name = "nel\(Lab.run)"
        try await lab.register(name, "nel-secret-1")
        signIn(lab, name, "nel-secret-1")
        // Without a face that the device knows there is nothing to choose.
        Face.enrol(false)
        switchLockOn(with: "1357")
        XCTAssertFalse(app.switches["app-lock-biometry"].exists, "no face to open it with")
        closeAccount()
        Face.enrol(true)
        openSettings("security")
        let face = toggle("app-lock-biometry")
        XCTAssertTrue(face.label.contains("Open it with Face ID too") || face.label.contains("Open it with Touch ID too"),
                      "what the device knows its owner by: \(face.label)")
        XCTAssertFalse(isOn(face), "off until chosen")
        clearOfTheFoot(face)
        turn(face)
        turned(face, on: true, "the face chosen")
        shot("app-lock-face")
        closeAccount()

        // Away long enough: locked, and the face asked for at once.
        leave(for: away + 4)
        XCTAssertTrue(locked.waitForExistence(timeout: 30), "the lock's screen")
        allowFace()
        shot("app-lock-face-asked")
        // A face that is not the owner's opens nothing.
        Face.show(matching: false)
        Thread.sleep(forTimeInterval: 3)
        XCTAssertTrue(locked.exists, "still locked after another face")
        putAwayFaceQuestion()
        // The owner's does, asked for with the button.
        let use = app.buttons["lock-biometry"]
        XCTAssertTrue(use.waitForExistence(timeout: 15), "the way to ask for the face again")
        use.tap()
        Thread.sleep(forTimeInterval: 2)
        Face.show(matching: true)
        XCTAssertTrue(locked.waitForNonExistence(timeout: 20), "opened by the face")
        XCTAssertTrue(app.buttons["account"].waitForExistence(timeout: 15), "the rooms again")

        // And the code still opens it.
        leave(for: away + 4)
        XCTAssertTrue(locked.waitForExistence(timeout: 30), "the lock's screen again")
        Thread.sleep(forTimeInterval: 2)
        Face.show(matching: false)
        Thread.sleep(forTimeInterval: 2)
        putAwayFaceQuestion()
        enter("1357", in: "lock-code")
        XCTAssertTrue(locked.waitForNonExistence(timeout: 15), "opened by the code")

        // The lock taken away, with the face's row beside it: both go.
        openSettings("security")
        let lock = lockSwitch()
        turn(lock)
        enter("1357", in: "lock-remove-code")
        app.buttons["lock-remove"].tap()
        turned(lock, on: false, "the lock off")
        XCTAssertTrue(app.switches["app-lock-biometry"].waitForNonExistence(timeout: 10), "no face without a lock")
        XCTAssertTrue(app.switches["app-lock"].exists, "the settings, still open")
    }

    /// The face opens the lock only while the device knows the faces it knew when the face
    /// was chosen: one added since (by whoever had the device's own code) opens nothing, and
    /// is not even asked for. The code still opens it, and the face is to be chosen again.
    /// (The simulator tells the same of its faces however they change: the app is told that
    /// one was added, `--faces-added-since`, at a new start, which finds it locked.)
    func testAFaceAddedSinceDoesNotOpenTheLock() async throws {
        let lab = try Lab()
        let name = "ora\(Lab.run)"
        try await lab.register(name, "ora-secret-1")
        signIn(lab, name, "ora-secret-1")
        Face.enrol(true)
        switchLockOn(with: "2580")
        let face = toggle("app-lock-biometry")
        clearOfTheFoot(face)
        turn(face)
        turned(face, on: true, "the face chosen")
        closeAccount()

        // A face added to the device since; the app started again.
        app.terminate()
        app.launchArguments = ["--mute", "--faces-added-since"]
        app.launch()
        XCTAssertTrue(locked.waitForExistence(timeout: 30), "the lock's screen")
        allowFace()
        Thread.sleep(forTimeInterval: 2)
        Face.show(matching: true)
        Thread.sleep(forTimeInterval: 3)
        putAwayFaceQuestion(seconds: 2)
        shot("app-lock-new-face")
        XCTAssertTrue(locked.exists, "still locked: the device's faces changed since the face was chosen")
        XCTAssertFalse(app.buttons["lock-biometry"].exists, "no way to ask for the face")
        enter("2580", in: "lock-code")
        XCTAssertTrue(locked.waitForNonExistence(timeout: 15), "opened by the code")
        openSettings("security")
        let again = toggle("app-lock-biometry")
        clearOfTheFoot(again)
        XCTAssertFalse(isOn(again), "the face, to be chosen again")
    }

    /// Started before the device was unlocked once after it started, the app cannot read
    /// whether it has a lock: iOS keeps the keychain closed until then, and may start the app
    /// before that, to have it ready. It is covered meanwhile, as if it had one.
    /// `--lock-keychain-closed` plays that, until the test opens it, as KeptTests does for
    /// the accounts. Without a lock the cover goes once the keychain opens: where iOS says
    /// so, and where it said nothing and the app becomes active again without having been
    /// away (as the first time an app started that way is opened, iOS need not say that it
    /// comes to the front). Before, the cover stood there until any code was typed. With a
    /// lock, it stays until the code.
    func testTheLockWaitsForTheKeychainToOpen() async throws {
        let lab = try Lab()
        let name = "ivo\(Lab.run)"
        try await lab.register(name, "ivo-secret-1")
        signIn(lab, name, "ivo-secret-1")
        let rooms = app.buttons["account"]
        for (opening, how) in [(keychainOpens, "iOS says the keychain is open"),
                               (keychainOpensQuietly, "the app becomes active again")] {
            startedWithTheLockClosed()
            XCTAssertTrue(locked.waitForExistence(timeout: 60), "covered while it cannot be read whether there is a lock (\(how))")
            XCTAssertFalse(rooms.exists, "nothing of the app (\(how))")
            shot(opening == keychainOpens ? "app-lock-keychain-closed" : "app-lock-keychain-closed-quietly")
            post(opening)
            if opening == keychainOpensQuietly {
                XCTAssertFalse(locked.waitForNonExistence(timeout: 5), "still covered: nothing told the app yet")
                activeAgain()
            }
            XCTAssertTrue(locked.waitForNonExistence(timeout: 30), "no cover once the keychain opens: there is no lock (\(how))")
            XCTAssertTrue(rooms.waitForExistence(timeout: 30), "the rooms (\(how))")
        }

        // With a lock: covered until the code, also once the keychain opens.
        switchLockOn(with: "1470")
        startedWithTheLockClosed()
        XCTAssertTrue(locked.waitForExistence(timeout: 60), "covered while the lock cannot be read")
        post(keychainOpens)
        XCTAssertFalse(locked.waitForNonExistence(timeout: 8), "still locked once the keychain opens: there is a lock")
        activeAgain()
        XCTAssertTrue(locked.exists, "still locked once the app is active again")
        enter("1470", in: "lock-code")
        XCTAssertTrue(locked.waitForNonExistence(timeout: 15), "open after the code")
        XCTAssertTrue(rooms.waitForExistence(timeout: 30), "the rooms")
    }

    /// How the tests open the keychain (`KeychainOpening` in the app): as iOS does, saying
    /// so; or quietly, as for an app that slept through that.
    private let keychainOpens = "net.oele.smaltino.tests.keychain-opens"
    private let keychainOpensQuietly = "net.oele.smaltino.tests.keychain-opens-quietly"

    /// The app started again with the lock's item in the keychain closed, as before the
    /// device was unlocked once after it started.
    private func startedWithTheLockClosed() {
        app.terminate()
        app.launchArguments = startedAgainWith + ["--lock-keychain-closed"]
        app.launch()
    }

    /// Says `name` to every process on the device (a notification of the system's).
    private func post(_ name: String) {
        CFNotificationCenterPostNotification(CFNotificationCenterGetDarwinNotifyCenter(),
                                             CFNotificationName(name as CFString), nil, nil, true)
    }

    /// Has the app no longer be active and then active again, without leaving it: the
    /// notifications pulled down over it and pushed up again. (Not by leaving and coming
    /// back, which iOS tells the app as coming to the front.)
    private func activeAgain() {
        let springboard = XCUIApplication(bundleIdentifier: "com.apple.springboard")
        springboard.coordinate(withNormalizedOffset: CGVector(dx: 0.25, dy: 0.005))
            .press(forDuration: 0.1, thenDragTo: springboard.coordinate(withNormalizedOffset: CGVector(dx: 0.25, dy: 0.7)))
        Thread.sleep(forTimeInterval: 2)
        springboard.coordinate(withNormalizedOffset: CGVector(dx: 0.5, dy: 0.995))
            .press(forDuration: 0.1, thenDragTo: springboard.coordinate(withNormalizedOffset: CGVector(dx: 0.5, dy: 0.3)))
        Thread.sleep(forTimeInterval: 1)
        // (Where they were not pulled down, the push sent the app away: that is not this.)
        XCTAssertEqual(app.state, .runningForeground, "the app, still in front")
    }

    /// The account's devices, as the server lists them.
    private func devices(of someone: Someone) async throws -> [String] {
        let answer = try await someone.lab.call("GET", "/_matrix/client/v3/devices", token: someone.token)
        return (answer["devices"] as? [[String: Any]] ?? []).compactMap { $0["device_id"] as? String }
    }
}

/// The face (or the finger) the simulator knows its owner by: what the Simulator's menu
/// "Features > Face ID" does, said to the simulated device from inside it. `xcrun simctl`
/// has no command for it.
enum Face {
    /// Whether the device knows a face at all.
    static func enrol(_ on: Bool) {
        var token: Int32 = 0
        notify_register_check("com.apple.BiometricKit.enrollmentChanged", &token)
        notify_set_state(token, on ? 1 : 0)
        notify_post("com.apple.BiometricKit.enrollmentChanged")
        notify_cancel(token)
    }

    /// Shows the device a face: its owner's, or another.
    static func show(matching: Bool) {
        let outcome = matching ? "match" : "nomatch"
        notify_post("com.apple.BiometricKit_Sim.pearl.\(outcome)")
        notify_post("com.apple.BiometricKit_Sim.fingerTouch.\(outcome)")
    }
}

// What the tests of this block (the lock, parental control, the shields) share.
extension AppTest {
    /// Types `text` into `field` once it has the keyboard: touched for it where it does not
    /// have it by itself, again if iOS's offer to keep the password took the touch (it can
    /// come in the first minute after a sign-in). A field that has the keyboard already is
    /// not touched: a touch then brings up iOS's menu for the field.
    func enterWithKeyboard(_ text: String, in field: XCUIElement) {
        func hasKeyboard(within seconds: TimeInterval) -> Bool {
            let has = XCTNSPredicateExpectation(predicate: NSPredicate(format: "hasKeyboardFocus == true"), object: field)
            return XCTWaiter().wait(for: [has], timeout: seconds) == .completed
        }
        if !hasKeyboard(within: 1) {
            for attempt in 0..<3 {
                notNowToSavingThePassword(seconds: attempt == 0 ? 0 : 3)
                field.tap()
                if hasKeyboard(within: 3) { break }
            }
        }
        field.typeText(text)
    }

    /// iOS asks once whether the app may use Face ID: yes.
    func allowFace() {
        let springboard = XCUIApplication(bundleIdentifier: "com.apple.springboard")
        for _ in 0..<10 {
            for place in [springboard, app!] {
                for label in ["Allow", "OK"] where place.alerts.buttons[label].firstMatch.exists {
                    place.alerts.buttons[label].firstMatch.tap()
                    Thread.sleep(forTimeInterval: 1)
                    return
                }
            }
            Thread.sleep(forTimeInterval: 0.5)
        }
    }

    /// What iOS shows after a face it does not know ("Try Face ID Again", "Cancel"), put away.
    func putAwayFaceQuestion(seconds: Int = 5) {
        let springboard = XCUIApplication(bundleIdentifier: "com.apple.springboard")
        for _ in 0...(seconds * 2) {
            // (iOS has two buttons of that name there, one in the other.)
            for place in [springboard, app!] where place.buttons["Cancel"].firstMatch.exists {
                place.buttons["Cancel"].firstMatch.tap()
                Thread.sleep(forTimeInterval: 1)
                return
            }
            Thread.sleep(forTimeInterval: 0.5)
        }
    }

    /// Draws the page up until `element` stands clear of the foot of the screen: a touch
    /// there, on a row that `reach` found within reach at the very bottom, was lost.
    func clearOfTheFoot(_ element: XCUIElement) {
        let window = app.windows.firstMatch
        for _ in 0..<6 where element.frame.maxY > window.frame.maxY * 0.8 {
            let before = element.frame.minY
            window.coordinate(withNormalizedOffset: CGVector(dx: 0.5, dy: 0.6))
                .press(forDuration: 0.05, thenDragTo: window.coordinate(withNormalizedOffset: CGVector(dx: 0.5, dy: 0.45)))
            // (At the end of the page it goes no higher.)
            if abs(element.frame.minY - before) < 1 { return }
        }
    }
}
