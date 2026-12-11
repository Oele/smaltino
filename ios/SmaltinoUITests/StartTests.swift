import XCTest

/// Starting things from the "+" on the room list: a conversation with someone, a room of
/// one's own, and joining a room that is there already.
final class StartTests: AppTest {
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
