import XCTest

/// Call behaviour on a physical iPhone (scripts/ios-device.sh;
/// skipped in a simulator): a ring given up by the one who called while the app is out of
/// sight (C), then the app opened (B), or while the phone is locked (D); and a call
/// answered that the other side hangs up (A). Each notes what it saw and when, as well as
/// whether that holds, and fails with all of it: the evidence a fix is checked against.
///
/// The one who calls is another account at the lab, through the API (`Someone`): in the
/// call by their membership, ringing by a word of the call's own (MSC4075), giving up and
/// hanging up by leaving. Out of sight and locked the ring comes through Apple
/// (SMALTINO_IOS_APPLE: a gateway with Apple's key; Apple's sandbox for a build from Xcode).
///
/// For privacy (docs/IOS-DEVICE.md), notifications are looked for
/// among smaltino's own alone (`Phone.notifications`), and the only pictures are of the
/// app's own screen (`shot`, which keeps none of the home screen, the lock screen or the
/// notifications pulled down).
final class PhoneCallTests: AppTest {
    /// (C, then B) Rung while the app is out of sight (the home screen), and the one who
    /// called gives up before it is answered: the ring's notification goes, and a "Missed
    /// call" says who called. Watched among the notifications pulled down, where the ring
    /// stays after its banner has gone up, until it is taken away. The app opened afterwards
    /// does not ring that call.
    func testCARingGivenUpOutOfSightStopsAndIsAMissedCall() async throws {
        let (run, caller, roomId) = try await rungLater("cas", "dov")
        let seen = Seen()
        try await outOfSight()
        guard try await ringAndGiveUp(caller, "dov\(run)", in: roomId, seen, pulledDown: true) else {
            return seen.done(self)
        }
        pushUp()
        try await stillToBeSeen(in: seen, caller: "dov\(run)")

        // (B) The app opened: no ring of the call given up.
        app.activate()
        seen.note("the app opened")
        await watch(seen, seconds: 15, [
            ("the app rings", { self.element("ring").exists }),
            ("the app's sound", { Phone.soundElsewhere }),
        ])
        if seen.ever("the app rings") { seen.fault("(B) opened, the app rang the call that was given up") }
        shot("B-opened")
        seen.done(self)
    }

    /// (D) Rung while the phone is locked, and the one who called gives up: the ring goes
    /// from the lock screen, and a "Missed call" says who called.
    func testDARingGivenUpOnTheLockedPhoneStops() async throws {
        let (run, caller, roomId) = try await rungLater("ida", "jem")
        let seen = Seen()
        Phone.lock()
        seen.note("the phone locked; the app is \(app.state.said)")
        // As a phone that was locked a while before the call: the app out of the way.
        // (Rung within a second of the lock, the ring once showed nowhere, 2026-12-04.)
        let until = Date().addingTimeInterval(15)
        while Date() < until, app.state == .runningForeground { try await Task.sleep(for: .milliseconds(500)) }
        try await Task.sleep(for: .seconds(3))
        seen.note("the app is \(app.state.said)")
        guard try await ringAndGiveUp(caller, "jem\(run)", in: roomId, seen, pulledDown: false) else {
            return seen.done(self)
        }
        try await stillToBeSeen(in: seen, caller: "jem\(run)")
        seen.done(self)
    }

    /// (D, at once) The same, rung within a second of the lock, while the app may still run
    /// out of sight: whether the ring comes to the lock screen then too.
    func testDBRungRightAfterTheLockStops() async throws {
        let (run, caller, roomId) = try await rungLater("ivo", "kai")
        let seen = Seen()
        Phone.lock()
        seen.note("the phone locked; the app is \(app.state.said)")
        guard try await ringAndGiveUp(caller, "kai\(run)", in: roomId, seen, pulledDown: false) else {
            return seen.done(self)
        }
        try await stillToBeSeen(in: seen, caller: "kai\(run)")
        seen.done(self)
    }

