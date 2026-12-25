import XCTest

/// Calls said in notifications: being rung while the app is out of sight, and a call that
/// rang unanswered, "Missed call". As Android's Notifier.kt `missed` and Ringing.kt.
///
/// Out of sight the app does not run: a ring comes as a push through Apple, which the
/// app's extension for notifications words. Those tests need Apple (as PushTests' with
/// Apple in it: SMALTINO_IOS_APPLE, the address of a gateway with Apple's key that the lab
/// asaroton reaches). A call missed while the app runs is said by the app itself, and needs
/// neither Apple nor an SFU: Apple is stood in for there as in PushTests.
final class CallNotificationTests: RoomTest {
    private let springboard = XCUIApplication(bundleIdentifier: "com.apple.springboard")

    /// Being rung by someone in an encrypted conversation of two while the app is out of
    /// sight: the notification says who is calling (the push said only "New message"; the
    /// extension read the ring with the device's keys, and found it although no rule of the
    /// server's or the device's has it announced: `call_passed_over` in the core's woken.rs).
    /// Touched, it opens the conversation, where the app rings with its two answers;
    /// declined there, the one who called is told. The notification's own two answers, as
    /// on Android: "Decline" tells the one who called without the app coming to the front,
    /// "Answer" brings it to the front, in the call. None of the three rings is said later
    /// as missed: the app heard each itself and took back the "Missed call" that iOS was
    /// asked to show once the ring was over.
    func testRungOutOfSightIsSaidWhoCallsAndAnsweredFromThere() async throws {
        let real = try appleGateway()
        let lab = try Lab()
        let run = Lab.run
        let me = "ann\(run)"
        let mine = try await lab.register(me, "ann-secret-1", signedIn: true)
        try await lab.register("bob\(run)", "bob-secret-1")
        let bob = try await Peer.signIn(lab, "bob\(run)", "bob-secret-1")
        // Ann's conversation with Bob, encrypted; made by her, so that Bob has no right to
        // notify the whole room, as anyone who did not make the room in an app's.
        let roomId = try await mine.createConversationForCalls(with: bob.client.userId(), encrypted: true)
        try await bob.client.joinRoom(roomId: roomId)

        app.launchArguments += ["--no-microphone"]
        try await signInToBeRung(lab, me, "ann-secret-1", mine, through: real)
        // Bob writes first: his device sends its key to hers, which the app takes in.
        let row = app.buttons["room bob\(run)"]
        XCTAssertTrue(row.waitForExistence(timeout: 60), "the conversation with bob, in the list")
        let timeline = try await bob.client.openTimeline(roomId: roomId, listener: CallNotificationsUnheard())
        try await timeline.sendText(text: "the kiln is on")
        tap(row, until: message("the kiln is on"), "bob's message, read in the app")
        back()
        XCTAssertTrue(row.waitForExistence(timeout: 30), "the list again")

        // Out of sight, Bob calls: the notification says so.
        try await outOfSight()
        let atBob = PeerCallHeard()
        var call = try await bob.client.joinCall(roomId: roomId, listener: atBob)
        let ringing = notification("bob\(run) is calling")
        XCTAssertTrue(ringing.waitForExistence(timeout: 90), "the notification of the ring, through Apple")
        Thread.sleep(forTimeInterval: 0.7)
        shot("ring-out-of-sight")
        XCTAssertFalse(notification("New message").exists, "the words the push came with")

        // Touched: the conversation, with the ring over it and its two answers.
        ringing.tap()
        let told = element("ring-told")
        try await eventually("the ring over the conversation", seconds: 60) {
            told.exists && told.label == "bob\(run) is calling"
        }
        XCTAssertTrue(message("the kiln is on").exists, "the conversation the ring is in")
        shot("ring-after-touch")
        element("ring-decline").tap()
        try await eventually("the ring gone, declined") { !self.element("ring").exists }
        try await eventually("bob told that she declined", seconds: 60) { atBob.declinedBy == mine.userId }
        call.leave()

        // He calls again, and she declines on the notification: he is told, and the app
        // stays out of sight.
        try await outOfSight()
        XCTAssertTrue(ringing.waitForNonExistence(timeout: 10), "no notification of a ring before the next")
        let again = PeerCallHeard()
        call = try await bob.client.joinCall(roomId: roomId, listener: again)
        choose("Decline", on: ringing, "ring-actions")
        try await eventually("bob told that she declined, from the notification", seconds: 60) {
            again.declinedBy == mine.userId
        }
        XCTAssertNotEqual(app.state, .runningForeground, "the app, still out of sight")
        call.leave()

        // A third time she answers on the notification: the app comes to the front, in the
        // call with him.
        XCTAssertTrue(ringing.waitForNonExistence(timeout: 10), "no notification of a ring before the next")
        let third = PeerCallHeard()
        call = try await bob.client.joinCall(roomId: roomId, listener: third)
        choose("Answer", on: ringing, "ring-answered")
        try await eventually("the call's own screen", seconds: 60) { self.element("call-screen").exists }
        try await eventually("ann in the call, at bob", seconds: 60) { third.members == 2 }
        shot("ring-answered-in-call")
        element("call-leave").tap()
        try await eventually("out of the call again") { !self.element("in-call-bar").exists }
        call.leave()

        // The app heard each ring itself: none is said later as missed. (iOS would have
        // said so a minute and a half after the ring, at the end of its time; long enough
        // is waited for, out of sight.)
        try await outOfSight()
        XCTAssertFalse(notification("Missed call").waitForExistence(timeout: 100), "a missed call, for a ring answered")
    }

