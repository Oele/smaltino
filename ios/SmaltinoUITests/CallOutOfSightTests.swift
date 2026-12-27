import XCTest

/// A call while the app is out of sight, and rings under parental control.
///
/// The call goes on out of sight (CallTests), and has a notification there, as on Android
/// (InCall.kt): it says the app is in a call, a touch leads back to the call's own screen,
/// and "Leave the call" and, while the screen is shown, "Stop showing your screen" are done
/// without the app coming to the front (InCallNotification.swift).
///
/// Parental control lets rings and missed calls come only from what it allows, as on
/// Android: in the app (the core's `subscribeRings` and `subscribeMissedCalls` hear nothing
/// else), and through the extension for notifications (the core's `woken` says nothing of
/// a ring from elsewhere).
final class CallOutOfSightTests: RoomTest {
    private let springboard = XCUIApplication(bundleIdentifier: "com.apple.springboard")

    /// Ann in a call with Bob, on the call's own screen: the other side of it is the app's own
    /// call code with a second device's core (as in CallTests), on the lab asaroton, which has
    /// an SFU. Notifications are on (Apple stood in for), as iOS lets the app notify only then.
    private func inACallWithBob(_ extra: [String] = [], group: Bool = false) async throws -> (run: String, atBob: CallSeen, bobs: CallSession) {
        try needsTheSfu()
        let lab = try Lab()
        let run = Lab.run
        let me = "ann\(run)"
        let mine = try await lab.register(me, "ann-secret-1", signedIn: true)
        try await lab.register("bob\(run)", "bob-secret-1")
        let bob = try await Peer.signIn(lab, "bob\(run)", "bob-secret-1")
        let room = "Studio \(run)"
        // Cas stays out of the call. In a group Bob can stay in after Ann leaves,
        // whereas a ringing two-person call can end at both devices.
        let cas = group ? try await lab.register("cas\(run)", "cas-secret-1", signedIn: true) : nil
        let invite = [mine.userId, cas?.userId].compactMap { $0 }
        let roomId = try await bob.client.createRoom(name: room, invite: invite, encrypted: true, space: nil)
        try await cas?.join(roomId)

        app.launchArguments += ["--no-microphone"] + extra
        try await signInWithNotifications(lab, me, "ann-secret-1", mine)
        let start = element("call-start")
        expandSection("Invites")
        let accept = app.buttons["accept \(room)"]
        XCTAssertTrue(accept.waitForExistence(timeout: 60), "the invitation")
        tap(accept, until: start, "the conversation, with the way into a call")
        start.tap()
        let screen = element("call-screen")
        try await eventually("the call's own screen", seconds: 30) { screen.exists }
        let told = element("call-told")
        try await eventually("the SFU reached") { self.value(of: told).contains("connected") }
        let atBob = CallSeen()
        let bobs = CallSession(client: bob.client, roomId: roomId, roomName: room, encrypted: true, standIn: true) { atBob.state = $0 }
        bobs.start()
        try await eventually("bob in the call, at ann", seconds: 60) { told.exists && told.label == "In the call with bob\(run)." }
        try await atBob.eventually("ann in the call, at bob", seconds: 60, in: self) {
            atBob.state?.members.count == 2 && atBob.state?.connected == true
        }
        return (run, atBob, bobs)
    }

    /// Out of sight, the call goes on, and its notification is among the others, quiet (no
    /// banner over what is on screen). Opened, it leads back to the call's own screen (from
    /// the conversation, where Ann had gone), still in the call. Pulled down over the call,
    /// the notifications cover the app, which iOS has leave the screen for them: the call's
    /// notification is among them then too, as Android's is in its shade. Once the call is
    /// over it is gone.
    func testACallOutOfSightHasANotificationThatLeadsBackToIt() async throws {
        let (run, atBob, bobs) = try await inACallWithBob()
        let screen = element("call-screen")
        let told = element("call-told")
        element("call-back").tap()
        try await eventually("the conversation, with the call's bar", seconds: 30) { !screen.exists && self.element("composer").exists }
        let inCall = notification("Smaltino is in a call")
        try await outOfSight()
        XCTAssertFalse(inCall.waitForExistence(timeout: 3), "no banner of the call's notification")
        try await notificationsPulledDown(until: inCall, "the call's notification, out of sight")
        XCTAssertTrue(notification("Touch to go back to it.").exists, "what a touch does, on the notification")
        shot("in-call-notification")

        open("Smaltino is in a call", until: screen)
        try await eventually("the call's own screen, from its notification", seconds: 30) { screen.exists && told.exists }
        XCTAssertEqual(told.label, "In the call with bob\(run).", "still in the call with bob")
        XCTAssertEqual(atBob.state?.members.count, 2, "ann still in the call, at bob")
        shot("in-call-from-its-notification")
        try await notificationsPulledDown(until: inCall, "the call's notification, pulled down over the call")
        pushUp()
        try await eventually("the app on screen again", seconds: 15) { screen.exists && screen.isHittable }

        let out = element("call-leave")
        still(out)
        out.tap()
        try await atBob.eventually("bob alone in the call", in: self) { atBob.state?.members.count == 1 }
        try await outOfSight()
        pullDown()
        XCTAssertFalse(inCall.waitForExistence(timeout: 5), "the call's notification, once the call is over")
        shot("in-call-notification-gone-after-leaving")
        bobs.leave()
        try await atBob.eventually("bob out of the call", in: self) { atBob.state?.over == true }
    }

