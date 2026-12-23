import XCTest

/// Coming back to a conversation from its notification, after a while away (CatchingUp.swift):
/// what the device kept of it shows at once, a line says that the app is catching up while
/// the server is slow to answer, and what came meanwhile is added to what was there.
///
/// A night away is stood in for by the lab proxy (scripts/ios.sh starts it; the app signs in
/// through it): the server forgets where the app's sync stood, as a server restarted
/// overnight does, and is slow to answer, as it is to a device just woken. Apple is stood in
/// for as in PushTests: the app announces the room itself when it leaves the screen
/// (`--announce`).
final class CatchingUpTests: AppTest {
    private let springboard = XCUIApplication(bundleIdentifier: "com.apple.springboard")

    /// The lab proxy of this run, if there is one.
    private func catchingUpProxy() throws -> String {
        guard let proxy = ProcessInfo.processInfo.environment["SMALTINO_PROXY"], !proxy.isEmpty else {
            throw XCTSkip("no lab proxy: run the tests through scripts/ios.sh test")
        }
        return proxy
    }

    /// Installs a rule for Ivo's signed-in session and arranges its cleanup immediately.
    private func rule(_ proxy: String, for token: String, _ spec: [String: Any]) async throws -> Int {
        var scoped = spec
        scoped["token"] = token
        let created = try await askProxy(proxy, "POST", "/_proxy/rules", scoped) as? [String: Any]
        let id = try XCTUnwrap(created?["id"] as? Int, "the new proxy rule's ID")
        addTeardownBlock { Self.removeRule(proxy, id) }
        return id
    }

    /// Takes this rule away again, and lets go of what it still holds. (Waited for
    /// without the main actor: also in a teardown block, which XCTest runs on the main
    /// thread after a failed assertion, where waiting for the main actor waits for ever.)
    private nonisolated static func removeRule(_ proxy: String, _ id: Int) {
        var request = URLRequest(url: URL(string: proxy + "/_proxy/rules/\(id)")!)
        request.httpMethod = "DELETE"
        let done = DispatchSemaphore(value: 0)
        URLSession.shared.dataTask(with: request) { _, _, _ in done.signal() }.resume()
        _ = done.wait(timeout: .now() + 10)
    }

    /// Ivo, signed in through the proxy, with notifications on and the room of Pim's thirty
    /// lines announced whenever the app leaves the screen; the conversation was opened, and
    /// the app is back at the list of rooms. Gives Pim, the room and Ivo's app session.
    private func ivoHasReadPimsLog(_ proxy: String) async throws -> (Someone, String, String) {
        let lab = try Lab()
        let run = Lab.run
        let me = "ivo\(run)"
        try await lab.register(me, "ivo-secret-1")
        let pim = try await lab.register("pim\(run)", "pim-secret-1", signedIn: true)
        let room = "Quay \(run)"
        let roomId = try await pim.createRoom(named: room, invite: ["@\(me):\(pim.server)"])
        for line in 1...30 { try await pim.send("line \(line) of the log", to: roomId) }

        app.launchArguments += ["--push-gateway", "https://push.invalid/_matrix/push/v1/notify",
                                "--push-token", String(repeating: "d4", count: 32), "--announce", roomId]
        signIn(Lab(through: proxy), me, "ivo-secret-1")
        let turnOn = app.buttons["notice Turn on"]
        XCTAssertTrue(turnOn.waitForExistence(timeout: 60), "the notice that offers notifications")
        for _ in 0..<3 where turnOn.exists {
            notNowToSavingThePassword(seconds: 0)
            turnOn.tap()
            if turnOn.waitForNonExistence(timeout: 5) { break }
        }
        // iOS asks whether the app may notify, the first time on a simulator: it may.
        let allow = springboard.buttons["Allow"]
        let until = Date().addingTimeInterval(10)
        while Date() < until {
            if allow.exists {
                allow.tap()
                break
            }
            notNowToSavingThePassword(seconds: 0)
            Thread.sleep(forTimeInterval: 0.5)
        }
        expandSection("Invites")
        let accept = app.buttons["accept \(room)"]
        XCTAssertTrue(accept.waitForExistence(timeout: 60), "the invitation to \(room)")
        tap(accept, until: message("line 30 of the log"), "Pim's log")
        app.navigationBars.buttons.element(boundBy: 0).tap()
        XCTAssertTrue(app.buttons["room \(room)"].waitForExistence(timeout: 30), "the list of rooms")
        // Only Ivo joined this fresh room through the proxy. Its join response names the
        // room even when the SDK percent-encodes the room ID in the request path.
        let joins = try await askProxy(proxy, "POST", "/_proxy/log", [
            "method": "POST", "path": #"/(?:rooms/[^/?]+/join|join/[^/?]+)(?:\?.*)?$"#,
            "response": #""room_id"\s*:\s*"# + NSRegularExpression.escapedPattern(for: "\"\(roomId)\""),
        ]) as? [[String: Any]]
        let tokens = Set((joins ?? []).compactMap { $0["token"] as? String }.filter { !$0.isEmpty })
        let token = try XCTUnwrap(tokens.count == 1 ? tokens.first : nil, "one session joined the test room")
        return (pim, roomId, token)
    }

