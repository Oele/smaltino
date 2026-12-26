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
/// C and D are the ring as a notification, which it is where there is no call screen (China,
/// or a ring iOS does not take): the app is started without one (`--no-call-screen`). With the
/// call screen: PhoneCallScreenTests, below.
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
        let (run, _, caller, roomId) = try await rungLater("cas", "dov", ["--no-call-screen"])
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
        let (run, _, caller, roomId) = try await rungLater("ida", "jem", ["--no-call-screen"])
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
        let (run, _, caller, roomId) = try await rungLater("ivo", "kai", ["--no-call-screen"])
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

    /// What an element says of itself besides its words ("connected", on the call's bar).
    private func value(of element: XCUIElement) -> String {
        guard element.exists else { return "" }
        return ((try? element.snapshot())?.value as? String) ?? ""
    }
}

/// Rings and calls on the iPhone's own call screen (CallKit; ios/Smaltino/SystemCalls.swift), on
/// a physical iPhone: what no simulator has. The ring comes through Apple to the extension,
/// from there to the app, which iOS wakes or starts for it, and onto the call screen; out of
/// sight, with the app ended, and with the device locked. What was said between the app and iOS
/// is the app's own note of it (`call-screen-told`), read once the app is in front again. The
/// other side is the app's own call code with a second device's core, or a membership through
/// the API.
///
/// For privacy (docs/IOS-DEVICE.md): of iOS's call screen the tests ask only whether it says the
/// made-up name of the test's own caller, and whether its buttons to accept, decline and end are
/// there; they touch those only where it does. Nothing else of it is read, and no picture taken.
final class PhoneCallScreenTests: AppTest {
    /// The one who calls gives up: rung out of sight, then with the app ended, then on the locked
    /// device. The call screen comes and goes, no notification of the ring is shown beside it,
    /// and "Missed call" says who called.
    func testAARingGivenUpEndsOnTheCallScreen() async throws {
        let (run, _, caller, roomId) = try await rungLater("lia", "mos", [])
        let name = "mos\(run)"
        self.caller = name
        let seen = seeing()
        for (state, when) in [("out of sight", 0), ("ended", 1), ("locked", 2)] {
            if when > 0 { app.activate() }
            try await away(when, seen)
            let start = Date().timeIntervalSince1970
            try await caller.joinCall(in: roomId)
            try await caller.ring(in: roomId, for: 60)
            let rang = seen.note("\(state): \(name) rings (for 60 s)")
            guard await callScreenThere(seen, seconds: 30) else {
                seen.fault("\(state): no call screen within 30 s")
                try await caller.leaveCall(in: roomId)
                try await told(seen, since: start, state)
                continue
            }
            let shown = seen.note("\(state): the call screen is there; the app is \(app.state.said)")
            seen.note("TIMES: \(state): the call screen came " + String(format: "%.1f s", shown - rang) + " after the ring")
            if notification("\(name) is calling").exists { seen.fault("\(state): the ring is a notification as well") }
            try await Task.sleep(for: .seconds(5))
            if !callScreenIsThere { seen.fault("\(state): the call screen went by itself") }
            try await caller.leaveCall(in: roomId)
            let gaveUp = seen.note("\(state): \(name) gives up")
            var gone: Double?
            while gone == nil, Date().timeIntervalSince1970 - start < 90 {
                if !callScreenIsThere { gone = seen.note("\(state): the call screen is gone") }
                try await Task.sleep(for: .milliseconds(300))
            }
            seen.note("TIMES: \(state): the call screen went " + (gone.map { String(format: "%.1f s", $0 - gaveUp) } ?? "never") + " after the give-up")
            if gone == nil || gone! - gaveUp > 10 { seen.fault("\(state): the call screen did not go within 10 s of the give-up") }
            let missed = missedCall(from: name)
            _ = missed.waitForExistence(timeout: 8)
            seen.note("\(state): \"Missed call\" " + (missed.exists ? "is shown" : "is not on the screen"))
            try await told(seen, since: start, state)
            // (As the app has it from iOS, its banner gone by then.)
            let standing = standing()
            if !standing.contains(where: { $0.contains("issed call") }) { seen.fault("\(state): no \"Missed call\" from \(name)") }
            if standing.contains(where: { $0.contains("is calling") }) { seen.fault("\(state): the ring's notification stands") }
        }
        seen.done(self)
    }

