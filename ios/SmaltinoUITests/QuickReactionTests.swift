import XCTest

/// The reactions one touch away, in what can be done with a message: the emoji picked most
/// often (of those picked as often, the latest first), then the usual ones; six, each once. A
/// reaction from them counts as picked, as one from all the emoji does. As Android's
/// QuickReactionsTest and the web's chat.spec.ts have it.
final class QuickReactionTests: RoomTest {
    func testTheReactionsOneTouchAwayAreThosePickedMostOftenThenTheUsualOnes() async throws {
        let lab = try Lab()
        let run = Lab.run
        let me = "ria\(run)"
        // (Signed in here too: a device of Ria's beside the app, for what the account keeps.)
        let mine = try await lab.register(me, "ria-secret-1", signedIn: true)
        let sol = try await lab.register("sol\(run)", "sol-secret-1", signedIn: true)
        let room = "Glazes \(run)"
        let roomId = try await sol.createRoom(named: room, invite: [mine.userId])
        _ = try await sol.send("the celadon came out well", to: roomId)

        signIn(lab, me, "ria-secret-1")
        accept(room, saying: "the celadon came out well")
        let said = message("the celadon came out well")

        // Nothing picked yet: the usual six, as they always were.
        let usual = ["👍", "❤️", "😂", "🎉", "😮", "😢"]
        press(said, until: element("react 👍"), "the reactions one touch away")
        try await offering(usual, "the usual ones")
        shot("quick-reactions-usual")
        putAway(element("react 👍"))

        // Picked twice on another device: the account keeps it, and it comes first here.
        try await mine.setAccountData("io.element.recent_emoji", ["recent_emoji": [["🦊", 2]]])
        try await eventually("the fox that another device picked, first", seconds: 60) {
            press(said, until: element("react-more"), "what can be done with the message")
            defer { putAway(element("react-more")) }
            return offered() == ["🦊", "👍", "❤️", "😂", "🎉", "😮"]
        }

        // Picked once from all the emoji, just now: after the one picked twice, which stays
        // first, and before the usual ones, the last of which makes way.
        pick("rocket", for: said)
        XCTAssertTrue(reaction("🚀 1").waitForExistence(timeout: 30), "the rocket under the message")
        press(said, until: element("react 🚀"), "the rocket among the reactions one touch away")
        try await offering(["🦊", "🚀", "👍", "❤️", "😂", "🎉"], "the fox picked twice first, then the rocket")
        shot("quick-reactions-picked")
        putAway(element("react 🚀"))

        // One of the usual ones, picked once: as often as the rocket and later, so before it;
        // and not twice.
        pick("red heart", for: said)
        XCTAssertTrue(reaction("❤️ 1").waitForExistence(timeout: 30), "the heart under the message")
        press(said, until: element("react ❤️"), "the reactions one touch away")
        try await offering(["🦊", "❤️", "🚀", "👍", "😂", "🎉"], "the heart before the rocket, and once")
        putAway(element("react ❤️"))

        // One of the reactions one touch away counts as picked too, at once: the heart a
        // second time (which takes the reaction back), as often as the fox now and later, so
        // first.
        press(said, until: element("react ❤️"), "the reactions one touch away")
        element("react ❤️").tap()
        XCTAssertTrue(reaction("❤️ 1").waitForNonExistence(timeout: 30), "the heart taken back")
        press(said, until: element("react ❤️"), "the reactions one touch away")
        try await offering(["❤️", "🦊", "🚀", "👍", "😂", "🎉"], "the heart picked twice, and last, first")
        putAway(element("react ❤️"))
        // The Element list carries over to Matrix. Both copies keep the latest first
        // and count each pick once.
        try await eventually("all three kept as Matrix emoji and totals, latest first") {
            let kept = await mine.accountData("m.recent_emoji")?["recent_emoji"] as? [[String: Any]] ?? []
            return kept.map { $0["emoji"] as? String } == ["❤️", "🚀", "🦊"]
                && kept.map { $0["total"] as? Int } == [2, 1, 2]
        }
        try await eventually("all three kept with the account, the latest first, counted") {
            let kept = await mine.accountData("io.element.recent_emoji")?["recent_emoji"] as? [[Any]] ?? []
            return kept.map { "\($0.first ?? "") \($0.last ?? "")" } == ["❤️ 2", "🚀 1", "🦊 2"]
        }

        // Another device cleared just the Matrix list. Neither the local list nor
        // Element's copy should bring the old reactions back.
        try await mine.setAccountData("m.recent_emoji", ["recent_emoji": [Any]()])
        try await eventually("the usual six again after the Matrix list was cleared", seconds: 60) {
            press(said, until: element("react-more"), "what can be done with the message")
            defer { putAway(element("react-more")) }
            return offered() == usual
        }
    }

    /// The reactions one touch away, as they stand now, in order.
    private func offered() -> [String] {
        app.buttons.matching(NSPredicate(format: "identifier BEGINSWITH 'react '")).allElementsBoundByIndex
            .map { String($0.identifier.dropFirst("react ".count)) }
    }

    /// Waits until the reactions one touch away are `keys`: those picked come from the account
    /// a moment after what can be done with the message is shown.
    private func offering(_ keys: [String], _ what: String) async throws {
        try await eventually("\(what): \(keys), not \(offered())") { offered() == keys }
    }

    /// Reacts to `message` with the emoji of that name, from all of them.
    private func pick(_ name: String, for message: XCUIElement) {
        press(message, until: element("react-more"), "the way to more reactions")
        tap(element("react-more"), until: element("emoji-search"), "every emoji, to pick from")
        write(name, in: "emoji-search")
        let found = app.buttons[name]
        XCTAssertTrue(found.waitForExistence(timeout: 30), "\(name), found")
        found.tap()
    }

    /// Puts what can be done with a message away again, with a touch beside it.
    private func putAway(_ action: XCUIElement) {
        for _ in 0..<3 where action.exists {
            app.coordinate(withNormalizedOffset: CGVector(dx: 0.5, dy: 0.08)).tap()
            _ = action.waitForNonExistence(timeout: 5)
        }
        XCTAssertFalse(action.exists, "what can be done with the message, put away")
    }

    /// A reaction under a message, by what it reads, such as "👍 1".
    private func reaction(_ label: String) -> XCUIElement {
        app.buttons.matching(NSPredicate(format: "identifier == 'reaction' AND label == %@", label)).firstMatch
    }
}