    /// Rung while the app is out of sight, and not answered: when the ring's time is over,
    /// the notification of the ring gives way to one that says the call was missed, and
    /// who called. Touched, that one opens the conversation. The ring here is a word of
    /// the call's own through the API, good for 25 seconds, from someone who is in the call.
    func testARingOutOfSightThatRunsOutIsAMissedCall() async throws {
        let real = try appleGateway()
        let lab = try Lab()
        let run = Lab.run
        let me = "cas\(run)"
        let mine = try await lab.register(me, "cas-secret-1", signedIn: true)
        let dov = try await lab.register("dov\(run)", "dov-secret-1", signedIn: true)
        let roomId = try await dov.createConversationForCalls(with: mine.userId, encrypted: false)
        try await mine.join(roomId)
        try await dov.send("glaze next", to: roomId)

        try await signInToBeRung(lab, me, "cas-secret-1", mine, through: real)
        XCTAssertTrue(app.buttons["room dov\(run)"].waitForExistence(timeout: 60), "the conversation with dov")
        try await outOfSight()
        try await dov.joinCall(in: roomId)
        try await dov.ring(in: roomId, for: 25)
        let ringing = notification("dov\(run) is calling")
        XCTAssertTrue(ringing.waitForExistence(timeout: 60), "the notification of the ring, through Apple")
        Thread.sleep(forTimeInterval: 0.7)
        shot("ring-that-runs-out")

        // Its time over: a missed call, in its place.
        let missed = notification("Missed call")
        XCTAssertTrue(missed.waitForExistence(timeout: 60), "the missed call, once the ring is over")
        Thread.sleep(forTimeInterval: 0.7)
        shot("missed-call-out-of-sight")
        XCTAssertTrue(notification("dov\(run)").exists, "who called, on the missed call")
        XCTAssertFalse(ringing.exists, "the ring's notification, after its time")
        try await dov.leaveCall(in: roomId)

        missed.tap()
        XCTAssertTrue(message("glaze next").waitForExistence(timeout: 30), "the conversation the missed call was in")
        XCTAssertFalse(element("ring").exists, "a ring, for a call over")
    }

    /// While the app runs, it hears the ring itself, and the one who calls gives up before
    /// it is answered: the ring goes, and a notification says that the call was missed,
    /// and who called, over the app as on Android. Touched, it opens the conversation.
    /// Without Apple, and without an SFU: the call is a membership through the API.
    func testARingGivenUpIsAMissedCallThatLeadsToTheRoom() async throws {
        let lab = try Lab()
        let run = Lab.run
        let me = "eva\(run)"
        let mine = try await lab.register(me, "eva-secret-1", signedIn: true)
        let fay = try await lab.register("fay\(run)", "fay-secret-1", signedIn: true)
        let roomId = try await fay.createConversationForCalls(with: mine.userId, encrypted: false)
        try await mine.join(roomId)
        try await fay.send("the wheel is free", to: roomId)

        // Notifications on, with Apple stood in for (PushTests).
        app.launchArguments += ["--push-gateway", "https://push.invalid/_matrix/push/v1/notify",
                                "--push-token", String(repeating: "d4", count: 32)]
        signIn(lab, me, "eva-secret-1")
        try await turnNotificationsOn(mine)
        XCTAssertTrue(app.buttons["room fay\(run)"].waitForExistence(timeout: 60), "the conversation with fay")

        // Fay calls: the app rings. She gives up: the ring goes, and the call is missed.
        try await fay.joinCall(in: roomId)
        try await fay.ring(in: roomId, for: 90)
        let told = element("ring-told")
        try await eventually("the ring", seconds: 60) { told.exists && told.label == "fay\(run) is calling" }
        try await fay.leaveCall(in: roomId)
        try await eventually("the ring gone, given up", seconds: 60) { !self.element("ring").exists }
        let missed = notification("Missed call")
        XCTAssertTrue(missed.waitForExistence(timeout: 30), "the missed call, over the app")
        shot("missed-call-on-screen")
        XCTAssertTrue(notification("fay\(run)").exists, "who called, on the missed call")
        missed.tap()
        XCTAssertTrue(message("the wheel is free").waitForExistence(timeout: 30), "the conversation the missed call was in")
    }

    /// Someone calls while the app is out of sight, and hangs up before the app is back:
    /// back, the app hears the ring and what became of it, and the call is a missed call at
    /// once, said without a sound, and never rings. An iPhone opened after Element X had hung
    /// up rang again, with its sound, "phonetest is calling", and said the call was missed
    /// only some seconds later (build 1238, 3 December 2026). Without Apple (stood in for, as
    /// in PushTests: what is tried is what the app does once it is back), and without an SFU.
    func testARingWhoseCallerLeftWhileTheAppWasAwayIsMissedQuietlyAndNeverRings() async throws {
        let lab = try Lab()
        let run = Lab.run
        let me = "kai\(run)"
        let mine = try await lab.register(me, "kai-secret-1", signedIn: true)
        let lou = try await lab.register("lou\(run)", "lou-secret-1", signedIn: true)
        let roomId = try await lou.createConversationForCalls(with: mine.userId, encrypted: false)
        try await mine.join(roomId)
        try await lou.send("the kiln has cooled", to: roomId)

        app.launchArguments += ["--push-gateway", "https://push.invalid/_matrix/push/v1/notify",
                                "--push-token", String(repeating: "f6", count: 32),
                                "--tell-notifications", "--no-microphone"]
        signIn(lab, me, "kai-secret-1")
        try await turnNotificationsOn(mine)
        let row = app.buttons["room lou\(run)"]
        XCTAssertTrue(row.waitForExistence(timeout: 60), "the conversation with lou")

        // Out of sight, the app paused: lou calls, rings, and hangs up.
        try await outOfSight()
        try await lou.joinCall(in: roomId)
        try await lou.ring(in: roomId, for: 90)
        try await Task.sleep(for: .seconds(3))
        try await lou.leaveCall(in: roomId)
        try await Task.sleep(for: .seconds(1))

        // Back, and in the conversation: a missed call at once, quietly, and no ring at all.
        app.activate()
        XCTAssertTrue(row.waitForExistence(timeout: 60), "the conversation with lou, back")
        let ring = element("ring")
        var rang = false
        tap(row, until: message("the kiln has cooled"), "the conversation")
        let until = Date().addingTimeInterval(15)
        while Date() < until {
            rang = rang || ring.exists
            if missedCallsShown(from: "lou\(run)") == ["Missed call | lou\(run) | silent"] { break }
            try await Task.sleep(for: .milliseconds(200))
        }
        shot("missed-quietly-when-back")
        XCTAssertFalse(rang, "a ring whose caller had left, ringing")
        try await missedCalls(["Missed call | lou\(run) | silent"], from: "lou\(run)",
                              "the call missed, quietly", seconds: 5)
        try await Task.sleep(for: .seconds(3))
        XCTAssertFalse(ring.exists, "a ring whose caller had left, ringing late")
    }