    /// The notification's actions, chosen out of sight, where the app stays: with Ann's screen
    /// shown (the broadcast played as in ScreenSharingTests), "Stop showing your screen" beside
    /// "Leave the call"; chosen, Bob no longer sees her screen and the extension is asked to
    /// end its broadcast, while she stays in the call. Said anew, without it; "Leave the call"
    /// then, and Bob is alone in the call. Back in the app she is in no call.
    ///
    /// Chosen on the banner (`--call-notification-banner` has the notification come as one):
    /// in the list pulled down, the simulator takes a long press for a touch, and only hints
    /// at a swipe (SpringBoard: "Notification Long Press Gesture ... Wants face detect
    /// monitoring", then "Hinting side swipe"); a banner shows its actions, as the tests of
    /// rings and messages choose them.
    func testTheCallsNotificationStopsTheScreenAndLeavesTheCall() async throws {
        let (run, atBob, bobs) = try await inACallWithBob(["--call-notification-banner"], group: true)
        let played = BroadcastPlayed()
        let share = element("call-share-screen")
        func hersAtBob() -> Bool { atBob.state?.pictures.contains { $0.screen } == true }
        BroadcastPlayed.tell(BroadcastPlayed.started)
        try await eventually("her screen shown", seconds: 30) { share.label == "Stop showing your screen" }
        try await atBob.eventually("her screen, at bob", seconds: 30, in: self) { hersAtBob() }

        let inCall = notification("Smaltino is in a call")
        try await outOfSight()
        XCTAssertTrue(inCall.waitForExistence(timeout: 15), "the call's notification, as a banner")
        choose("Stop showing your screen", on: "Smaltino is in a call", besides: ["Leave the call"], "in-call-notification-screen")
        try await quietly("her screen gone, at bob", seconds: 30) { !hersAtBob() }
        try await quietly("the extension asked to end the broadcast", seconds: 30) { played.stopsAsked == 1 }
        BroadcastPlayed.tell(BroadcastPlayed.stopped)
        XCTAssertNotEqual(app.state, .runningForeground, "the app, still out of sight")
        XCTAssertEqual(atBob.state?.members.count, 2, "ann still in the call, at bob")

        XCTAssertTrue(inCall.waitForExistence(timeout: 15), "the call's notification, said anew")
        choose("Leave the call", on: "Smaltino is in a call", without: ["Stop showing your screen"], "in-call-notification-leave")
        try await quietly("ann out of the call, at bob", seconds: 30) { atBob.state?.members.count == 1 }
        XCTAssertNotEqual(app.state, .runningForeground, "the app, still out of sight")

        app.activate()
        try await eventually("no call's bar of her own", seconds: 30) { !self.element("in-call-bar").exists }
        let bar = app.descendants(matching: .any).matching(NSPredicate(
            format: "identifier == %@ AND label == %@", "call-bar", "bob\(run) is in a call here."
        )).firstMatch
        try await eventually("bob's call, said over the conversation", seconds: 30) { bar.exists }
        bobs.leave()
        try await atBob.eventually("bob out of the call", in: self) { atBob.state?.over == true }
    }

