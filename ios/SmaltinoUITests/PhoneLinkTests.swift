import XCTest

/// The project's own links to rooms, `https://links.smaltino.org/#/<address>`, opened
/// elsewhere on a real iPhone (scripts/ios-device.sh; skipped in a simulator): iOS hands them
/// to the app by the host's Apple association, as a universal link, in a build that claims
/// the host (`applinks:links.smaltino.org`, scripts/ios-sign-in-entitlements.py: the device's
/// test build and the opted-in Release build). A simulator's build does not claim it, and iOS
/// gives such a link to Safari there; OutsideLinkTests follows the same link inside the app.
///
/// Each link is opened through iOS as a tap in another app opens it (XCUISystem's `open`, not
/// the app started at the link), while the app is out of sight and, once, while it is not
/// running at all. The app must come to the front at the room the link names, or at the
/// question before joining a room the user is not in. The host is the real one, so that iOS
/// goes by the site's real association; the address in the fragment is the lab's.
///
/// What this looks at outside the app: only whether Safari, which would open the link
/// otherwise, is in front (its state, nothing on its screen). Pictures are of smaltino alone
/// (`shot`), and where the app did not come, it is brought back to the front at once. What
/// came to the front for each link is kept as a note ("link-route").
final class PhoneLinkTests: RoomTest {
    /// A room the user is in: opened at once, from the background and from a cold start.
    func testARoomLinkOpenedElsewhereOpensTheRoomInTheApp() async throws {
        try Phone.needed()
        let lab = try Lab()
        let run = Lab.run
        let me = try await lab.register("lia\(run)", "lia-secret-1", signedIn: true)
        let max = try await lab.register("max\(run)", "max-secret-1", signedIn: true)
        let door = "Door \(run)"
        let doorId = try await max.createPublicRoom(named: door, alias: "door-u-\(run)")
        try await me.join(doorId)
        for n in 1...3 { try await max.send("the door is open \(n)", to: doorId) }
        let link = "https://links.smaltino.org/#/%23door-u-\(run):\(max.server)"

        signIn(lab, "lia\(run)", "lia-secret-1")
        XCTAssertTrue(app.buttons["room \(door)"].waitForExistence(timeout: 60), "her room, in the list")
        let title = app.buttons["room-title"]

        // From the background: the room list out of sight, the link opened elsewhere.
        outOfSight()
        opened(link, "joined room, app in the background")
        try await eventually("the room the link names, open", seconds: 60) { title.exists && title.label.contains(door) }
        XCTAssertTrue(message("the door is open 3").waitForExistence(timeout: 30), "at its latest")
        XCTAssertFalse(app.buttons["link-join"].exists, "nothing asked: she is in it")
        shot("phone-link-room")

        // From a cold start: the app not running, started by iOS for the link (without the
        // tests' launch arguments), signed in as it was.
        app.terminate()
        XCTAssertTrue(app.wait(for: .notRunning, timeout: 10), "the app, ended")
        opened(link, "joined room, app not running")
        try await eventually("the room the link names, open after a cold start", seconds: 90) {
            title.exists && title.label.contains(door)
        }
        XCTAssertTrue(message("the door is open 3").waitForExistence(timeout: 30), "at its latest")
        XCTAssertFalse(app.buttons["link-join"].exists, "nothing asked: she is in it")
        shot("phone-link-room-cold")
    }

