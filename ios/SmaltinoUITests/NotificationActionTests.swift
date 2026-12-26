import XCTest

/// "Reply" and "Mark as read" on the notification of a message (NotificationActions.swift):
/// chosen with the app out of sight, which it stays; the core, paused there, is woken for
/// it and paused again. At the lab: the answer arrives, the room is read. With two accounts
/// in one room, as the account the notification is for, whichever is on screen.
///
/// Apple is stood in for, as in PushTests: the app announces the room itself when it leaves
/// the screen (`--announce`), as a notification from Apple worded by the extension would be,
/// with the two actions.
final class NotificationActionTests: RoomTest {
    private let springboard = XCUIApplication(bundleIdentifier: "com.apple.springboard")

    /// Something of a notification on the simulator's screen, outside the app, that says `words`.
    private func notified(_ words: String) -> XCUIElement {
        springboard.descendants(matching: .any)
            .matching(NSPredicate(format: "label CONTAINS[c] %@", words)).firstMatch
    }

    /// Asks the lab until `check` holds, for up to `seconds`, without a look at the app (as
    /// `eventually` takes one, for iOS's offer to keep the password): XCTest takes such a
    /// look on the app's main thread, which the app needs for what it was woken for in the
    /// little time iOS gives it out of sight. On a busy Mac one look took a dozen seconds,
    /// and the time was up before the answer went out.
    private func atTheLab(_ what: String, seconds: Double = 30, _ check: () async throws -> Bool) async throws {
        let until = Date().addingTimeInterval(seconds)
        while Date() < until {
            if try await check() { return }
            try await Task.sleep(for: .milliseconds(500))
        }
        XCTFail("not within \(Int(seconds)) s, at the lab: \(what)")
    }

    /// Signs in with notifications on (Apple's part stood in for), the room `roomId` to be
    /// announced whenever the app leaves the screen.
    private func signInToBeNotified(_ lab: Lab, _ name: String, _ password: String, announcing roomId: String) {
        app.launchArguments += ["--push-gateway", "https://push.invalid/_matrix/push/v1/notify",
                                "--push-token", String(repeating: "d4", count: 32), "--announce", roomId]
        signIn(lab, name, password)
        let turnOn = app.buttons["notice Turn on"]
        XCTAssertTrue(turnOn.waitForExistence(timeout: 60), "the notice that offers notifications")
        for _ in 0..<3 where turnOn.exists {
            notNowToSavingThePassword(seconds: 0)
            turnOn.tap()
            if turnOn.waitForNonExistence(timeout: 5) { break }
        }
        XCTAssertTrue(turnOn.waitForNonExistence(timeout: 30), "the notice, once answered")
        // iOS asks whether the app may notify, the first time on a simulator: it may. (Its
        // offer to keep the password may stand over that question a while.)
        let allow = springboard.buttons["Allow"]
        let until = Date().addingTimeInterval(10)
        while Date() < until {
            if allow.exists {
                allow.tap()
                break
            }
            notNowToSavingThePassword(seconds: 0)
            Thread.sleep(forTimeInterval: 0.5)
        }
    }