    /// Accepted on the call screen of the locked device, by an app that iOS started for the ring:
    /// the call is joined without the app coming to the front, and goes on so; ended on the call
    /// screen, it is left. Then the same, accepted over the home screen, and hung up by the other
    /// side.
    func testBARingAcceptedOnTheLockedDeviceIsTheCall() async throws {
        let (run, mine, caller, roomId) = try await rungLater("noa", "ole", [], encrypted: true)
        let lab = try Lab()
        let peer = try await Peer.signIn(lab, "ole\(run)", "ole-secret-1")
        self.caller = "ole\(run)"
        let seen = seeing()
        for (state, when) in [("ended and locked", 3), ("out of sight", 0), ("locked", 2)] {
            app.activate()
            try await away(when, seen)
            let start = Date().timeIntervalSince1970
            let atPeer = CallSeen()
            let calling = CallSession(client: peer.client, roomId: roomId, roomName: "noa", encrypted: true, standIn: true) { atPeer.state = $0 }
            calling.start()
            seen.note("\(state): ole calls")
            guard await callScreenThere(seen, seconds: 40) else {
                seen.fault("\(state): no call screen within 40 s; ole's call: \(atPeer)")
                calling.leave()
                try await told(seen, since: start, state)
                continue
            }
            seen.note("\(state): the call screen is there; the app is \(app.state.said)")
            try await Task.sleep(for: .seconds(2))
            touch(Self.answers, seen)
            let accepted = seen.note("\(state): accepted")
            var joined: Double?
            while joined == nil, seen.now - accepted < 40 {
                if atPeer.state?.heard.isEmpty == false { joined = seen.note("\(state): in the call, and heard at the other side") }
                try await Task.sleep(for: .milliseconds(500))
            }
            seen.note("TIMES: \(state): in the call " + (joined.map { String(format: "%.1f s", $0 - accepted) } ?? "never") + " after the acceptance")
            if joined == nil { seen.fault("\(state): never heard at the other side: \(atPeer)") }
            // It goes on: longer than a membership lasts without the app.
            try await Task.sleep(for: .seconds(20))
            seen.note("\(state): 20 s later: \(atPeer); the app is \(app.state.said)")
            if atPeer.state?.members.count != 2 || atPeer.state?.heard.isEmpty != false {
                seen.fault("\(state): no longer in the call, or not heard, after 20 s: \(atPeer)")
            }
            if when >= 2 {
                // (The sound at the earpiece, the side button ends a call.)
                Phone.wake()
                Phone.lock()
                seen.note("\(state): ended with the side button")
            } else {
                calling.leave()
                seen.note("\(state): the other side hangs up")
            }
            let ended = Date()
            while Date().timeIntervalSince(ended) < 20, try await caller.inCall(mine.userId, in: roomId) {
                try await Task.sleep(for: .milliseconds(500))
            }
            seen.note(String(format: "TIMES: %@: out of the call after %.1f s", state, Date().timeIntervalSince(ended)))
            if try await caller.inCall(mine.userId, in: roomId) { seen.fault("\(state): still in the call at the server") }
            calling.leave()
            try await told(seen, since: start, state)
        }
        seen.done(self)
    }

