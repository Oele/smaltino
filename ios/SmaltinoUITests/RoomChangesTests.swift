import XCTest

/// Changes of the room that follow each other, told in one line that opens (RoomChanges.swift),
/// as Android's `RoomChangesTest` and the web's media.spec.ts.
final class RoomChangesTests: FurnitureTest {
    /// Where the lines that say the topic was changed stand on screen, from the top down, by one
    /// look at all of it. (Such a line and its words may both be told, in the same place.)
    private func topics() -> [CGRect] {
        var lines: [CGRect] = []
        func look(_ node: any XCUIElementSnapshot) {
            let frame = node.frame
            if node.label.contains("changed the topic"), !frame.isEmpty, !lines.contains(where: { abs($0.midY - frame.midY) < 8 }) {
                lines.append(frame)
            }
            node.children.forEach(look)
        }
        if let all = try? app.snapshot() { look(all) }
        return lines.sorted { $0.minY < $1.minY }
    }

    /// Three or more changes in a row stand in one line, which opens and closes; two do not, and
    /// what is not to be missed never does: who was banned stands in sight between them.
    /// Pictured by day and by night (`room-changes`, `room-changes-open`).
    func testThreeChangesFoldIntoALineAndWhatMattersStaysInSight() async throws {
        let lab = try Lab()
        let run = Lab.run
        let me = "may\(run)"
        try await lab.register(me, "may-secret-1")
        let bea = try await lab.register("bea\(run)", "bea-secret-1", signedIn: true)
        let pip = try await lab.register("pip\(run)", "pip-secret-1", signedIn: true)
        let room = "Pottery \(run)"
        let roomId = try await bea.createRoom(named: room, invite: ["@\(me):\(bea.server)", pip.userId])
        try await pip.join(roomId)
        try await bea.send("the kiln is free on Friday", to: roomId)
        func topic(_ words: String) async throws { try await bea.setState("m.room.topic", ["topic": words], in: roomId) }

        signIn(lab, me, "may-secret-1")
        accept(room, saying: "the kiln is free on Friday")
        // (Something said since may joined: her joining is a change of the room too.)
        try await bea.send("the glazes are in", to: roomId)
        let before = message("the glazes are in")
        XCTAssertTrue(before.waitForExistence(timeout: 30), "what was said since")
        // The line under the message: the room's own beginning may stand in one above it.
        let closed = app.buttons.matching(identifier: "room-changes"), opened = app.buttons.matching(identifier: "room-changes-open")
        func under(_ lines: XCUIElementQuery) -> XCUIElement? {
            lines.allElementsBoundByIndex.last { $0.exists && $0.frame.minY > before.frame.midY }
        }
        try await topic("Glazing on Friday")
        try await topic("Glazing on Saturday")
        try await eventually("two changes, as they are") { topics().count == 2 }
        XCTAssertNil(under(closed), "no line for two")

        try await topic("Glazing on Sunday")
        try await eventually("three in a line") { under(closed)?.label == "3 room changes" }
        try await eventually("none of them by itself", seconds: 10) { topics().isEmpty }
        try await bea.ban(pip.userId, saying: "glaze thief", in: roomId)
        let banned = showing("glaze thief")
        XCTAssertTrue(banned.waitForExistence(timeout: 30), "who was banned, and why, in sight")
        try await topic("Glazing on Monday")
        try await eventually("one after it, as it is") { topics().count == 1 }
        XCTAssertEqual(under(closed)?.label, "3 room changes", "what matters ends the line")
        settle()
        shot("room-changes")

        let line = try XCTUnwrap(under(closed), "the line")
        line.tap()
        try await eventually("opened, each by itself", seconds: 10) { topics().count == 4 }
        let stand = topics()
        let open = try XCTUnwrap(under(opened), "the line, open")
        XCTAssertLessThan(open.frame.midY, stand[0].midY, "the line over what it stands for")
        XCTAssertLessThan(stand[2].midY, banned.frame.midY, "which stand before the ban")
        XCTAssertLessThan(banned.frame.midY, stand[3].midY, "and the one after it under that")
        settle()
        shot("room-changes-open")
        for look in ["dark"] {
            app.terminate()
            app.launchArguments = ["--mute", "-brightness", look]
            app.launch()
            XCTAssertTrue(before.waitForExistence(timeout: 60), "the conversation, in \(look)")
            try await eventually("the line, closed again in an app started anew") {
                under(closed)?.label == "3 room changes"
            }
            settle()
            shot("room-changes-\(look)")
            under(closed)?.tap()
            try await eventually("opened, in \(look)", seconds: 10) { topics().count == 4 }
            settle()
            shot("room-changes-open-\(look)")
        }
        under(opened)?.tap()
        try await eventually("closed again", seconds: 10) { topics().count == 1 }
        XCTAssertTrue(banned.exists && before.exists, "what is not of the line, as it was")
    }

