import XCTest

/// Answering, reacting, correcting and deleting, from a long press on a message; and what
/// someone else does to it, as the app shows it. As the web's "replies, edits, reactions
/// and deleting".
final class MessageTests: RoomTest {
    func testTappingAQuoteOpensTheOriginalInHistory() async throws {
        let lab = try Lab()
        let run = Lab.run
        let name = "potter\(run)"
        let me = try await lab.register(name, "potter-secret-1", signedIn: true)
        let room = "Clay \(run)"
        let roomId = try await me.createRoom(named: room, invite: [])
        let original = "the first firing"
        let eventId = try await me.send(original, to: roomId)
        for n in 1...200 { try await me.send("kiln note \(n)", to: roomId) }
        try await me.send("which firing?", to: roomId, replyingTo: eventId)

        signIn(lab, name, "potter-secret-1")
        let quote = app.buttons["reply-original"]
        let roomButton = app.buttons["room \(room)"]
        XCTAssertTrue(roomButton.waitForExistence(timeout: 60))
        tap(roomButton, until: quote, "the reply at the end of the room")
        XCTAssertFalse(app.buttons["to-latest"].exists)
        quote.tap()
        let marked = app.descendants(matching: .any).matching(NSPredicate(
            format: "identifier == 'message' AND label CONTAINS %@ AND label CONTAINS %@", "Linked message", original
        )).firstMatch
        XCTAssertTrue(marked.waitForExistence(timeout: 60), "the quoted original marked in the older history")
        XCTAssertTrue(marked.isHittable)
        XCTAssertFalse(marked.label.contains("which firing?"))
        app.buttons["to-latest"].tap()
        XCTAssertTrue(quote.waitForExistence(timeout: 30), "back at the reply")
    }

    func testRepliesEditsReactionsAndDeleting() async throws {
        let lab = try Lab()
        let run = Lab.run
        let me = "eli\(run)"
        try await lab.register(me, "eli-secret-1")
        let fay = try await lab.register("fay\(run)", "fay-secret-1", signedIn: true)
        let myId = "@\(me):\(fay.userId.split(separator: ":", maxSplits: 1)[1])"
        let room = "Kiln \(run)"
        let roomId = try await fay.createRoom(named: room, invite: [myId])
        let kiln = try await fay.send("the kiln is at 800 degrees", to: roomId)

        signIn(lab, me, "eli-secret-1")
        expandSection("Invites")
        let accept = app.buttons["accept \(room)"]
        XCTAssertTrue(accept.waitForExistence(timeout: 60), "the invitation to \(room)")
        tap(accept, until: message("the kiln is at 800 degrees"), "Fay's message")
        let composer = element("composer")

        // Eli answers it: what is answered is in a card in the box, and quoted in the answer.
        press(message("the kiln is at 800 degrees"), until: element("action-reply"), "what can be done with it")
        XCTAssertFalse(element("action-edit").exists, "Fay's message is not Eli's to correct")
        XCTAssertFalse(element("action-delete").exists, "nor to delete, in a room Fay keeps order in")
        shot("actions")
        element("action-reply").tap()
        let drafting = element("drafting")
        XCTAssertTrue(drafting.waitForExistence(timeout: 10), "the card of what is answered")
        XCTAssertTrue(drafting.label.contains("the kiln is at 800 degrees"), drafting.label)
        writeAtTheEnd(of: composer, "too hot for the blue")
        shot("replying")
        app.buttons["send"].tap()
        XCTAssertTrue(drafting.waitForNonExistence(timeout: 10), "the card gone once it is sent")
        let answer = message("too hot for the blue")
        XCTAssertTrue(answer.waitForExistence(timeout: 30), "the answer")
        XCTAssertTrue(answer.label.contains("the kiln is at 800 degrees"), "the answer quotes: \(answer.label)")
        var answerId = ""
        try await eventually("the answer at Fay, as one") {
            guard let found = try await fay.events(in: roomId).first(where: { body($0)?.contains("too hot for the blue") == true }),
                  let replied = relation(found)["m.in_reply_to"] as? [String: Any] else { return false }
            XCTAssertEqual(replied["event_id"] as? String, kiln)
            answerId = found["event_id"] as! String
            return true
        }

        // Eli reacts to Fay's message, with one touch.
        press(message("the kiln is at 800 degrees"), until: element("react 👍"), "the reactions offered")
        element("react 👍").tap()
        XCTAssertTrue(reaction("👍 1").waitForExistence(timeout: 30), "the reaction under the message")
        try await eventually("Eli's reaction at Fay") {
            try await fay.events(in: roomId).contains { annotation($0) == "\(kiln) 👍" && $0["sender"] as? String == myId }
        }

        // Fay reacts to the answer; Eli joins in with a touch on hers, and takes it back.
        try await fay.react(to: answerId, with: "❤️", in: roomId)
        XCTAssertTrue(reaction("❤️ 1").waitForExistence(timeout: 30), "Fay's reaction")
        reaction("❤️ 1").tap()
        XCTAssertTrue(reaction("❤️ 2").waitForExistence(timeout: 30), "Eli's as well")
        shot("reactions")
        try await eventually("Eli's heart at Fay") {
            try await fay.events(in: roomId).contains { annotation($0) == "\(answerId) ❤️" && $0["sender"] as? String == myId }
        }
        reaction("❤️ 2").tap()
        XCTAssertTrue(reaction("❤️ 1").waitForExistence(timeout: 30), "Eli's taken back")

        // Eli corrects the answer: its words come into the box, and Fay gets the new ones.
        press(message("too hot for the blue"), until: element("action-edit"), "a correction offered")
        element("action-edit").tap()
        XCTAssertTrue(drafting.waitForExistence(timeout: 10), "the card of a correction")
        XCTAssertEqual(composer.value as? String, "too hot for the blue")
        XCTAssertEqual(app.buttons["send"].label, "Save")
        writeAtTheEnd(of: composer, " glaze")
        app.buttons["send"].tap()
        let corrected = message("too hot for the blue glaze")
        XCTAssertTrue(corrected.waitForExistence(timeout: 30), "the new words")
        XCTAssertTrue(corrected.label.contains("(edited)"), corrected.label)
        XCTAssertEqual(composer.value as? String ?? "", "", "the box empty again")
        try await eventually("the correction at Fay") {
            try await fay.events(in: roomId).contains { event in
                let new = content(event)["m.new_content"] as? [String: Any]
                return relation(event)["rel_type"] as? String == "m.replace"
                    && relation(event)["event_id"] as? String == answerId
                    && new?["body"] as? String == "too hot for the blue glaze"
            }
        }

        // Giving up on deleting keeps the message and discards the reason.
        press(corrected, until: element("action-delete"), "deleting offered")
        let asked = app.alerts.firstMatch
        tap(element("action-delete"), until: asked, "asked first")
        XCTAssertTrue(showing("Others in the room can see the reason.").exists)
        self.answer("Changed my mind")
        asked.buttons["Cancel"].tap()
        XCTAssertTrue(asked.waitForNonExistence(timeout: 10))
        let kept = try await fay.events(in: roomId)
        XCTAssertTrue(kept.contains { $0["event_id"] as? String == answerId && body($0)?.contains("too hot for the blue") == true })

        // Fay sees exactly the reason given the second time.
        tap(element("action-delete"), until: asked, "asked again")
        self.answer(" Wrong temperature ")
        shot("deleting-message")
        asked.buttons["Delete"].tap()
        XCTAssertTrue(message("Message deleted").waitForExistence(timeout: 30), "the answer deleted")
        XCTAssertFalse(message("too hot for the blue glaze").exists)
        try await eventually("deleted at Fay") {
            let events = try await fay.events(in: roomId)
            guard let deletion = redaction(of: answerId, in: events) else { return false }
            XCTAssertEqual(content(deletion)["reason"] as? String, "Wrong temperature")
            return events.contains { $0["event_id"] as? String == answerId && content($0).isEmpty }
        }
    }