    /// Declined on the call screen, by an app that was ended: the one who calls is told. Then
    /// answered and declined on another device: the call screen goes.
    func testCARingDeclinedHereOrTakenElsewhereEndsOnTheCallScreen() async throws {
        let (run, mine, caller, roomId) = try await rungLater("pia", "quy", [])
        self.caller = "quy\(run)"
        let seen = seeing()
        for (state, when) in [("declined here", 1), ("answered elsewhere", 0), ("declined elsewhere", 2)] {
            app.activate()
            let missedBefore = missedCalls()
            try await away(when, seen)
            let start = Date().timeIntervalSince1970
            try await caller.joinCall(in: roomId)
            let event = try await caller.ring(in: roomId, for: 60)
            seen.note("\(state): quy\(run) rings (for 60 s)")
            guard await callScreenThere(seen, seconds: 30) else {
                seen.fault("\(state): no call screen within 30 s")
                try await caller.leaveCall(in: roomId)
                try await told(seen, since: start, state)
                continue
            }
            seen.note("\(state): the call screen is there; the app is \(app.state.said)")
            // It rings on until someone does something.
            try await Task.sleep(for: .seconds(7))
            if !callScreenIsThere { seen.fault("\(state): the call screen went before anyone did anything") }
            switch state {
            case "declined here":
                touchDecline(seen)
            case "answered elsewhere": try await mine.joinCall(in: roomId)
            default: try await mine.declineRing(event, in: roomId)
            }
            let done = seen.note("\(state): done")
            var gone: Double?
            while gone == nil, seen.now - done < 20 {
                if !callScreenIsThere { gone = seen.note("\(state): the call screen is gone") }
                try await Task.sleep(for: .milliseconds(300))
            }
            seen.note("TIMES: \(state): the call screen went " + (gone.map { String(format: "%.1f s", $0 - done) } ?? "never") + " after")
            if gone == nil { seen.fault("\(state): the call screen stayed") }
            if state == "declined here" {
                var knows = false
                while !knows, seen.now - done < 40 {
                    knows = try await caller.declines(of: event, in: roomId).contains(mine.userId)
                    try await Task.sleep(for: .milliseconds(500))
                }
                seen.note("TIMES: \(state): the one who calls " + (knows ? String(format: "knows after %.1f s", seen.now - done) : "was never told"))
                if !knows { seen.fault("\(state): the one who calls was never told") }
            }
            try await mine.leaveCall(in: roomId)
            try await caller.leaveCall(in: roomId)
            try await told(seen, since: start, state)
            let missed = missedCalls()
            if missed != missedBefore { seen.fault("\(state): a \"Missed call\" all the same: \(missed), before it \(missedBefore)") }
        }
        seen.done(self)
    }

    /// A call begun in the app is on the call screen too: iOS gives it its sound, and it goes on
    /// with the device locked.
    func testDACallBegunInTheAppGoesOnWithTheDeviceLocked() async throws {
        let (run, _, _, roomId) = try await rungLater("ria", "sem", [], encrypted: true)
        let lab = try Lab()
        let peer = try await Peer.signIn(lab, "sem\(run)", "sem-secret-1")
        let seen = seeing()
        let start = Date().timeIntervalSince1970
        let begin = element("call-start")
        app.buttons["room sem\(run)"].tap()
        XCTAssertTrue(begin.waitForExistence(timeout: 30), "the way into a call")
        begin.tap()
        XCTAssertTrue(element("call-screen").waitForExistence(timeout: 30), "the call's own screen")
        let atPeer = CallSeen()
        let answering = CallSession(client: peer.client, roomId: roomId, roomName: "ria", encrypted: true, standIn: true) { atPeer.state = $0 }
        answering.start()
        try await atPeer.eventually("ria heard, at the other side", seconds: 60, in: self) { atPeer.state?.heard.isEmpty == false }
        let heard = element("call-told")
        try await eventually("the other side heard") { (try? heard.snapshot())?.value as? String == "connected heard" }
        shot("call-with-the-call-screen")
        Phone.lock()
        seen.note("locked")
        try await Task.sleep(for: .seconds(25))
        seen.note("25 s later: \(atPeer); the app is \(app.state.said)")
        if atPeer.state?.members.count != 2 { seen.fault("no longer in the call, with the device locked: \(atPeer)") }
        Phone.wake()
        app.activate()
        answering.leave()
        try await eventually("the call over in the app") { !self.element("call-screen").exists || self.element("call-close").exists }
        try await told(seen, since: start, "begun here")
        if !words(since: start).contains("sound on") { seen.fault("iOS never gave the call its sound") }
        seen.done(self)
    }

    // MARK: helpers

    /// Sends the app away: 0 out of sight, 1 ended (over the home screen), 2 out of sight and
    /// the device locked, 3 ended and the device locked.
    private func away(_ how: Int, _ seen: Seen) async throws {
        try await Task.sleep(for: .seconds(2))
        if how == 0 || how == 2 { try await outOfSight() }
        if how == 1 || how == 3 {
            app.terminate()
            XCUIDevice.shared.press(.home)
        }
        if how >= 2 { Phone.lock() }
        try await Task.sleep(for: .seconds(4))
        seen.note("the app is \(app.state.said)\(how >= 2 ? ", the device locked" : "")")
    }

