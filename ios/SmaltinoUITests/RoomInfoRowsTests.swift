import XCTest

/// The rows of a room's info that Element X has: its polls, on a page of their own; who asks
/// to join, for those who may let them in; the room's address and its ID, copied with a
/// touch; a long topic folded to its first lines; and marking the room as unread, which
/// leaves it for the list. As on Android (RoomInfoRowsTest) and the web ("room info: …").
final class RoomInfoRowsTests: FurnitureTest {
    /// The room's polls, from its info: the one still open under "Ongoing", the ended one
    /// under "Ended", each with who asked it; a touch goes to it in the conversation.
    func testThePollsOfARoom() async throws {
        let lab = try Lab()
        let run = Lab.run
        let me = "zoe\(run)"
        try await lab.register(me, "zoe-secret-1")
        let yke = try await lab.register("yke\(run)", "yke-secret-1", signedIn: true)
        let myId = "@\(me):\(yke.server)"
        let room = "Kiln day \(run)"
        let roomId = try await yke.createRoom(named: room, invite: [myId])
        // One asked and ended, one asked and still open; then more than the screen holds.
        let day = try await yke.ask("Which day?", in: roomId)
        try await yke.sendEvent("org.matrix.msc3381.poll.end", [
            "m.relates_to": ["rel_type": "m.reference", "event_id": day],
            "org.matrix.msc3381.poll.end": [String: Any](),
            "org.matrix.msc1767.text": "The poll has ended.",
        ], to: roomId)
        _ = try await yke.ask("Which glazes?", in: roomId)
        for n in 1...20 { try await yke.send("a note on the kiln, \(n)", to: roomId) }

        signIn(lab, me, "zoe-secret-1")
        accept(room, saying: "a note on the kiln, 20")

        touch(app.buttons["room-title"], until: element("polls-row"), "the room's info")
        let polls = app.descendants(matching: .any).matching(identifier: "room-poll")
        touch(element("polls-row"), until: polls.firstMatch, "the room's polls")
        try await eventually("both polls") { polls.count == 2 }
        let listed = polls.allElementsBoundByIndex.map(\.label)
        XCTAssertTrue(listed[0].contains("Which glazes?") && listed[0].contains("yke\(run)"), "the open one first: \(listed)")
        XCTAssertTrue(listed[1].contains("Which day?"), "the ended one after it: \(listed)")
        XCTAssertTrue(showing("Ongoing (1)").exists, "the header over the open one")
        XCTAssertTrue(showing("Ended (1)").exists, "the header over the ended one")
        XCTAssertFalse(element("polls-further").exists, "no way further back at the room's beginning")
        shot("room-polls")

        // To the ended one, in the conversation.
        polls.element(boundBy: 1).tap()
        XCTAssertTrue(element("composer").waitForExistence(timeout: 30), "the conversation again")
        let ended = app.descendants(matching: .any)
            .matching(NSPredicate(format: "identifier == 'poll-state' AND label BEGINSWITH 'The poll has ended.'")).firstMatch
        XCTAssertTrue(ended.waitForExistence(timeout: 30), "the ended poll")
        try await eventually("the ended poll in sight") { self.inSight(ended) }
    }

