import XCTest

/// Starting things from the "+" on the room list: a conversation with someone, a room of
/// one's own, and joining a room that is there already.
final class StartTests: AppTest {
    /// Share the app itself from a filtered list. Cancel once, then use only iOS's Copy.
    func testThePlusSharesOnlyThePublicAppLink() async throws {
        let lab = try Lab()
        let me = "mia\(Lab.run)"
        let mine = try await lab.register(me, "mia-secret-1", signedIn: true)
        signIn(lab, me, "mia-secret-1")
        let empty = showing("No conversations yet.")
        XCTAssertTrue(empty.waitForExistence(timeout: 60))
        chooseRoomFilter("Unread")
        let filtered = showing("No conversations match this filter.")
        XCTAssertTrue(filtered.waitForExistence(timeout: 30))

        let invite = app.buttons["start-invite"]
        tap(app.buttons["start"], until: invite, "what the + offers")
        XCTAssertEqual(invite.label, "Invite people to Smaltino")
        for kind in ["person", "room", "space", "join"] {
            let neighbor = app.buttons["start-\(kind)"]
            XCTAssertTrue(neighbor.isHittable)
            XCTAssertLessThan(neighbor.frame.midY, invite.frame.midY)
        }
        shot("invite-app-menu")
        invite.tap()
        let sheet = app.otherElements["ActivityListView"]
        XCTAssertTrue(sheet.waitForExistence(timeout: 30))
        shot("invite-app-share")
        let close = app.buttons["Close"]
        if close.exists && close.isHittable {
            close.tap()
        } else {
            // Dismiss the popover above the bottom bar by touching outside it.
            app.coordinate(withNormalizedOffset: CGVector(dx: 0.5, dy: 0.1)).tap()
        }
        XCTAssertTrue(sheet.waitForNonExistence(timeout: 30))
        XCTAssertTrue(filtered.waitForExistence(timeout: 30))
        XCTAssertTrue(roomFilter("Unread").isSelected)

        UIPasteboard.general.string = "before sharing"
        start("invite")
        XCTAssertTrue(sheet.waitForExistence(timeout: 30))
        let copy = app.descendants(matching: .any).matching(NSPredicate(
            format: "identifier == 'com.apple.UIKit.activity.CopyToPasteboard' OR label == 'Copy'")).firstMatch
        XCTAssertTrue(copy.waitForExistence(timeout: 30))
        copy.tap()
        XCTAssertTrue(sheet.waitForNonExistence(timeout: 30))
        XCTAssertTrue(filtered.waitForExistence(timeout: 30))
        XCTAssertTrue(roomFilter("Unread").isSelected)

        // Paste in a local field. Never open the link, send anything or submit the form.
        start("room")
        let field = element("room-name")
        XCTAssertTrue(field.waitForExistence(timeout: 30))
        field.tap()
        let paste = app.menuItems["Paste"]
        for _ in 0..<3 where !paste.exists {
            field.press(forDuration: 1.2)
            _ = paste.waitForExistence(timeout: 5)
        }
        XCTAssertTrue(paste.exists)
        paste.tap()
        try await eventually("the exact public URL") { field.value as? String == "https://smaltino.org/" }
        shot("invite-app-copied")
        element("cancel").tap()
        XCTAssertTrue(filtered.waitForExistence(timeout: 30))
        clearRoomFilters()
        XCTAssertTrue(empty.waitForExistence(timeout: 30))
        let joined = try await mine.joinedRooms()
        XCTAssertTrue(joined.isEmpty)
    }

    func testAChatARoomAndJoiningOneFromThePlus() async throws {
        let lab = try Lab()
        let run = Lab.run
        let me = "mia\(run)"
        try await lab.register(me, "mia-secret-1")
        let ned = try await lab.register("ned\(run)", "ned-secret-1", signedIn: true)
        try await lab.register("oda\(run)", "oda-secret-1")
        let server = ned.userId.split(separator: ":", maxSplits: 1)[1]
        let kiln = try await ned.createPublicRoom(named: "Kiln \(run)", alias: "kiln\(run)")
        try await ned.send("the kiln is free on Friday", to: kiln)

        signIn(lab, me, "mia-secret-1")
        XCTAssertTrue(showing("No conversations yet.").waitForExistence(timeout: 60), "an empty room list")

        // A conversation with someone found by their address: it opens, and they are invited.
        // (By address: a server's directory need not know someone who is in no room yet.)
        // Each sheet from the "+" has its field ready to type in, untouched.
        start("person")
        writeAtOnce("@ned\(run):\(server)", in: "people")
        tap(found("ned\(run)"), until: element("composer"), "the conversation with Ned")
        try await eventually("Ned is invited to talk") { try await ned.invitations().count == 1 }
        shot("direct")
        back()

        // A room of one's own, with a name, and someone invited as it is made.
        start("room")
        writeAtOnce("Kiln rota", in: "room-name")
        write("@oda\(run):\(server)", in: "people")
        tap(found("oda\(run)"), until: app.buttons["Do not invite oda\(run)"], "Oda among those to invite")
        shot("new-room")
        tap(app.buttons["create-room"], until: element("composer"), "the new room")
        XCTAssertTrue(app.navigationBars["Kiln rota"].waitForExistence(timeout: 30), "its name over it")
        back()

        // A room that is there already, by its address: what it is, and then in it.
        start("join")
        writeAtOnce("#kiln\(run):\(server)", in: "join-sought")
        XCTAssertTrue(element("room-preview").waitForExistence(timeout: 30), "what the room is, before joining")
        shot("join")
        tap(app.buttons["join-address"], until: message("the kiln is free on Friday"), "the room, joined")
        back()
        XCTAssertTrue(app.buttons["room Kiln \(run)"].waitForExistence(timeout: 30), "the joined room in the list")
        XCTAssertTrue(app.buttons["room Kiln rota"].exists, "the new room in the list")
    }

    /// Chooses `kind` from the "+" over the room list.
    private func start(_ kind: String) {
        let plus = app.buttons["start"]
        XCTAssertTrue(plus.waitForExistence(timeout: 30), "the + over the rooms")
        let choice = app.buttons["start-\(kind)"]
        tap(plus, until: choice, "what the + starts")
        choice.tap()
    }

    /// Back from a conversation to the rooms.
    private func back() {
        app.navigationBars.buttons.firstMatch.tap()
        XCTAssertTrue(app.buttons["start"].waitForExistence(timeout: 30), "the room list again")
    }
}