    /// (A) A call answered in the app, and the one who called hangs up: the app ends its
    /// side of the call, and never rings them back; "Calling …" never shows.
    func testAACallTheOtherSideHangsUpEndsWithoutRingingBack() async throws {
        try Phone.needed()
        guard let sfu = ProcessInfo.processInfo.environment["SMALTINO_SFU"], !sfu.isEmpty else {
            throw XCTSkip("no SFU at this lab server: calls are tried against the lab asaroton")
        }
        let lab = try Lab()
        let run = Lab.run
        let me = "eva\(run)"
        let mine = try await lab.register(me, "eva-secret-1", signedIn: true)
        let fay = try await lab.register("fay\(run)", "fay-secret-1", signedIn: true)
        let roomId = try await fay.createConversationForCalls(with: mine.userId, encrypted: false)
        try await mine.join(roomId)
        try await fay.send("the wheel is free", to: roomId)
        app.launchArguments += ["--no-microphone"]
        signIn(lab, me, "eva-secret-1")
        XCTAssertTrue(app.buttons["room fay\(run)"].waitForExistence(timeout: 60), "the conversation with fay")

        // Fay calls, in the call with the lab's own SFU, which the app then reaches as well.
        let seen = Seen()
        try await fay.joinCall(in: roomId, through: try await lab.callService())
        try await fay.ring(in: roomId, for: 60)
        seen.note("fay rings (for 60 s)")
        let told = element("ring-told")
        try await eventually("the ring, in the app", seconds: 60) { told.exists && told.label == "fay\(run) is calling" }
        seen.note("the app rings")
        element("ring-answer").tap()
        seen.note("answered")
        let screen = element("call-screen")
        try await eventually("the call's own screen", seconds: 60) { screen.exists }
        let inCall = element("call-told")
        await watch(seen, seconds: 10, [
            ("the call says", { self.said(inCall).map { "\($0) [\(self.value(of: inCall))]" } }),
        ])
        shot("A-in-the-call")
        // Only a call that was on tells how one ends (the first run on the phone had the
        // server refuse the SFU's address, the call over at once, and nothing to see then).
        guard seen.last("the call says")?.hasSuffix("[connected]") == true else {
            seen.fault("the call was never on: \(seen.last("the call says") ?? "nothing said")")
            return seen.done(self)
        }

        let hungUp = UInt64(Date().timeIntervalSince1970 * 1000)
        try await fay.leaveCall(in: roomId)
        let left = seen.note("fay hangs up")
        await watch(seen, seconds: 30, [
            ("the call's screen", { screen.exists }),
            ("the call's bar", { self.element("in-call-bar").exists }),
            ("the call over (its way out)", { self.element("call-close").exists }),
            ("the call says", { self.said(inCall).map { "\($0) [\(self.value(of: inCall))]" } }),
            ("\"Calling …\" shown", { self.said(self.element("call-calling")) }),
            ("the app rings", { self.element("ring").exists }),
        ])
        shot("A-after-the-hang-up")
        let rings = try await fay.rings(in: roomId, from: mine.userId, since: hungUp)
        let member = try await fay.inCall(mine.userId, in: roomId)
        seen.note("at the server: \(rings) ring(s) from eva since the hang-up; eva \(member ? "in" : "not in") the call")
        let screenGone = seen.first("the call's screen", after: left) { $0 == "false" }
        let over = seen.first("the call over (its way out)", after: left) { $0 == "true" }
        let ended = [screenGone, over].compactMap { $0 }.min()
        seen.note("TIMES: the app's side of the call ended "
            + (ended.map { String(format: "%.1f s", $0 - left) } ?? "never, within 30 s") + " after fay hung up"
            + (screenGone.map { String(format: " (its screen gone after %.1f s)", $0 - left) } ?? ""))

        if seen.ever("\"Calling …\" shown") { seen.fault("\"Calling …\" was shown after fay hung up") }
        if rings > 0 { seen.fault("the app rang fay back after she hung up (\(rings) ring(s) at the server)") }
        if member { seen.fault("eva is still (or again) in the call at the server, 30 s after fay hung up") }
        if seen.last("the call's bar") == "true" || seen.last("the call's screen") == "true" {
            if !element("call-close").exists { seen.fault("the app did not end its side of the call within 30 s") }
        }
        if seen.ever("the app rings") { seen.fault("the app rang after fay hung up") }
        seen.done(self)
    }