    /// Rung out of sight, through Apple, and the one who called hangs up before the ring is
    /// over (no push says so: their leave is no event the server notifies of): the ring's
    /// sound lasts no longer than the ring may (the ringtone is made in whole turns of three
    /// seconds, as many as fit), and its notification gives way to "Missed call", out of
    /// sight, counted once. On a device the ringtone went on after Element X had stopped
    /// calling, and a ring out of sight left no missed call (build 1238, 3 December 2026).
    func testARingOutOfSightWhoseCallerHangsUpSoundsNoLongerThanItAndIsMissedOnce() async throws {
        let real = try appleGateway()
        let lab = try Lab()
        let run = Lab.run
        let me = "mia\(run)"
        let mine = try await lab.register(me, "mia-secret-1", signedIn: true)
        let ned = try await lab.register("ned\(run)", "ned-secret-1", signedIn: true)
        let roomId = try await ned.createConversationForCalls(with: mine.userId, encrypted: false)
        try await mine.join(roomId)
        try await ned.send("the shelves are stacked", to: roomId)

        app.launchArguments += ["--tell-notifications", "--no-microphone"]
        try await signInToBeRung(lab, me, "mia-secret-1", mine, through: real)
        XCTAssertTrue(app.buttons["room ned\(run)"].waitForExistence(timeout: 60), "the conversation with ned")

        // A ring of fifteen seconds: its sound, five turns at the most.
        try await outOfSight()
        try await ned.joinCall(in: roomId)
        try await ned.ring(in: roomId, for: 15)
        let ringing = notification("ned\(run) is calling")
        XCTAssertTrue(ringing.waitForExistence(timeout: 60), "the notification of the ring, through Apple")
        app.activate()
        let told = element("notifications-told")
        var turns: Int?
        let until = Date().addingTimeInterval(10)
        while Date() < until, turns == nil {
            if told.exists {
                turns = told.label.components(separatedBy: " ¶ ")
                    .first { $0.hasPrefix("ned\(run) is calling") }
                    .flatMap { $0.components(separatedBy: " | ").dropFirst(6).first }
                    .flatMap { Int($0) }
            }
            try await Task.sleep(for: .milliseconds(100))
        }
        XCTAssertNotNil(turns, "the ring's notification, as the app reads it: \(told.exists ? told.label : "(not told)")")
        XCTAssertLessThanOrEqual(turns ?? 99, 5, "the turns of the ring's sound")
        XCTAssertGreaterThanOrEqual(turns ?? 0, 1, "the turns of the ring's sound")
        try await ned.leaveCall(in: roomId)
        try await eventually("the ring over", seconds: 60) { !self.element("ring").exists }
        tap(app.buttons["room ned\(run)"], until: message("the shelves are stacked"), "the conversation")
        back()

        // Rung again out of sight, for twenty seconds; he hangs up as the notification shows.
        try await outOfSight()
        try await ned.joinCall(in: roomId)
        try await ned.ring(in: roomId, for: 20)
        XCTAssertTrue(ringing.waitForExistence(timeout: 60), "the notification of the second ring")
        try await ned.leaveCall(in: roomId)
        let missed = notification("Missed call")
        XCTAssertTrue(missed.waitForExistence(timeout: 60), "the missed call, at the ring's end, out of sight")
        Thread.sleep(forTimeInterval: 0.7)
        shot("missed-after-caller-hung-up")
        XCTAssertFalse(ringing.exists, "the ring's notification, after its end")
        XCTAssertFalse(notification("2 missed calls").exists, "the missed call, counted twice")

        // Back: one missed call, and no ring.
        app.activate()
        try await eventually("one missed call, and no ring", seconds: 30) {
            self.missedCallsShown(from: "ned\(run)") == ["Missed call | ned\(run) | sound"]
                && !self.element("notifications-told").label.contains("is calling")
        }
        try await Task.sleep(for: .seconds(3))
        XCTAssertFalse(element("ring").exists, "a ring that was over, ringing")
    }

    /// Rung out of sight, through Apple, for a minute, and the one who called gives up a few
    /// seconds after the notification shows: the ring's notification goes at once, and
    /// "Missed call" takes its place, counted once. No push says that they gave up (their
    /// leave is no event the server notifies of), and the ring's notification stood until
    /// the ring was over by itself, some fifty seconds after they had hung up (an iPhone out
    /// of sight, and locked, 3 December 2026). The extension now looks at what becomes of a
    /// ring for as long as iOS lets it run (NotificationService.swift, `watched`).
    func testARingOutOfSightWhoseCallerGivesUpIsMissedAtOnce() async throws {
        let real = try appleGateway()
        let lab = try Lab()
        let run = Lab.run
        let me = "ora\(run)"
        let mine = try await lab.register(me, "ora-secret-1", signedIn: true)
        let pat = try await lab.register("pat\(run)", "pat-secret-1", signedIn: true)
        let roomId = try await pat.createConversationForCalls(with: mine.userId, encrypted: false)
        try await mine.join(roomId)
        try await pat.send("the kiln is cooling", to: roomId)

        app.launchArguments += ["--tell-notifications", "--no-microphone"]
        try await signInToBeRung(lab, me, "ora-secret-1", mine, through: real)
        XCTAssertTrue(app.buttons["room pat\(run)"].waitForExistence(timeout: 60), "the conversation with pat")

        try await outOfSight()
        try await pat.joinCall(in: roomId)
        try await pat.ring(in: roomId, for: 60)
        let ringing = notification("pat\(run) is calling")
        XCTAssertTrue(ringing.waitForExistence(timeout: 60), "the notification of the ring, through Apple")
        try await Task.sleep(for: .seconds(6))
        XCTAssertTrue(ringing.exists, "the ring's notification, before he gave up")
        try await pat.leaveCall(in: roomId)
        let gaveUp = Date()
        let missed = notification("Missed call")
        XCTAssertTrue(missed.waitForExistence(timeout: 10), "the missed call, within ten seconds of his giving up")
        NSLog("smaltino-test: the missed call shown %.1f s after he gave up", Date().timeIntervalSince(gaveUp))
        XCTAssertTrue(ringing.waitForNonExistence(timeout: 3), "the ring's notification, after he gave up")
        Thread.sleep(forTimeInterval: 0.7)
        shot("missed-at-once")
        XCTAssertFalse(notification("2 missed calls").exists, "the missed call, counted twice")

        // Back: one missed call, and no ring.
        app.activate()
        try await eventually("one missed call, and no ring", seconds: 30) {
            self.missedCallsShown(from: "pat\(run)") == ["Missed call | pat\(run) | sound"]
                && !self.element("notifications-told").label.contains("pat\(run) is calling")
                && !self.element("notifications-told").label.contains("pat\(run) started a call")
        }
        try await Task.sleep(for: .seconds(3))
        XCTAssertFalse(element("ring").exists, "a ring that was over, ringing")
    }