    /// A room the user is not in: the question before joining, with the room's name; nothing
    /// is joined until she says so.
    func testALinkToARoomNotJoinedAsksBeforeJoining() async throws {
        try Phone.needed()
        let lab = try Lab()
        let run = Lab.run
        let me = try await lab.register("mia\(run)", "mia-secret-1", signedIn: true)
        let max = try await lab.register("max\(run)", "max-secret-1", signedIn: true)
        let (porch, gate) = ("Porch \(run)", "Gate \(run)")
        // A room of her own, so that the list has something to show; and the one the link names.
        let porchId = try await max.createRoom(named: porch, invite: [me.userId])
        try await me.join(porchId)
        let gateId = try await max.createPublicRoom(named: gate, alias: "gate-u-\(run)")
        try await max.send("welcome at the gate", to: gateId)
        let link = "https://links.smaltino.org/#/%23gate-u-\(run):\(max.server)"

        signIn(lab, "mia\(run)", "mia-secret-1")
        XCTAssertTrue(app.buttons["room \(porch)"].waitForExistence(timeout: 60), "her room, in the list")

        outOfSight()
        opened(link, "room not joined, app in the background")
        let join = app.buttons["link-join"]
        XCTAssertTrue(join.waitForExistence(timeout: 60), "the question before joining")
        XCTAssertTrue(showing("Join this room?").exists, "the question")
        let preview = element("room-preview")
        XCTAssertTrue(preview.waitForExistence(timeout: 30), "what the room is")
        try await eventually("the room by its name") { preview.label.contains(gate) }
        shot("phone-link-join")
        let cancel = app.buttons["link-cancel"]
        XCTAssertTrue(cancel.exists, "the way out of the question")
        cancel.tap()
        XCTAssertTrue(join.waitForNonExistence(timeout: 30), "the question, gone")
        let joined = try await max.joined(in: gateId)
        XCTAssertFalse(joined.contains(me.userId), "not in the room: she did not say so")
    }

    // MARK: helpers

    /// Sends the app out of sight, as the home button does (nothing is pictured meanwhile);
    /// once more where the first press did not. Its state is waited for with the run loop
    /// going (`away`): XCTest hears of a change of state on the main thread, so a
    /// `Thread.sleep` there would not see one come (the first run on the phone, 2026-12-18).
    private func outOfSight() {
        var said: [String] = []
        for _ in 0..<2 where app.state == .runningForeground {
            XCUIDevice.shared.press(.home)
            let gone = away(within: 15)
            said.append("home pressed: \(Self.said(app.state))\(gone ? "" : " after 15 s")")
        }
        Phone.keep("link-route", "out of sight: " + said.joined(separator: "; "))
        XCTAssertNotEqual(app.state, .runningForeground, "the app, out of sight: \(said.joined(separator: "; "))")
    }

    /// Waits up to `seconds` for the app to leave the front, the run loop going meanwhile.
    private func away(within seconds: TimeInterval) -> Bool {
        let until = Date().addingTimeInterval(seconds)
        while app.state == .runningForeground, Date() < until {
            RunLoop.current.run(until: Date().addingTimeInterval(0.25))
        }
        return app.state != .runningForeground
    }

    /// Opens `link` through iOS, as a tap in another app does, and waits for the app to come
    /// to the front by it. Keeps a note of what came: the app, and whether Safari was in
    /// front instead. Where the app did not come, it is brought back at once, so that nothing
    /// else stays on the screen, and the test fails.
    private func opened(_ link: String, _ what: String) {
        let safari = XCUIApplication(bundleIdentifier: "com.apple.mobilesafari")
        let before = app.state
        let start = Date()
        XCUIDevice.shared.system.open(URL(string: link)!)
        let came = app.wait(for: .runningForeground, timeout: 30)
        let after = Date().timeIntervalSince(start)
        let inSafari = safari.state == .runningForeground
        Phone.keep("link-route", """
            \(what)
            link: \(link)
            the app before: \(Self.said(before))
            in front within 30 s: \(came ? "smaltino, after \(String(format: "%.1f", after)) s" : "not smaltino")
            Safari in front: \(inSafari)
            """)
        if !came { app.activate() }
        XCTAssertTrue(came, "smaltino, in front by the link (\(what)); Safari in front instead: \(inSafari)")
        XCTAssertFalse(inSafari, "Safari, in front by the link (\(what))")
    }

    private static func said(_ state: XCUIApplication.State) -> String {
        switch state {
        case .notRunning: "not running"
        case .runningBackgroundSuspended: "suspended"
        case .runningBackground: "in the background"
        case .runningForeground: "in front"
        default: "unknown"
        }
    }
}