    // MARK: the parts of C and D

    /// Signs in as a new `me`, rung by a new `caller` in a conversation of the two, with
    /// notifications through Apple; the room list is on screen.
    private func rungLater(_ me: String, _ caller: String) async throws -> (String, Someone, String) {
        try Phone.needed()
        let real = try appleGateway()
        let lab = try Lab()
        let run = Lab.run
        let mine = try await lab.register("\(me)\(run)", "\(me)-secret-1", signedIn: true)
        let them = try await lab.register("\(caller)\(run)", "\(caller)-secret-1", signedIn: true)
        let roomId = try await them.createConversationForCalls(with: mine.userId, encrypted: false)
        try await mine.join(roomId)
        try await them.send("glaze next", to: roomId)
        app.launchArguments += ["--push-gateway", real, "--no-microphone", "--tell-notifications"]
        signIn(lab, "\(me)\(run)", "\(me)-secret-1")
        try await turnNotificationsOn(mine)
        XCTAssertTrue(app.buttons["room \(caller)\(run)"].waitForExistence(timeout: 60), "the conversation with \(caller)")
        return (run, them, roomId)
    }

    /// `caller` rings for a minute, out of sight of the app; once the ring is shown (through
    /// Apple), gives up some seconds later; then half a minute of what follows is noted,
    /// and how long after the give-up the ring went and the "Missed call" came. With
    /// `pulledDown`, the notifications are pulled down before the give-up and watched
    /// there (out of sight the ring's banner goes up on its own while its notification
    /// stays). False where the ring never showed.
    private func ringAndGiveUp(_ caller: Someone, _ name: String, in roomId: String, _ seen: Seen,
                               pulledDown: Bool) async throws -> Bool {
        try await caller.joinCall(in: roomId)
        try await caller.ring(in: roomId, for: 60)
        seen.note("\(name) rings (for 60 s)")
        let ringing = notification("\(name) is calling")
        guard ringing.waitForExistence(timeout: 60) else {
            seen.fault("no notification of the ring within 60 s (through Apple)")
            // What came of it all the same: among the notifications, and as the app has
            // them from iOS (its own, `--tell-notifications`).
            try await caller.leaveCall(in: roomId)
            seen.note("\(name) gives up (leaves the call)")
            Phone.wake()
            pullDown()
            try await Task.sleep(for: .seconds(2))
            seen.note("pulled down: the ring \(ringing.exists ? "stands" : "is not there"); a \"Missed call\" from \(name) "
                + (said(missedCall(from: name)).map { "stands (\($0))" } ?? "is not there"))
            pushUp()
            app.activate()
            let told = element("notifications-told")
            if told.waitForExistence(timeout: 10) {
                let theirs = told.label.components(separatedBy: " ¶ ").filter { $0.contains(name) }
                seen.note("as the app has them from iOS: \(theirs.isEmpty ? "nothing of \(name)" : theirs.joined(separator: " ¶ "))")
            }
            return false
        }
        let shown = Date()
        seen.note("the ring's notification shown: \(said(ringing) ?? "(gone)"); sound from the app: \(Phone.soundElsewhere); the app is \(app.state.said)")
        if pulledDown {
            try await Task.sleep(for: .seconds(2))
            pullDown()
            seen.note("the notifications pulled down; the ring \(ringing.waitForExistence(timeout: 3) ? "stands there" : "is not there")")
        }
        try await Task.sleep(for: .seconds(max(0, 6 - Date().timeIntervalSince(shown))))
        try await caller.leaveCall(in: roomId)
        let gaveUp = seen.note("\(name) gives up (leaves the call)")
        let missed = missedCall(from: name)
        await watch(seen, seconds: 30, [
            ("the ring shown", { ringing.exists }),
            ("\"Missed call\" shown", { self.said(missed) }),
            ("the app's sound", { Phone.soundElsewhere }),
            ("the app", { self.app.state.said }),
        ])
        let gone = seen.first("the ring shown", after: gaveUp) { $0 == "false" }
        let came = seen.first("\"Missed call\" shown", after: gaveUp) { $0 != "nil" }
        seen.note("TIMES: after the give-up, the ring went "
            + (gone.map { String(format: "after %.1f s", $0 - gaveUp) } ?? "not within 30 s")
            + "; \"Missed call\" from \(name) came "
            + (came.map { String(format: "after %.1f s", $0 - gaveUp) } ?? "not within 30 s")
            + (pulledDown ? " (among the notifications pulled down)" : " (on the lock screen)"))
        if pulledDown, gone == nil { seen.fault("the ring still stood half a minute after \(name) gave up") }
        return true
    }

