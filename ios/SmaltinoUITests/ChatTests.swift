import XCTest

/// Signing in, being invited, joining and talking; coming back after a restart; signing out.
final class ChatTests: AppTest {
    func testSignInJoinTalkRestartAndSignOut() async throws {
        let lab = try Lab()
        let run = Lab.run
        let me = "ari\(run)"
        try await lab.register(me, "ari-secret-1")
        let bo = try await lab.register("bo\(run)", "bo-secret-1", signedIn: true)
        let myId = "@\(me):\(bo.userId.split(separator: ":", maxSplits: 1)[1])"
        let room = "Tea \(run)"
        let roomId = try await bo.createRoom(named: room, invite: [myId])
        try await bo.send("Hello from Bo, see www.example.org/tea.", to: roomId)

        signIn(lab, me, "ari-secret-1")

        // The invitation, among the rooms; accepting it opens the conversation.
        expandSection("Invites")
        let accept = app.buttons["accept \(room)"]
        XCTAssertTrue(accept.waitForExistence(timeout: 60), "the invitation to \(room)")
        shot("invited")
        tap(accept, until: message("Hello from Bo"), "Bo's message")

        let composer = element("composer")
        composer.tap()
        composer.typeText("Hi Bo, from an iPhone")
        app.buttons["send"].tap()
        XCTAssertTrue(message("Hi Bo, from an iPhone").waitForExistence(timeout: 30), "the message sent")
        try await eventually("Bo receives it") {
            try await bo.messages(in: roomId).contains("Hi Bo, from an iPhone")
        }
        shot("conversation")

        // Who is typing: Bo, said above the box; and Ari, told to the room while writing,
        // until it is sent.
        try await bo.typing(true, in: roomId)
        let typing = element("typing")
        XCTAssertTrue(typing.waitForExistence(timeout: 30), "Bo typing")
        XCTAssertEqual(typing.label, "bo\(run) is typing")
        shot("typing")
        try await bo.typing(false, in: roomId)
        XCTAssertTrue(typing.waitForNonExistence(timeout: 30), "Bo no longer typing")
        composer.tap()
        composer.typeText("And tea")
        try await eventually("Bo sees Ari typing") { try await bo.typists(in: roomId).contains(myId) }
        app.buttons["send"].tap()
        try await eventually("Ari no longer typing once it is sent") { try await !bo.typists(in: roomId).contains(myId) }

        // Started again, the app comes back signed in, from what the keychain kept, and in
        // the conversation that was open.
        app.terminate()
        app.launchArguments = []
        app.launch()
        XCTAssertTrue(message("Hi Bo, from an iPhone").waitForExistence(timeout: 60), "the conversation that was open, after a restart")
        app.navigationBars.buttons.firstMatch.tap()
        let row = app.buttons["room \(room)"]
        XCTAssertTrue(row.waitForExistence(timeout: 60), "the room, after a restart")
        shot("rooms")

        // And after an update, which is a restart with the app's files moved to another
        // folder: the sign-in is still there, with its conversation.
        app.terminate()
        app.launchArguments = ["--files-moved"]
        app.launch()
        XCTAssertTrue(row.waitForExistence(timeout: 60), "the room, after an update moved the app's files")
        shot("after-update")
        tap(row, until: message("Hi Bo, from an iPhone"), "the conversation, after an update")
        app.navigationBars.buttons.firstMatch.tap()
        stillSignedIn("the rooms again, after an update")

        // Signed out, it forgets the account: started again, it asks for a sign-in.
        openAccount()
        signOutHere()
        XCTAssertTrue(app.textFields["server"].waitForExistence(timeout: 30), "the sign-in form after signing out")
        app.terminate()
        app.launch()
        XCTAssertTrue(app.textFields["server"].waitForExistence(timeout: 30), "the sign-in form after a restart")
    }

    /// The rooms are on screen, `what`. Where the sign-in form is instead, the test fails with
    /// what the form says, and a picture of it: that the server signed this device out ("This
    /// device was signed out"), that what was kept could not be read, or nothing (no account
    /// was found kept).
    private func stillSignedIn(_ what: String) {
        if app.buttons["account"].waitForExistence(timeout: 30) { return }
        shot("not-signed-in")
        let notice = element("sign-in-problem")
        let seen = !app.buttons["sign-in"].exists ? "neither they nor the sign-in form"
            : notice.exists ? "the sign-in form, which says: \(notice.label)" : "the sign-in form, which says nothing"
        XCTFail("\(what): \(seen)")
    }

