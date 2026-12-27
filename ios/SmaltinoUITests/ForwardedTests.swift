import XCTest

/// A message forwarded to another room says over what it says who first wrote it and when
/// (MSC2723), and stays the message of who forwarded it. For a reader who is in the room it
/// was written in, a touch leads there, to the original, marked as a linked message is. One
/// that another app forwarded, from a room the reader is not in, is read the same way, and
/// only says so. As the web's "a forwarded message says who wrote it and when, and leads to
/// the original" and Android's ForwardedTest.
final class ForwardedTests: RoomTest {
    func testAForwardedMessageSaysWhoWroteItAndLeadsToTheOriginal() async throws {
        let lab = try Lab()
        let run = Lab.run
        let ada = try await lab.register("ada\(run)", "ada-secret-1", signedIn: true)
        let bob = try await lab.register("bob\(run)", "bob-secret-1", signedIn: true)
        let me = try await lab.register("cleo\(run)", "cleo-secret-1", signedIn: true)
        try await ada.callItself("Ada \(run)")
        // Ada writes in the kiln, where Bob and Cleo are too; Bob and Cleo share the shed.
        let (kiln, shed) = ("Kiln \(run)", "Shed \(run)")
        let kilnId = try await ada.createRoom(named: kiln, invite: [bob.userId, me.userId])
        try await bob.join(kilnId)
        try await me.join(kilnId)
        let shedId = try await bob.createRoom(named: shed, invite: [me.userId])
        try await me.join(shedId)
        try await ada.send("the glaze is ready", to: kilnId)

        // Bob, on a device of his, forwards it to the shed.
        let bobs = try await Peer.signIn(lab, "bob\(run)", "bob-secret-1")
        let seen = Seen()
        // (Once his first sync has brought the room: until then the device knows of no kiln.)
        var opened: Timeline?
        try await eventually("the kiln on bob's device", seconds: 60) {
            if opened == nil { opened = try? await bobs.client.openTimeline(roomId: kilnId, listener: seen) }
            return opened != nil
        }
        let kilnAtBob = opened!
        try await eventually("ada's message at bob's", seconds: 60) { seen.id(of: "the glaze is ready") != nil }
        try await kilnAtBob.forward(id: seen.id(of: "the glaze is ready")!, toRoomId: shedId)

        // Cleo has it in the shed as Bob's message, from Ada, with the day and time Ada wrote it.
        signIn(lab, "cleo\(run)", "cleo-secret-1")
        touch(app.buttons["room \(shed)"], until: message("the glaze is ready"), "the shed, with the forward")
        let from = element("forwarded")
        XCTAssertTrue(from.waitForExistence(timeout: 30), "where it was first written")
        let year = String(Calendar.current.component(.year, from: .now))
        XCTAssertTrue(from.label.hasPrefix("Forwarded from Ada \(run), "), from.label)
        XCTAssertTrue(from.label.contains(year), "with the year: \(from.label)")
        XCTAssertEqual(from.elementType, .button, "something to touch")
        XCTAssertTrue(message("the glaze is ready").label.contains("bob\(run)"), "under Bob's name: \(message("the glaze is ready").label)")
        XCTAssertFalse(message("the glaze is ready").label.contains("Forwarded from"), "said apart from the message's words")
        shot("forwarded-light")
        // By night too.
        back()
        openSettings("appearance")
        let appearance = app.segmentedControls["appearance"]
        reach(appearance, "the choice of light or dark")
        appearance.buttons["Dark"].tap()
        closeAccount()
        touch(app.buttons["room \(shed)"], until: from, "the shed again, by night")
        shot("forwarded-dark")

        // A touch: the kiln, at Ada's message there, marked.
        from.tap()
        try await eventually("the kiln") { element("room-title").label.contains(kiln) }
        try await eventually("the original, marked") { linked().count == 1 && linked()[0].contains("the glaze is ready") }
        XCTAssertFalse(element("forwarded").exists, "the original is no forward")

        // Forwarded by another app, from a room Cleo is not in: who wrote it (by Matrix ID,
        // the forward giving no name) and when, and nothing to touch.
        let server = ada.server
        try await ada.sendContent([
            "msgtype": "m.text", "body": "passed on from elsewhere",
            "com.famedly.app.forwarded": [
                "event_id": "$elsewhere\(run):\(server)", "room_id": "!elsewhere\(run):\(server)",
                "sender": "@dora\(run):\(server)", "origin_server_ts": 1_750_000_000_000,
            ] as [String: Any],
        ], to: kilnId)
        XCTAssertTrue(message("passed on from elsewhere").waitForExistence(timeout: 30), "the other app's forward")
        let elsewhere = app.descendants(matching: .any)
            .matching(NSPredicate(format: "identifier == 'forwarded' AND label CONTAINS %@", "@dora\(run):\(server)"))
            .firstMatch
        XCTAssertTrue(elsewhere.waitForExistence(timeout: 30), "where that one was first written")
        XCTAssertTrue(elsewhere.label.hasPrefix("Forwarded from @dora\(run):\(server), "), elsewhere.label)
        XCTAssertTrue(elsewhere.label.contains("2025"), "its year: \(elsewhere.label)")
        XCTAssertNotEqual(elsewhere.elementType, .button, "nothing to touch")
    }

    /// The labels of the messages in sight that say they are the one a link led to.
    private func linked() -> [String] {
        app.descendants(matching: .any)
            .matching(NSPredicate(format: "identifier == 'message' AND label CONTAINS %@", "Linked message"))
            .allElementsBoundByIndex
            .map(\.label)
    }
}

/// What a timeline of the core's shows, kept as it comes (on the core's threads).
private final class Seen: TimelineListener, @unchecked Sendable {
    private let lock = NSLock()
    private var items: [TimelineItem] = []

    func onUpdate(items: [TimelineItem]) { lock.withLock { self.items = items } }

    /// The item of the message with these words, once it is with the server.
    func id(of words: String) -> String? {
        for item in lock.withLock({ items }) {
            if case let .event(id, _, _, _, _, _, _, _, .text(text, _), _, _, _, _, _, _, _, true, _, _, _, _, _, _, _, _, _, _, _, _, _) = item,
               text == words {
                return id
            }
        }
        return nil
    }
}

private func part(_ text: String) -> String {
    text.addingPercentEncoding(withAllowedCharacters: .alphanumerics.union(CharacterSet(charactersIn: "-._~")))!
}

private extension Someone {
    /// Gives this account a name to be shown by.
    func callItself(_ name: String) async throws {
        _ = try await lab.call("PUT", "/_matrix/client/v3/profile/\(part(userId))/displayname", ["displayname": name], token: token)
    }

    /// Sends a message of this content as it is, as another app would.
    func sendContent(_ content: [String: Any], to roomId: String) async throws {
        _ = try await lab.call("PUT", "/_matrix/client/v3/rooms/\(part(roomId))/send/m.room.message/\(UUID().uuidString)",
                               content, token: token)
    }
}
