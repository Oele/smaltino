import XCTest

/// The app leaves the screen and comes back. Out of sight it pauses the core, which stops
/// syncing and closes its databases; back, the core resumes (Background.swift).
final class BackgroundTests: AppTest {
    /// What was said while the app was away is there when it comes back, in the conversation
    /// that was open and in the list of rooms; what is written after goes out; and so does
    /// what was sent with the last touch before the app left.
    /// This covers the usual pause. The second test keeps sync running while away.
    func testWhatWasSaidWhileTheAppWasAwayIsThereWhenItComesBack() async throws {
        let lab = try Lab()
        let run = Lab.run
        let me = "noa\(run)"
        try await lab.register(me, "noa-secret-1")
        let pim = try await lab.register("pim\(run)", "pim-secret-1", signedIn: true)
        let myId = "@\(me):\(pim.userId.split(separator: ":", maxSplits: 1)[1])"
        let room = "Harbour \(run)"
        let roomId = try await pim.createRoom(named: room, invite: [myId])
        try await pim.send("the ferry leaves at eight", to: roomId)

        signIn(lab, me, "noa-secret-1")
        expandSection("Invites")
        let accept = app.buttons["accept \(room)"]
        XCTAssertTrue(accept.waitForExistence(timeout: 60), "the invitation to \(room)")
        tap(accept, until: message("the ferry leaves at eight"), "Pim's message")
        // On screen, what comes in is read, and said to be.
        let seen = try await pim.send("are you coming?", to: roomId)
        XCTAssertTrue(message("are you coming?").waitForExistence(timeout: 30), "what Pim says while the app is on screen")
        try await eventually("Pim sees that it was read") {
            try await pim.readers(of: seen, in: roomId).contains(myId)
        }
        shot("before-leaving")

        // The app leaves the screen with the conversation open. What Pim says now it does
        // not take in: nobody has read it, for as long as the app is away.
        try await leave()
        try await pim.send("it left without you", to: roomId)
        let last = try await pim.send("the next one is at ten", to: roomId)
        try await Task.sleep(for: .seconds(6))
        let readWhileAway = try await pim.readers(of: last, in: roomId)
        XCTAssertFalse(readWhileAway.contains(myId), "the app read a message while it was away: it did not pause")

        // Back on screen: the conversation as it was left, with what was said meanwhile,
        // and read now.
        app.activate()
        XCTAssertTrue(message("the next one is at ten").waitForExistence(timeout: 60), "what Pim said last, after coming back")
        XCTAssertTrue(message("it left without you").exists, "what Pim said first, after coming back")
        XCTAssertTrue(message("the ferry leaves at eight").exists, "what was there before")
        shot("back")
        try await eventually("Pim sees that the last message was read, after the app came back") {
            try await pim.readers(of: last, in: roomId).contains(myId)
        }

        // What is written now goes out.
        let composer = element("composer")
        composer.tap()
        composer.typeText("then I take the ten")
        app.buttons["send"].tap()
        XCTAssertTrue(message("then I take the ten").waitForExistence(timeout: 30), "the message sent after coming back")
        try await eventually("Pim receives what was written after coming back") {
            try await pim.messages(in: roomId).contains("then I take the ten")
        }

        // Sent with the last touch before the app leaves: it goes out all the same, while
        // the app is away.
        composer.tap()
        composer.typeText("see you at the quay")
        app.buttons["send"].tap()
        XCUIDevice.shared.press(.home)
        try await eventually("Pim receives what was sent as the app left") {
            try await pim.messages(in: roomId).contains("see you at the quay")
        }
        try await Task.sleep(for: .seconds(3))
        app.activate()
        XCTAssertTrue(message("see you at the quay").waitForExistence(timeout: 30), "what was sent as the app left, after coming back")

        // And from the list of rooms: what is said while the app is away shows there.
        app.navigationBars.buttons.firstMatch.tap()
        XCTAssertTrue(app.buttons["account"].waitForExistence(timeout: 30), "the rooms again")
        try await leave()
        try await pim.send("the quay is closed today", to: roomId)
        try await Task.sleep(for: .seconds(3))
        app.activate()
        XCTAssertTrue(showing("the quay is closed today").waitForExistence(timeout: 60), "what Pim said, in the list of rooms")
        shot("back-in-the-rooms")
        tap(app.buttons["room \(room)"], until: message("the quay is closed today"), "the conversation, opened after coming back")
    }