    /// What stands among the notifications half a minute after the ring was given up: the
    /// phone woken (and, locked, opened: it has no passcode), the notifications pulled down.
    private func stillToBeSeen(in seen: Seen, caller: String) async throws {
        Phone.wake()
        pullDown()
        try await Task.sleep(for: .seconds(2))
        let ring = notification("\(caller) is calling").exists
        // (Its own: a "Missed call" of an earlier test, from someone else, may stand too.)
        let missed = missedCall(from: caller)
        let standing = said(missed)
        seen.note("pulled down: the ring \(ring ? "stands" : "is gone"); a \"Missed call\" from \(caller) "
            + (standing.map { "stands (\($0))" } ?? "is not there"))
        if ring { seen.fault("the ring's notification still stands, half a minute after \(caller) gave up") }
        if seen.last("the app's sound") == "true" { seen.fault("the app still made a sound half a minute after \(caller) gave up") }
        if standing == nil && !seen.ever("\"Missed call\" shown") {
            seen.fault("no \"Missed call\" from \(caller), half a minute after the give-up")
            // When it does come, if it does: the ring was sent to last a minute.
            await watch(seen, seconds: 45, [
                ("a \"Missed call\" from \(caller), later", { self.said(missed) }),
                ("the ring, later", { self.notification("\(caller) is calling").exists }),
            ])
        }
        pushUp()
    }

    /// The "Missed call" notification of a call from `caller`.
    private func missedCall(from caller: String) -> XCUIElement {
        Phone.notifications(springboard)
            .matching(NSPredicate(format: "label CONTAINS[c] 'Missed call' AND label CONTAINS[c] %@", caller)).firstMatch
    }

    /// What an element says of itself besides its words ("connected", on the call's bar).
    private func value(of element: XCUIElement) -> String {
        guard element.exists else { return "" }
        return ((try? element.snapshot())?.value as? String) ?? ""
    }
}