    /// Parental control on, with one person allowed: of two who call at once, only the one
    /// allowed rings, over the app; when both give up, only that one's call is said to have
    /// been missed. The other's conversation is not shown, and nothing of their call is.
    /// The calls are memberships and rings through the API (as in CallNotificationTests):
    /// no SFU, both lab servers. As Android, whose rings come from the same core.
    func testOnlyWhatParentalControlAllowsRingsOrIsAMissedCall() async throws {
        let lab = try Lab()
        let run = Lab.run
        let me = "kim\(run)"
        let kim = try await lab.register(me, "kim-secret-1", signedIn: true)
        let gus = try await lab.register("gus\(run)", "gus-secret-1", signedIn: true)
        let oz = try await lab.register("oz\(run)", "oz-secret-1", signedIn: true)
        let (allowed, barred) = try await conversations(of: kim, with: gus, and: oz)

        try await signInWithNotifications(lab, me, "kim-secret-1", kim)
        let gusRow = app.buttons["room gus\(run)"]
        let ozRow = app.buttons["room oz\(run)"]
        XCTAssertTrue(gusRow.waitForExistence(timeout: 60), "the conversation with gus")
        XCTAssertTrue(ozRow.waitForExistence(timeout: 60), "the conversation with oz")
        allowOnly(gus, code: "86420")
        XCTAssertTrue(ozRow.waitForNonExistence(timeout: 30), "oz's conversation, no longer listed")
        XCTAssertTrue(gusRow.exists, "gus's, listed")

        // Oz calls, and then Gus: Gus rings, Oz does not.
        try await oz.joinCall(in: barred)
        try await oz.ring(in: barred, for: 90)
        try await gus.joinCall(in: allowed)
        try await gus.ring(in: allowed, for: 90)
        let told = element("ring-told")
        try await eventually("gus's ring", seconds: 60) { told.exists && told.label == "gus\(run) is calling" }
        try await Task.sleep(for: .seconds(2))
        XCTAssertEqual(app.descendants(matching: .any).matching(identifier: "ring-told").count, 1, "one ring: gus's")
        XCTAssertFalse(showing("oz\(run)").exists, "nothing of oz's call")
        shot("parental-ring-allowed-only")

        // Both give up, Oz first: Gus's call is said to have been missed, over the app; Oz's
        // is not, there or among the notifications.
        try await oz.leaveCall(in: barred)
        try await Task.sleep(for: .seconds(3))
        try await gus.leaveCall(in: allowed)
        try await eventually("the ring gone, given up", seconds: 60) { !self.element("ring").exists }
        let missed = notification("Missed call")
        XCTAssertTrue(missed.waitForExistence(timeout: 30), "gus's missed call, over the app")
        XCTAssertTrue(notification("gus\(run)").exists, "who called, on the missed call")
        // (Pulled down once its banner has gone: a pull that begins on the banner only drags
        // the banner.)
        try await Task.sleep(for: .seconds(5))
        if !missed.waitForNonExistence(timeout: 20) {
            missed.coordinate(withNormalizedOffset: CGVector(dx: 0.5, dy: 0.5))
                .press(forDuration: 0.1, thenDragTo: springboard.coordinate(withNormalizedOffset: CGVector(dx: 0.5, dy: 0.0)))
            XCTAssertTrue(missed.waitForNonExistence(timeout: 10), "the banner of the missed call, gone")
        }
        pullDown()
        XCTAssertTrue(notification("gus\(run)").waitForExistence(timeout: 10), "gus's missed call, among the notifications")
        XCTAssertFalse(notification("oz\(run)").exists, "nothing of oz's call among the notifications")
        shot("parental-missed-allowed-only")
        pushUp()
    }

