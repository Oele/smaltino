import XCTest

/// A push the app would say nothing of is shown as nothing at all (ios/Shared/
/// NotificationFilter.swift): the extension for notifications hands iOS an empty notification,
/// which Apple's leave to filter ("Notification (NSE) Filtering") lets it do, where it used to
/// let the push go on as a bare "New message". As Android, which shows nothing then.
///
/// What the extension's choice makes of each case (a build for testing says it, with
/// `--tell-notifications`): without Apple, on both lab servers. And through Apple, as
/// PushTests' tests with Apple in it (SMALTINO_IOS_APPLE, the lab asaroton; skipped
/// otherwise), in a simulator and on a test device (Phone.cleared): under parental control,
/// what it does not allow (a message, an invitation, a ring) shows nothing, while a message
/// from the person it allows shows who wrote and what. What the extension showed as nothing it
/// notes, in a build for testing, where the app shows it (`notifications-held-back`), and what
/// iOS shows for the app is read as the app has it from iOS (`notifications-told`): on a
/// device nothing of other apps is looked at (docs/IOS-DEVICE.md).
final class NotificationFilterTests: RoomTest {
    private let springboard = XCUIApplication(bundleIdentifier: "com.apple.springboard")

    /// The cases the extension knows, each with what it shows with Apple's leave and
    /// without: nothing at all only where what the app knows says the user is not to be told,
    /// never where something could not be looked at or failed.
    func testWhatTheExtensionShowsAsNothingAndWhatAsItCame() async throws {
        let lab = try Lab()
        let me = "ada\(Lab.run)"
        try await lab.register(me, "ada-secret-1")
        app.launchArguments += ["--tell-notifications"]
        signIn(lab, me, "ada-secret-1")
        let checked = element("notification-filter-checked")
        XCTAssertTrue(checked.waitForExistence(timeout: 30), "the extension's choice, as a build for testing says it")
        let expected = [
            // A build for the simulator claims the leave (SMALTINO_IOS_NSE_FILTERING, 1 unless
            // said otherwise).
            "claimed=true",
            "keychain-closed=shown/shown", "no-shared-folder=shown/shown",
            "stranger-unsure=shown/shown", "stranger-sure=nothing/shown",
            "none-asked=shown/shown", "one-nothing=nothing/shown", "one-unknown=shown/shown",
            "one-not-asked=shown/shown", "two-nothing=nothing/shown",
            "nothing-then-unknown=shown/shown", "nothing-then-not-asked=shown/shown",
            "ring-over-elsewhere=nothing/shown",
        ].joined(separator: "; ")
        XCTAssertEqual(checked.label, expected)
    }