    /// The app leaves the screen and pauses, and the room is announced; Pim writes five lines
    /// meanwhile. Gives the notification.
    ///
    /// (The notification is looked for before Pim writes, while it is a banner: the app asks
    /// for it 2 seconds after it leaves the screen, and the banner stays some 7 seconds. Looked
    /// for after the five lines, it was gone where they took long: on the lab Synapse, in a
    /// whole suite with three classes at a time, they took some 8 seconds, and the banner,
    /// shown from 3.5 to 10.8 seconds after the app left, was gone by the 13th, when the test
    /// began to look for it on the home screen, which has no notification on it (23 December
    /// 2026). Gone by the time it is opened, `open` finds it among the others.)
    private func awayWhilePimWrites(_ pim: Someone, in roomId: String) async throws -> XCUIElement {
        XCUIDevice.shared.press(.home)
        let away = app.wait(for: .runningBackground, timeout: 30) || app.state == .runningBackgroundSuspended
        XCTAssertTrue(away, "the app, off the screen")
        try await Task.sleep(for: .seconds(4))
        let announced = springboard.descendants(matching: .any)
            .matching(NSPredicate(format: "label CONTAINS[c] %@", "New message")).firstMatch
        XCTAssertTrue(announced.waitForExistence(timeout: 30), "the notification")
        for line in 1...5 { try await pim.send("while away \(line)", to: roomId) }
        return announced
    }

    /// Opens the app from the notification `announced`: touched, while it is a banner at the
    /// top of the screen. Once that is gone (it was by the time five slow messages had been
    /// sent, 1 December) it is among the others, pulled down, where in the simulator a touch
    /// only hints at a swipe, as on a locked device (CallOutOfSightTests): it is swiped to
    /// the side there, which opens it, or shows "Open", which is touched then. Gives the
    /// moment of the touch that opens it.
    private func open(_ announced: XCUIElement) -> Date {
        if announced.waitForExistence(timeout: 2) {
            announced.tap()
            return Date()
        }
        springboard.coordinate(withNormalizedOffset: CGVector(dx: 0.25, dy: 0.005))
            .press(forDuration: 0.1, thenDragTo: springboard.coordinate(withNormalizedOffset: CGVector(dx: 0.25, dy: 0.7)))
        XCTAssertTrue(announced.waitForExistence(timeout: 10), "the notification, among the others")
        // (The notification itself: the smallest thing that says so, not the app's stack of
        // them; and of those the newest, on top. One left from an earlier run, never opened,
        // stood stacked behind it, smaller and mostly hidden, and was the one swiped; it opened
        // nothing, 23 December 2026.)
        func cell() -> XCUIElement? {
            springboard.descendants(matching: .any).matching(NSPredicate(format: "label CONTAINS[c] %@", "New message"))
                .allElementsBoundByIndex
                .filter { $0.exists && $0.frame.height > 20 }
                .min { ($0.frame.minY, $0.frame.width * $0.frame.height) < ($1.frame.minY, $1.frame.width * $1.frame.height) }
        }
        // (The swipe went all the way and opened it by itself, on both lab servers: then nothing
        // is waited for. Waited for "Open" for three seconds, the first test looked for what
        // came meanwhile seven after the swipe, when the server's six had passed.)
        let opening = springboard.descendants(matching: .any).matching(NSPredicate(format: "label == 'Open'")).firstMatch
        var touched = Date()
        for _ in 0..<3 where !opening.exists && app.state != .runningForeground {
            // (Once the list stands still after the pull.)
            Thread.sleep(forTimeInterval: 1)
            touched = Date()
            cell()?.swipeRight()
            let until = Date().addingTimeInterval(3)
            while Date() < until && app.state != .runningForeground && !opening.exists {
                Thread.sleep(forTimeInterval: 0.2)
            }
        }
        if opening.exists {
            touched = Date()
            opening.tap()
        }
        return touched
    }