/// What a notification shows, chosen in the app's settings (Everything, Name only, Nothing),
/// as it comes on the phone through Apple while the app is out of sight: worded by the app's
/// extension, which reads the choice from what it shares with the app. Each message's
/// notification is found among smaltino's own on the home screen (`Phone.notifications`), and
/// read again as the app has it from iOS (`--tell-notifications`: "title | subtitle | body |
/// kind | …"). With Nothing, a ring says "Incoming call" and the missed call after it says
/// nobody's name.
final class PhoneNotificationTests: AppTest {
    func testWhatANotificationShowsThroughAppleInEachChoice() async throws {
        try Phone.needed()
        let real = try appleGateway()
        let lab = try Lab()
        let run = Lab.run
        let me = "wes\(run)"
        let wes = try await lab.register(me, "wes-secret-1", signedIn: true)
        let xia = try await lab.register("xia\(run)", "xia-secret-1", signedIn: true)
        let kiln = "Kiln \(run)"
        let kilnId = try await xia.createRoomForCalls(named: kiln, invite: [wes.userId])
        try await wes.join(kilnId)
        try await xia.send("the kiln is cold", to: kilnId)

        app.launchArguments += ["--push-gateway", real, "--tell-notifications", "--no-microphone"]
        signIn(lab, me, "wes-secret-1")
        try await turnNotificationsOn(wes)
        XCTAssertTrue(app.buttons["room \(kiln)"].waitForExistence(timeout: 60), "the Kiln, in the list")
        let choice = app.segmentedControls["notification-shows"]
        var words: [String] = []
        defer { Phone.keep("notification-words", words.joined(separator: "\n")) }

        // Everything, as it comes until chosen otherwise: who, where, and what.
        openSettings()
        reach(choice, "what a notification shows")
        XCTAssertTrue(choice.buttons["Everything"].isSelected, "as it comes")
        closeAccount()
        let all = try await announced("Celadon, three coats \(run).", by: xia, in: kilnId, "Everything", &words)
        XCTAssertTrue(all.banner.contains("xia\(run)") && all.banner.contains(kiln), "who and where, with Everything: \(all.banner)")
        XCTAssertTrue(all.banner.contains("Celadon, three coats \(run)."), "the words, with Everything: \(all.banner)")
        XCTAssertTrue(all.told.contains("xia\(run)") && all.told.contains(kiln) && all.told.contains("Celadon, three coats \(run)."),
                      "as iOS has it, with Everything: \(all.told)")

        // Name only: who and where, "New message" in the words' place.
        try choose(choice, "Name only")
        let names = try await announced("Second firing \(run).", by: xia, in: kilnId, "Name only", &words)
        XCTAssertTrue(names.banner.contains("xia\(run)") && names.banner.contains("New message"), "who, and \"New message\", with Name only: \(names.banner)")
        XCTAssertFalse(names.banner.contains("Second firing"), "the words, with Name only: \(names.banner)")
        XCTAssertTrue(names.told.contains("xia\(run)") && names.told.contains(kiln) && names.told.contains("New message")
                      && !names.told.contains("Second firing"), "as iOS has it, with Name only: \(names.told)")

        // Nothing: "New message" alone.
        try choose(choice, "Nothing")
        let nothing = try await announced("Cone six \(run).", by: xia, in: kilnId, "Nothing", &words)
        XCTAssertTrue(nothing.banner.contains("New message"), "\"New message\", with Nothing: \(nothing.banner)")
        XCTAssertFalse(nothing.banner.contains("xia\(run)") || nothing.banner.contains(kiln) || nothing.banner.contains("Cone six"),
                       "who, where or what, with Nothing: \(nothing.banner)")
        XCTAssertTrue(nothing.told.hasPrefix("New message |") && !nothing.told.contains("xia\(run)")
                      && !nothing.told.contains(kiln) && !nothing.told.contains("Cone six"), "as iOS has it, with Nothing: \(nothing.told)")

        // A ring with Nothing: "Incoming call"; given up, a "Missed call" without who.
        try await outOfSight()
        try await xia.joinCall(in: kilnId)
        try await xia.ring(in: kilnId, for: 60)
        let ring = Phone.notifications(springboard).matching(NSPredicate(format: "label CONTAINS 'Incoming call'")).firstMatch
        XCTAssertTrue(ring.waitForExistence(timeout: 60), "the ring's notification, with Nothing")
        let rung = said(ring) ?? "(gone)"
        words.append("Nothing, the ring: \(rung)")
        XCTAssertFalse(rung.contains("xia\(run)") || rung.contains(kiln), "who or where on a ring, with Nothing: \(rung)")
        try await Task.sleep(for: .seconds(6))
        try await xia.leaveCall(in: kilnId)
        let missed = Phone.notifications(springboard).matching(NSPredicate(format: "label CONTAINS 'Missed call'")).firstMatch
        XCTAssertTrue(missed.waitForExistence(timeout: 30), "the missed call, with Nothing")
        let missing = said(missed) ?? "(gone)"
        words.append("Nothing, the missed call: \(missing)")
        XCTAssertFalse(missing.contains("xia\(run)") || missing.contains(kiln), "who or where on a missed call, with Nothing: \(missing)")
        app.activate()
        let told = element("notifications-told")
        var calls: [String] = []
        try await eventually("the missed call as iOS has it", seconds: 30) {
            calls = told.exists ? told.label.components(separatedBy: " ¶ ").filter { $0.hasPrefix("Missed call") || $0.hasPrefix("Incoming call") } : []
            return calls.contains { $0.hasPrefix("Missed call |  |  | ") }
        }
        words.append("Nothing, the calls as iOS has them: \(calls.joined(separator: " ¶ "))")
        XCTAssertFalse(calls.contains { $0.contains("xia\(run)") || $0.contains(kiln) }, "who called, or where, with Nothing: \(calls)")
    }