    /// The same out of sight, through Apple's push service and the extension for
    /// notifications: Oz's ring comes as a push all the same (the homeserver knows nothing of
    /// parental control), and the extension shows nothing at all for it, with Apple's leave
    /// to (NotificationFilter.swift; a build without it, SMALTINO_IOS_NSE_FILTERING=0, lets the
    /// push go on as it came, and says under its title why: "nothing to announce"), and no
    /// "Missed call" follows it; Gus's rings, and is a missed call when its time is over.
    /// Needs Apple, as CallNotificationTests' tests through it: SMALTINO_IOS_APPLE.
    func testOutOfSightOnlyWhatParentalControlAllowsRings() async throws {
        guard let real = ProcessInfo.processInfo.environment["SMALTINO_APPLE"], !real.isEmpty else {
            throw XCTSkip("with Apple in it only when asked for: SMALTINO_IOS_APPLE")
        }
        let lab = try Lab()
        let run = Lab.run
        let me = "kim\(run)"
        let kim = try await lab.register(me, "kim-secret-1", signedIn: true)
        let gus = try await lab.register("gus\(run)", "gus-secret-1", signedIn: true)
        let oz = try await lab.register("oz\(run)", "oz-secret-1", signedIn: true)
        let (allowed, barred) = try await conversations(of: kim, with: gus, and: oz)

        try await signInWithNotifications(lab, me, "kim-secret-1", kim, through: real)
        let gusRow = app.buttons["room gus\(run)"]
        let ozRow = app.buttons["room oz\(run)"]
        XCTAssertTrue(gusRow.waitForExistence(timeout: 60), "the conversation with gus")
        XCTAssertTrue(ozRow.waitForExistence(timeout: 60), "the conversation with oz")
        allowOnly(gus, code: "86420")
        XCTAssertTrue(ozRow.waitForNonExistence(timeout: 30), "oz's conversation, no longer listed")

        // Oz calls, out of sight: a push comes, and shows nothing (or, without the leave to,
        // nothing of a call).
        try await outOfSight()
        try await oz.joinCall(in: barred)
        try await oz.ring(in: barred, for: 25)
        let passed = notification("nothing to announce")
        if Build.notificationFiltering {
            XCTAssertFalse(passed.waitForExistence(timeout: 30), "the push for oz's ring, as it came")
            XCTAssertFalse(notification("New message").exists, "the words the push came with")
        } else {
            XCTAssertTrue(passed.waitForExistence(timeout: 90), "the push for oz's ring, through the extension")
        }
        Thread.sleep(forTimeInterval: 0.7)
        shot("parental-ring-barred-out-of-sight")
        XCTAssertFalse(notification("oz\(run) is calling").exists, "oz's ring")
        // Its time over, it is not said to have been missed. (Among the notifications pulled
        // down are older tests' missed calls: only one that names oz would be his.)
        try await Task.sleep(for: .seconds(35))
        pullDown()
        Thread.sleep(forTimeInterval: 1)
        XCTAssertFalse(notification("oz\(run)").exists, "a missed call of oz's")
        shot("parental-no-missed-call-out-of-sight")
        try await oz.leaveCall(in: barred)

        // Gus calls: the notification says so (among the others, still pulled down), and is
        // a missed call when its time is over.
        try await gus.joinCall(in: allowed)
        try await gus.ring(in: allowed, for: 25)
        let ringing = notification("gus\(run) is calling")
        XCTAssertTrue(ringing.waitForExistence(timeout: 90), "gus's ring, through Apple")
        Thread.sleep(forTimeInterval: 0.7)
        shot("parental-ring-allowed-out-of-sight")
        let missed = springboard.descendants(matching: .any)
            .matching(NSPredicate(format: "label CONTAINS 'Missed call' AND label CONTAINS %@", "gus\(run)")).firstMatch
        XCTAssertTrue(missed.waitForExistence(timeout: 60), "gus's missed call, once the ring is over")
        shot("parental-missed-allowed-out-of-sight")
        try await gus.leaveCall(in: allowed)
    }

    // MARK: helpers

    /// Kim's conversations of two with `gus` and with `oz`, each begun by the other (who may
    /// then ring the whole room), with a message each; marked as conversations of two in
    /// Kim's account, as the app marks them, which is how parental control knows them as
    /// a person's.
    private func conversations(of kim: Someone, with gus: Someone, and oz: Someone) async throws -> (String, String) {
        let allowed = try await gus.createConversationForCalls(with: kim.userId, encrypted: false)
        let barred = try await oz.createConversationForCalls(with: kim.userId, encrypted: false)
        try await kim.join(allowed)
        try await kim.join(barred)
        try await gus.send("hello from gus", to: allowed)
        try await oz.send("hello from oz", to: barred)
        _ = try await kim.lab.call("PUT", "/_matrix/client/v3/user/\(kim.userId)/account_data/m.direct",
                                   [gus.userId: [allowed], oz.userId: [barred]], token: kim.token)
        return (allowed, barred)
    }