    /// Sends the app off the screen (and ends it there, `ending`); its notification of the
    /// room comes, and is long pressed until its actions show. Gives the action called `action`.
    private func actionOnTheNotification(_ action: String, _ picture: String, ending: Bool = false) -> XCUIElement {
        XCUIDevice.shared.press(.home)
        let away = app.wait(for: .runningBackground, timeout: 30) || app.state == .runningBackgroundSuspended
        XCTAssertTrue(away, "the app, off the screen")
        let announced = notified("New message")
        XCTAssertTrue(announced.waitForExistence(timeout: 30), "the notification")
        // (Once it is iOS's to show: ended sooner, the app may not have handed it over.)
        if ending {
            app.terminate()
            XCTAssertEqual(app.state, .notRunning, "the app, ended")
            // Gone from the top of the screen meanwhile, it is among the others, pulled down.
            if !announced.waitForExistence(timeout: 2) {
                springboard.coordinate(withNormalizedOffset: CGVector(dx: 0.25, dy: 0.005))
                    .press(forDuration: 0.1, thenDragTo: springboard.coordinate(withNormalizedOffset: CGVector(dx: 0.25, dy: 0.7)))
                XCTAssertTrue(announced.waitForExistence(timeout: 10), "the notification, among the others")
            }
        }
        let chosen = springboard.buttons[action]
        for _ in 0..<3 where !chosen.exists {
            announced.press(forDuration: 1.5)
            if chosen.waitForExistence(timeout: 5) { break }
        }
        XCTAssertTrue(chosen.waitForExistence(timeout: 5), "\(action), on the notification")
        XCTAssertTrue(springboard.buttons[action == "Reply" ? "Mark as read" : "Reply"].exists, "the other action beside it")
        shot(picture)
        return chosen
    }

    /// Writes `words` into the notification's field, after "Reply", and sends them.
    private func replyOnTheNotification(_ words: String, ending: Bool = false) {
        actionOnTheNotification("Reply", "notification-actions", ending: ending).tap()
        let field = springboard.descendants(matching: .any)
            .matching(NSPredicate(format: "elementType == %d OR elementType == %d",
                                  XCUIElement.ElementType.textField.rawValue, XCUIElement.ElementType.textView.rawValue))
            .firstMatch
        XCTAssertTrue(field.waitForExistence(timeout: 10), "the field to write the answer in")
        field.typeText(words)
        shot("notification-answer")
        let send = springboard.buttons["Send"]
        if send.exists { send.tap() } else { field.typeText("\n") }
    }