    /// Missed calls in a room are said in one notification, which counts them, as on Android
    /// and the web: two rings that run out while the app runs give "2 missed calls", naming
    /// who called, with a sound the first time only. Opening the room takes it away; the next
    /// one missed there is "Missed call" again. A ring that only rings leaves it standing;
    /// answering a ring in that room takes it away. What iOS shows is read as the app has it
    /// from iOS (`--tell-notifications`). Without Apple, and without an SFU (the call is a
    /// membership through the API: the one answered does not get through, which is not what
    /// this is about).
    func testMissedCallsInARoomCountInOneNotificationUntilAnswered() async throws {
        let lab = try Lab()
        let run = Lab.run
        let me = "gus\(run)"
        let mine = try await lab.register(me, "gus-secret-1", signedIn: true)
        let hal = try await lab.register("hal\(run)", "hal-secret-1", signedIn: true)
        let roomId = try await hal.createConversationForCalls(with: mine.userId, encrypted: false)
        try await mine.join(roomId)
        try await hal.send("the slip is sieved", to: roomId)

        // Notifications on, with Apple stood in for (PushTests).
        app.launchArguments += ["--push-gateway", "https://push.invalid/_matrix/push/v1/notify",
                                "--push-token", String(repeating: "e5", count: 32),
                                "--tell-notifications", "--no-microphone"]
        signIn(lab, me, "gus-secret-1")
        try await turnNotificationsOn(mine)
        let row = app.buttons["room hal\(run)"]
        XCTAssertTrue(row.waitForExistence(timeout: 60), "the conversation with hal")

        // Hal is in the call, and rings twice; each ring runs out: one notification, which
        // counts both and says who called, quietly the second time.
        try await hal.joinCall(in: roomId)
        let first = try await ringsOut(hal, roomId, "hal\(run) is calling", "the first ring")
        try await missedCalls(["Missed call | hal\(run) | sound"], from: "hal\(run)", "the first missed call")
        // It goes on, as Hal was gone for a moment only: not missed after all; run out, one call
        // missed, not two.
        try await ringsOut(hal, roomId, "hal\(run) is calling", "the first ring, going on", goingOnFrom: first) {
            try await self.missedCalls([], from: "hal\(run)", "the missed call taken back", seconds: 15)
        }
        try await missedCalls(["Missed call | hal\(run) | sound"], from: "hal\(run)", "the call that went on, missed once")
        try await ringsOut(hal, roomId, "hal\(run) is calling", "the second ring")
        try await missedCalls(["2 missed calls | hal\(run) | silent"], from: "hal\(run)",
                              "one notification of two missed calls")
        shot("two-missed-calls-in-one")

        // The room opened: the missed calls are seen, and their notification goes.
        tap(row, until: message("the slip is sieved"), "the conversation")
        try await missedCalls([], from: "hal\(run)", "the missed calls gone, the room opened", seconds: 15)

        // A third ring runs out there: counted from one again.
        try await ringsOut(hal, roomId, "hal\(run) is calling", "the third ring")
        try await missedCalls(["Missed call | hal\(run) | sound"], from: "hal\(run)", "a missed call again")

        // A fourth only rings: the missed call stands meanwhile. Answered, it goes.
        try await hal.ring(in: roomId, for: 90)
        let told = element("ring-told")
        try await eventually("the fourth ring", seconds: 60) { told.exists && told.label == "hal\(run) is calling" }
        try await Task.sleep(for: .seconds(2))
        XCTAssertEqual(missedCallsShown(from: "hal\(run)"), ["Missed call | hal\(run) | sound"],
                       "the missed call, while a ring only rings")
        element("ring-answer").tap()
        try await missedCalls([], from: "hal\(run)", "the missed call gone, a call in its room answered",
                              seconds: 15)
        shot("missed-call-answered")
        try await outOfTheCall()
        try await hal.leaveCall(in: roomId)
    }

    /// Missed calls out of sight, through Apple: two rings that run out leave one
    /// notification, "2 missed calls", and no ring. A third ring takes it along while it
    /// rings (iOS can put the "Missed call" at a ring's end in the ring's place, but take
    /// nothing else away then: CallNotification.swift); declined from its notification, the
    /// app shows it again as it was. A fourth, answered from its notification, takes it away.
    func testMissedCallsOutOfSightCountInOneNotification() async throws {
        let real = try appleGateway()
        let lab = try Lab()
        let run = Lab.run
        let me = "ida\(run)"
        let mine = try await lab.register(me, "ida-secret-1", signedIn: true)
        let jem = try await lab.register("jem\(run)", "jem-secret-1", signedIn: true)
        let roomId = try await jem.createConversationForCalls(with: mine.userId, encrypted: false)
        try await mine.join(roomId)
        try await jem.send("bisque at noon", to: roomId)

        app.launchArguments += ["--tell-notifications", "--no-microphone"]
        try await signInToBeRung(lab, me, "ida-secret-1", mine, through: real)
        XCTAssertTrue(app.buttons["room jem\(run)"].waitForExistence(timeout: 60), "the conversation with jem")
        try await outOfSight()
        try await jem.joinCall(in: roomId)

        // Two rings that run out, out of sight.
        let ringing = notification("jem\(run) is calling")
        try await jem.ring(in: roomId, for: 20)
        XCTAssertTrue(ringing.waitForExistence(timeout: 60), "the first ring, through Apple")
        XCTAssertTrue(notification("Missed call").waitForExistence(timeout: 60), "the first missed call")
        let second = try await jem.ring(in: roomId, for: 20)
        XCTAssertTrue(ringing.waitForExistence(timeout: 60), "the second ring, through Apple")
        let twice = notification("2 missed calls")
        XCTAssertTrue(twice.waitForExistence(timeout: 60), "two missed calls, once the second ring is over")
        // The second goes on, as Jem was gone for a moment only: counted once.
        try await jem.ring(in: roomId, for: 20, goingOnFrom: second)
        XCTAssertTrue(ringing.waitForExistence(timeout: 60), "the second ring, going on, through Apple")
        XCTAssertTrue(twice.waitForExistence(timeout: 60), "still two missed calls, once it is over")
        Thread.sleep(forTimeInterval: 0.7)
        shot("two-missed-calls-out-of-sight")
        app.activate()
        try await eventually("one notification of missed calls, and no ring", seconds: 30) {
            self.missedCallsShown(from: "jem\(run)") == ["2 missed calls | jem\(run) | silent"]
                && !self.element("notifications-told").label.contains("is calling")
        }

        // A third rings, and is declined from its notification: the two come back.
        try await outOfSight()
        try await jem.ring(in: roomId, for: 60)
        choose("Decline", on: ringing, "missed-calls-ring-declined")
        try await Task.sleep(for: .seconds(5))
        app.activate()
        try await eventually("the two missed calls again, after a ring declined", seconds: 30) {
            self.missedCallsShown(from: "jem\(run)") == ["2 missed calls | jem\(run) | silent"]
                && !self.element("notifications-told").label.contains("is calling")
        }

        // A fourth, answered from its notification: the app comes to the front, in its call,
        // and the missed calls are answered with it.
        try await outOfSight()
        XCTAssertTrue(ringing.waitForNonExistence(timeout: 10), "no notification of a ring before the next")
        try await jem.ring(in: roomId, for: 60)
        choose("Answer", on: ringing, "missed-calls-ring-answered")
        try await eventually("the call's own screen", seconds: 60) { self.element("call-screen").exists }
        try await eventually("the missed calls gone, a call in its room answered", seconds: 30) {
            self.missedCallsShown(from: "jem\(run)").isEmpty
        }
        try await outOfTheCall()
        try await jem.leaveCall(in: roomId)
    }