    /// When sync continues in the background, as during a call, the open conversation
    /// stays unread until the app comes back. No further message should be necessary.
    func testWhatCameOutOfSightIsReadWhenTheAppIsBack() async throws {
        let lab = try Lab()
        let run = Lab.run
        let me = "fenna\(run)"
        try await lab.register(me, "fenna-secret-1")
        let kees = try await lab.register("kees\(run)", "kees-secret-1", signedIn: true)
        let myId = "@\(me):\(kees.userId.split(separator: ":", maxSplits: 1)[1])"
        let room = "Lighthouse \(run)"
        let roomId = try await kees.createRoom(named: room, invite: [myId])
        try await kees.send("the light is on", to: roomId)

        app.launchArguments.append("--no-pause")
        signIn(lab, me, "fenna-secret-1")
        expandSection("Invites")
        let accept = app.buttons["accept \(room)"]
        XCTAssertTrue(accept.waitForExistence(timeout: 60), "the invitation to \(room)")
        tap(accept, until: message("the light is on"), "Kees's message")
        let seen = try await kees.send("can you see it?", to: roomId)
        XCTAssertTrue(message("can you see it?").waitForExistence(timeout: 30), "what Kees says while the app is on screen")
        try await eventually("Kees sees that it was read") {
            try await kees.readers(of: seen, in: roomId).contains(myId)
        }

        // Out of sight, the core goes on and takes in what Kees says; nobody reads it.
        try await leave()
        let last = try await kees.send("a ship in the fog", to: roomId)
        try await Task.sleep(for: .seconds(6))
        let readWhileAway = try await kees.readers(of: last, in: roomId)
        XCTAssertFalse(readWhileAway.contains(myId), "read while the app was out of sight")

        // Back on screen: read now, with nothing new to bring.
        app.activate()
        XCTAssertTrue(message("a ship in the fog").waitForExistence(timeout: 30), "what Kees said while the app was away")
        shot("back-while-syncing")
        try await eventually("Kees sees that it was read, after the app came back") {
            try await kees.readers(of: last, in: roomId).contains(myId)
        }
    }

    /// Sends the app off the screen, and gives it the moment its pause takes.
    private func leave() async throws {
        XCUIDevice.shared.press(.home)
        let away = app.wait(for: .runningBackground, timeout: 30) || app.state == .runningBackgroundSuspended
        XCTAssertTrue(away, "the app, off the screen")
        try await Task.sleep(for: .seconds(3))
    }
}

private extension Someone {
    /// Who has read the room up to the event `eventId`, as the server tells this account.
    /// (Asked in new words each time, as `typists` is.)
    func readers(of eventId: String, in roomId: String) async throws -> [String] {
        let nowhere = "!\(UUID().uuidString):nowhere.invalid"
        let filter = #"{"room":{"rooms":["\#(roomId)"],"not_rooms":["\#(nowhere)"],"timeline":{"limit":1},"state":{"types":[]},"ephemeral":{"types":["m.receipt"]}},"presence":{"types":[]},"account_data":{"types":[]}}"#
        let escaped = filter.addingPercentEncoding(withAllowedCharacters: .alphanumerics.union(CharacterSet(charactersIn: "-._~")))!
        let answer = try await lab.call("GET", "/_matrix/client/v3/sync?timeout=0&filter=\(escaped)", token: token)
        let joined = ((answer["rooms"] as? [String: Any])?["join"] as? [String: Any])?[roomId] as? [String: Any]
        let events = (joined?["ephemeral"] as? [String: Any])?["events"] as? [[String: Any]] ?? []
        return events.filter { $0["type"] as? String == "m.receipt" }
            .flatMap { receipt -> [String] in
                let onEvent = (receipt["content"] as? [String: Any])?[eventId] as? [String: Any]
                return Array(((onEvent?["m.read"] as? [String: Any]) ?? [:]).keys)
            }
    }
}