    func testAMessageIsAnsweredAndMarkedAsReadFromItsNotification() async throws {
        let lab = try Lab()
        let run = Lab.run
        let me = "ivy\(run)"
        let ivy = try await lab.register(me, "ivy-secret-1", signedIn: true)
        let tom = try await lab.register("tom\(run)", "tom-secret-1", signedIn: true)
        let room = "Pottery \(run)"
        let roomId = try await tom.createRoom(named: room, invite: [ivy.userId])
        try await ivy.join(roomId)
        let asked = try await tom.send("Shall I fire the kiln tonight?", to: roomId)

        signInToBeNotified(lab, me, "ivy-secret-1", announcing: roomId)
        XCTAssertTrue(showing("Shall I fire the kiln tonight?").waitForExistence(timeout: 60), "Tom's message, in the list")

        // "Reply": the words go to the room, as Ivy's; the room is read; the notification
        // goes; and the app stays where it was, out of sight.
        replyOnTheNotification("Yes, at nine.")
        try await atTheLab("the answer", seconds: 60) {
            try await tom.events(in: roomId).contains {
                $0["sender"] as? String == ivy.userId && ($0["content"] as? [String: Any])?["body"] as? String == "Yes, at nine."
            }
        }
        try await atTheLab("the room read up to Tom's message, or Ivy's answer") {
            let answer = try await tom.events(in: roomId).first { $0["sender"] as? String == ivy.userId }?["event_id"] as? String
            return try await tom.receipts(in: roomId).contains {
                $0.user == ivy.userId && $0.type == "m.read" && ($0.event == asked || $0.event == answer)
            }
        }
        XCTAssertTrue(notified("New message").waitForNonExistence(timeout: 10), "the notification, once answered")
        XCTAssertNotEqual(app.state, .runningForeground, "the app came to the front for an answer")
        shot("answered")

        // Back on screen and away again; Tom writes while the app is away, which it does
        // not take in (it paused again after the answer, and now). "Mark as read": the room
        // is read up to what Tom wrote last.
        app.activate()
        XCTAssertTrue(app.buttons["room \(room)"].waitForExistence(timeout: 30), "the rooms, back on screen")
        let chosen = actionOnTheNotification("Mark as read", "notification-mark-as-read")
        let glaze = try await tom.send("Bring the celadon glaze.", to: roomId)
        try await Task.sleep(for: .seconds(4))
        let readBefore = try await tom.receipts(in: roomId)
        XCTAssertFalse(readBefore.contains { $0.user == ivy.userId && $0.event == glaze }, "read while the app was away")
        chosen.tap()
        try await atTheLab("the room read up to what Tom wrote last", seconds: 60) {
            try await tom.receipts(in: roomId).contains { $0.user == ivy.userId && $0.type == "m.read" && $0.event == glaze }
        }
        XCTAssertTrue(notified("New message").waitForNonExistence(timeout: 10), "the notification, once marked as read")
        XCTAssertNotEqual(app.state, .runningForeground, "the app came to the front to mark a room as read")

        // The app, on screen again, is as it was, with what came meanwhile.
        app.activate()
        tap(app.buttons["room \(room)"], until: message("Bring the celadon glaze."), "the conversation, with what Tom wrote")
        XCTAssertTrue(message("Yes, at nine.").exists, "the answer, in the conversation")
        shot("back-after-actions")
        app.navigationBars.buttons.firstMatch.tap()
        XCTAssertTrue(app.buttons["room \(room)"].waitForExistence(timeout: 30), "the rooms again")

        // An answer that cannot go out (Ivy was put out of the room meanwhile) says so, in
        // a notification of its own, in words of the app's: not the refusal as the core or
        // the SDK passes it on ("[403 / M_FORBIDDEN] …", "wrong room state: …"). (Where the
        // server refused it, what it said comes after them: on Android, NotifyTest.)
        try await tom.kick(ivy.userId, from: roomId)
        replyOnTheNotification("Still there?")
        let notSent = notified("Your answer was not sent")
        XCTAssertTrue(notSent.waitForExistence(timeout: 60), "the notification that says so")
        XCTAssertTrue(notSent.label.contains("Your answer was not sent: you may not write in this conversation."),
                      "why, in plain words: \(notSent.label)")
        for code in ["M_FORBIDDEN", "[403", "wrong room state", "Joined"] {
            XCTAssertFalse(notSent.label.contains(code), "the refusal's code: \(notSent.label)")
        }
        shot("answer-not-sent")
        let sent = try await tom.events(in: roomId).contains { ($0["content"] as? [String: Any])?["body"] as? String == "Still there?" }
        XCTAssertFalse(sent, "an answer from someone who is no longer in the room")
    }