    /// Parental control on, allowing Gus: out of sight, a message from Oz in his conversation,
    /// an invitation from him, and a ring of his come as pushes all the same (the homeserver
    /// knows nothing of parental control), and show nothing at all, not even "New message";
    /// a message from Gus shows who wrote and what. Needs Apple.
    func testOutOfSightWhatParentalControlBarsShowsNothingAtAll() async throws {
        guard let real = ProcessInfo.processInfo.environment["SMALTINO_APPLE"], !real.isEmpty else {
            throw XCTSkip("with Apple in it only when asked for: SMALTINO_IOS_APPLE")
        }
        try XCTSkipUnless(Build.notificationFiltering, "a build without the leave to show nothing (SMALTINO_IOS_NSE_FILTERING=0)")
        let lab = try Lab()
        let run = Lab.run
        let me = "kim\(run)"
        let kim = try await lab.register(me, "kim-secret-1", signedIn: true)
        let gus = try await lab.register("gus\(run)", "gus-secret-1", signedIn: true)
        let oz = try await lab.register("oz\(run)", "oz-secret-1", signedIn: true)
        let allowed = try await gus.createConversationForCalls(with: kim.userId, encrypted: false)
        let barred = try await oz.createConversationForCalls(with: kim.userId, encrypted: false)
        try await kim.join(allowed)
        try await kim.join(barred)
        try await gus.send("hello from gus", to: allowed)
        try await oz.send("hello from oz", to: barred)
        // Marked as conversations of two in Kim's account, as the app marks them: that is how
        // parental control knows them as a person's.
        _ = try await kim.lab.call("PUT", "/_matrix/client/v3/user/\(kim.userId)/account_data/m.direct",
                                   [gus.userId: [allowed], oz.userId: [barred]], token: kim.token)

        app.launchArguments += ["--push-gateway", real, "--tell-notifications", "--no-microphone"]
        signIn(lab, me, "kim-secret-1")
        try await turnNotificationsOn(kim)
        let ozRow = app.buttons["room oz\(run)"]
        XCTAssertTrue(app.buttons["room gus\(run)"].waitForExistence(timeout: 60), "the conversation with gus")
        XCTAssertTrue(ozRow.waitForExistence(timeout: 60), "the conversation with oz")
        allowOnly(gus, code: "86420")
        XCTAssertTrue(ozRow.waitForNonExistence(timeout: 30), "oz's conversation, no longer listed")
        let told = element("notifications-told")
        let heldBack = element("notifications-held-back")
        XCTAssertTrue(heldBack.waitForExistence(timeout: 10), "what the extension showed as nothing, as the app has it")
        let before = heldBack.label
        // What iOS has for the app already (on a device, notifications of earlier runs may
        // stand, from the same app): only what comes now counts.
        XCTAssertTrue(told.waitForExistence(timeout: 10), "the app's record of its notifications")
        let shownBefore = entries(told.label)

        // Out of sight: Oz writes, invites Kim to a room of his, and rings; then Gus writes.
        try await outOfSight()
        let barredMessage = try await oz.send("barred words \(run)", to: barred)
        let den = try await oz.createRoom(named: "Den \(run)", invite: [kim.userId])
        try await oz.joinCall(in: barred)
        let ring = try await oz.ring(in: barred, for: 25)
        try await Task.sleep(for: .seconds(4))
        try await gus.send("allowed words \(run)", to: allowed)
        let banner = Phone.notifications(springboard)
            .matching(NSPredicate(format: "label CONTAINS[c] %@", "allowed words \(run)")).firstMatch
        XCTAssertTrue(banner.waitForExistence(timeout: 90), "gus's message, through Apple")
        XCTAssertTrue((banner.label).contains("gus\(run)"), "who wrote, on gus's message")
        // Nothing of Oz on the screen meanwhile, nor a bare "New message".
        for words in ["barred words", "oz\(run)", "Den \(run)", "New message"] {
            XCTAssertFalse(Phone.notifications(springboard)
                .matching(NSPredicate(format: "label CONTAINS[c] %@", words)).firstMatch.exists,
                "a notification that says \"\(words)\"")
        }

        // Back: the extension showed Oz's message, his invitation and his ring as nothing, and
        // iOS has nothing of them; Gus's message it has, with who wrote and what.
        app.activate()
        var held: [String] = []
        try await eventually("oz's message, invitation and ring, shown as nothing", seconds: 60) {
            held = heldBack.label == before ? [] : heldBack.label.components(separatedBy: " ¶ ")
            return held.contains("\(barredMessage) nothing to announce")
                && held.contains("\(ring) nothing to announce")
                && held.contains { $0.hasSuffix(" nothing to announce") && !$0.hasPrefix(barredMessage) && !$0.hasPrefix(ring)
                    && !before.contains($0) }
        }
        _ = den
        try await eventually("gus's message, as iOS has it", seconds: 30) {
            told.label.contains("allowed words \(run)") && told.label.contains("gus\(run)")
        }
        let shown = entries(told.label, besides: shownBefore)
        if Phone.here {
            Phone.keep("notification-filter", (["held back:"] + held + ["shown since:"] + shown).joined(separator: "\n"))
        }
        for words in ["barred words", "oz\(run)", "Den \(run)", "New message", "seen on its way"] {
            XCTAssertFalse(shown.contains { $0.contains(words) }, "iOS has a notification that says \"\(words)\": \(shown)")
        }
        shot("parental-barred-shows-nothing")
        // Its time over, Oz's ring is not said to have been missed either.
        try await Task.sleep(for: .seconds(25))
        XCTAssertFalse(told.label.contains("oz\(run)"), "a missed call of oz's")
        try await oz.leaveCall(in: barred)
    }