    /// Out of sight, `someone`'s `text` in the room: waits for smaltino's notification of
    /// it on the home screen (a banner: earlier ones have gone up into the notifications)
    /// and gives its label, then, back in front, the app's own record of it (the newest that
    /// iOS has for the app). Both are added to `words`.
    private func announced(_ text: String, by someone: Someone, in roomId: String, _ chosen: String,
                           _ words: inout [String]) async throws -> (banner: String, told: String) {
        let told = element("notifications-told")
        XCTAssertTrue(told.waitForExistence(timeout: 10), "the app's record of its notifications")
        let before = told.label.components(separatedBy: " ¶ ").first ?? ""
        try await outOfSight()
        try await someone.send(text, to: roomId)
        let banner = Phone.notifications(springboard)
            .matching(NSPredicate(format: "label CONTAINS[c] ', now, '")).firstMatch
        XCTAssertTrue(banner.waitForExistence(timeout: 60), "smaltino's notification of \"\(text)\", with \(chosen)")
        let label = said(banner) ?? "(none)"
        words.append("\(chosen), the banner: \(label)")
        app.activate()
        var newest = ""
        try await eventually("the notification as iOS has it, with \(chosen)", seconds: 30) {
            newest = told.exists ? told.label.components(separatedBy: " ¶ ").first ?? "" : ""
            return !newest.isEmpty && newest != "none" && newest != before
        }
        words.append("\(chosen), as iOS has it: \(newest)")
        return (label, newest)
    }

    /// Chooses what a notification shows, in the settings, and back to the rooms.
    private func choose(_ choice: XCUIElement, _ which: String) throws {
        openSettings()
        reach(choice, "what a notification shows")
        choice.buttons[which].tap()
        let chosen = choice.buttons[which]
        let until = Date().addingTimeInterval(10)
        while Date() < until, !chosen.isSelected { Thread.sleep(forTimeInterval: 0.3) }
        XCTAssertTrue(chosen.isSelected, "\(which), chosen")
        closeAccount()
    }
}

// MARK: what the tests on the phone share

private extension AppTest {
    var springboard: XCUIApplication { XCUIApplication(bundleIdentifier: "com.apple.springboard") }

    /// What `element` says, where it is there: nil where it is not, or where it went before
    /// it could be read (a notification can go between `exists` and `label`, and reading the
    /// label of one that has gone fails the test: C, 2026-12-04).
    func said(_ element: XCUIElement) -> String? {
        // (Looked for first: a snapshot asked of something not there can have XCTest describe
        // what is there instead, springboard and all.)
        guard element.exists else { return nil }
        return (try? element.snapshot())?.label
    }