    /// The app is not running when someone calls; it is started (as a touch on the ring's
    /// notification starts it), hears the ring, and the ring is declined there at once: the
    /// one who called is told. On a device the decline, right after such a start, did not
    /// reach Element X, which rang on (build 1172, 2 December 2026); the core now tries it
    /// again where it does not go out (rings.rs). Without Apple, and without an SFU: the
    /// call is a membership through the API, its ring a word of its own, and what the one
    /// who called is told is the decline in the room, relating to that word.
    func testARingDeclinedRightAfterTheAppStartsReachesTheCaller() async throws {
        let lab = try Lab()
        let run = Lab.run
        let me = "eva\(run)"
        let mine = try await lab.register(me, "eva-secret-1", signedIn: true)
        let fay = try await lab.register("fay\(run)", "fay-secret-1", signedIn: true)
        let roomId = try await fay.createConversationForCalls(with: mine.userId, encrypted: false)
        try await mine.join(roomId)
        try await fay.send("the wheel is free", to: roomId)
        signIn(lab, me, "eva-secret-1")
        XCTAssertTrue(app.buttons["room fay\(run)"].waitForExistence(timeout: 60), "the conversation with fay")

        // The app is not running when she calls.
        app.terminate()
        XCTAssertEqual(app.state, .notRunning, "the app, ended")
        try await fay.joinCall(in: roomId)
        let rang = try await fay.ring(in: roomId, for: 90)
        app.launchArguments = app.launchArguments.filter { $0 != "--forget-everything" }
        app.launch()
        let told = element("ring-told")
        try await eventually("the ring, right after the start", seconds: 60) {
            told.exists && told.label == "fay\(run) is calling"
        }
        shot("ring-after-start")
        element("ring-decline").tap()
        try await eventually("the ring gone, declined") { !self.element("ring").exists }
        XCTAssertFalse(element("in-call-bar").exists, "in no call")
        try await eventually("fay told that she declined", seconds: 60) {
            try await fay.declines(of: rang, in: roomId).contains(mine.userId)
        }
        try await fay.leaveCall(in: roomId)
    }

    /// The notification of a ring has "Answer" and "Decline", as iOS shows them when it is
    /// pressed long or pulled down (on the locked screen too): "Answer" brings the app to
    /// the front, "Decline" does not, and is drawn as what ends something. "Decline" tells the
    /// one who called, also where the app was not running and has not heard the ring itself
    /// yet: it declines the ring that the notification names. What iOS hands the app for
    /// "Decline" is handed it here (`--decline-from-notification`, as `NotificationActions`
    /// takes it from iOS): a notification cannot be pressed long without Apple in the test
    /// (`testRungOutOfSightIsSaidWhoCallsAndAnsweredFromThere` does, with Apple). The ring
    /// does not sound in the app afterwards. Without Apple, and without an SFU.
    func testARingsNotificationHasAnswerAndDeclineAndDeclineTellsTheCaller() async throws {
        let lab = try Lab()
        let run = Lab.run
        let me = "eva\(run)"
        let mine = try await lab.register(me, "eva-secret-1", signedIn: true)
        let fay = try await lab.register("fay\(run)", "fay-secret-1", signedIn: true)
        let roomId = try await fay.createConversationForCalls(with: mine.userId, encrypted: false)
        try await mine.join(roomId)
        try await fay.send("the wheel is free", to: roomId)
        app.launchArguments += ["--tell-notifications"]
        signIn(lab, me, "eva-secret-1")
        XCTAssertTrue(app.buttons["room fay\(run)"].waitForExistence(timeout: 60), "the conversation with fay")

        // The kind of notification a ring is, as the app told iOS of it, with its two answers.
        let kinds = element("notification-kinds-told")
        try await eventually("the ring's kind of notification, told to iOS") {
            kinds.exists && kinds.label.contains("ring: ")
        }
        let ring = kinds.label.components(separatedBy: " ¶ ").first { $0.hasPrefix("ring: ") }
        XCTAssertEqual(ring, "ring: answer=Answer[foreground], decline=Decline[destructive]")

        // The app is not running when she calls; "Decline" is chosen on the notification.
        app.terminate()
        try await fay.joinCall(in: roomId)
        let rang = try await fay.ring(in: roomId, for: 90)
        app.launchArguments = app.launchArguments.filter { $0 != "--forget-everything" }
            + ["--decline-from-notification", roomId, rang]
        app.launch()
        try await eventually("fay told that she declined, from the notification", seconds: 60) {
            try await fay.declines(of: rang, in: roomId).contains(mine.userId)
        }
        // Declined, it does not ring here afterwards, once the app has caught up.
        XCTAssertTrue(app.buttons["room fay\(run)"].waitForExistence(timeout: 60), "the rooms, caught up")
        try await Task.sleep(for: .seconds(3))
        XCTAssertFalse(element("ring").exists, "a ring that was declined, ringing")
        try await fay.leaveCall(in: roomId)
    }