    /// An answer from the notification of somebody the user had verified, whose identity changed
    /// since, does not go out: a notification says so, and why; the conversation has it nowhere.
    func testAnAnswerToSomeoneVerifiedWithANewIdentityIsRefused() async throws {
        let lab = try Lab()
        let run = Lab.run
        let me = "ida\(run)"
        let ida = try await lab.register(me, "ida-secret-1", signedIn: true)
        try await lab.register("jan\(run)", "jan-secret-1")
        let jan = try await Peer.signIn(lab, "jan\(run)", "jan-secret-1")
        try await eventually("Jan's device to vouch for itself", seconds: 60) { jan.security?.device == .verified }
        let talk = try await jan.client.startDirectChat(userId: ida.userId)
        let heard = Written()
        let looking = try await jan.client.openTimeline(roomId: talk, listener: heard)

        signInToBeNotified(lab, me, "ida-secret-1", announcing: talk)
        XCTAssertTrue(element("notice Set up recovery").waitForExistence(timeout: 60), "this device vouching for itself")
        let accept = app.buttons.matching(NSPredicate(format: "identifier BEGINSWITH 'accept '")).firstMatch
        XCTAssertTrue(accept.waitForExistence(timeout: 60), "the invitation")
        touch(accept, until: element("composer"), "the conversation")

        // The two verify each other, from the conversation's info.
        touch(app.buttons["room-title"], until: element("verify-direct"), "the conversation's info")
        element("verify-direct").tap()
        try await eventually("the request at Jan", seconds: 60) {
            if case .requested = jan.verification { return true }
            return false
        }
        try await jan.client.acceptVerification()
        XCTAssertTrue(element("verification-compare").waitForExistence(timeout: 60), "the emoji")
        try await eventually("the emoji at Jan") {
            if case .comparing = jan.verification { return true }
            return false
        }
        element("verification-match").tap()
        try await jan.client.confirmVerification()
        XCTAssertTrue(element("verification-done").waitForExistence(timeout: 60), "the outcome")
        element("verification-continue").tap()
        XCTAssertTrue(element("mark-verified").waitForExistence(timeout: 60), "Jan, verified")
        back()

        // Jan starts over with a new identity, and writes.
        if case .password = try await jan.client.resetIdentity() {
            try await jan.client.confirmIdentityReset(password: "jan-secret-1")
        }
        XCTAssertTrue(app.buttons["identity-verify"].waitForExistence(timeout: 60), "the notice in the box's place")
        try await looking.sendText(text: "are you coming?")
        XCTAssertTrue(message("are you coming?").waitForExistence(timeout: 60), "Jan's message")

        try await eventually("Jan sees what is written there") { heard.holds("are you coming?") }

        replyOnTheNotification("On my way.")
        XCTAssertTrue(notified("Your answer was not sent: someone's identity has changed").waitForExistence(timeout: 60), "that it was not sent, and why")
        shot("notification-answer-held")
        XCTAssertFalse(heard.holds("On my way."), "it went to Jan all the same")
        app.activate()
        XCTAssertTrue(app.buttons["identity-verify"].waitForExistence(timeout: 60), "the notice still there")
        XCTAssertFalse(message("On my way.").exists, "it is in the conversation")
    }

    /// The server has accepted the reply, but its response is still on the way when a
    /// second message is announced. Only the earlier delivery and its unread count go.
    func testANotificationDeliveredWhileAnAnswerIsFinishingStaysUnread() async throws {
        let lab = try Lab()
        let proxy = try XCTUnwrap(labProxy(), "the lab proxy from scripts/ios.sh test")
        let run = Lab.run
        let ivy = try await lab.register("ivy\(run)", "ivy-secret-1", signedIn: true)
        let tom = try await lab.register("tom\(run)", "tom-secret-1", signedIn: true)
        let room = "Pottery \(run)"
        let roomId = try await tom.createRoom(named: room, invite: [ivy.userId])
        try await ivy.join(roomId)
        app.launchArguments += ["--announce-arrivals", "--tell-notifications"]
        signInToBeNotified(Lab(through: proxy), "ivy\(run)", "ivy-secret-1", announcing: roomId)
        XCTAssertTrue(app.buttons["room \(room)"].waitForExistence(timeout: 60))

        let first = "The glaze is ready."
        let next = "Bring the red glaze too."
        let reply = "I will bring it \(run)"
        let told = element("notifications-told")
        try await tom.send(first, to: roomId)
        try await eventually("the first message among the delivered notifications") {
            told.exists && told.label.contains(first)
        }

        // Only this test's reply, after the server accepted it. The room is unencrypted.
        let rule = try await askProxy(proxy, "POST", "/_proxy/rules", [
            "action": "hold", "method": "PUT", "path": "/send/m[.]room[.]message/", "body": reply,
            "times": 1, "seconds": 90,
        ]) as? [String: Any]
        let id = try XCTUnwrap(rule?["id"] as? Int)
        let rulePath = "/_proxy/rules/\(id)"
        addTeardownBlock { _ = try await askProxy(proxy, "DELETE", rulePath) }
        func replyIsHeld() async throws -> Bool {
            let rules = try await askProxy(proxy, "GET", "/_proxy/rules") as? [[String: Any]]
            return rules?.contains { $0["id"] as? Int == id && $0["holding"] as? Int == 1 } == true
        }
        replyOnTheNotification(reply)
        try await atTheLab("the reply accepted, with its response still held", replyIsHeld)
        let events = try await tom.events(in: roomId)
        let answer = try XCTUnwrap(events.first {
            $0["sender"] as? String == ivy.userId && ($0["content"] as? [String: Any])?["body"] as? String == reply
        }?["event_id"] as? String)

        try await tom.send(next, to: roomId)
        XCTAssertTrue(notified(next).waitForExistence(timeout: 20), "the new notification while the reply is held")
        app.activate()
        // (The first may have gone already: the app hears its own answer from sync as well, and
        // where that comes in before the next message, nothing waits in the room for a moment.)
        try await eventually("the newer notification delivered before the reply completes") {
            told.exists && told.label.contains(next)
        }
        let stillHeld = try await replyIsHeld()
        XCTAssertTrue(stillHeld, "the newer delivery preceded the release of the reply")
        _ = try await askProxy(proxy, "DELETE", rulePath)
        try await eventually("the old notification cleared with the new one still delivered") {
            told.exists && !told.label.contains(first) && told.label.contains(next)
        }
        try await atTheLab("the read receipt stops at the answer") {
            try await tom.receipts(in: roomId).contains {
                $0.user == ivy.userId && $0.type == "m.read" && $0.event == answer
            }
        }
        shot("notification-after-late-reply")
    }