    func testDeletingWithoutAReasonAfterCancellingAReport() async throws {
        let lab = try Lab()
        let run = Lab.run
        let me = try await lab.register("ava\(run)", "ava-secret-1", signedIn: true)
        let ben = try await lab.register("ben\(run)", "ben-secret-1", signedIn: true)
        let room = "Clay \(run)"
        let roomId = try await me.createRoom(named: room, invite: [ben.userId])
        try await ben.join(roomId)
        let id = try await ben.send("a duplicate", to: roomId)

        signIn(lab, "ava\(run)", "ava-secret-1")
        touch(app.buttons["room \(room)"], until: message("a duplicate"), "the conversation")
        press(message("a duplicate"), until: element("action-delete"), "Ava can delete what Ben wrote")
        let ignore = app.switches["report-ignore"]
        tap(element("action-report"), until: ignore, "a private report")
        write("For the server only", in: "report-reason")
        element("cancel").tap()
        XCTAssertTrue(ignore.waitForNonExistence(timeout: 10))

        // (What can be done with the message is there again.)
        let asked = app.alerts.firstMatch
        tap(element("action-delete"), until: asked, "deleting for everyone")
        XCTAssertTrue(asked.textFields.firstMatch.waitForExistence(timeout: 10))
        asked.buttons["Delete"].tap()
        XCTAssertTrue(message("Message deleted").waitForExistence(timeout: 30))
        try await eventually("no report or empty reason sent to Ben") {
            let events = try await ben.events(in: roomId)
            guard let deletion = redaction(of: id, in: events) else { return false }
            XCTAssertEqual(deletion["sender"] as? String, me.userId)
            XCTAssertNil(content(deletion)["reason"])
            return events.contains { $0["event_id"] as? String == id && content($0).isEmpty }
        }
    }