    /// MSC4075's invitation to a call in the form the MSC has now (`m.rtc.invite`, a sticky
    /// event that does not say whether it rings) rings in a conversation of two as a ring of
    /// the first form does, and given up it is a missed call. Where the homeserver keeps no
    /// sticky events (the lab's Synapse) it is an ordinary event, never active (MSC4075): it
    /// does not ring, while a ring of the first form after it does. Without Apple, and without
    /// an SFU: the call is a membership through the API.
    func testAnInvitationInTheFormMSC4075HasNowRingsAndGivenUpIsAMissedCall() async throws {
        let lab = try Lab()
        let run = Lab.run
        let me = "inva\(run)"
        let mine = try await lab.register(me, "inva-secret-1", signedIn: true)
        let fay = try await lab.register("invf\(run)", "invf-secret-1", signedIn: true)
        let roomId = try await fay.createConversationForCalls(with: mine.userId, encrypted: false)
        try await mine.join(roomId)
        try await fay.send("the wheel is free", to: roomId)
        let features = try await lab.call("GET", "/_matrix/client/versions")["unstable_features"] as? [String: Any]
        let sticky = features?["org.matrix.msc4354"] as? Bool == true

        app.launchArguments += ["--push-gateway", "https://push.invalid/_matrix/push/v1/notify",
                                "--push-token", String(repeating: "d4", count: 32)]
        signIn(lab, me, "inva-secret-1")
        try await turnNotificationsOn(mine)
        XCTAssertTrue(app.buttons["room invf\(run)"].waitForExistence(timeout: 60), "the conversation with fay")

        // Fay is in the call and invites: the app rings (on a server without sticky events,
        // only for the first form's ring after it). She gives up: the ring goes, and the call
        // is missed.
        try await fay.joinCall(in: roomId)
        try await fay.invite(in: roomId, for: 90)
        let told = element("ring-told")
        if !sticky {
            try await Task.sleep(for: .seconds(5))
            XCTAssertFalse(element("ring").exists, "an invitation that is an ordinary event, ringing")
            try await fay.ring(in: roomId, for: 90)
        }
        try await eventually("the ring", seconds: 60) { told.exists && told.label == "invf\(run) is calling" }
        try await fay.leaveCall(in: roomId)
        try await eventually("the ring gone, given up", seconds: 60) { !self.element("ring").exists }
        XCTAssertTrue(notification("Missed call").waitForExistence(timeout: 30), "the missed call, over the app")
        XCTAssertTrue(notification("invf\(run)").exists, "who called, on the missed call")
        // The room list shows it as the room's latest, as a ring of the first form.
        let row = app.buttons["room invf\(run)"]
        try await eventually("the room's latest: a call", seconds: 30) { row.label.contains("invf\(run): Call") }
    }

    /// An invitation of the form MSC4075 has now, declined from its notification before the
    /// app has heard of it, is declined in that form: an `m.rtc.decline` that relates to it
    /// and has its ID for sticky key, as the MSC has it. Also where the homeserver keeps no
    /// sticky events. Without Apple (what iOS hands the app for "Decline" is handed it here,
    /// as in `testARingsNotificationHasAnswerAndDeclineAndDeclineTellsTheCaller`), and without
    /// an SFU.
    func testAnInvitationInTheFormMSC4075HasNowDeclinedFromItsNotificationIsDeclinedInThatForm() async throws {
        let lab = try Lab()
        let run = Lab.run
        let me = "inda\(run)"
        let mine = try await lab.register(me, "inda-secret-1", signedIn: true)
        let fay = try await lab.register("indf\(run)", "indf-secret-1", signedIn: true)
        let roomId = try await fay.createConversationForCalls(with: mine.userId, encrypted: false)
        try await mine.join(roomId)
        try await fay.send("the wheel is free", to: roomId)
        signIn(lab, me, "inda-secret-1")
        XCTAssertTrue(app.buttons["room indf\(run)"].waitForExistence(timeout: 60), "the conversation with fay")

        // The app is not running when she invites; "Decline" is chosen on the notification.
        app.terminate()
        try await fay.joinCall(in: roomId)
        let invited = try await fay.invite(in: roomId, for: 90)
        app.launchArguments = app.launchArguments.filter { $0 != "--forget-everything" }
            + ["--decline-from-notification", roomId, invited]
        app.launch()
        try await eventually("fay told that she declined, in the form of the invitation", seconds: 60) {
            try await fay.declinesInTheFormOfNow(of: invited, in: roomId)[mine.userId] == invited
        }
        XCTAssertTrue(app.buttons["room indf\(run)"].waitForExistence(timeout: 60), "the rooms, caught up")
        try await Task.sleep(for: .seconds(3))
        XCTAssertFalse(element("ring").exists, "an invitation that was declined, ringing")
        try await fay.leaveCall(in: roomId)
    }

    /// A ring that comes while the app is in front but no longer active: on a phone locked a
    /// moment before, the app on its way out of sight, where it pauses and rings nowhere;
    /// here, the notifications pulled down over it. iOS asks the app what to show of it all
    /// the same, and the app, which rings itself while it is in front, showed nothing and
    /// took back the "Missed call" that was to follow it: on a phone, a ring right after the
    /// lock was never heard, nor missed (4 December 2026). Now it is shown, and its "Missed
    /// call" comes. In front and active, the app shows nothing of a ring it does not ring
    /// itself (here one the core knows nothing of) and keeps nothing of it among the
    /// notifications, but its "Missed call" comes all the same: the app might have gone
    /// out of sight before it rang. Stood in for (`--ring-stand-in`): neither Apple nor an
    /// SFU.
    func testARingThatComesWhileTheAppIsNotActiveIsShownAndMissed() async throws {
        let lab = try Lab()
        let run = Lab.run
        let me = "ivy\(run)"
        let mine = try await lab.register(me, "ivy-secret-1", signedIn: true)
        let roomId = "!standin\(run):lab"
        app.launchArguments += ["--tell-notifications", "--push-gateway", "https://push.invalid/_matrix/push/v1/notify",
                                "--push-token", String(repeating: "d4", count: 32)]
        signIn(lab, me, "ivy-secret-1")
        try await turnNotificationsOn(mine)
        let started = app.launchArguments.filter { $0 != "--forget-everything" }

        // The notifications pulled down over the app, and a ring comes.
        app.terminate()
        app.launchArguments = started + ["--ring-stand-in", "inactive", mine.userId, roomId, "uma\(run)"]
        app.launch()
        XCTAssertTrue(app.buttons["account"].waitForExistence(timeout: 60), "the rooms, after a new start")
        let ring = notification("uma\(run) is calling")
        for _ in 0..<3 where !ring.exists {
            springboard.coordinate(withNormalizedOffset: CGVector(dx: 0.25, dy: 0.005))
                .press(forDuration: 0.1, thenDragTo: springboard.coordinate(withNormalizedOffset: CGVector(dx: 0.25, dy: 0.7)))
            _ = ring.waitForExistence(timeout: 8)
        }
        XCTAssertTrue(ring.exists, "the ring, among the notifications pulled down over the app")
        shot("ring-while-not-active")
        XCTAssertTrue(missedCall(from: "uma\(run)").waitForExistence(timeout: 40), "the missed call after it")
        springboard.coordinate(withNormalizedOffset: CGVector(dx: 0.5, dy: 0.995))
            .press(forDuration: 0.1, thenDragTo: springboard.coordinate(withNormalizedOffset: CGVector(dx: 0.5, dy: 0.3)))
        try await Task.sleep(for: .seconds(1))
        if app.state != .runningForeground { app.activate() }

        // In front, and active.
        app.terminate()
        app.launchArguments = started + ["--ring-stand-in", "now", mine.userId, roomId, "vic\(run)"]
        app.launch()
        XCTAssertTrue(app.buttons["account"].waitForExistence(timeout: 60), "the rooms, after a new start")
        let told = element("notifications-told")
        // (The ring comes two seconds after the start; what iOS keeps of it goes within four.)
        try await Task.sleep(for: .seconds(9))
        XCTAssertFalse(notification("vic\(run) is calling").exists, "the ring, over the app")
        XCTAssertTrue(told.exists, "the notifications, as the app has them from iOS")
        XCTAssertFalse(told.label.contains("vic\(run) is calling"), "the ring, kept among the notifications: \(told.label)")
        try await eventually("vic's missed call, as the app has it from iOS", seconds: 40) {
            told.exists && told.label.components(separatedBy: " ¶ ").contains { $0.hasPrefix("Missed call |  | vic\(run) |") }
        }
    }