    /// The address of a gateway with Apple's key; skipped without one.
    func appleGateway() throws -> String {
        guard let real = ProcessInfo.processInfo.environment["SMALTINO_APPLE"], !real.isEmpty else {
            throw XCTSkip("needs Apple: SMALTINO_IOS_APPLE (scripts/ios-device.sh)")
        }
        return real
    }

    /// Turns notifications on from the notice above the rooms, answers iOS's question, and
    /// waits until the homeserver has a token from Apple for this phone.
    func turnNotificationsOn(_ someone: Someone) async throws {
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
        XCTFail("no token from Apple for this phone at the homeserver")
    }

    /// Sends the app out of sight (the home screen) and gives it a moment there.
    func outOfSight() async throws {
        XCUIDevice.shared.press(.home)
        let away = app.wait(for: .runningBackground, timeout: 30) || app.state == .runningBackgroundSuspended
        XCTAssertTrue(away, "the app, out of sight")
        try await Task.sleep(for: .seconds(3))
    }

    /// smaltino's notification on the screen, outside the app, that says `words`.
    func notification(_ words: String) -> XCUIElement {
        Phone.notifications(springboard).matching(NSPredicate(format: "label CONTAINS[c] %@", words)).firstMatch
    }

    /// Pulls the notifications down from the top of the screen.
    func pullDown() {
        springboard.coordinate(withNormalizedOffset: CGVector(dx: 0.25, dy: 0.005))
            .press(forDuration: 0.1, thenDragTo: springboard.coordinate(withNormalizedOffset: CGVector(dx: 0.25, dy: 0.7)))
    }

    /// Pushes them up again.
    func pushUp() {
        springboard.coordinate(withNormalizedOffset: CGVector(dx: 0.5, dy: 0.995))
            .press(forDuration: 0.1, thenDragTo: springboard.coordinate(withNormalizedOffset: CGVector(dx: 0.5, dy: 0.3)))
        Thread.sleep(forTimeInterval: 1)
    }

    /// Looks at each of `things` every half second for `seconds`, and notes each change
    /// (a thing that is nil is not there).
    func watch(_ seen: Seen, seconds: Double, _ things: [(String, () -> Any?)]) async {
        let until = Date().addingTimeInterval(seconds)
        while Date() < until {
            for (name, look) in things {
                let now = look().map { "\($0)" } ?? "nil"
                seen.saw(name, now)
            }
            try? await Task.sleep(for: .milliseconds(500))
        }
    }
}

/// What a test saw, and when (seconds from its start), and what of it is a fault: kept with
/// its results, and said in full where it fails.
@MainActor
private final class Seen {
    private let began = Date()
    private var lines: [String] = []
    private var faults: [String] = []
    private var latest: [String: String] = [:]
    private var values: [String: Set<String>] = [:]
    /// Each change of each thing, and when.
    private var changes: [(at: Double, thing: String, now: String)] = []

    /// Notes `what`; gives when (seconds from the start).
    @discardableResult
    func note(_ what: String) -> Double {
        let at = Date().timeIntervalSince(began)
        lines.append(String(format: "%6.1f s  ", at) + what)
        return at
    }

    /// `thing` is `now`: noted where it changed.
    func saw(_ thing: String, _ now: String) {
        values[thing, default: []].insert(now)
        guard latest[thing] != now else { return }
        latest[thing] = now
        changes.append((note("\(thing): \(now)"), thing, now))
    }

    /// When `thing` first came to be what `holds` after `after` (seconds from the start).
    func first(_ thing: String, after: Double, _ holds: (String) -> Bool) -> Double? {
        changes.first { $0.thing == thing && $0.at >= after && holds($0.now) }?.at
    }