    /// Who asks to join, from the room's info: the row is there where anyone may ask, its list
    /// says when nobody does, and how many ask stands at its end; one is let in from there. The
    /// address and the room's ID are copied with a touch; a long topic is folded, and unfolded
    /// with "Show more"; marked as unread, the room is left for the list.
    func testTheRowsOfItsOwn() async throws {
        let lab = try Lab()
        let run = Lab.run
        let me = "sam\(run)"
        let mine = try await lab.register(me, "sam-secret-1", signedIn: true)
        let ada = try await lab.register("ada\(run)", "ada-secret-1", signedIn: true)
        let bo = try await lab.register("bo\(run)", "bo-secret-1", signedIn: true)
        let myId = "@\(me):\(ada.server)"
        let room = "Slip course \(run)"
        let address = "#slip\(run):\(ada.server)"
        let topic = (1...8).map { "Week \($0): throwing, trimming and glazing." }.joined(separator: "\n")
        let roomId = try await ada.createAskingRoom(named: room, alias: "slip\(run)", topic: topic, invite: [myId])
        try await ada.promote(myId, in: roomId)
        try await ada.send("welcome to the course", to: roomId)

        signIn(lab, me, "sam-secret-1")
        accept(room, saying: "welcome to the course")
        touch(app.buttons["room-title"], until: element("people-row"), "the room's info")

        // The topic: its first lines, and the way to the rest and back.
        let fold = element("topic-fold")
        XCTAssertTrue(fold.waitForExistence(timeout: 30), "the way to the rest of the topic")
        XCTAssertEqual(fold.label, "Show more")
        let shownTopic = element("room-topic")
        let folded = shownTopic.frame.height
        shot("room-info-topic-folded")
        fold.tap()
        try await eventually("all of the topic") { shownTopic.frame.height > folded * 2 }
        XCTAssertEqual(fold.label, "Show less")
        fold.tap()
        try await eventually("folded again") { fold.label == "Show more" }

        // An address in it is a link, as in a message: a room's is followed here.
        let rules = "Kiln rules \(run)"
        let rulesId = try await ada.createRoom(named: rules, invite: [myId])
        try await mine.join(rulesId)
        try await ada.setState("m.room.topic", ["topic": "https://matrix.to/#/\(rulesId)"], in: roomId)
        try await eventually("the topic with a link") { shownTopic.label.contains("matrix.to") }
        shownTopic.tap()
        try await eventually("the room it leads to") { app.buttons["room-title"].exists && app.buttons["room-title"].label.contains(rules) }
        back()
        tap(app.buttons["room \(room)"], until: message("welcome to the course"), "the conversation again")
        touch(app.buttons["room-title"], until: element("people-row"), "the room's info again")

        // The address under the name, copied with a touch.
        let addressShown = element("info-address")
        XCTAssertEqual(addressShown.label, address)
        addressShown.tap()
        XCTAssertTrue(showing("Address copied.").waitForExistence(timeout: 15), "word that the address was copied")

        // Nobody asks yet: the row is there all the same, and its list says so.
        let requests = element("join-requests-row")
        touch(requests, until: element("join-requests-none"), "the list of who asks, empty")
        touch(element("join-requests-close"), until: requests, "the info again")
        // Bo asks: one, at the row's end; let in from its list, which stays, saying nobody asks now.
        try await bo.knock(on: roomId, saying: "may I?")
        try await eventually("one who asks, at the row's end") { requests.label.hasSuffix("1") }
        shot("room-info-join-requests")
        touch(requests, until: element("let-in"), "the list of who asks")
        XCTAssertTrue(showing("“may I?”").exists, "why he asks")
        element("let-in").tap()
        XCTAssertTrue(element("join-requests-none").waitForExistence(timeout: 30), "word that nobody asks now")
        try await eventually("bo invited, at the server") { try await ada.invited(in: roomId).contains(bo.userId) }
        touch(element("join-requests-close"), until: requests, "the info again")

        // The room's ID, at the end, copied with a touch.
        let id = element("room-id")
        reach(id, "the room's ID")
        XCTAssertTrue(element("advanced-head").exists, "the header over it")
        XCTAssertTrue(id.label.contains(roomId), "the ID itself: \(id.label)")
        id.tap()
        XCTAssertTrue(showing("Room ID copied.").waitForExistence(timeout: 15), "word that the ID was copied")

        // Marked as unread from the info: the room is left for the list, marked so. (From the
        // info opened anew: the row is above the room's ID, scrolled out of reach.)
        back()
        XCTAssertTrue(element("composer").waitForExistence(timeout: 30), "the conversation again")
        touch(app.buttons["room-title"], until: element("people-row"), "the room's info again")
        let marking = element("mark-unread")
        reach(marking, "the way to mark it unread")
        XCTAssertEqual(marking.label, "Mark as unread")
        marking.tap()
        XCTAssertTrue(app.buttons["room-title"].waitForNonExistence(timeout: 30), "the conversation left")
        try await eventually("marked unread, as the server has it") { try await mine.markedUnread(roomId) }
    }
}

private extension Someone {
    /// Asks a poll of two answers, and gives its event ID.
    func ask(_ question: String, in roomId: String) async throws -> String {
        try await sendEvent("org.matrix.msc3381.poll.start", [
            "org.matrix.msc3381.poll.start": [
                "kind": "org.matrix.msc3381.poll.disclosed", "max_selections": 1,
                "question": ["org.matrix.msc1767.text": question],
                "answers": [["id": "yes", "org.matrix.msc1767.text": "Yes"], ["id": "no", "org.matrix.msc1767.text": "No"]],
            ],
            "org.matrix.msc1767.text": "\(question)\n1. Yes\n2. No",
        ], to: roomId)
    }

    /// Makes a room that anyone may ask to join, at the address `#alias:server`, with a topic.
    func createAskingRoom(named name: String, alias: String, topic: String, invite: [String]) async throws -> String {
        let answer = try await lab.call("POST", "/_matrix/client/v3/createRoom", [
            "name": name, "preset": "private_chat", "room_alias_name": alias, "topic": topic, "invite": invite,
            "initial_state": [["type": "m.room.join_rules", "state_key": "", "content": ["join_rule": "knock"]]],
        ], token: token)
        return answer["room_id"] as! String
    }

    /// Asks to join a room, with why.
    func knock(on roomId: String, saying reason: String) async throws {
        let room = roomId.addingPercentEncoding(withAllowedCharacters: .alphanumerics)!
        _ = try await lab.call("POST", "/_matrix/client/v3/knock/\(room)", ["reason": reason], token: token)
    }
}