    // MARK: helpers

    /// The notification on the simulator's screen of a call from `caller` that was missed.
    private func missedCall(from caller: String) -> XCUIElement {
        springboard.descendants(matching: .any)
            .matching(NSPredicate(format: "label CONTAINS[c] 'Missed call' AND label CONTAINS[c] %@", caller)).firstMatch
    }

    /// `caller` rings in `roomId` for twenty seconds; the ring shows over the app (`told`),
    /// and goes once its time is over. `first` is the ring it goes on from; `meanwhile` is done
    /// while it is on. Returns the ring's event.
    @discardableResult
    private func ringsOut(_ caller: Someone, _ roomId: String, _ told: String, _ what: String,
                          goingOnFrom first: String? = nil, _ meanwhile: () async throws -> Void = {}) async throws -> String {
        let event = try await caller.ring(in: roomId, for: 20, goingOnFrom: first)
        let ring = element("ring-told")
        try await eventually(what, seconds: 60) { ring.exists && ring.label == told }
        try await meanwhile()
        try await eventually("\(what), over", seconds: 60) { !self.element("ring").exists }
        return event
    }

    /// The notifications of calls from `caller` missed that iOS shows for the app, as the
    /// app has them (`--tell-notifications`, NotificationsTold.swift): each as "title | body
    /// | sound", the newest first. (iOS keeps what earlier tests left on the simulator.)
    private func missedCallsShown(from caller: String) -> [String] {
        let told = element("notifications-told")
        guard told.exists else { return ["(the app does not tell)"] }
        return told.label.components(separatedBy: " ¶ ").compactMap { notification in
            let said = notification.components(separatedBy: " | ")
            guard said.count >= 6, said[0] == "Missed call" || said[0].hasSuffix(" missed calls"),
                  said[2].hasPrefix(caller) else { return nil }
            return [said[0], said[2], said[4]].joined(separator: " | ")
        }
    }

    /// Waits until the notifications of calls from `caller` missed that are shown are
    /// `expected` (`missedCallsShown`); says what was shown where they do not come to be.
    private func missedCalls(_ expected: [String], from caller: String, _ what: String,
                             seconds: Double = 30) async throws {
        let until = Date().addingTimeInterval(seconds)
        while Date() < until {
            if missedCallsShown(from: caller) == expected { return }
            notNowToSavingThePassword(seconds: 0)
            try await Task.sleep(for: .milliseconds(500))
        }
        let told = element("notifications-told")
        XCTFail("not within \(Int(seconds)) s: \(what); shown: \(told.exists ? told.label : "(not told)")")
    }

    /// Out of a call answered here, whether it got through or not.
    private func outOfTheCall() async throws {
        // (Once for each: the button stands until the homeserver has the leave, and a second touch
        // came as it went.)
        var touched: Set<String> = []
        try await eventually("out of the call", seconds: 60) {
            for way in ["call-leave", "call-close"] where !touched.contains(way) && self.element(way).exists {
                self.element(way).tap()
                touched.insert(way)
                break
            }
            return !self.element("call-screen").exists && !self.element("in-call-bar").exists
        }
    }

    /// The address of a gateway with Apple's key, where the test was asked to go through
    /// Apple; skipped otherwise.
    private func appleGateway() throws -> String {
        guard let real = ProcessInfo.processInfo.environment["SMALTINO_APPLE"], !real.isEmpty else {
            throw XCTSkip("with Apple in it only when asked for: SMALTINO_IOS_APPLE")
        }
        return real
    }

    /// Signs in as `name` and turns notifications on, through the gateway at `real` that has
    /// Apple's key; waits until the homeserver has the token Apple gave this simulator.
    private func signInToBeRung(_ lab: Lab, _ name: String, _ password: String, _ someone: Someone,
                                through real: String) async throws {
        app.launchArguments += ["--push-gateway", real]
        signIn(lab, name, password)
        try await turnNotificationsOn(someone) { $0.count >= 64 && $0.allSatisfy(\.isHexDigit) }
    }

    /// Turns notifications on from the notice above the rooms, answers iOS's question, and
    /// waits until `someone`'s homeserver has a token for this device (one that `fits`).
    private func turnNotificationsOn(_ someone: Someone, fits: @escaping (String) -> Bool = { _ in true }) async throws {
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
            if keys.contains(where: fits) { return }
            notNowToSavingThePassword(seconds: 0)
            try await Task.sleep(for: .milliseconds(500))
        }
        XCTFail("no token for this device at the homeserver")
    }

    /// Sends the app out of sight and gives it the moment its pause takes.
    private func outOfSight() async throws {
        XCUIDevice.shared.press(.home)
        let away = app.wait(for: .runningBackground, timeout: 30) || app.state == .runningBackgroundSuspended
        XCTAssertTrue(away, "the app, out of sight")
        try await Task.sleep(for: .seconds(3))
    }

    /// Waits for `notification`, presses it long until its actions show, and chooses `action`
    /// (the other of the two beside it); a picture of the two is kept as `picture`.
    private func choose(_ action: String, on notification: XCUIElement, _ picture: String) {
        XCTAssertTrue(notification.waitForExistence(timeout: 90), "the notification of the ring, through Apple")
        let chosen = springboard.buttons[action]
        for _ in 0..<3 where !chosen.exists {
            notification.press(forDuration: 1.5)
            if chosen.waitForExistence(timeout: 5) { break }
        }
        XCTAssertTrue(chosen.waitForExistence(timeout: 5), "\(action), on the notification")
        XCTAssertTrue(springboard.buttons[action == "Answer" ? "Decline" : "Answer"].exists, "the other answer beside it")
        shot(picture)
        chosen.tap()
    }

    /// Something of a notification on the simulator's screen that says `words`.
    private func notification(_ words: String) -> XCUIElement {
        springboard.descendants(matching: .any)
            .matching(NSPredicate(format: "label CONTAINS[c] %@", words)).firstMatch
    }
}