    /// iOS's call screen, over the whole screen or as a banner: a program of its own.
    private let callScreen = XCUIApplication(bundleIdentifier: "com.apple.InCallService")

    /// The made-up name of the one who calls in this test: nothing is touched on a call screen
    /// that does not say it.
    private var caller = ""

    /// What a call is answered with there, by the words iOS has for it: a button, but on a locked
    /// device a slider.
    private static let answers = ["Accept", "Answer", "slide to answer"]

    /// The first of `names` on the call screen, where the caller's name is there too.
    /// (Asked with `snapshot`, which throws where a program has no window yet; `exists` fails the
    /// test then. It reads the one element. What is not there it looks for for seconds, and in a
    /// program that sleeps for half a minute: so only while the call screen is in front.)
    private func thing(_ names: [String]) -> XCUIElement? {
        guard !caller.isEmpty, callScreenIsThere else { return nil }
        let all = callScreen.descendants(matching: .any)
        guard (try? all.matching(NSPredicate(format: "label CONTAINS[c] %@", caller)).firstMatch.snapshot()) != nil else { return nil }
        let named = NSCompoundPredicate(orPredicateWithSubpredicates: names.map { NSPredicate(format: "label ==[c] %@", $0) })
        let found = all.matching(named).firstMatch
        return (try? found.snapshot()) != nil ? found : nil
    }

    /// Whether iOS's call screen is up.
    private var callScreenIsThere: Bool { callScreen.state == .runningForeground }

    /// Waits for the call screen with the caller's ring, and notes what is there to answer with.
    private func callScreenThere(_ seen: Seen, seconds: Double) async -> Bool {
        let until = Date().addingTimeInterval(seconds)
        while Date() < until {
            if callScreenIsThere {
                let up = seen.note("the call screen is up")
                if let found = thing(Self.answers) {
                    seen.note("\"\(found.label)\" there, looked for " + String(format: "%.1f s", seen.now - up))
                    return true
                }
            }
            try? await Task.sleep(for: .milliseconds(200))
        }
        return false
    }

    /// Does the first of `names` that the call screen has: touches it, or slides it.
    private func touch(_ names: [String], _ seen: Seen) {
        guard let what = thing(names) else { return seen.fault("none of \(names) on the call screen") }
        seen.note("\"\(what.label)\" to touch")
        if what.label.lowercased().hasPrefix("slide") {
            what.coordinate(withNormalizedOffset: CGVector(dx: 0.08, dy: 0.5))
                .press(forDuration: 0.2, thenDragTo: what.coordinate(withNormalizedOffset: CGVector(dx: 0.98, dy: 0.5)))
        } else {
            what.tap()
        }
    }

    /// Touches the button that declines on the banner: the one of the same size to the left of the
    /// one that accepts. (By its place: the one that is called "Decline" there is small, under
    /// the banner, and out of reach.)
    private func touchDecline(_ seen: Seen) {
        guard let accept = thing(Self.answers) else { return seen.fault("nothing to answer with on the call screen") }
        let place = accept.frame
        let beside = callScreen.buttons.allElementsBoundByIndex.first {
            abs($0.frame.width - place.width) < 3 && abs($0.frame.midY - place.midY) < 3 && $0.frame.maxX <= place.minX
        }
        guard let beside else { return seen.fault("no button to the left of the one that accepts, at \(place.integral)") }
        seen.note("the button to decline to touch, at \(beside.frame.integral), beside \(place.integral)")
        beside.tap()
    }

    /// The app's notifications that say the caller's name, as the app says (in front).
    private func standing() -> [String] {
        let notes = element("notifications-told")
        guard notes.exists else { return [] }
        return notes.label.components(separatedBy: " ¶ ").filter { $0.contains(caller) }
    }

    /// What "Missed call" says of the caller ("Missed call", "2 missed calls"). (Not whether it
    /// sounded: one that a ring took back is put back without a sound.)
    private func missedCalls() -> [String] {
        standing().filter { $0.contains("issed call") }.map { $0.components(separatedBy: " | ").first ?? $0 }
    }

    /// What a test sees, kept also where XCTest ends the test before it is done.
    private func seeing() -> Seen {
        let seen = Seen()
        addTeardownBlock { @MainActor [unowned self] in seen.keep(self) }
        return seen
    }