    // MARK: helpers

    /// The notifications in `label` (`notifications-told`: newest first), but for one of each
    /// in `besides` (what stood before).
    private func entries(_ label: String, besides: [String] = []) -> [String] {
        var all = label == "none" ? [] : label.components(separatedBy: " ¶ ")
        for old in besides {
            if let at = all.lastIndex(of: old) { all.remove(at: at) }
        }
        return all
    }

    /// Turns notifications on from the notice above the rooms, answers iOS's question, and
    /// waits until the homeserver has a token from Apple for this device.
    private func turnNotificationsOn(_ someone: Someone) async throws {
        let turnOn = app.buttons["notice Turn on"]
        XCTAssertTrue(turnOn.waitForExistence(timeout: 60), "the notice that offers notifications")
        for _ in 0..<3 where turnOn.exists {
            notNowToSavingThePassword(seconds: 0)
            turnOn.tap()
            if turnOn.waitForNonExistence(timeout: 5) { break }
        }
        let allow = springboard.buttons["Allow"]
        let until = Date().addingTimeInterval(60)
        while Date() < until {
            if allow.exists { allow.tap() }
            let keys = try await someone.pushers().compactMap { $0["pushkey"] as? String }
            if keys.contains(where: { $0.count >= 64 && $0.allSatisfy(\.isHexDigit) }) { return }
            notNowToSavingThePassword(seconds: 0)
            try await Task.sleep(for: .milliseconds(500))
        }
        XCTFail("no token from Apple for this device at the homeserver")
    }

    /// Sets parental control up with `code`, allows the person `allowed` and nothing else,
    /// switches it on, and is back at the rooms. As CallOutOfSightTests.
    private func allowOnly(_ allowed: Someone, code: String) {
        openSettings()
        let setup = element("parental-setup")
        reach(setup, "parental control, in the settings")
        clearOfTheFoot(setup)
        setup.tap()
        for field in ["parental-new-code", "parental-new-code-again"] {
            let typed = app.secureTextFields[field]
            XCTAssertTrue(typed.waitForExistence(timeout: 30), "the field \(field)")
            enterWithKeyboard(code, in: typed)
            app.buttons[field == "parental-new-code" ? "parental-next" : "parental-set-code"].tap()
        }
        XCTAssertTrue(app.buttons["parental-done"].waitForExistence(timeout: 30), "the code set")
        app.buttons["parental-done"].tap()
        let choose = element("parental-choose")
        reach(choose, "what is allowed")
        clearOfTheFoot(choose)
        choose.tap()
        let person = element("allow \(allowed.userId)")
        XCTAssertTrue(person.waitForExistence(timeout: 30), "\(allowed.userId), among the people")
        reach(person, "\(allowed.userId), within reach")
        person.tap()
        chosen(person, "\(allowed.userId) ticked")
        app.buttons["parental-save"].tap()
        XCTAssertTrue(person.waitForNonExistence(timeout: 15), "the sheet closed")
        let switched = toggle("parental")
        clearOfTheFoot(switched)
        let before = switched.value as? String ?? ""
        switched.coordinate(withNormalizedOffset: CGVector(dx: 0.92, dy: 0.5)).tap()
        let turned = XCTNSPredicateExpectation(predicate: NSPredicate(format: "value != %@", before), object: switched)
        XCTAssertEqual(XCTWaiter().wait(for: [turned], timeout: 15), .completed, "parental control, switched on")
        closeAccount()
    }

    /// Sends the app out of sight and gives it a moment there.
    private func outOfSight() async throws {
        XCUIDevice.shared.press(.home)
        let away = app.wait(for: .runningBackground, timeout: 30) || app.state == .runningBackgroundSuspended
        XCTAssertTrue(away, "the app, out of sight")
        try await Task.sleep(for: .seconds(3))
    }
}
