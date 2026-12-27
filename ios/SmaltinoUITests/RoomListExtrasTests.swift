import XCTest

/// What the room list offers beyond a room's name and last message, as Element X has it: an
/// invitation answered on its row (each answer named with the room to VoiceOver), and opened
/// at a touch, with what the room is (how many are in it, its topic) and who invited; a muted
/// room marked so; a count that names the user reading apart from a plain one ("@"); and a
/// filter that leaves nothing, with the way back to all of them. As on Android and the web.
/// (Here also: who invited, copied from the row's menu after a long press; and an invitation
/// found by its name in the search, opened there as from the list.)
final class RoomListExtrasTests: RoomListTest {
    func testInvitationsAreAnsweredInTheListAndOpenedWithWhatTheRoomIs() async throws {
        let lab = try Lab()
        let run = Lab.run
        let me = "liv\(run)"
        let mine = try await lab.register(me, "liv-secret-1", signedIn: true)
        let moe = try await lab.register("moe\(run)", "moe-secret-1", signedIn: true)
        let ned = try await lab.register("ned\(run)", "ned-secret-1", signedIn: true)
        // A room of two with a topic, which Liv is invited to; one to accept from its row; and
        // one to decline when opened.
        let kiln = "Kiln rota \(run)"
        let topic = "Who fires the kiln on which day"
        let kilnId = try await moe.createRoom(named: kiln, invite: [ned.userId], topic: topic)
        try await ned.join(kilnId)
        try await moe.invite(mine.userId, to: kilnId)
        let shelf = "Glaze shelf \(run)"
        let shelfId = try await moe.createRoom(named: shelf, invite: [mine.userId])
        try await moe.send("the shelf is cleared", to: shelfId)
        let spare = "Spare wheel \(run)"
        _ = try await moe.createRoom(named: spare, invite: [mine.userId])

        signIn(lab, me, "liv-secret-1")
        expandSection("Invites")
        // Each answer on the row says which room it answers.
        let accept = app.buttons["accept \(kiln)"]
        XCTAssertTrue(accept.waitForExistence(timeout: 60), "the invitation to \(kiln)")
        XCTAssertEqual(accept.label, "Accept: \(kiln)")
        XCTAssertEqual(app.buttons["decline \(kiln)"].label, "Decline: \(kiln)")
        XCTAssertFalse(app.buttons["decline-ignore \(kiln)"].exists, "the other answers are in a menu")
        XCTAssertEqual(app.buttons["invitation-more \(kiln)"].label, "More about \(kiln)")
        XCTAssertTrue(app.buttons["accept \(spare)"].waitForExistence(timeout: 60), "the invitation to \(spare)")
        shot("extras-invitation-rows")

        // Opened from its row: its name, how many are in it, its topic, and who invited, by
        // name and by Matrix ID.
        tap(app.buttons["invitation \(kiln)"], until: element("invitation-view"), "the invitation, opened")
        let declineAt = element("invitation-decline").frame.minY
        XCTAssertEqual(element("invitation-name").label, kiln)
        wait(element("invitation-members"), says: "2 people", "how many are in it", seconds: 30)
        // (Its line was kept free: a finger on its way to an answer still finds it there.)
        XCTAssertEqual(element("invitation-decline").frame.minY, declineAt, accuracy: 1, "the answers where they were")
        XCTAssertEqual(element("invitation-topic").label, topic)
        let by = element("invited-by")
        XCTAssertTrue(by.label.contains("Invited by"), "who invited, under its heading: \(by.label)")
        XCTAssertTrue(by.label.contains("moe\(run)"), "who invited, by name: \(by.label)")
        XCTAssertTrue(by.label.contains(moe.userId), "who invited, by Matrix ID: \(by.label)")
        XCTAssertTrue(element("invitation-accept").exists && element("invitation-decline").exists
                      && element("invitation-decline-ignore").exists, "the answers")
        shot("extras-invitation-view")
        back()

        // Who invited, by Matrix ID, copied from the row's menu after a long press (pasted
        // into the conversation once it is accepted, below).
        app.buttons["invitation \(kiln)"].press(forDuration: 1.2)
        let copy = app.buttons.matching(NSPredicate(format: "identifier == 'copy-inviter' OR label == 'Copy'")).firstMatch
        XCTAssertTrue(copy.waitForExistence(timeout: 10), "Copy, in the invitation's menu")
        shot("extras-invitation-copy")
        copy.tap()
        XCTAssertTrue(copy.waitForNonExistence(timeout: 10), "the menu, closed")

        // Found by its name in the search, the invitation opens there as from the list: what
        // the room is, and who invited.
        tap(app.buttons["search-open"], until: element("search"), "the search")
        let box = element("search")
        box.tap()
        box.typeText(kiln + "\n")
        let found = app.buttons["invitation \(kiln)"]
        XCTAssertTrue(found.waitForExistence(timeout: 30), "the invitation, found by its name")
        tap(found, until: element("invitation-view"), "the invitation, opened from the search")
        XCTAssertEqual(element("invitation-name").label, kiln)
        XCTAssertTrue(element("invited-by").label.contains(moe.userId), "who invited, opened from the search")
        app.navigationBars.buttons.firstMatch.tap()
        XCTAssertTrue(box.waitForExistence(timeout: 30), "back to the search")
        back()

        // Another opened and declined there: back to the list, without it.
        tap(app.buttons["invitation \(spare)"], until: element("invitation-view"), "the second invitation, opened")
        // (Its answers move down as the server says how many are in it.)
        XCTAssertTrue(element("invitation-members").waitForExistence(timeout: 30), "how many are in it")
        element("invitation-decline").tap()
        XCTAssertTrue(app.buttons["start"].waitForExistence(timeout: 30), "the list again, once declined")
        XCTAssertTrue(app.buttons["accept \(spare)"].waitForNonExistence(timeout: 30), "the declined invitation, gone")

        // Accepted from its row: the conversation opens.
        tap(app.buttons["accept \(shelf)"], until: message("the shelf is cleared"), "accepted from its row")
        back()
        // Accepted from the opened invitation: the conversation stands in its place.
        tap(app.buttons["invitation \(kiln)"], until: element("invitation-view"), "the invitation, opened again")
        tap(element("invitation-accept"), until: element("composer"), "accepted, the conversation")
        // What was copied from its row: who invited, by Matrix ID.
        let composer = element("composer")
        composer.tap()
        let paste = app.menuItems["Paste"]
        for _ in 0..<4 where !paste.exists {
            composer.tap()
            _ = paste.waitForExistence(timeout: 3)
        }
        XCTAssertTrue(paste.exists, "Paste, in iOS's menu")
        paste.tap()
        try await eventually("who invited, as copied") { (composer.value as? String ?? "").contains(moe.userId) }
        composer.typeText(String(repeating: XCUIKeyboardKey.delete.rawValue, count: moe.userId.count + 8))
        back()

        // Muted from its menu: its row says so.
        let shelfRow = app.buttons["room \(shelf)"]
        XCTAssertTrue(shelfRow.waitForExistence(timeout: 30), "the accepted room in the list")
        wait(shelfRow, says: "Muted", not: true, "not muted yet")
        hear(shelf, "mute", says: "Mute", ticked: "default")
        wait(shelfRow, says: "Muted", "the muted room, marked")

        // Named in a message: the count reads apart from a plain one.
        let kilnRow = app.buttons["room \(kiln)"]
        XCTAssertTrue(kilnRow.waitForExistence(timeout: 30), "the room in the list")
        let html = "<a href=\"https://matrix.to/#/\(mine.userId)\">\(me)</a>, your turn on Friday"
        try await moe.send("\(me), your turn on Friday", html: html, mentioning: [mine.userId], to: kilnId)
        wait(kilnRow, says: "1 unread, with a mention of you", "the count of a mention", seconds: 60)
        shot("extras-muted-and-mention")

        // Show all clears the combination in one go.
        chooseRoomFilter("Rooms")
        chooseRoomFilter("Favourites")
        let none = element("rooms-filtered-none")
        XCTAssertTrue(none.waitForExistence(timeout: 30), "nothing among the favourites: said so")
        XCTAssertTrue(showing("No conversations match this filter.").exists)
        let showAll = app.buttons["empty-action"]
        XCTAssertTrue(showAll.waitForExistence(timeout: 10), "the way back to all")
        XCTAssertEqual(showAll.label, "Show all")
        shot("extras-filter-empty")
        showAll.tap()
        XCTAssertTrue(app.buttons["conversation-filter-clear"].waitForNonExistence(timeout: 10))
        XCTAssertFalse(roomFilter("Rooms").isSelected || roomFilter("Favourites").isSelected)
        XCTAssertTrue(kilnRow.waitForExistence(timeout: 30) && shelfRow.exists, "the rooms again")
    }
}
