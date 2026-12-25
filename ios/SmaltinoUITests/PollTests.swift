import XCTest

/// Polls: one that came in is shown with its answers and voted in, a second thought takes
/// the place of the first, and it ends for everyone when the one who asked ends it; one is
/// asked from the "+" beside the box, where several answers may be chosen and who chose what
/// kept until it has ended, and ended by who asked. As the web's "a poll is asked, voted in
/// and ended".
final class PollTests: FurnitureTest {
    /// One original event and one replacement, as received by a different account.
    /// A response to an undisclosed poll must close even an already open editor.
    func testAPollCanBeEditedBeforeTheFirstVote() async throws {
        let lab = try Lab()
        let run = Lab.run
        let login = "uma\(run)"
        let me = try await lab.register(login, "uma-secret-1", signedIn: true)
        let vic = try await lab.register("vic\(run)", "vic-secret-1", signedIn: true)
        let room = "Clay days \(run)"
        let roomId = try await me.createRoom(named: room, invite: [vic.userId])
        try await vic.join(roomId)
        let start = "org.matrix.msc3381.poll.start", text = "org.matrix.msc1767.text"
        let original = try await me.sendEvent(start, [
            start: [
                "kind": "org.matrix.msc3381.poll.disclosed", "max_selections": 1,
                "question": [text: "Which day"],
                "answers": [["id": "fri", text: "Friday"], ["id": "sat", text: "Saturday"]],
            ],
            text: "Which day\n1. Friday\n2. Saturday",
        ], to: roomId)
        func polls() async throws -> [[String: Any]] {
            try await vic.events(in: roomId).filter {
                $0["sender"] as? String == me.userId && ($0["type"] as? String)?.hasSuffix("poll.start") == true
            }
        }

        signIn(lab, login, "uma-secret-1")
        let heading = element("poll-question-asked")
        touch(app.buttons["room \(room)"], until: heading, "the sent poll")
        let draft = "save the blue tiles"
        write(draft, in: "composer")
        let edit = element("action-edit-poll"), save = element("poll-save")
        let question = element("poll-question")
        func openEditor() {
            press(heading, until: edit, "a poll correction")
            XCTAssertFalse(element("action-edit").exists, "a poll never opens in the text composer")
            tap(edit, until: save, "the existing question")
            XCTAssertFalse(element("poll-ask").exists)
            XCTAssertFalse(save.isEnabled, "nothing changed yet")
        }

        openEditor()
        XCTAssertEqual(question.value as? String, "Which day")
        XCTAssertEqual(element("poll-answer-0").value as? String, "Friday")
        XCTAssertEqual(element("poll-answer-1").value as? String, "Saturday")
        XCTAssertFalse(isOn(toggle("poll-several")))
        XCTAssertFalse(isOn(toggle("poll-hidden")))
        flip("poll-hidden")
        XCTAssertTrue(save.isEnabled)
        element("poll-cancel").tap()
        XCTAssertTrue(save.waitForNonExistence(timeout: 10))
        XCTAssertEqual(element("composer").value as? String, draft)
        let before = try await polls()
        XCTAssertEqual(before.compactMap { $0["event_id"] as? String }, [original])

        openEditor()
        XCTAssertFalse(isOn(toggle("poll-hidden")), "the cancelled change is gone")
        question.coordinate(withNormalizedOffset: CGVector(dx: 0.97, dy: 0.5)).tap()
        question.typeText(" next week?")
        write("Sunday\n", in: "poll-answer-2")
        XCTAssertTrue(element("poll-answer-3").waitForExistence(timeout: 10))
        flip("poll-several")
        flip("poll-hidden")
        XCTAssertTrue(save.isEnabled)
        shot("poll-edit")
        save.tap()
        XCTAssertTrue(save.waitForNonExistence(timeout: 30))
        XCTAssertTrue(element("vote Sunday").waitForExistence(timeout: 30))
        XCTAssertEqual(heading.label, "Which day next week?")
        XCTAssertEqual(element("composer").value as? String, draft)
        XCTAssertTrue(element("poll-state").label.contains("Who chose what is shown when the poll ends. Choose up to 3."))

        try await eventually("the correction reached Vic") { try await polls().count >= 2 }
        let received = try await polls()
        XCTAssertEqual(received.count, 2)
        XCTAssertEqual(received.filter { $0["event_id"] as? String == original }.count, 1)
        let editEvent = try XCTUnwrap(received.first { $0["event_id"] as? String != original })
        let content = try XCTUnwrap(editEvent["content"] as? [String: Any])
        let relation = try XCTUnwrap(content["m.relates_to"] as? [String: Any])
        XCTAssertEqual(relation["rel_type"] as? String, "m.replace")
        XCTAssertEqual(relation["event_id"] as? String, original)
        let replacement = try XCTUnwrap(content["m.new_content"] as? [String: Any])
        let poll = try XCTUnwrap(replacement[start] as? [String: Any])
        XCTAssertEqual((poll["question"] as? [String: Any])?[text] as? String, "Which day next week?")
        XCTAssertEqual(poll["kind"] as? String, "org.matrix.msc3381.poll.undisclosed")
        XCTAssertEqual(poll["max_selections"] as? Int, 3)
        let options = try XCTUnwrap(poll["answers"] as? [[String: Any]])
        XCTAssertEqual(options.compactMap { $0[text] as? String }, ["Friday", "Saturday", "Sunday"])
        let sunday = try XCTUnwrap(options.last?["id"] as? String)

        openEditor()
        XCTAssertTrue(isOn(toggle("poll-several")))
        XCTAssertTrue(isOn(toggle("poll-hidden")))
        XCTAssertEqual(element("poll-answer-2").value as? String, "Sunday")
        flip("poll-several")
        XCTAssertTrue(save.isEnabled)
        try await vic.sendEvent("org.matrix.msc3381.poll.response", [
            "m.relates_to": ["rel_type": "m.reference", "event_id": original],
            "org.matrix.msc3381.poll.response": ["answers": [sunday]],
        ], to: roomId)
        XCTAssertTrue(showing("This poll can no longer be changed. Nothing was saved.").waitForExistence(timeout: 30), "why the form closed")
        XCTAssertTrue(save.waitForNonExistence(timeout: 30), "a hidden vote withdraws the edit")
        XCTAssertEqual(element("composer").value as? String, draft)
        checkNoEdit(heading)
        let after = try await polls()
        XCTAssertEqual(after.count, 2, "no second replacement or new poll")
    }