    /// Back from the notification, after the server forgot where the app's sync stood and
    /// while it is slow: the conversation shows what was kept at once, says it is catching up,
    /// and then has what came meanwhile below what was there. It used to show nothing but the
    /// box to write in: the sync, begun anew, no longer brought the open room in full, the
    /// room came as one of the list with its newest message alone, and the core let go of all
    /// it held of the room but that one, which was out of sight.
    func testAConversationFromItsNotificationShowsWhatWasKeptAndCatchesUp() async throws {
        let proxy = try catchingUpProxy()
        let (pim, roomId, token) = try await ivoHasReadPimsLog(proxy)
        let announced = try await awayWhilePimWrites(pim, in: roomId)

        // The server no longer knows where the app's sync of the rooms stood; and its answers
        // to the sync take six seconds.
        let forget = try await rule(proxy, for: token, [
            "action": "answer", "path": "simplified_msc3575/sync", "body": #""conn_id":"room-list""#,
            "status": 400, "times": 1,
            "json": ["errcode": "M_UNKNOWN_POS", "error": "Unknown or expired sliding sync position."],
        ])
        let delay = try await rule(proxy, for: token, ["action": "delay", "path": "/sync", "seconds": 6, "times": 6])
        let touched = open(announced)

        // What the device kept, at once; and the line that says more is on its way.
        XCTAssertTrue(message("line 30 of the log").waitForExistence(timeout: 5), "what was kept, at once")
        XCTAssertTrue(element("catching-up").waitForExistence(timeout: 10), "the line that says the app catches up")
        XCTAssertFalse(message("while away 5").exists, "what came meanwhile, before the server said so")
        shot("catching-up-kept")
        NSLog("smaltino-test: kept shown and catching up said %.1f s after the touch", Date().timeIntervalSince(touched))

        // What came meanwhile, below what was there; and caught up.
        XCTAssertTrue(message("while away 5").waitForExistence(timeout: 60), "what came while the app was away")
        XCTAssertTrue(message("while away 1").exists, "the first of it")
        XCTAssertTrue(message("line 30 of the log").waitForExistence(timeout: 10), "what was there, still there")
        XCTAssertTrue(element("catching-up").waitForNonExistence(timeout: 30), "caught up")
        shot("catching-up-done")

        // And it goes on: what Pim writes now comes in, below the rest.
        Self.removeRule(proxy, forget)
        Self.removeRule(proxy, delay)
        for line in 1...3 { try await pim.send("back again \(line)", to: roomId) }
        XCTAssertTrue(message("back again 3").waitForExistence(timeout: 30), "what Pim writes next")
        XCTAssertTrue(message("back again 1").exists, "all of it")
        XCTAssertTrue(message("while away 5").exists, "what was there")
    }

    /// Started anew from the notification (iOS ended the app overnight), with a server that
    /// takes fifteen seconds to answer Ivo's signed-in requests: the conversation shows what was kept before
    /// any answer could have come, and says that it catches up.
    func testAStartFromANotificationShowsWhatWasKeptBeforeTheServerAnswers() async throws {
        let proxy = try catchingUpProxy()
        let (pim, roomId, token) = try await ivoHasReadPimsLog(proxy)
        let announced = try await awayWhilePimWrites(pim, in: roomId)
        app.terminate()
        XCTAssertEqual(app.state, .notRunning, "the app, ended")

        let delay = try await rule(proxy, for: token, ["action": "delay", "seconds": 15, "times": 1000])
        let touched = open(announced)
        XCTAssertTrue(message("line 30 of the log").waitForExistence(timeout: 12), "what was kept, before the server answered")
        let shownAfter = Date().timeIntervalSince(touched)
        XCTAssertTrue(element("catching-up").waitForExistence(timeout: 5), "the line that says the app catches up")
        shot("catching-up-started")
        NSLog("smaltino-test: kept shown %.1f s after the touch", shownAfter)
        XCTAssertLessThan(shownAfter, 14, "shown before any answer of the server")

        Self.removeRule(proxy, delay)
        XCTAssertTrue(message("while away 5").waitForExistence(timeout: 60), "what came while the app was away")
        XCTAssertTrue(element("catching-up").waitForNonExistence(timeout: 30), "caught up")
    }
}