    /// Sets parental control up with `code`, allows the person `allowed` and nothing else,
    /// switches it on, and is back at the rooms. As ParentalTests.
    private func allowOnly(_ allowed: Someone, code: String) {
        openSettings("parental")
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

    /// Signs in and turns notifications on from the notice above the rooms, answering iOS's
    /// question; waits until the homeserver has a token for this device. Apple stood in for
    /// (as in PushTests), or through the gateway at `real`, which has Apple's key.
    private func signInWithNotifications(_ lab: Lab, _ name: String, _ password: String, _ someone: Someone,
                                         through real: String? = nil) async throws {
        if let real {
            app.launchArguments += ["--push-gateway", real]
        } else {
            app.launchArguments += ["--push-gateway", "https://push.invalid/_matrix/push/v1/notify",
                                    "--push-token", String(repeating: "d4", count: 32)]
        }
        signIn(lab, name, password)
        let turnOn = app.buttons["notice Turn on"]
        XCTAssertTrue(turnOn.waitForExistence(timeout: 60), "the notice that offers notifications")
        for _ in 0..<3 where turnOn.exists {
            notNowToSavingThePassword(seconds: 0)
            turnOn.tap()
            if turnOn.waitForNonExistence(timeout: 5) { break }
        }
        let fits: (String) -> Bool = real == nil ? { _ in true } : { $0.count >= 64 && $0.allSatisfy(\.isHexDigit) }
        let allow = springboard.buttons["Allow"]
        let until = Date().addingTimeInterval(60)
        while Date() < until {
            if allow.exists { allow.tap() }
            let keys = try await someone.pushers().compactMap { $0["pushkey"] as? String }
            if keys.contains(where: fits) { return }
            notNowToSavingThePassword(seconds: 0)
            try await Task.sleep(for: .milliseconds(500))
        }
        XCTFail("no token for this device at the homeserver")
    }

    /// Sends the app out of sight and gives it a moment there.
    private func outOfSight() async throws {
        XCUIDevice.shared.press(.home)
        let away = app.wait(for: .runningBackground, timeout: 30) || app.state == .runningBackgroundSuspended
        XCTAssertTrue(away, "the app, out of sight")
        try await Task.sleep(for: .seconds(2))
    }

    /// Pulls the notifications down from the top of the screen, over whatever is on it.
    private func pullDown() {
        springboard.coordinate(withNormalizedOffset: CGVector(dx: 0.25, dy: 0.005))
            .press(forDuration: 0.1, thenDragTo: springboard.coordinate(withNormalizedOffset: CGVector(dx: 0.25, dy: 0.7)))
    }

    /// Pushes the notifications back up, out of the way, over the app. (Where they were not
    /// down after all, the same push sends the app out of sight: it is brought back.)
    private func pushUp() {
        springboard.coordinate(withNormalizedOffset: CGVector(dx: 0.5, dy: 0.995))
            .press(forDuration: 0.1, thenDragTo: springboard.coordinate(withNormalizedOffset: CGVector(dx: 0.5, dy: 0.3)))
        Thread.sleep(forTimeInterval: 1)
        if app.state != .runningForeground { app.activate() }
    }

    /// Pulls the notifications down until `wanted` is among them, for up to `seconds` in all;
    /// the pull is tried again whenever they are not down (it did not take). The app says the
    /// call's notification as it leaves the screen, which a pull over it is too, and iOS can
    /// take its time to show it: it waits on its own guess of what the notification is worth
    /// (usernotificationsd's "Waiting for inference", for suggestd), which took about 10
    /// seconds (9.7 to 10.5) on copies of the simulator that Xcode made, under a loaded Mac
    /// (2026-12-11): as long as was waited after a pull over the call. (Where iOS asked the
    /// app whether to show it, as the app left the screen, it never came: Push.swift,
    /// `willPresent`.) Where it does not come, what was seen is said: whether the
    /// notifications were down, and the app's own among them.
    private func notificationsPulledDown(until wanted: XCUIElement, seconds: Double = 45, _ what: String) async throws {
        let start = Date()
        var pulls = 0
        repeat {
            if pulls == 0 || !notificationsDown() {
                pullDown()
                pulls += 1
            }
            if wanted.waitForExistence(timeout: 3) {
                NSLog("smaltino-test: %@ after %.1f s, %d pulls", what, Date().timeIntervalSince(start), pulls)
                return
            }
        } while Date().timeIntervalSince(start) < seconds
        let down = notificationsDown() ? "down" : "not down"
        let away = app.state == .runningForeground ? "in front" : "out of sight"
        // (Each is there twice: the notification and what is in it.)
        var ours: [String] = []
        for label in Phone.notifications(springboard)
            .matching(NSPredicate(format: "label BEGINSWITH[c] %@", "Smaltino, "))
            .allElementsBoundByIndex.map(\.label) where !ours.contains("\"\(label)\"") {
            ours.append("\"\(label)\"")
        }
        let seen = ours.isEmpty ? "none of the app's" : "the app's: \(ours.joined(separator: "; "))"
        XCTFail("not within \(Int(seconds)) s (\(pulls) pulls): \(what); the notifications were \(down), the app \(away), with \(seen)")
    }

    /// Whether the notifications are pulled down: iOS's window for them is there only then.
    private func notificationsDown() -> Bool {
        springboard.windows["SBCoverSheetWindow"].exists
    }

    /// The notification itself that says `words`, among the others pulled down: the smallest
    /// thing that says them. (What `notification` finds first can be the whole stack of the
    /// app's notifications, whose middle lay between two of them once the stack was open:
    /// touches there did nothing.) Nil while there is none.
    private func cell(_ words: String) -> XCUIElement? {
        springboard.descendants(matching: .any).matching(NSPredicate(format: "label CONTAINS[c] %@", words))
            .allElementsBoundByIndex
            .filter { $0.exists && $0.frame.height > 20 }
            .min { $0.frame.width * $0.frame.height < $1.frame.width * $1.frame.height }
    }

    /// Waits until the notification that says `words` stands still after the pull.
    private func settled(_ words: String) {
        var before = cell(words)?.frame ?? .zero
        for _ in 0..<10 {
            Thread.sleep(forTimeInterval: 0.3)
            let now = cell(words)?.frame ?? .zero
            if now == before { return }
            before = now
        }
    }

    /// Opens the notification that says `words`, among the others pulled down, until the app
    /// shows `then`: swiped to the side, and "Open" touched. In the simulator a touch on any
    /// notification in that list (the app's "Missed call" too) only hints at that swipe
    /// (SpringBoard's log: "Hinting side swipe instead of executing action"), as it does on a
    /// locked device; banners open at a touch.
    private func open(_ words: String, until then: XCUIElement) {
        let bared = springboard.descendants(matching: .any).matching(NSPredicate(format: "label == 'Open'")).firstMatch
        for _ in 0..<3 where !then.exists {
            settled(words)
            if !bared.exists { cell(words)?.swipeRight() }
            if bared.waitForExistence(timeout: 3) { bared.tap() } else { cell(words)?.tap() }
            if then.waitForExistence(timeout: 8) { return }
        }
        XCTAssertTrue(then.waitForExistence(timeout: 10), "the app, from the notification")
    }

    /// Presses the notification that says `words` long until its actions show, and chooses
    /// `action`: with the actions `besides` beside it, and none of `without`. A picture of
    /// them is kept.
    private func choose(_ action: String, on words: String, besides: [String] = [], without: [String] = [],
                        _ picture: String) {
        let chosen = springboard.buttons[action]
        for _ in 0..<3 where !chosen.exists {
            settled(words)
            cell(words)?.press(forDuration: 1.5)
            if chosen.waitForExistence(timeout: 5) { break }
        }
        XCTAssertTrue(chosen.waitForExistence(timeout: 5), "\(action), on the call's notification")
        for other in besides { XCTAssertTrue(springboard.buttons[other].exists, "\(other), beside it") }
        for other in without { XCTAssertFalse(springboard.buttons[other].exists, "no \(other)") }
        shot(picture)
        chosen.tap()
    }

    /// Something of a notification on the simulator's screen that says `words`.
    private func notification(_ words: String) -> XCUIElement {
        springboard.descendants(matching: .any).matching(NSPredicate(format: "label CONTAINS[c] %@", words)).firstMatch
    }

    /// Waits until `check` holds, without a look at the app: one takes the app's main thread,
    /// which it needs for what it does out of sight (NotificationActionTests).
    private func quietly(_ what: String, seconds: Double = 30, _ check: () -> Bool) async throws {
        let until = Date().addingTimeInterval(seconds)
        while Date() < until {
            if check() { return }
            try await Task.sleep(for: .milliseconds(300))
        }
        XCTFail("not within \(Int(seconds)) s: \(what)")
    }

    /// Skips where the lab server has no SFU (the lab Synapse).
    private func needsTheSfu() throws {
        guard let port = ProcessInfo.processInfo.environment["SMALTINO_SFU"], !port.isEmpty else {
            throw XCTSkip("no SFU at this lab server: calls with sound are tried against the lab asaroton")
        }
    }

    /// What an element says of itself besides its words: the call's bar says "connected" there.
    private func value(of element: XCUIElement) -> String {
        element.exists ? (element.value as? String) ?? "" : ""
    }
}