extension Someone {
    /// Makes a conversation of two with `other`, unnamed (it is called after the other
    /// person), where everyone may say that they are in its call, as in a conversation the
    /// app makes; encrypted where asked.
    func createConversationForCalls(with other: String, encrypted: Bool) async throws -> String {
        var asked: [String: Any] = [
            "preset": "private_chat", "is_direct": true, "invite": [other],
            "power_level_content_override": ["events": ["org.matrix.msc3401.call.member": 0]],
        ]
        if encrypted {
            asked["initial_state"] = [["type": "m.room.encryption", "state_key": "",
                                       "content": ["algorithm": "m.megolm.v1.aes-sha2"]]]
        }
        let answer = try await lab.call("POST", "/_matrix/client/v3/createRoom", asked, token: token)
        return answer["room_id"] as! String
    }

    /// Who declined the ring `eventId` in `roomId` (MSC4310): the senders of the declines
    /// that relate to it.
    func declines(of eventId: String, in roomId: String) async throws -> [String] {
        let allowed = CharacterSet.alphanumerics.union(CharacterSet(charactersIn: "-._~"))
        let room = roomId.addingPercentEncoding(withAllowedCharacters: allowed)!
        let event = eventId.addingPercentEncoding(withAllowedCharacters: allowed)!
        let answer = try await lab.call("GET", "/_matrix/client/v1/rooms/\(room)/relations/\(event)", token: token)
        let related = answer["chunk"] as? [[String: Any]] ?? []
        return related
            .filter { ($0["type"] as? String)?.hasSuffix("rtc.decline") == true }
            .compactMap { $0["sender"] as? String }
    }

    /// The declines of the invitation `eventId` in `roomId` in the form MSC4075 has now
    /// (`m.rtc.decline`): of each who declined, the sticky key their decline has.
    func declinesInTheFormOfNow(of eventId: String, in roomId: String) async throws -> [String: String] {
        let allowed = CharacterSet.alphanumerics.union(CharacterSet(charactersIn: "-._~"))
        let room = roomId.addingPercentEncoding(withAllowedCharacters: allowed)!
        let event = eventId.addingPercentEncoding(withAllowedCharacters: allowed)!
        let answer = try await lab.call("GET", "/_matrix/client/v1/rooms/\(room)/relations/\(event)", token: token)
        var keys: [String: String] = [:]
        for related in answer["chunk"] as? [[String: Any]] ?? [] where related["type"] as? String == "m.rtc.decline" {
            if let sender = related["sender"] as? String,
               let key = (related["content"] as? [String: Any])?["sticky_key"] as? String {
                keys[sender] = key
            }
        }
        return keys
    }

    /// Invites the others of the room to the call this account is in, in the form MSC4075 has
    /// now (`m.rtc.invite`): everyone in it, good for `seconds`, sticky for two minutes where
    /// the homeserver keeps sticky events (MSC4354; elsewhere an ordinary event). The room's
    /// call slot is opened first (MSC4143, under its unstable name): the invitation is active
    /// only while it is.
    @discardableResult
    func invite(in roomId: String, for seconds: Int) async throws -> String {
        let now = UInt64(Date().timeIntervalSince1970 * 1000)
        let room = roomId.addingPercentEncoding(withAllowedCharacters: .alphanumerics.union(CharacterSet(charactersIn: "-._~")))!
        _ = try await lab.call("PUT", "/_matrix/client/v3/rooms/\(room)/state/org.matrix.msc4143.rtc.slot/m.call%23ROOM", [
            "status": "open", "application": ["type": "m.call"],
        ], token: token)
        let path = "/_matrix/client/v3/rooms/\(room)/send/m.rtc.invite/\(UUID().uuidString)?org.matrix.msc4354.sticky_duration_ms=120000"
        let answer = try await lab.call("PUT", path, [
            "slot_id": "m.call#ROOM", "sticky_key": "m.call#ROOM", "m.mentions": ["room": true],
            "sender_ts": now, "lifetime": seconds * 1000,
        ], token: token)
        return answer["event_id"] as! String
    }

    /// Rings the others of the room for the call this account is in, as a call app does
    /// (MSC4075): a word in the room for everyone in it, good for `seconds`. With `first`, it
    /// says that it goes on from that ring, as Smaltino's own does when the homeserver had ended
    /// its caller's membership of the call.
    @discardableResult
    func ring(in roomId: String, for seconds: Int, goingOnFrom first: String? = nil) async throws -> String {
        let now = UInt64(Date().timeIntervalSince1970 * 1000)
        let room = roomId.addingPercentEncoding(withAllowedCharacters: .alphanumerics.union(CharacterSet(charactersIn: "-._~")))!
        var word: [String: Any] = [
            "m.mentions": ["room": true], "notification_type": "ring", "m.call.intent": "audio",
            "sender_ts": now, "lifetime": seconds * 1000,
        ]
        word["net.oele.smaltino.goes_on_from"] = first
        let path = "/_matrix/client/v3/rooms/\(room)/send/org.matrix.msc4075.rtc.notification/\(UUID().uuidString)"
        let answer = try await lab.call("PUT", path, word, token: token)
        return answer["event_id"] as! String
    }
}

/// What a peer's call was told: who declined it, and how many devices are in it.
private final class PeerCallHeard: CallListener, @unchecked Sendable {
    private let lock = NSLock()
    private var declined: String?
    private var count = 0
    var declinedBy: String? { lock.withLock { declined } }
    var members: Int { lock.withLock { count } }
    func onUpdate(update: CallUpdate) {
        switch update {
        case let .declined(userId, _): lock.withLock { declined = userId }
        case let .members(members, _, _): lock.withLock { count = members.count }
        default: break
        }
    }
}

/// Listens to a timeline and does nothing with it: the peer only writes.
private final class CallNotificationsUnheard: TimelineListener, @unchecked Sendable {
    func onUpdate(items: [TimelineItem]) {}
}