    /// Where the app is not running, iOS starts it out of sight for an answer: the account
    /// comes back, the words go out, and the app stays out of sight.
    func testAnAnswerFromItsNotificationStartsTheAppOutOfSight() async throws {
        let lab = try Lab()
        let run = Lab.run
        let me = "una\(run)"
        let una = try await lab.register(me, "una-secret-1", signedIn: true)
        let rex = try await lab.register("rex\(run)", "rex-secret-1", signedIn: true)
        let room = "Wheel \(run)"
        let roomId = try await rex.createRoom(named: room, invite: [una.userId])
        try await una.join(roomId)
        try await rex.send("Is the wheel free tomorrow?", to: roomId)
        signInToBeNotified(lab, me, "una-secret-1", announcing: roomId)
        XCTAssertTrue(showing("Is the wheel free tomorrow?").waitForExistence(timeout: 60), "Rex's message, in the list")

        // Ended as it leaves the screen; its notification comes all the same, and is answered.
        replyOnTheNotification("Free after ten.", ending: true)
        try await atTheLab("the answer", seconds: 90) {
            try await rex.events(in: roomId).contains {
                $0["sender"] as? String == una.userId && ($0["content"] as? [String: Any])?["body"] as? String == "Free after ten."
            }
        }
        XCTAssertTrue(notified("New message").waitForNonExistence(timeout: 10), "the notification, once answered")
        XCTAssertNotEqual(app.state, .runningForeground, "the app came to the front for an answer")
        shot("answered-from-nothing")
    }

