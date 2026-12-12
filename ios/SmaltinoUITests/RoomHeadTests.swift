import XCTest

/// The head of a room's info, as Element X has it: round buttons under the room's name (Mute
/// or Unmute, the room's call, Invite, Share), editing and the link in the bar; and in a
/// conversation of two, inviting a third and verifying the other person from there.
final class RoomHeadTests: RoomTest {
    private let heads = ["head-mute", "head-unmute", "head-call", "invite", "head-share"]

    /// The round buttons shown now, from the start of the line.
    private func shownHeads() -> [String] {
        heads.filter { element($0).exists }.sorted { element($0).frame.minX < element($1).frame.minX }
    }

    /// Accepts the one invitation in the list, whatever it is called (a conversation of two is
    /// called by who asked).
    private func acceptTheInvitation() {
        expandSection("Invites")
        let accept = app.buttons.matching(NSPredicate(format: "identifier BEGINSWITH 'accept '")).firstMatch
        XCTAssertTrue(accept.waitForExistence(timeout: 60), "the invitation")
        touch(accept, until: element("composer"), "the conversation")
    }

    func testTheHeadMutesCallsInvitesAndShares() async throws {
        let lab = try Lab()
        let run = Lab.run
        let me = "ida\(run)"
        try await lab.register(me, "ida-secret-1")
        let mine = try await lab.login(me, "ida-secret-1")
        let jon = try await lab.register("jon\(run)", "jon-secret-1", signedIn: true)
        let room = "Glaze lab \(run)"
        let roomId = try await jon.createRoom(named: room, invite: [mine.userId], anyoneInvites: true)
        try await jon.send("welcome", to: roomId)

        app.launchArguments += ["--no-microphone"]
        signIn(lab, me, "ida-secret-1")
        accept(room, saying: "welcome")
        touch(app.buttons["room-title"], until: element("head-share"), "the room's info, with its head")
        XCTAssertTrue(element("invite").waitForExistence(timeout: 30), "inviting, as anyone may here")
        XCTAssertEqual(shownHeads(), ["head-mute", "head-call", "invite", "head-share"], "the head's buttons, in Element X's order")
        // On one line, under the name.
        let middles = Set(["head-mute", "head-call", "invite", "head-share"].map { Int(element($0).frame.midY.rounded()) })
        XCTAssertEqual(middles.count, 1, "one line: \(middles)")
        XCTAssertLessThan(element("room-name").frame.maxY, element("head-mute").frame.minY, "under the name")
        XCTAssertEqual(element("head-mute").label, "Mute")
        XCTAssertEqual(element("head-call").label, "Call")
        XCTAssertEqual(element("invite").label, "Invite")
        XCTAssertEqual(element("head-share").label, "Share")
        // The link, in the bar. (Editing too, for who runs the room: not ida.)
        XCTAssertTrue(app.navigationBars.buttons["copy-link"].exists, "the link, in the bar")
        XCTAssertFalse(element("edit-room").exists, "no editing for a member")
        shot("room-head")

        // Muted from the head: the choice under it follows, and the server keeps it; the
        // button becomes Unmute.
        element("head-mute").tap()
        XCTAssertTrue(element("head-unmute").waitForExistence(timeout: 30), "Unmute, in the head")
        XCTAssertEqual(element("head-unmute").label, "Unmute")
        try await eventually("the room muted, at the server") { await mine.pushRule("override", roomId) != nil }
        app.swipeUp()
        chosen(element("hear-mute"), "muted, in the choice under it")
        app.swipeDown()
        // Unmuted: as the account has a room of its kind, every message; no rule of its own.
        element("head-unmute").tap()
        XCTAssertTrue(element("head-mute").waitForExistence(timeout: 30), "Mute again, in the head")
        try await eventually("the room unmuted, at the server") { await mine.pushRule("override", roomId) == nil }
        app.swipeUp()
        chosen(element("hear-all"), "every message heard again")
        // Muted from the choice: the head follows.
        element("hear-mute").tap()
        chosen(element("hear-mute"), "muted, from the choice")
        app.swipeDown()
        XCTAssertTrue(element("head-unmute").waitForExistence(timeout: 30), "Unmute, in the head, after the choice")
        element("head-unmute").tap()
        XCTAssertTrue(element("head-mute").waitForExistence(timeout: 30), "Mute, in the head")

        // Shared through the system's sheet.
        element("head-share").tap()
        let sheet = app.otherElements["ActivityListView"]
        XCTAssertTrue(sheet.waitForExistence(timeout: 30), "the system's sheet for sharing")
        shot("room-head-share")
        // (A popover by the button since iOS 26, put away by a touch beside it; a sheet before,
        // with a button to close it.)
        let close = app.buttons["Close"]
        if close.exists && close.isHittable {
            close.tap()
        } else {
            app.coordinate(withNormalizedOffset: CGVector(dx: 0.5, dy: 0.1)).tap()
        }
        XCTAssertTrue(sheet.waitForNonExistence(timeout: 30), "the sheet put away")
        // The link copied, from the bar.
        app.navigationBars.buttons["copy-link"].tap()
        XCTAssertTrue(showing("Link copied.").waitForExistence(timeout: 30), "word that the link was copied")
        // Invite leads to the invitation.
        element("invite").tap()
        XCTAssertTrue(element("people").waitForExistence(timeout: 30), "the field for whom to invite")
        app.swipeDown(velocity: .fast)
        XCTAssertTrue(element("head-call").waitForExistence(timeout: 30), "the info again")

        // The call, begun from here as from the conversation: its own screen, over everything.
        guard let port = ProcessInfo.processInfo.environment["SMALTINO_SFU"], !port.isEmpty else { return }
        element("head-call").tap()
        let screen = element("call-screen")
        try await eventually("the call's own screen", seconds: 30) { screen.exists }
        let out = element("call-leave")
        XCTAssertTrue(out.waitForExistence(timeout: 30), "the way out of the call")
        out.tap()
        try await eventually("the call's screen gone", seconds: 30) { !screen.exists }
    }

    /// A conversation of two invites a third from its info, as a room does.
    func testAThirdIsInvitedFromAConversationOfTwo() async throws {
        let lab = try Lab()
        let run = Lab.run
        let me = "ida\(run)"
        let mine = try await lab.register(me, "ida-secret-1")
        try await lab.register("jon\(run)", "jon-secret-1")
        let kim = try await lab.register("kim\(run)", "kim-secret-1", signedIn: true)
        let jon = try await Peer.signIn(lab, "jon\(run)", "jon-secret-1")
        let talk = try await jon.client.startDirectChat(userId: mine.userId)

        signIn(lab, me, "ida-secret-1")
        acceptTheInvitation()
        touch(app.buttons["room-title"], until: element("direct-person"), "the conversation's info, about jon")
        let invite = element("invite")
        XCTAssertTrue(invite.waitForExistence(timeout: 30), "inviting, in a conversation of two")
        invite.tap()
        write(kim.userId, in: "people")
        touch(found("kim\(run)"), until: showing("Invited kim\(run)."), "word that kim was invited")
        try await eventually("the invitation, at kim") { try await kim.invitations().contains(talk) }
    }
}