    /// The reading view: the conversation as one column of words, without grounds, lines of
    /// narration or the box to write in; switched in the room's bar, kept for the room over a
    /// new start of the app, and switched off again there. As on the web and Android.
    func testTheReadingViewShowsTheConversationAsAColumnOfWords() async throws {
        let lab = try Lab()
        let run = Lab.run
        let me = "kit\(run)"
        try await lab.register(me, "kit-secret-1")
        let lou = try await lab.register("lou\(run)", "lou-secret-1", signedIn: true)
        let myId = "@\(me):\(lou.userId.split(separator: ":", maxSplits: 1)[1])"
        let room = "Glaze \(run)"
        let roomId = try await lou.createRoom(named: room, invite: [myId])
        try await lou.send("the glaze came out blue", to: roomId)

        signIn(lab, me, "kit-secret-1")
        expandSection("Invites")
        let accept = app.buttons["accept \(room)"]
        XCTAssertTrue(accept.waitForExistence(timeout: 60), "the invitation to \(room)")
        tap(accept, until: message("the glaze came out blue"), "Lou's message")
        try await lou.send("and the rim crazed", to: roomId)
        XCTAssertTrue(message("and the rim crazed").waitForExistence(timeout: 30), "Lou's second message")
        let composer = element("composer")
        composer.tap()
        composer.typeText("show me tomorrow")
        app.buttons["send"].tap()
        XCTAssertTrue(message("show me tomorrow").waitForExistence(timeout: 30), "Kit's answer")

        // Off at first; the book in the bar switches it on.
        let book = app.buttons["reading-view"]
        XCTAssertFalse(book.isSelected, "the reading view is off at first")
        tap(book, until: element("reading-entry"), "the reading view")
        XCTAssertTrue(book.isSelected, "the book says it is on")
        // Who speaks, once for each turn; no line of narration; nothing to write in.
        let speakers = app.staticTexts.matching(identifier: "reading-who").allElementsBoundByIndex.map(\.label)
        XCTAssertEqual(speakers, ["lou\(run)", me])
        XCTAssertTrue(showing("and the rim crazed").exists, "what Lou said, in the reading view")
        XCTAssertFalse(showing("\(me) joined").exists, "no line of narration")
        XCTAssertFalse(composer.exists, "no box to write in")
        shot("reading")

        // Kept for the room over a new start, which comes back to the conversation that was
        // open; off again with the same button.
        app.terminate()
        app.launchArguments = []
        app.launch()
        XCTAssertTrue(element("reading-entry").waitForExistence(timeout: 60), "the reading view, still, after a restart")
        tap(book, until: composer, "the box again")
    }

    /// From further up in a conversation, sending a message brings the reader to the latest
    /// one; writing it moves nothing. As in Element, and as on the web and Android.
    func testSendingAMessageLeadsToTheLatestAndWritingOneMovesNothing() async throws {
        let lab = try Lab()
        let run = Lab.run
        let me = "zia\(run)"
        try await lab.register(me, "zia-secret-1")
        let otto = try await lab.register("otto\(run)", "otto-secret-1", signedIn: true)
        let myId = "@\(me):\(otto.userId.split(separator: ":", maxSplits: 1)[1])"
        let room = "Shelves \(run)"
        let roomId = try await otto.createRoom(named: room, invite: [myId])
        // More is said than the screen holds.
        for n in 1...40 { try await otto.send("shelf \(n) of forty is full", to: roomId) }

        signIn(lab, me, "zia-secret-1")
        expandSection("Invites")
        let accept = app.buttons["accept \(room)"]
        XCTAssertTrue(accept.waitForExistence(timeout: 60), "the invitation to \(room)")
        let last = message("shelf 40 of forty is full")
        tap(accept, until: last, "the last of Otto's messages")

        // With the keyboard there, Zia goes back up. What she writes there moves nothing:
        // she may be looking something up for it.
        let composer = element("composer")
        composer.tap()
        try await eventually("the latest in sight over the keyboard") { inSight(last) }
        goUp(from: composer)
        composer.tap()
        XCTAssertFalse(inSight(last), "further up, the latest is out of sight")
        composer.typeText("a full shelf then")
        XCTAssertFalse(inSight(last), "still further up while she writes")

        // Sent, it brings her to the latest message: there it is, hers. (Where it is not, a
        // picture of where the conversation stands instead.)
        app.buttons["send"].tap()
        let sent = message("a full shelf then")
        let until = Date().addingTimeInterval(30)
        while !inSight(sent) && Date() < until {
            notNowToSavingThePassword(seconds: 0)
            try await Task.sleep(for: .milliseconds(500))
        }
        if !inSight(sent) { shot("not-in-sight") }
        XCTAssertTrue(inSight(sent), "what she sent in sight, within 30 s")
        shot("latest-after-sending")
    }

    /// Whether `element` is on the screen where a finger could reach it: not scrolled out of
    /// sight, nor under the box or the keyboard.
    private func inSight(_ element: XCUIElement) -> Bool {
        element.exists && element.isHittable
    }

    /// Draws the conversation down under a finger, towards what was said before, a few times
    /// over. The finger stays above the box: drawn on into the keyboard it would put that away.
    private func goUp(from composer: XCUIElement) {
        let box = composer.coordinate(withNormalizedOffset: CGVector(dx: 0.5, dy: 0))
        for _ in 0..<3 {
            box.withOffset(CGVector(dx: 0, dy: -220)).press(forDuration: 0.1, thenDragTo: box.withOffset(CGVector(dx: 0, dy: -40)))
        }
    }
}