    /// With two accounts signed in, both in one room, what is chosen on a notification of the
    /// account that is not on screen is done as that account (the one the extension read it
    /// as, `--announce-as` here): its answer goes out as it, and its read receipt moves, not
    /// the other's; the app stays on the account it showed. First with that account not
    /// brought back since the app started, then put aside since, and last with the app
    /// ended, started by iOS out of sight for it.
    func testAnActionOnANotificationOfTheAccountNotShownIsDoneAsThatAccount() async throws {
        let lab = try Lab()
        let run = Lab.run
        let ada = try await lab.register("ada\(run)", "ada-secret-1", signedIn: true)
        let bea = try await lab.register("bea\(run)", "bea-secret-1", signedIn: true)
        let tom = try await lab.register("tom\(run)", "tom-secret-1", signedIn: true)
        let both = "Studio \(run)"
        let roomId = try await tom.createRoom(named: both, invite: [ada.userId, bea.userId])
        try await ada.join(roomId)
        try await bea.join(roomId)
        // (One of each one's own, to know whose rooms are on screen: the room of both is in either.)
        let adas = "Kiln \(run)"
        let beas = "Glaze \(run)"
        _ = try await ada.createRoom(named: adas, invite: [])
        _ = try await bea.createRoom(named: beas, invite: [])
        let asked = try await tom.send("Who fires the kiln tonight?", to: roomId)
        let adaRow = app.buttons["room \(adas)"]
        let beaRow = app.buttons["room \(beas)"]
        let said: ([String: Any]) -> String? = { ($0["content"] as? [String: Any])?["body"] as? String }

        // Ada signed in, with notifications on; Bea added; Ada on screen. The room of both is
        // announced as Bea's whenever the app leaves the screen.
        app.launchArguments += ["--announce-as", bea.userId]
        signInToBeNotified(lab, "ada\(run)", "ada-secret-1", announcing: roomId)
        XCTAssertTrue(adaRow.waitForExistence(timeout: 60), "Ada's room")
        addAccount(lab, "bea\(run)", "bea-secret-1")
        XCTAssertTrue(beaRow.waitForExistence(timeout: 60), "Bea's room, once she is added")
        switchAccount(to: ada.userId, until: adaRow)

        // A new start: Ada on screen, Bea not brought back since.
        let started = app.launchArguments.filter { $0 != "--forget-everything" }
        app.terminate()
        app.launchArguments = started
        app.launch()
        XCTAssertTrue(adaRow.waitForExistence(timeout: 60), "Ada's room, after a new start")
        XCTAssertFalse(beaRow.exists, "Bea's room, with Ada on screen")

        // "Reply" on Bea's notification: the words go to the room as Bea's, not Ada's; Bea's
        // receipt moves, not Ada's; the app stays out of sight.
        replyOnTheNotification("Bea does, at nine.")
        try await atTheLab("the answer, as Bea's", seconds: 60) {
            try await tom.events(in: roomId).contains { said($0) == "Bea does, at nine." }
        }
        let answers = try await tom.events(in: roomId).filter { said($0) == "Bea does, at nine." }
        XCTAssertEqual(answers.compactMap { $0["sender"] as? String }, [bea.userId], "who the answer went out as")
        let answer = answers.first?["event_id"] as? String
        try await atTheLab("Bea's room read up to Tom's message, or her answer") {
            try await tom.receipts(in: roomId).contains {
                $0.user == bea.userId && $0.type == "m.read" && ($0.event == asked || $0.event == answer)
            }
        }
        let readByAda = try await tom.receipts(in: roomId).filter { $0.user == ada.userId }
        XCTAssertFalse(readByAda.contains { $0.event == asked || $0.event == answer }, "Ada's room read, for Bea's answer")
        XCTAssertTrue(notified("New message").waitForNonExistence(timeout: 10), "the notification, once answered")
        XCTAssertNotEqual(app.state, .runningForeground, "the app came to the front for an answer")

        // Back on screen: still Ada.
        app.activate()
        XCTAssertTrue(adaRow.waitForExistence(timeout: 30), "Ada's rooms, back on screen")
        XCTAssertFalse(beaRow.exists, "Bea's room, after answering as her")
        shot("answered-as-the-other-account")

        // "Mark as read" on Bea's notification, of what Tom wrote while the app was away (Bea
        // is put aside now, as she was paused after the answer): Bea's receipt moves to it,
        // and Ada's does not.
        let chosen = actionOnTheNotification("Mark as read", "notification-of-the-other-account")
        let glaze = try await tom.send("Bring the celadon glaze.", to: roomId)
        try await Task.sleep(for: .seconds(4))
        let readBefore = try await tom.receipts(in: roomId)
        XCTAssertFalse(readBefore.contains { $0.event == glaze && $0.user != tom.userId }, "read while the app was away")
        chosen.tap()
        try await atTheLab("Bea's room read up to what Tom wrote last", seconds: 60) {
            try await tom.receipts(in: roomId).contains { $0.user == bea.userId && $0.type == "m.read" && $0.event == glaze }
        }
        let readAfter = try await tom.receipts(in: roomId)
        XCTAssertFalse(readAfter.contains { $0.user == ada.userId && $0.event == glaze }, "Ada's room read, marked as read as Bea")
        XCTAssertTrue(notified("New message").waitForNonExistence(timeout: 10), "the notification, once marked as read")
        XCTAssertNotEqual(app.state, .runningForeground, "the app came to the front to mark a room as read")

        // With the app ended as it leaves the screen, iOS starts it out of sight for the
        // answer: the accounts come back, and Bea's goes out as hers.
        app.activate()
        XCTAssertTrue(adaRow.waitForExistence(timeout: 30), "Ada's rooms, back on screen again")
        replyOnTheNotification("Bea again, from nothing.", ending: true)
        try await atTheLab("the answer, as Bea's, with the app started for it", seconds: 90) {
            try await tom.events(in: roomId).contains { said($0) == "Bea again, from nothing." }
        }
        let again = try await tom.events(in: roomId).filter { said($0) == "Bea again, from nothing." }
        XCTAssertEqual(again.compactMap { $0["sender"] as? String }, [bea.userId], "who the answer from nothing went out as")
        XCTAssertNotEqual(app.state, .runningForeground, "the app came to the front for an answer")

        // Started again: Ada is on screen as she was, and in the room of both she reads what
        // Bea answered, as Bea's.
        app.terminate()
        app.launchArguments = started
        app.launch()
        XCTAssertTrue(adaRow.waitForExistence(timeout: 60), "Ada's room, after the start for the answer")
        XCTAssertFalse(beaRow.exists, "Bea's room, after the start for the answer")
        tap(app.buttons["room \(both)"], until: message("Bea again, from nothing."), "the room of both, in Ada's account")
        XCTAssertTrue(message("Bea does, at nine.").exists, "Bea's first answer, in Ada's account")
        shot("answers-of-the-other-account")
    }

