import XCTest

/// Element X for Android as the one who calls: the real thing, on the desktop's emulator ex2,
/// driven through its screen by scripts/ex-peer-ios.py (docs/EXPEER.md), which also starts
/// this test. The two tell each other how far they are in a room of the lab server's,
/// `#expeer:SERVER`: Element X is ready to call someone, this test has made the conversation
/// and is signed in, the app rings, Element X gave up.
///
/// Without a run of scripts/ex-peer-ios.py waiting in that room, the test is skipped: a whole
/// suite passes it by.
final class ElementXTests: AppTest {
    /// Element X calls, and the app rings; the app is sent out of sight, and Element X gives
    /// up meanwhile. Brought back, the app does not ring for it, and neither does it once it
    /// is started anew: an iPhone stopped ringing when Element X gave up, and when the app
    /// was opened afterwards it rang the old ring again for a few seconds. The core's test of the same is in tests/expeer.rs.
    func testElementXGivesUpWhileTheAppIsAway() async throws {
        let lab = try Lab()
        let run = Lab.run
        let me = "exios\(run)"
        let mine = try await lab.register(me, "exios-secret-1", signedIn: true)
        let meeting = try await Meeting.join(lab, as: mine)
        let elementX = try await meeting.elementX()

        // A conversation of two with Element X, encrypted, as Element X makes one.
        let roomId = try await mine.createConversationForCalls(with: elementX, encrypted: true)
        app.launchArguments += ["--no-microphone"]
        signIn(lab, me, "exios-secret-1")
        try await meeting.say("ios ready \(roomId) \(mine.userId)")

        // Element X takes the invitation and calls: the app rings.
        let name = String(elementX.dropFirst().prefix { $0 != ":" })
        let ring = element("ring")
        let told = element("ring-told")
        try await eventually("Element X's ring", seconds: 180) { told.exists && told.label.hasPrefix(name) }
        shot("expeer-ring")
        try await meeting.say("ios rung \(roomId)")

        // Out of sight; Element X gives up meanwhile.
        XCUIDevice.shared.press(.home)
        let away = app.wait(for: .runningBackground, timeout: 30) || app.state == .runningBackgroundSuspended
        XCTAssertTrue(away, "the app, out of sight")
        try await meeting.heard("expeer gave up \(roomId)", seconds: 90)
        try await Task.sleep(for: .seconds(3))

        // Back: the ring, which was on as the app went, is over at once (a second for the
        // app to hear what it missed), and does not come back.
        app.activate()
        let back = Date()
        var lastRang: TimeInterval?
        while Date().timeIntervalSince(back) < 12 {
            if ring.exists {
                if lastRang ?? 0 <= 1 && Date().timeIntervalSince(back) > 1 { shot("expeer-rings-again-back") }
                lastRang = Date().timeIntervalSince(back)
            }
            try await Task.sleep(for: .milliseconds(250))
        }
        if let lastRang, lastRang > 1 {
            XCTFail("back in sight, the app rang for the call Element X gave up, until \(lastRang) s after")
        }

        // Started anew, from what it kept: no ring either.
        app.terminate()
        app.launchArguments = ["--mute", "--no-microphone"]
        app.launch()
        XCTAssertTrue(app.navigationBars.firstMatch.waitForExistence(timeout: 60), "the app, started anew")
        var rangAnew = false
        for _ in 0..<60 where !rangAnew {
            rangAnew = ring.exists
            try await Task.sleep(for: .milliseconds(250))
        }
        if rangAnew { shot("expeer-rings-again-started") }
        XCTAssertFalse(rangAnew, "started anew, the app rang for the call Element X gave up")
        try await meeting.say("ios done \(roomId)")
    }
}

/// The room in which this test and scripts/ex-peer-ios.py meet: what each says there is a
/// line of words ("expeer ready @ex:server 1764000000000 smaltino-a2da40e1", "ios ready
/// !room @me").
private struct Meeting {
    let lab: Lab
    let me: Someone
    let roomId: String

    /// How long ago Element X may have said that it is ready, for this test to take it up.
    static let fresh: TimeInterval = 15 * 60

    /// Joins the meeting room, or skips the test where there is none.
    static func join(_ lab: Lab, as me: Someone) async throws -> Meeting {
        let server = me.userId.split(separator: ":", maxSplits: 1).last.map(String.init) ?? ""
        let alias = "#expeer:\(server)"
        let escaped = alias.addingPercentEncoding(withAllowedCharacters: .alphanumerics)!
        guard let found = try? await lab.call("GET", "/_matrix/client/v3/directory/room/\(escaped)", token: me.token),
              let roomId = found["room_id"] as? String else {
            throw XCTSkip("no Element X: scripts/ex-peer-ios.py runs this test")
        }
        _ = try await lab.call("POST", "/_matrix/client/v3/join/\(escaped)", [:], token: me.token)
        return Meeting(lab: lab, me: me, roomId: roomId)
    }

    /// The account Element X is signed in to, as it said when it got ready: skipped where
    /// it said nothing lately, is busy with another test, or waits for another checkout's
    /// (it names the checkout's copy on the Mac, which is in the path of the screenshots).
    func elementX() async throws -> String {
        let said = try await lines()
        guard let last = said.first(where: { $0.body.hasPrefix("expeer ") }),
              last.body.hasPrefix("expeer ready "),
              Date().timeIntervalSince1970 * 1000 - last.at < Self.fresh * 1000 else {
            throw XCTSkip("no Element X waiting in the meeting room: scripts/ex-peer-ios.py runs this test")
        }
        let words = last.body.split(separator: " ").map(String.init)
        let shots = ProcessInfo.processInfo.environment["SMALTINO_SHOTS"] ?? ""
        let parts = URL(fileURLWithPath: shots).pathComponents
        let copy = parts.count >= 4 ? parts[parts.count - 4] : ""
        guard words.count >= 5, words[4] == copy else {
            throw XCTSkip("Element X waits for another checkout's test: \(last.body)")
        }
        return words[2]
    }

    func say(_ words: String) async throws {
        try await me.send(words, to: roomId)
    }

    /// Waits until someone else says `words` in the room.
    func heard(_ words: String, seconds: Double) async throws {
        let until = Date().addingTimeInterval(seconds)
        while Date() < until {
            if try await lines().contains(where: { $0.body == words && $0.sender != me.userId }) { return }
            try await Task.sleep(for: .seconds(1))
        }
        XCTFail("not said within \(Int(seconds)) s: \(words)")
    }

    /// The room's latest lines, newest first, with who said them and when (ms since 1970).
    private func lines() async throws -> [(body: String, sender: String, at: Double)] {
        try await me.events(in: roomId).compactMap { event in
            guard event["type"] as? String == "m.room.message",
                  let body = (event["content"] as? [String: Any])?["body"] as? String,
                  let sender = event["sender"] as? String else { return nil }
            return (body, sender, (event["origin_server_ts"] as? Double) ?? 0)
        }
    }
}