    /// Opened and closed further up in the conversation, the line stays where it is, with what is
    /// over it; older messages and lines that come in above it move nothing; and at the end what
    /// opens is in sight over the box, with its line.
    func testALineOpensInItsPlace() async throws {
        let lab = try Lab()
        let run = Lab.run
        let me = "ada\(run)"
        try await lab.register(me, "ada-secret-1")
        let rob = try await lab.register("rob\(run)", "rob-secret-1", signedIn: true)
        let room = "Log \(run)"
        let roomId = try await rob.createRoom(named: room, invite: ["@\(me):\(rob.server)"])
        func line(_ n: Int) -> String { String(format: "line %03d of the log", n) }
        var said = 0
        func change(_ times: Int) async throws {
            for _ in 0..<times {
                said += 1
                try await rob.setState("m.room.topic", ["topic": "Subject \(said)"], in: roomId)
            }
        }
        // Four changes after each ten messages: lines in what comes in above as well.
        for n in 1...100 {
            try await rob.send(line(n), to: roomId)
            if n % 10 == 0, n < 100 { try await change(4) }
        }
        signIn(lab, me, "ada-secret-1")
        accept(room, saying: line(100))
        still(message(line(100)))

        // Up until the line under message 80 stands in the middle of the screen, as it does.
        let window = app.windows.firstMatch.frame
        let above = message(line(80)), closed = app.buttons.matching(identifier: "room-changes")
        let opened = app.buttons.matching(identifier: "room-changes-open")
        func foldUnderIt() -> XCUIElement? {
            guard above.exists else { return nil }
            let foot = above.frame.maxY
            return closed.allElementsBoundByIndex.first { $0.frame.minY >= foot - 1 && $0.frame.minY < foot + 60 }
        }
        for _ in 0..<40 where !(above.exists && above.frame.minY > window.height * 0.3) { goBack(by: 0.15, times: 1) }
        still(above)
        // Older messages come in meanwhile, with their own lines.
        try await Task.sleep(for: .seconds(3))
        let fold = try XCTUnwrap(foldUnderIt(), "the line under message 80, at \(above.frame)")
        XCTAssertEqual(fold.label, "4 room changes")
        let (stoodAbove, stoodLine) = (above.frame, fold.frame)
        try await Task.sleep(for: .seconds(3))
        XCTAssertEqual(above.frame.minY, stoodAbove.minY, accuracy: 2, "still as older ones come")
        shot("room-changes-place-closed")
        fold.tap()
        try await eventually("opened: its changes", seconds: 10) { topics().count == 4 }
        settle()
        shot("room-changes-place-open")
        XCTAssertEqual(above.frame.minY, stoodAbove.minY, accuracy: 2, "opened: what is over the line stays")
        let open = opened.firstMatch
        XCTAssertEqual(open.frame.minY, stoodLine.minY, accuracy: 2, "opened: the line stays")
        XCTAssertGreaterThanOrEqual(topics().first?.minY ?? 0, open.frame.maxY - 2, "its changes under it")
        open.tap()
        try await eventually("closed again", seconds: 10) { topics().isEmpty }
        still(above)
        XCTAssertEqual(above.frame.minY, stoodAbove.minY, accuracy: 2, "closed: what is over the line stays")
        XCTAssertEqual(foldUnderIt()?.frame.minY ?? 0, stoodLine.minY, accuracy: 2, "closed: the line stays")

        // At the end: what opens is in sight, over the box, and so is its line.
        app.buttons["jump-latest"].coordinate(withNormalizedOffset: CGVector(dx: 0.1, dy: 0.1)).tap()
        try await eventually("at the latest") { inSight(message(line(100))) }
        // (Below a message sent since ada joined: her joining is a change of the room too.)
        try await rob.send(line(101), to: roomId)
        let last = message(line(101))
        try await eventually("the latest message") { inSight(last) }
        try await change(5)
        try await eventually("five changes in a line at the end") {
            closed.allElementsBoundByIndex.last?.label == "5 room changes" && inSight(last)
        }
        still(last)
        let atEnd = try XCTUnwrap(closed.allElementsBoundByIndex.last)
        XCTAssertLessThanOrEqual(atEnd.frame.maxY, element("composer").frame.minY, "the line over the box")
        shot("room-changes-end-closed")
        atEnd.tap()
        try await eventually("opened at the end", seconds: 10) { topics().count == 5 }
        settle()
        shot("room-changes-end-open")
        let lowest = try XCTUnwrap(topics().last)
        XCTAssertLessThanOrEqual(lowest.maxY, element("composer").frame.minY, "the last change in sight, over the box")
        XCTAssertGreaterThan(lowest.minY, window.height * 0.4, "at the end still")
        XCTAssertTrue(inSight(opened.firstMatch), "and its line")
    }
}
