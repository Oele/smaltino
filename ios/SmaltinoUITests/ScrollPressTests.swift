import XCTest

/// A scroll that begins on a button is a scroll: the button does nothing as the finger lets
/// go (`scrollEndsPress`, Tokens.swift). In a `ScrollView` in a sheet iOS lets it go off where
/// the finger rested on it for a quarter of a second before it moved, as a hand does.
final class ScrollPressTests: RoomTest {
    /// Draws the page by `dy` with a finger that comes down on the middle of `button`, rests
    /// there a moment, and lets go: slowly, and fast.
    private func scrolls(from button: XCUIElement, by dy: CGFloat, _ what: String, _ after: (String) -> Void) {
        for (velocity, how) in [(XCUIGestureVelocity.slow, "slowly"), (.fast, "fast")] {
            still(button)
            let middle = button.coordinate(withNormalizedOffset: CGVector(dx: 0.5, dy: 0.5))
            middle.press(forDuration: 0.3, thenDragTo: middle.withOffset(CGVector(dx: 0, dy: dy)),
                         withVelocity: velocity, thenHoldForDuration: 0.1)
            settle()
            after("\(what), drawn \(how)")
        }
    }

    /// The security page's rows, and its plain button, on a device that is not verified:
    /// starting over is asked by a touch, or a press let go where it began, never by a scroll.
    func testAScrollOfTheSecurityPageStartsNothingOver() async throws {
        let lab = try Lab()
        let name = "sol\(Lab.run)"
        try await lab.register(name, "sol-secret-1")
        let first = try await Peer.signIn(lab, name, "sol-secret-1")
        try await eventually("the first device to vouch for itself", seconds: 60) { first.security?.device == .verified }
        _ = try await first.client.newRecoveryKey()
        try await eventually("recovery to be set up") { first.security?.recovery == .enabled }

        signIn(lab, name, "sol-secret-1", device: .later)
        let verify = element("notice Verify")
        XCTAssertTrue(verify.waitForExistence(timeout: 60), "word that this device is not verified")
        tap(verify, until: showing("This device is not verified yet."), "the security screen")
        let reset = element("reset-identity")
        reach(reset, "the way to start over")
        let start = app.alerts.buttons["reset-start"].firstMatch
        scrolls(from: reset, by: -150, "the way to start over") { what in
            XCTAssertFalse(start.exists, "\(what): asked for by a scroll")
        }

        // Pressed for a second and let go in place, it counts, as ever; and so does a touch.
        reset.press(forDuration: 1)
        XCTAssertTrue(start.waitForExistence(timeout: 10), "starting over, asked after a long press")
        app.alerts.buttons["Cancel"].firstMatch.tap()
        XCTAssertTrue(start.waitForNonExistence(timeout: 10), "the question, answered")
        reset.tap()
        XCTAssertTrue(start.waitForExistence(timeout: 10), "starting over, asked after a touch")
        start.tap()

        // The way out of it, a button in iOS's own style: over the keyboard, drawn up there.
        let password = app.secureTextFields["reset-password"]
        XCTAssertTrue(password.waitForExistence(timeout: 30), "the password asked for")
        let cancel = app.buttons["Cancel"].firstMatch
        let window = app.windows.firstMatch
        for _ in 0..<4 where !(cancel.isHittable && cancel.frame.maxY < window.frame.height * 0.55) {
            // (From between the rows.)
            let from = showing("Neither of those?").coordinate(withNormalizedOffset: CGVector(dx: 0.5, dy: 0.5))
            from.press(forDuration: 0.05, thenDragTo: from.withOffset(CGVector(dx: 0, dy: -120)), withVelocity: .slow, thenHoldForDuration: 0.3)
            settle()
        }
        scrolls(from: cancel, by: 90, "the way out of starting over") { what in
            XCTAssertTrue(password.exists, "\(what): left by a scroll")
        }
        cancel.tap()
        XCTAssertTrue(password.waitForNonExistence(timeout: 10), "starting over, left")
    }

    /// The security page's filled button: a scroll makes no recovery key.
    func testAScrollFromAFilledButtonDoesNotAnswer() async throws {
        let lab = try Lab()
        let name = "sam\(Lab.run)"
        try await lab.register(name, "sam-secret-1")
        signIn(lab, name, "sam-secret-1")
        openSettings("security")
        let create = element("create-recovery-key")
        tap(element("security"), until: create, "the security screen")
        scrolls(from: create, by: -150, "a recovery key") { what in
            XCTAssertTrue(create.exists && create.isEnabled && create.label == "Create recovery key", "\(what): made by a scroll")
        }
        create.tap()
        XCTAssertTrue(element("recovery-key").waitForExistence(timeout: 60), "a recovery key, made by a touch")
    }

    /// Every emoji, for a reaction, in a sheet: a scroll that begins on one gives none.
    func testAScrollThroughTheEmojiGivesNoReaction() async throws {
        let lab = try Lab()
        let run = Lab.run
        let me = "sue\(run)"
        let mine = try await lab.register(me, "sue-secret-1", signedIn: true)
        let quin = try await lab.register("quin\(run)", "quin-secret-1", signedIn: true)
        let room = "Scrolls \(run)"
        let roomId = try await quin.createRoom(named: room, invite: [mine.userId])
        let said = "the glaze ran off the shelf"
        _ = try await quin.send(said, to: roomId)
        signIn(lab, me, "sue-secret-1")
        accept(room, saying: said)
        press(message(said), until: element("react-more"), "the way to more reactions")
        let search = element("emoji-search")
        tap(element("react-more"), until: search, "every emoji, to pick from")
        XCTAssertTrue(app.buttons["grinning face"].waitForExistence(timeout: 30), "the emoji, group after group")
        settle()

        let window = app.windows.firstMatch.frame
        // (The sheet first, which comes half up and is drawn up whole; then the emoji in it.)
        for (velocity, how) in [(XCUIGestureVelocity.fast, "the sheet drawn up"), (.slow, "the emoji drawn slowly"), (.fast, "the emoji drawn fast")] {
            let one = try anEmoji(in: window)
            let name = one.label, stood = one.frame
            let middle = app.coordinate(withNormalizedOffset: .zero).withOffset(CGVector(dx: stood.midX, dy: stood.midY))
            middle.press(forDuration: 0.3, thenDragTo: middle.withOffset(CGVector(dx: 0, dy: -150)), withVelocity: velocity, thenHoldForDuration: 0.1)
            settle()
            XCTAssertTrue(search.exists, "\(how) from \(name): given by a scroll")
            // (Scrolled far, it is no longer laid out.)
            let now = app.buttons[name].firstMatch
            let moved = now.exists ? stood.minY - now.frame.minY : window.height
            XCTAssertGreaterThan(moved, 60, "\(how) from \(name): moved")
        }
        let before = try await quin.events(in: roomId).filter { $0["type"] as? String == "m.reaction" }
        XCTAssertTrue(before.isEmpty, "no reaction from a scroll")

        try anEmoji(in: window).tap()
        XCTAssertTrue(element("reaction").waitForExistence(timeout: 30), "a reaction, given by a touch")
    }

    /// One of the emoji low on the screen, whichever stands there.
    private func anEmoji(in window: CGRect) throws -> XCUIElement {
        try XCTUnwrap(app.buttons.matching(identifier: "emoji").allElementsBoundByIndex
            .first { $0.frame.minY > window.height * 0.6 && $0.isHittable }, "an emoji to touch")
    }
}