    private func checkNoEdit(_ heading: XCUIElement) {
        let reply = element("action-reply")
        press(heading, until: reply, "the poll's actions")
        XCTAssertFalse(element("action-edit-poll").exists)
        XCTAssertFalse(element("action-edit").exists)
        app.coordinate(withNormalizedOffset: CGVector(dx: 0.5, dy: 0.08)).tap()
        XCTAssertTrue(reply.waitForNonExistence(timeout: 10))
    }

    func testAPollIsAskedVotedInAndEnded() async throws {
        let lab = try Lab()
        let run = Lab.run
        let me = "zoe\(run)"
        try await lab.register(me, "zoe-secret-1")
        let yke = try await lab.register("yke\(run)", "yke-secret-1", signedIn: true)
        let myId = "@\(me):\(yke.server)"
        let room = "Kiln day \(run)"
        let roomId = try await yke.createRoom(named: room, invite: [myId])
        // More is said than the screen holds.
        for n in 1...30 { try await yke.send("firing \(n) of thirty is booked", to: roomId) }

        signIn(lab, me, "zoe-secret-1")
        accept(room, saying: "firing 30 of thirty is booked")

        // Yke asks: the question and its answers are there, nobody has voted, and only the
        // one who asked may end it.
        let asked = try await yke.sendEvent("org.matrix.msc3381.poll.start", [
            "org.matrix.msc3381.poll.start": [
                "kind": "org.matrix.msc3381.poll.disclosed", "max_selections": 1,
                "question": ["org.matrix.msc1767.text": "Which day?"],
                "answers": [["id": "fri", "org.matrix.msc1767.text": "Friday"], ["id": "sat", "org.matrix.msc1767.text": "Saturday"]],
            ],
            "org.matrix.msc1767.text": "Which day?\n1. Friday\n2. Saturday",
        ], to: roomId)
        let friday = element("vote Friday")
        let saturday = element("vote Saturday")
        XCTAssertTrue(friday.waitForExistence(timeout: 30), "the poll's first answer")
        XCTAssertTrue(showing("Which day?").exists, "its question")
        let state = element("poll-state")
        XCTAssertEqual(state.label, "No votes yet.")
        XCTAssertFalse(element("poll-end").exists, "only the one who asked may end it")
        shot("poll")
        checkNoEdit(element("poll-question-asked"))  // Someone else's, even before a vote.

        // A vote: it shows as chosen and counted, and Yke's side has it.
        friday.tap()
        try await eventually("the vote, counted") { state.label == "1 person voted." }
        XCTAssertTrue(friday.isSelected, "Friday, chosen")
        XCTAssertEqual(friday.value as? String, "1")
        try await eventually("the vote at Yke") { try await !votes(of: myId, in: roomId, seenBy: yke, for: asked).isEmpty }
        let first = try await votes(of: myId, in: roomId, seenBy: yke, for: asked)
        XCTAssertEqual(first.last, ["fri"])
        // A second thought takes the place of the first.
        saturday.tap()
        try await eventually("the second thought, counted") {
            saturday.value as? String == "1" && friday.value as? String == "0"
        }
        XCTAssertEqual(state.label, "1 person voted.")
        try await eventually("the second thought at Yke") {
            try await votes(of: myId, in: roomId, seenBy: yke, for: asked).last == ["sat"]
        }
        shot("poll-voted")

        // Yke ends it: said here, and no more votes are taken.
        try await yke.sendEvent("org.matrix.msc3381.poll.end", [
            "m.relates_to": ["rel_type": "m.reference", "event_id": asked],
            "org.matrix.msc3381.poll.end": [String: Any](),
            "org.matrix.msc1767.text": "The poll has ended.",
        ], to: roomId)
        try await eventually("the poll, ended") { state.label == "The poll has ended. 1 person voted." }
        XCTAssertFalse(saturday.isEnabled, "no more votes once it has ended")

        // One asked from the "+", from further up in the conversation: several answers may
        // be chosen, and who chose what is kept until it has ended. A field more comes as
        // the last is filled; without two answers there is nothing to ask.
        goBack()
        XCTAssertFalse(inSight(saturday), "further up, the latest is out of sight")
        tap(element("attach"), until: element("attach-poll"), "what can be attached")
        element("attach-poll").tap()
        let ask = app.buttons["poll-ask"]
        XCTAssertTrue(ask.waitForExistence(timeout: 10), "the poll's form")
        XCTAssertFalse(ask.isEnabled, "nothing to ask yet")
        // (The question's field ready to type in, untouched, as the sheet comes.)
        writeAtOnce("Which glazes?", in: "poll-question")
        write("celadon", in: "poll-answer-0")
        XCTAssertFalse(ask.isEnabled, "one answer is no poll")
        write("tenmoku", in: "poll-answer-1")
        // (And the keyboard put away, which lies over the rest of the form.)
        write("shino\n", in: "poll-answer-2")
        XCTAssertTrue(element("poll-answer-3").waitForExistence(timeout: 10), "a field more, as the last was filled")
        flip("poll-several")
        flip("poll-hidden")
        shot("poll-form")
        XCTAssertTrue(ask.isEnabled, "a question and three answers")
        ask.tap()
        XCTAssertTrue(ask.waitForNonExistence(timeout: 30), "the form gone once it is asked")

        // It is a message sent like any other: it brings her to the latest, where it stands.
        let shino = element("vote shino")
        try await eventually("the poll she asked, in sight") { inSight(shino) }
        XCTAssertTrue(showing("Who chose what is shown when the poll ends. Choose up to 3.").waitForExistence(timeout: 10),
                      "how her poll stands")
        var glazes = ""
        try await eventually("the poll at Yke") {
            guard let found = try await yke.events(in: roomId).first(where: { ($0["type"] as? String)?.hasSuffix("poll.start") == true && $0["sender"] as? String == myId }),
                  let poll = (found["content"] as? [String: Any])?["org.matrix.msc3381.poll.start"] as? [String: Any] else { return false }
            XCTAssertEqual(poll["kind"] as? String, "org.matrix.msc3381.poll.undisclosed")
            XCTAssertEqual(poll["max_selections"] as? Int, 3)
            XCTAssertEqual((poll["question"] as? [String: Any])?["org.matrix.msc1767.text"] as? String, "Which glazes?")
            XCTAssertEqual((poll["answers"] as? [[String: Any]])?.compactMap { $0["org.matrix.msc1767.text"] as? String }, ["celadon", "tenmoku", "shino"])
            glazes = found["event_id"] as! String
            return true
        }
        shot("poll-asked")

        // Hers to end: the room hears it, and it is said here.
        let end = app.buttons["poll-end"]
        XCTAssertTrue(end.waitForExistence(timeout: 30), "the way to end her own poll")
        end.tap()
        XCTAssertTrue(showing("The poll has ended. No votes yet.").waitForExistence(timeout: 30), "her poll, ended")
        XCTAssertTrue(end.waitForNonExistence(timeout: 10), "nothing more to end")
        let ended = app.descendants(matching: .any).matching(NSPredicate(
            format: "identifier == 'poll-question-asked' AND label == 'Which glazes?'")).firstMatch
        checkNoEdit(ended)  // One's own, ended with no votes.
        try await eventually("the end at Yke") {
            try await yke.events(in: roomId).contains { event in
                (event["type"] as? String)?.hasSuffix("poll.end") == true && event["sender"] as? String == myId
                    && (((event["content"] as? [String: Any])?["m.relates_to"] as? [String: Any])?["event_id"] as? String) == glazes
            }
        }
    }

    /// The answers `userId` voted for in the poll `poll`, each vote in turn, as `someone` sees them.
    private func votes(of userId: String, in roomId: String, seenBy someone: Someone, for poll: String) async throws -> [[String]] {
        try await someone.events(in: roomId).reversed().compactMap { event -> [String]? in
            guard (event["type"] as? String)?.hasSuffix("poll.response") == true, event["sender"] as? String == userId,
                  let content = event["content"] as? [String: Any],
                  (content["m.relates_to"] as? [String: Any])?["event_id"] as? String == poll else { return nil }
            let response = content["org.matrix.msc3381.poll.response"] as? [String: Any] ?? content["m.poll.response"] as? [String: Any]
            return response?["answers"] as? [String] ?? (content["m.selections"] as? [String])
        }
    }
}