    /// Formatting as its writer meant it, a mention of the reader among it; and naming
    /// someone with "@", which the message then points at.
    func testFormattingAndNaming() async throws {
        let lab = try Lab()
        let run = Lab.run
        let me = "gus\(run)"
        try await lab.register(me, "gus-secret-1")
        let hal = try await lab.register("hal\(run)", "hal-secret-1", signedIn: true)
        let myId = "@\(me):\(hal.userId.split(separator: ":", maxSplits: 1)[1])"
        let room = "Glaze \(run)"
        let roomId = try await hal.createRoom(named: room, invite: [myId])
        let html = "<p><strong>Firing</strong> notes for <a href=\"https://matrix.to/#/\(myId)\">\(myId)</a>:</p>"
            + "<ul><li>bisque at <code>cone 04</code></li><li>glaze at <em>cone 6</em></li></ul>"
            + "<blockquote>keep the lid shut</blockquote><p>more at www.example.org/kiln &amp; here</p>"
        try await hal.send("Firing notes for \(myId): bisque at cone 04, glaze at cone 6", html: html,
                           mentioning: [myId], to: roomId)

        signIn(lab, me, "gus-secret-1")
        expandSection("Invites")
        let accept = app.buttons["accept \(room)"]
        XCTAssertTrue(accept.waitForExistence(timeout: 60), "the invitation to \(room)")
        tap(accept, until: message("Firing notes"), "Hal's message")

        // Lists, quotes and references as they were meant; the reader named by their name.
        let notes = message("Firing notes")
        for part in ["• bisque at cone 04", "• glaze at cone 6", "keep the lid shut", "www.example.org/kiln & here"] {
            XCTAssertTrue(notes.label.contains(part), "\(part) in \(notes.label)")
        }
        try await eventually("the mention named by the name Gus goes by in the room", seconds: 30) {
            message("Firing notes").label.contains(me) && !message("Firing notes").label.contains("@\(me)")
        }
        shot("formatted")

        // Gus names Hal: "@" and the start of his name offers him.
        let composer = element("composer")
        composer.tap()
        composer.typeText("@ha")
        let offered = app.buttons.matching(NSPredicate(format: "identifier BEGINSWITH 'person hal'")).firstMatch
        XCTAssertTrue(offered.waitForExistence(timeout: 30), "Hal offered")
        shot("naming")
        offered.tap()
        let named = composer.value as? String ?? ""
        XCTAssertTrue(named.hasPrefix("@hal") && named.hasSuffix(" "), named)
        composer.typeText("the lid is shut")
        app.buttons["send"].tap()
        XCTAssertTrue(message("the lid is shut").waitForExistence(timeout: 30), "the message sent")
        try await eventually("Hal pointed at") {
            try await hal.events(in: roomId).contains { event in
                guard body(event)?.contains("the lid is shut") == true else { return false }
                let pointed = (content(event)["m.mentions"] as? [String: Any])?["user_ids"] as? [String] ?? []
                return pointed.contains(hal.userId)
            }
        }

        // A message of emoji and nothing else is shown large, as Element shows one: one
        // emoji, or a row of them with spaces between. Words with an emoji among them are
        // as large as words.
        try await hal.send("👍", to: roomId)
        try await hal.send("🍵 🍵 🍵 🍵", to: roomId)
        try await hal.send("fine 👍", to: roomId)
        XCTAssertTrue(message("fine 👍").waitForExistence(timeout: 30), "the last of Hal's three")
        let (one, row, words) = (message("👍").frame.height, message("🍵 🍵 🍵 🍵").frame.height, message("fine 👍").frame.height)
        XCTAssertGreaterThan(one, words + 25, "an emoji alone stands higher than a line of words")
        XCTAssertGreaterThan(row, words + 25, "and so does a row of them")
        shot("emoji-only")
    }

    /// Types `text` into `field` after what it holds: a touch at its far end puts the cursor
    /// there (and opens the keyboard, if it is not open yet).
    private func writeAtTheEnd(of field: XCUIElement, _ text: String) {
        field.coordinate(withNormalizedOffset: CGVector(dx: 0.97, dy: 0.5)).tap()
        field.typeText(text)
    }

    /// A reaction under a message, by what it reads, such as "👍 1".
    private func reaction(_ label: String) -> XCUIElement {
        app.buttons.matching(NSPredicate(format: "identifier == 'reaction' AND label == %@", label)).firstMatch
    }
}

private func content(_ event: [String: Any]) -> [String: Any] { event["content"] as? [String: Any] ?? [:] }
private func relation(_ event: [String: Any]) -> [String: Any] { content(event)["m.relates_to"] as? [String: Any] ?? [:] }
private func body(_ event: [String: Any]) -> String? { content(event)["body"] as? String }

/// Redactions name their target in the content from room version 11 onwards.
private func redaction(of id: String, in events: [[String: Any]]) -> [String: Any]? {
    events.first { event in
        let target = content(event)["redacts"] as? String ?? event["redacts"] as? String
        return event["type"] as? String == "m.room.redaction" && target == id
    }
}

/// A reaction event as "event key"; nil for any other.
private func annotation(_ event: [String: Any]) -> String? {
    guard relation(event)["rel_type"] as? String == "m.annotation",
          let target = relation(event)["event_id"] as? String, let key = relation(event)["key"] as? String else { return nil }
    return "\(target) \(key)"
}