    // MARK: - Helpers of this class

    /// Adds an account from the account's page, through the sign-in form (as AccountsTests
    /// does: the server there is the one signed in to last).
    private func addAccount(_ lab: Lab, _ name: String, _ password: String) {
        openSettings("account")
        let add = element("add-account")
        reach(add, "the way to add an account")
        add.tap()
        let server = app.textFields["server"]
        XCTAssertTrue(server.waitForExistence(timeout: 30), "the sign-in form")
        server.tap()
        server.typeText(String(repeating: XCUIKeyboardKey.delete.rawValue, count: 80) + lab.url)
        app.textFields["username"].tap()
        app.textFields["username"].typeText(name)
        app.secureTextFields["password"].tap()
        app.secureTextFields["password"].typeText(password)
        app.buttons["sign-in"].tap()
        XCTAssertTrue(app.textFields["server"].waitForNonExistence(timeout: 60), "the sign-in form, gone")
        notNowToSavingThePassword()
    }

    /// Puts the account `userId` on screen from the account's page, and waits for `then`.
    private func switchAccount(to userId: String, until then: XCUIElement) {
        openSettings("account")
        let button = element("switch-account \(userId)")
        reach(button, "the way to \(userId)")
        tap(button, until: then, "the rooms of \(userId)")
    }
}

private extension Someone {
    /// Puts someone out of a room this account runs.
    func kick(_ userId: String, from roomId: String) async throws {
        let room = roomId.addingPercentEncoding(withAllowedCharacters: .alphanumerics.union(CharacterSet(charactersIn: "-._~")))!
        _ = try await lab.call("POST", "/_matrix/client/v3/rooms/\(room)/kick", ["user_id": userId], token: token)
    }
}

/// What a peer in a test sees in a conversation (on the core's threads, hence the lock).
private final class Written: TimelineListener, @unchecked Sendable {
    private let lock = NSLock()
    private var latest = ""
    func holds(_ words: String) -> Bool { lock.withLock { latest.contains(words) } }
    func onUpdate(items: [TimelineItem]) { lock.withLock { latest = String(describing: items) } }
}