    /// The app in front again: what was said between it and the call screen since `start`.
    private func told(_ seen: Seen, since start: Double, _ state: String) async throws {
        Phone.wake()
        // (iOS may have started the app itself, without what the tests start it with.)
        app.terminate()
        app.launchArguments = app.launchArguments.filter { $0 != "--forget-everything" }
        app.launch()
        XCTAssertTrue(element("call-screen-told").waitForExistence(timeout: 30), "the app's note of the call screen")
        try await Task.sleep(for: .seconds(2))
        for line in lines(since: start) { seen.note("\(state): \(String(format: "+%.2f s", line.at - start)) \(line.what)") }
        seen.note("\(state): the app's notifications: \(standing())")
    }

    private func lines(since start: Double) -> [(at: Double, what: String)] {
        element("call-screen-told").label.components(separatedBy: " ¶ ").compactMap { line in
            let parts = line.split(separator: " ").map(String.init)
            guard parts.count >= 3, let at = Double(parts[0]), at >= start - 0.01 else { return nil }
            return (at, parts[1..<(parts.count - 1)].joined(separator: " "))
        }
    }

    private func words(since start: Double) -> [String] { lines(since: start).map(\.what) }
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

        // (Its rings as notifications: what the call screen says is PhoneCallScreenTests'.)
        app.launchArguments += ["--push-gateway", real, "--tell-notifications", "--no-microphone", "--no-call-screen"]
        signIn(lab, me, "wes-secret-1")
        try await turnNotificationsOn(wes)
        XCTAssertTrue(app.buttons["room \(kiln)"].waitForExistence(timeout: 60), "the Kiln, in the list")
        let choice = app.segmentedControls["notification-shows"]
        var words: [String] = []
        defer { Phone.keep("notification-words", words.joined(separator: "\n")) }

        // Everything, as it comes until chosen otherwise: who, where, and what.
        openSettings("notifications")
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
        openSettings("notifications")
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

    /// Signs in as a new `me`, rung by a new `caller` in a conversation of the two, with
    /// notifications through Apple; the room list is on screen.
    func rungLater(_ me: String, _ caller: String, _ extra: [String], encrypted: Bool = false) async throws -> (run: String, mine: Someone, caller: Someone, roomId: String) {
        try Phone.needed()
        let real = try appleGateway()
        let lab = try Lab()
        let run = Lab.run
        let mine = try await lab.register("\(me)\(run)", "\(me)-secret-1", signedIn: true)
        let them = try await lab.register("\(caller)\(run)", "\(caller)-secret-1", signedIn: true)
        let roomId = try await them.createConversationForCalls(with: mine.userId, encrypted: encrypted)
        try await mine.join(roomId)
        try await them.send("glaze next", to: roomId)
        app.launchArguments += ["--push-gateway", real, "--no-microphone", "--tell-notifications"] + extra
        signIn(lab, "\(me)\(run)", "\(me)-secret-1")
        try await turnNotificationsOn(mine)
        XCTAssertTrue(app.buttons["room \(caller)\(run)"].waitForExistence(timeout: 60), "the conversation with \(caller)")
        return (run, mine, them, roomId)
    }

    /// The "Missed call" notification of a call from `caller`.
    func missedCall(from caller: String) -> XCUIElement {
        Phone.notifications(springboard)
            .matching(NSPredicate(format: "label CONTAINS[c] 'Missed call' AND label CONTAINS[c] %@", caller)).firstMatch
    }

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

    /// Seconds from the start.
    var now: Double { Date().timeIntervalSince(began) }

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

    private var kept = false

    /// Keeps what was seen with the results.
    func keep(_ test: XCTestCase) {
        guard !kept else { return }
        kept = true
        let attachment = XCTAttachment(string: lines.joined(separator: "\n"))
        attachment.name = "seen"
        attachment.lifetime = .keepAlways
        test.add(attachment)
    }

    /// Keeps what was seen with the results, and fails with it where there were faults.
    func done(_ test: XCTestCase) {
        keep(test)
        if !faults.isEmpty {
            XCTFail("\(faults.count) fault(s): \(faults.joined(separator: "; "))\n\(lines.joined(separator: "\n"))")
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
