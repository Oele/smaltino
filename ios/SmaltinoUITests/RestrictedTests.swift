import XCTest

/// An account that the server's admin suspends, and later locks (the core's `restricted.rs`,
/// Restricted.swift; as the web's and Android's tests of it). Suspended, an invitation that is
/// accepted is refused, and from then on the list and the box's place say so; what would be
/// refused is not offered, and reading goes on. Lifted, the app finds that by itself. Locked,
/// the app shows that and the way to sign out in place of everything else; unlocked, it goes
/// back to where it was with no new start.
///
/// The lab's admin is reached through the lab proxy (`POST /_proxy/admin`, scripts/lab-admin.py),
/// which scripts/ios.sh starts. Without it, or where the lab server cannot suspend an account
/// (a build of asaroton's before 28 November), the test is skipped.
final class RestrictedTests: AppTest {
    /// Has the lab server's admin suspend, unsuspend, lock or unlock `user`; false where it cannot.
    private func admin(_ proxy: String, _ what: String, _ user: String) async -> Bool {
        var request = URLRequest(url: URL(string: proxy + "/_proxy/admin")!)
        request.httpMethod = "POST"
        request.setValue("application/json", forHTTPHeaderField: "Content-Type")
        request.httpBody = try? JSONSerialization.data(withJSONObject: ["do": what, "user": user])
        guard let (_, answer) = try? await URLSession.shared.data(for: request) else { return false }
        return (answer as? HTTPURLResponse)?.statusCode == 200
    }

    func testASuspendedOrLockedAccountIsToldSoAndWhatStillWorksKeepsWorking() async throws {
        guard let proxy = ProcessInfo.processInfo.environment["SMALTINO_PROXY"], !proxy.isEmpty else {
            throw XCTSkip("no lab proxy: run the tests through scripts/ios.sh test")
        }
        let lab = try Lab()
        let run = Lab.run
        let me = "ann\(run)"
        let ann = try await lab.register(me, "ann-secret-1")
        let bob = try await lab.register("bob\(run)", "bob-secret-1", signedIn: true)
        let room = "Glaze \(run)"
        let roomId = try await bob.createRoom(named: room, invite: [ann.userId])
        try await bob.send("the kiln is warm", to: roomId)
        signIn(lab, me, "ann-secret-1")
        expandSection("Invites")
        let accept = app.buttons["accept \(room)"]
        XCTAssertTrue(accept.waitForExistence(timeout: 60), "the invitation to \(room)")
        tap(accept, until: message("the kiln is warm"), "Bob's message")
        app.navigationBars.buttons.element(boundBy: 0).tap()
        XCTAssertTrue(app.buttons["room \(room)"].waitForExistence(timeout: 30), "the list of rooms")

        // Suspended: accepting a second invitation is refused (joining is), and from then on
        // the list says why, and the invitation says it too.
        let other = "Wheel \(run)"
        _ = try await bob.createRoom(named: other, invite: [ann.userId])
        let acceptOther = app.buttons["accept \(other)"]
        XCTAssertTrue(acceptOther.waitForExistence(timeout: 60), "the invitation to \(other)")
        guard await admin(proxy, "suspend", ann.userId) else {
            throw XCTSkip("the lab server cannot suspend an account")
        }
        acceptOther.tap()
        let suspended = element("account-suspended")
        XCTAssertTrue(suspended.waitForExistence(timeout: 30), "the banner over the list")
        XCTAssertTrue(showing("Your account is suspended: you can read, but not send").exists, "its words")
        XCTAssertTrue(element("invitation-suspended").waitForExistence(timeout: 10), "the invitation saying why")
        XCTAssertFalse(acceptOther.isEnabled, "no accepting while suspended")
        XCTAssertFalse(element("start").exists, "nothing new to start while suspended")
        shot("account-suspended-list-light")

        // In a conversation the box's place says so; reading goes on.
        app.buttons["room \(room)"].tap()
        XCTAssertTrue(message("the kiln is warm").waitForExistence(timeout: 30), "the conversation")
        XCTAssertTrue(element("account-suspended").waitForExistence(timeout: 10), "the box's place saying why")
        XCTAssertFalse(element("composer").exists, "no box to write in while suspended")
        try await bob.send("you can still read this", to: roomId)
        XCTAssertTrue(message("you can still read this").waitForExistence(timeout: 30), "Bob's message, read while suspended")
        shot("account-suspended-room-light")

        // Lifted: the app finds that by itself.
        let lifted = await admin(proxy, "unsuspend", ann.userId)
        XCTAssertTrue(lifted)
        XCTAssertTrue(element("account-suspended").waitForNonExistence(timeout: 30), "the suspension seen to be over")
        XCTAssertTrue(element("composer").waitForExistence(timeout: 10), "the box back")

        // Locked: everything gives way to what happened, and the way to sign out. (Bob's
        // message ends the sync's request under way; the next one is refused.)
        let locked = await admin(proxy, "lock", ann.userId)
        XCTAssertTrue(locked)
        try await bob.send("something for the sync", to: roomId)
        XCTAssertTrue(showing("Your account is locked").waitForExistence(timeout: 30), "the account said to be locked")
        XCTAssertFalse(element("composer").exists, "nothing of the conversation while locked")
        shot("account-locked-light")
        // Signing out is asked once more; not now.
        app.buttons["locked-sign-out"].tap()
        let asked = app.alerts.firstMatch
        XCTAssertTrue(asked.waitForExistence(timeout: 10), "the question")
        shot("account-locked-sign-out-light")
        asked.buttons["Cancel"].tap()
        XCTAssertTrue(asked.waitForNonExistence(timeout: 10), "the question gone")

        // Unlocked: back to the conversation that was open, with no new start.
        let unlocked = await admin(proxy, "unlock", ann.userId)
        XCTAssertTrue(unlocked)
        XCTAssertTrue(element("composer").waitForExistence(timeout: 60), "the conversation again")
        try await bob.send("after the lock", to: roomId)
        XCTAssertTrue(message("after the lock").waitForExistence(timeout: 75), "Bob's message after the lock")
    }
}
