import XCTest

/// Words of the user's own with a forward (SendTo.swift): written in a box under the
/// conversations to choose from, in sight however many those are, and sent as a message of their
/// own before what is forwarded, in each conversation. The card of the message's link goes along.
/// Blank ones are not sent. As the web's "words of one's own go before a message that is
/// forwarded, and its link's card goes along" and Android's ForwardWordsTest.
final class ForwardWordsTests: RoomTest {
    func testWordsOfOnesOwnGoBeforeWhatIsForwardedWithItsCard() async throws {
        let lab = try Lab()
        let run = Lab.run
        let me = try await lab.register("ana\(run)", "ana-secret-1", signedIn: true)
        // More conversations than the list has room for.
        for n in 1 ... 12 { _ = try await me.createRoom(named: "Shelf \(n) \(run)", invite: []) }
        let (notes, shed, kiln) = ("Notes \(run)", "Shed \(run)", "Kiln \(run)")
        let notesId = try await me.createRoom(named: notes, invite: [])
        let shedId = try await me.createRoom(named: shed, invite: [])
        try await me.setState("m.room.encryption", ["algorithm": "m.megolm.v1.aes-sha2"], in: shedId)
        let kilnId = try await me.createRoom(named: kiln, invite: [])
        let page = "https://glass.example.org/recipe\(run)"
        let glaze = "the glaze: \(page)"
        _ = try await lab.call(
            "PUT", "/_matrix/client/v3/rooms/\(part(kilnId))/send/m.room.message/\(UUID().uuidString)",
            ["msgtype": "m.text", "body": glaze,
             "m.url_previews": [["matrix:matched_url": page, "og:title": "Deep blue", "og:description": "Four parts ash"]]],
            token: me.token)

        signIn(lab, "ana\(run)", "ana-secret-1")
        touch(app.buttons["room \(kiln)"], until: message(glaze), "the conversation")
        press(message(glaze), until: element("action-forward"), "sending on offered")
        let box = element("forward-words"), send = element("send-to"), sought = element("rooms-search")
        tap(element("action-forward"), until: box, "where to, with the box")
        /// The box and the answer that sends, whole above the foot of the screen (or the keyboard).
        func inSight(_ when: String) {
            let foot = app.keyboards.firstMatch.exists ? app.keyboards.firstMatch.frame.minY : app.windows.firstMatch.frame.maxY
            for part in [box, send] {
                XCTAssertTrue(part.isHittable, "\(part), in sight \(when)")
                XCTAssertLessThanOrEqual(part.frame.maxY, foot + 1, "\(part), whole in sight \(when)")
            }
        }
        inSight("at once")
        XCTAssertEqual(box.label, "Add a message (optional)")
        // It grows with what is written, to four lines, and stays in sight.
        let low = box.frame.height
        // (Touched inside its edge, over its one line of words.)
        beside(box, over: true)
        box.typeText("for **Bo**\nand me\nand you\nand all")
        try await eventually("the box grown to four lines") { box.frame.height > low + 40 }
        still(box)
        let four = box.frame.height
        inSight("with four lines")
        box.typeText("\nand more")
        still(box)
        XCTAssertEqual(box.frame.height, four, accuracy: 2, "no higher than four lines")
        inSight("with five lines")
        box.typeText(String(repeating: XCUIKeyboardKey.delete.rawValue, count: "\nand you\nand all\nand more".count))
        try await eventually("what is to go") { box.value as? String == "for **Bo**\nand me" }
        // (Sought by name: with the keyboard up the list has little room.)
        func tick(_ room: String, _ name: String) {
            sought.tap()
            sought.typeText(name)
            tap(element("forward-to \(room)"), until: chosen(room), "\(name), ticked")
            element("rooms-search-clear").tap()
        }
        tick(notes, "Notes")
        tick(shed, "Shed")
        let both = app.buttons.matching(NSPredicate(format: "identifier == 'send-to' AND label == 'Forward to 2 conversations'")).firstMatch
        XCTAssertTrue(both.waitForExistence(timeout: 10), "how many, on the way to send")
        shot("forward-words")
        both.tap()
        XCTAssertTrue(showing("Sent to 2 conversations").waitForExistence(timeout: 30), "both have it")

        // In the one that is not encrypted, as everyone reads it: the words, then the message,
        // with its card. (The server gives the newest first.)
        func there() async throws -> [[String: Any]] {
            try await me.events(in: notesId).reversed().filter { $0["type"] as? String == "m.room.message" }
                .compactMap { $0["content"] as? [String: Any] }
        }
        let sent = try await there()
        XCTAssertEqual(sent.compactMap { $0["body"] as? String }, ["for **Bo**\nand me", glaze], "the words first")
        guard sent.count == 2 else { return }
        XCTAssertTrue((sent[0]["formatted_body"] as? String ?? "").contains("<strong>Bo</strong>"), "as written in a box: \(sent[0])")
        XCTAssertNil(sent[0]["com.famedly.app.forwarded"], "not forwarded from anywhere")
        XCTAssertNotNil(sent[1]["com.famedly.app.forwarded"], "the forward says where from")
        let card = (sent[1]["m.url_previews"] as? [[String: Any]])?.first
        XCTAssertEqual(card?["matrix:matched_url"] as? String, page, "the card of its link: \(sent[1])")
        XCTAssertEqual(card?["og:title"] as? String, "Deep blue", "what it says: \(sent[1])")

        // And in the encrypted one, opened from how it went: the same, in that order.
        tap(element("sent-to \(shed)"), until: message(glaze), "the shed, with the forward")
        XCTAssertTrue(message("for Bo").waitForExistence(timeout: 30), "the words there")
        XCTAssertLessThan(message("for Bo").frame.minY, message(glaze).frame.minY, "the words above the message")
        XCTAssertTrue(app.descendants(matching: .any).matching(NSPredicate(format: "label CONTAINS 'Deep blue'"))
            .firstMatch.waitForExistence(timeout: 30), "its card")
        shot("forwarded-with-words")

        // Only blanks: the message goes alone.
        back()
        touch(app.buttons["room \(kiln)"], until: message(glaze), "the kiln again")
        press(message(glaze), until: element("action-forward"), "sending on offered again")
        tap(element("action-forward"), until: box, "where to, once more")
        beside(box, over: false)
        box.typeText("  \n ")
        tick(notes, "Notes")
        tap(send, until: showing("Forwarded to \(notes)."), "sent on")
        let bodies = try await there().compactMap { $0["body"] as? String }
        XCTAssertEqual(bodies, ["for **Bo**\nand me", glaze, glaze], "nothing of the blanks")
    }