    /// Whether `thing` was ever seen to be true (or there, for one that has words).
    func ever(_ thing: String) -> Bool {
        (values[thing] ?? []).contains { $0 != "false" && $0 != "nil" }
    }

    /// What `thing` was last seen to be.
    func last(_ thing: String) -> String? { latest[thing] }

    func fault(_ what: String) {
        faults.append(what)
        note("FAULT: \(what)")
    }

    /// Keeps what was seen with the results, and fails with it where there were faults.
    func done(_ test: XCTestCase) {
        let text = lines.joined(separator: "\n")
        let attachment = XCTAttachment(string: text)
        attachment.name = "seen"
        attachment.lifetime = .keepAlways
        test.add(attachment)
        if !faults.isEmpty {
            XCTFail("\(faults.count) fault(s): \(faults.joined(separator: "; "))\n\(text)")
        }
    }
}

private extension XCUIApplication.State {
    var said: String {
        switch self {
        case .notRunning: "not running"
        case .runningBackgroundSuspended: "suspended"
        case .runningBackground: "in the background"
        case .runningForeground: "in front"
        default: "unknown"
        }
    }
}

extension Lab {
    /// The address of the lab's service for calls (its SFU), as the server says it.
    func callService() async throws -> String {
        let known = try await call("GET", "/.well-known/matrix/client")
        let foci = known["org.matrix.msc4143.rtc_foci"] as? [[String: Any]] ?? []
        guard let service = foci.first?["livekit_service_url"] as? String else {
            throw LabError(what: "no SFU in the lab's .well-known")
        }
        return service
    }
}

extension Someone {
    /// Comes into the room's call as `joinCall(in:)` does, with the SFU at `service` as
    /// theirs, which whoever joins after them then uses too.
    func joinCall(in roomId: String, through service: String) async throws {
        let who = try await lab.call("GET", "/_matrix/client/v3/account/whoami", token: token)
        let device = who["device_id"] as! String
        try await setState("org.matrix.msc3401.call.member", key: "_\(userId)_\(device)", [
            "application": "m.call", "call_id": "", "scope": "m.room", "device_id": device,
            "expires": 3_600_000,
            "focus_active": ["type": "livekit", "focus_selection": "oldest_membership"],
            "foci_preferred": [["type": "livekit", "livekit_service_url": service, "livekit_alias": roomId]],
        ], in: roomId)
    }

    /// How many rings `sender` sent in the room since `since` (milliseconds).
    func rings(in roomId: String, from sender: String, since: UInt64) async throws -> Int {
        let room = roomId.addingPercentEncoding(withAllowedCharacters: .alphanumerics.union(CharacterSet(charactersIn: "-._~")))!
        let answer = try await lab.call("GET", "/_matrix/client/v3/rooms/\(room)/messages?dir=b&limit=100", token: token)
        return (answer["chunk"] as? [[String: Any]] ?? []).filter { event in
            (event["sender"] as? String) == sender
                && ((event["type"] as? String) ?? "").hasSuffix("rtc.notification")
                && ((event["origin_server_ts"] as? NSNumber)?.uint64Value ?? 0) >= since
        }.count
    }

    /// Whether `user` says, in the room's state, that one of their devices is in its call.
    func inCall(_ user: String, in roomId: String) async throws -> Bool {
        let room = roomId.addingPercentEncoding(withAllowedCharacters: .alphanumerics.union(CharacterSet(charactersIn: "-._~")))!
        let data = try await lab.bytes("GET", "/_matrix/client/v3/rooms/\(room)/state", token: token)
        let state = (try JSONSerialization.jsonObject(with: data)) as? [[String: Any]] ?? []
        return state.contains { event in
            ((event["type"] as? String) ?? "").hasSuffix("call.member")
                && ((event["state_key"] as? String) ?? "").contains(user)
                && !((event["content"] as? [String: Any]) ?? [:]).isEmpty
        }
    }
}
