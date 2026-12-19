import XCTest

/// A long press on someone's name or picture beside a message brings up what can be done
/// about them, as their page has it, in its order, with the trout among it: as on Android
/// and the web. A long press on the message itself still offers what can
/// be done with the message. And the trout from their page.
final class PersonMenuTests: RoomTest {
    /// Puts what can be done with a message away again, with a touch above it.
    private func putAway(_ action: XCUIElement) {
        for _ in 0..<3 where action.exists {
            app.coordinate(withNormalizedOffset: CGVector(dx: 0.5, dy: 0.08)).tap()
            _ = action.waitForNonExistence(timeout: 5)
        }
        XCTAssertFalse(action.exists, "what can be done with the message, put away")
    }

    /// The trout at the other's, said of them by name, `count` times by now.
    private func slapped(_ count: Int, at who: Someone, in roomId: String, named name: String) async throws {
        try await eventually("\(count) slap(s) at \(name)'s", seconds: 60) {
            let emotes = try await who.events(in: roomId).compactMap { $0["content"] as? [String: Any] }.filter {
                $0["msgtype"] as? String == "m.emote"
                    && ($0["body"] as? String)?.contains("around a bit with a large trout") == true
                    && ($0["body"] as? String)?.contains(name) == true
            }
            return emotes.count >= count
        }
    }

    func testALongPressOnWhoWroteAMessageOffersWhatCanBeDoneAboutThem() async throws {
        let lab = try Lab()
        let run = Lab.run
        let me = try await lab.register("ivo\(run)", "ivo-secret-1", signedIn: true)
        let jan = try await lab.register("jan\(run)", "jan-secret-1", signedIn: true)
        let room = "Kiln \(run)"
        let roomId = try await jan.createRoom(named: room, invite: [me.userId])
        try await me.join(roomId)
        try await jan.send("the kiln is hot", to: roomId)

        signIn(lab, "ivo\(run)", "ivo-secret-1")
        touch(app.buttons["room \(room)"], until: message("the kiln is hot"), "the conversation")

        // On the picture: what can be done about Jan, in the order of Jan's page. (Ivo keeps
        // no order in Jan's room: no roles, no taking out or banning.)
        let slap = app.buttons["Slap"]
        holdSender(of: "the kiln is hot", until: slap, "Jan's menu")
        let order = ["About jan\(run)", "Mention", "Message", "Slap", "Ignore", "Report"]
        for entry in order { XCTAssertTrue(app.buttons[entry].waitForExistence(timeout: 10), "\(entry) in Jan's menu") }
        let tops = order.map { app.buttons[$0].frame.minY }
        XCTAssertEqual(tops, tops.sorted(), "in the order of the page: \(order) at \(tops)")
        for absent in ["Member", "Moderator", "Remove from room", "Ban from room"] {
            XCTAssertFalse(app.buttons[absent].exists, "no \(absent) for one who keeps no order")
        }
        XCTAssertFalse(element("action-reply").exists, "not the message's actions")
        shot("person-menu")

        // The trout: said in the room, of Jan, by name.
        slap.tap()
        XCTAssertTrue(slap.waitForNonExistence(timeout: 15), "the menu gone")
        XCTAssertTrue(showing("around a bit with a large trout").waitForExistence(timeout: 60), "the slap, in the conversation")
        try await slapped(1, at: jan, in: roomId, named: "jan\(run)")
        shot("slapped")

        // Named in the box from there, the message points at them.
        let mention = app.buttons["Mention"]
        holdSender(of: "the kiln is hot", until: mention, "Jan's menu again")
        mention.tap()
        let composer = element("composer")
        try await eventually("Jan named in the box") { (composer.value as? String)?.contains("@jan\(run) ") == true }
        app.buttons["send"].tap()
        try await eventually("the message that names Jan, at Jan's", seconds: 60) {
            try await jan.events(in: roomId).contains { event in
                let content = event["content"] as? [String: Any]
                let named = (content?["m.mentions"] as? [String: Any])?["user_ids"] as? [String] ?? []
                return content?["msgtype"] as? String == "m.text" && named.contains(jan.userId)
            }
        }

        // What is asked first is asked on their page: reporting, with why.
        let report = app.buttons["Report"]
        holdSender(of: "the kiln is hot", until: report, "Jan's menu once more")
        report.tap()
        XCTAssertTrue(showing("Report jan\(run)?").waitForExistence(timeout: 30), "the question, on Jan's page")
        shot("person-report")
        app.alerts.buttons["Cancel"].tap()
        element("person-close").tap()
        XCTAssertTrue(element("person-name").waitForNonExistence(timeout: 15), "the page gone")

        // From Jan's page, the trout as well; the page is done with then.
        touchSender(of: "the kiln is hot")
        let fromPage = element("person-slap")
        XCTAssertTrue(fromPage.waitForExistence(timeout: 30), "the trout on Jan's page")
        shot("person-page-slap")
        fromPage.tap()
        XCTAssertTrue(element("person-name").waitForNonExistence(timeout: 30), "the page done with")
        try await slapped(2, at: jan, in: roomId, named: "jan\(run)")

        // A long press on the message itself offers what can be done with it, as before.
        press(message("the kiln is hot"), until: element("action-reply"), "the message's actions")
        XCTAssertFalse(app.buttons["Slap"].exists, "not Jan's menu")
        shot("message-actions")
        putAway(element("action-reply"))

        // To VoiceOver the message is one element, which offers both as its actions ("About
        // jan…", the way to all the menu offers, and "Message actions"): VoiceOver says
        // there are actions on it. (Its actions themselves are not to be had by a test.)
        let said = message("the kiln is hot")
        XCTAssertTrue(said.waitForExistence(timeout: 15), "the message again")
        XCTAssertTrue(said.label.contains("the kiln is hot"), "the message read as one: \(said.label)")
        if let heard = voiceOverSays("the message", until: { $0.contains("the kiln is hot") }) {
            XCTAssertTrue(heard.last?.localizedCaseInsensitiveContains("actions available") == true,
                          "VoiceOver says there are actions on the message: \(heard)")
        }
    }
}
