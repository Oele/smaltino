import XCTest

/// Joining a room that the server takes long over, as it does over a large room on another
/// server: said after a few seconds; what asked for it can be closed, the join goes on, and the
/// room comes into the list by itself, or it is said why not. The lab proxy (scripts/ios.sh
/// starts it) keeps the request to join waiting. As Android's JoinsTest and the web's
/// joins.spec.ts.
final class JoinTests: RoomTest {
    func testAJoinThatTakesLongGoesOnWhenItsSheetIsClosed() async throws {
        guard let proxy = labProxy() else { throw XCTSkip("no lab proxy: run the tests through scripts/ios.sh test") }
        let lab = try Lab()
        let run = Lab.run
        try await lab.register("una\(run)", "una-secret-1")
        let tor = try await lab.register("tor\(run)", "tor-secret-1", signedIn: true)
        let (slow, shut) = ("slow-\(run)", "shut-\(run)")
        _ = try await tor.createPublicRoom(named: "Slow \(run)", alias: slow)
        let shutRoom = try await tor.createPublicRoom(named: "Shut \(run)", alias: shut)

        /// Keeps requests to join the room at `alias` waiting, before the server hears of them.
        func joinsWait(_ alias: String) async throws -> Int {
            let made = try await askProxy(proxy, "POST", "/_proxy/rules",
                                          ["action": "stall", "method": "POST", "path": "/v3/join/[^/]*\(alias)"]) as? [String: Any]
            let id = try XCTUnwrap(made?["id"] as? Int, "the proxy rule's ID: \(String(describing: made))")
            addTeardownBlock { _ = try? await askProxy(proxy, "DELETE", "/_proxy/rules/\(id)") }
            return id
        }
        func waiting(_ rule: Int) async throws -> Bool {
            let rules = try await askProxy(proxy, "GET", "/_proxy/rules") as? [[String: Any]] ?? []
            return rules.contains { $0["id"] as? Int == rule && ($0["holding"] as? Int ?? 0) > 0 }
        }

        signIn(Lab(through: proxy), "una\(run)", "una-secret-1")
        XCTAssertTrue(showing("No conversations yet.").waitForExistence(timeout: 60), "an empty room list")
        let long = element("joining-long")

        // "Join a room": waited for, then what it can take and that it may be closed.
        let first = try await joinsWait(slow)
        touch(app.buttons["start"], until: element("start-join"), "what can be started")
        element("start-join").tap()
        writeAtOnce("#\(slow):\(tor.server)", in: "join-sought")
        let join = app.buttons["join-address"]
        XCTAssertTrue(join.waitForExistence(timeout: 30), "the way to join it")
        join.tap()
        try await eventually("the join waiting at the proxy") { try await waiting(first) }
        XCTAssertTrue(long.waitForExistence(timeout: 15), "that this can take long")
        shot("joining-long")
        // Closed: the join goes on, and the room comes into the list, without being gone to.
        XCTAssertEqual(app.buttons["cancel"].label, "Close")
        app.buttons["cancel"].tap()
        XCTAssertTrue(long.waitForNonExistence(timeout: 10), "the sheet closed")
        let still = try await waiting(first)
        XCTAssertTrue(still, "the join still waiting, not hung up")
        _ = try await askProxy(proxy, "DELETE", "/_proxy/rules/\(first)")
        XCTAssertTrue(app.buttons["room Slow \(run)"].waitForExistence(timeout: 60), "the room in the list")
        XCTAssertFalse(app.buttons["room-title"].exists, "the room not gone to")

        // A link to a room, closed on the way; and refused in the end, which is said.
        let second = try await joinsWait(shut)
        let answer = app.buttons["link-join"]
        follow("matrix:r/\(shut):\(tor.server)?action=join", until: answer)
        answer.tap()
        XCTAssertTrue(long.waitForExistence(timeout: 20), "that this can take long")
        shot("joining-long-link")
        XCTAssertEqual(app.buttons["link-cancel"].label, "Close")
        app.buttons["link-cancel"].tap()
        XCTAssertTrue(answer.waitForNonExistence(timeout: 10), "the sheet closed")
        let stillSecond = try await waiting(second)
        XCTAssertTrue(stillSecond, "the join still waiting, not hung up")
        let inPath = try XCTUnwrap(shutRoom.addingPercentEncoding(withAllowedCharacters: .alphanumerics))
        _ = try await lab.call("PUT", "/_matrix/client/v3/rooms/\(inPath)/state/m.room.join_rules/",
                               ["join_rule": "invite"], token: tor.token)
        _ = try await askProxy(proxy, "DELETE", "/_proxy/rules/\(second)")
        let failed = element("join-failed")
        XCTAssertTrue(failed.waitForExistence(timeout: 30), "why it failed")
        XCTAssertTrue(failed.label.contains("Could not join #\(shut):\(tor.server): Your server refused this. It said:"), failed.label)
        shot("join-failed-later")
        XCTAssertFalse(app.buttons["room Shut \(run)"].exists, "not in the list")
    }

    /// Opens `link` as iOS does for a page or another app, which may ask first.
    private func follow(_ link: String, until shown: XCUIElement) {
        XCUIDevice.shared.system.open(URL(string: link)!)
        let openIt = XCUIApplication(bundleIdentifier: "com.apple.springboard").buttons["Open"]
        for _ in 0..<100 where !shown.exists {
            if openIt.exists { openIt.tap() }
            Thread.sleep(forTimeInterval: 0.2)
        }
        XCTAssertTrue(shown.waitForExistence(timeout: 30), "the question before joining")
    }
}