    /// A touch `over` the one line of words of an empty box, or under them, at the edge of the
    /// 44 points about them that a control is to be touched over, gives the box the keyboard.
    /// (The accessibility audit weighs the words alone: `touchedOver`, Audit.swift.)
    private func beside(_ box: XCUIElement, over: Bool) {
        let words = box.frame
        let reach = (44 - words.height) / 2
        XCTAssertGreaterThan(reach, 0, "one line of words, \(words)")
        XCTAssertFalse(app.keyboards.firstMatch.exists, "no keyboard yet")
        app.coordinate(withNormalizedOffset: .zero)
            .withOffset(CGVector(dx: words.midX, dy: over ? words.minY - reach : words.maxY + reach)).tap()
        XCTAssertTrue(app.keyboards.firstMatch.waitForExistence(timeout: 10), "the keyboard, touched \(over ? "over" : "under") the words")
    }

    /// The row of a conversation that is ticked.
    private func chosen(_ room: String) -> XCUIElement {
        app.descendants(matching: .any).matching(NSPredicate(format: "identifier == %@ AND isSelected == true", "forward-to \(room)")).firstMatch
    }
}

private func part(_ text: String) -> String {
    text.addingPercentEncoding(withAllowedCharacters: .alphanumerics.union(CharacterSet(charactersIn: "-._~")))!
}
